//go:build nativegui && cgo

package desktop

import (
	"errors"
	"fmt"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/process"
	"arcana-world/internal/tray"
)

type desktopPhase uint8

const (
	starting desktopPhase = iota
	windowed
	cleaning
	lite
	recovering
	restoring
	quitting
)

// 窗口退出和清理期间只保留一个目标，退出确认优先于恢复。
type intent uint8

const (
	stay intent = iota
	restore
	confirmQuit
)

// 只有事件循环能切换窗口、发布托盘状态或转移快照。业务协程运行时不读 backend。
type desktop struct {
	*session
	tray                                *tray.Tray
	window                              *windowProcess
	state                               *wire.WindowState
	generation, sequence                uint64
	live                                int
	controlled, available               bool
	phase                               desktopPhase
	intent                              intent
	recovery                            process.Retry
	lastDrop                            *wire.Reply
	windowDeadline, retry, probeTimeout <-chan time.Time
}

func (d *desktop) open() error {
	p, err := openWindow(d.ctx, &wire.Reply{
		Window: d.state, English: i18n.Language() == "en", TrayAvailable: new(d.available),
		Generation: d.generation, OperationId: d.sequence, ExitControlsLive: d.controlled,
		RequestQuit: d.intent == confirmQuit,
	})
	if err != nil {
		return err
	}
	d.window = p
	if d.generation == 0 {
		d.phase = starting
	} else {
		d.phase = restoring
	}
	d.intent = stay
	d.retry, d.probeTimeout = nil, nil
	d.windowDeadline = time.After(windowTimeout)
	return nil
}

func (d *desktop) run(events <-chan tray.Event) error {
	ticker := time.NewTicker(5 * time.Second)
	defer ticker.Stop()
	for d.ctx.Err() == nil {
		if d.window == nil && d.active == nil {
			if d.phase == cleaning {
				// 取消在途命令并等它交回业务状态后，才能释放窗口专属资源。
				d.phase = recovering
				d.sequence++
				d.start(&wire.Request{Id: d.sequence, Generation: d.generation, Action: wire.Action_RELEASE_WINDOW})
				continue
			}
			if d.intent == confirmQuit && !d.controlled {
				d.phase = quitting
				return nil
			}
			if d.intent != stay {
				if err := d.open(); err != nil {
					d.openFailed(err)
				}
			}
		}
		var requests <-chan *wire.Request
		enabled := d.phase == lite || d.phase == recovering
		if p := d.window; p != nil {
			requests = p.requests
			enabled = p.phase == visible
		}
		d.tray.Update(tray.Menu{Live: d.live, Lite: d.window == nil, Enabled: d.available && enabled && d.intent == stay})
		select {
		case <-d.ctx.Done():
			return nil
		case <-d.windowDeadline:
			d.windowDeadline = nil
			d.window.stop()
		case <-d.probeTimeout:
			// 无响应时取消交接；已在轻量模式则恢复窗口，保留可操作入口。
			d.trayEvent(tray.Unavailable)
		case <-d.retry:
			d.retry = nil
			d.intent = max(d.intent, restore)
		case <-ticker.C:
			if d.window == nil && d.available {
				d.probeTray()
			} else if !d.available {
				d.tray.Probe()
			}
		case event := <-events:
			d.trayEvent(event)
		case r, ok := <-requests:
			if !ok {
				if err := d.closed(); err != nil {
					return err
				}
				continue
			}
			if r.Quit {
				// 等窗口完成清理，显式退出才允许结束整个业务会话。
				d.phase = quitting
				<-d.window.done
				return nil
			}
			if err := d.request(r); err != nil {
				// 协议故障只回收窗口；绝不能当成用户退出并触发自动停播。
				logger.Warn("invalid window command", "err", err)
				d.window.stop()
			}
		case reply := <-d.replies:
			if reply.Id == 0 {
				d.notify(reply)
				continue
			}
			if reply.Quit {
				return nil
			}
			d.confirm(reply)
			d.published(reply)
			if d.window == nil {
				d.saveDrop()
			}
		case r := <-d.progress:
			if d.active.GetId() == r.OperationId {
				d.notify(r)
			}
		case <-d.obsChanged:
			if d.window != nil {
				d.notify(&wire.Reply{Obs: d.b.obsSnapshot()})
			}
		}
	}
	return nil
}

func (d *desktop) probeTray() {
	if d.probeTimeout == nil {
		d.probeTimeout = time.After(6 * time.Second)
		d.tray.Probe()
	}
}

func (d *desktop) request(r *wire.Request) error {
	if r.Id <= d.sequence {
		return errors.New("out-of-order native request")
	}
	d.sequence = r.Id
	p := d.window
	if p.phase == opening {
		d.windowDeadline = nil
	}
	if r.Window != nil {
		if p.phase != awaitingSnapshot || d.active != nil || r.Generation != d.generation {
			return errors.New("invalid window handoff")
		}
		d.b.chatView.set(&wire.Request{})
		d.state = r.Window
		d.windowDeadline = nil
		p.phase = detached
		return nil
	}
	switch r.Action {
	case wire.Action_RELEASE_WINDOW:
		if p.phase != visible || d.active != nil {
			return errors.New("concurrent window release")
		}
		// 每次交接重新探测；回执先于允许释放窗口的快照。
		p.phase, p.probe = probing, r
		d.probeTray()
		return nil
	case wire.Action_CANCEL_RELEASE:
		d.intent = stay
		if p.phase == probing {
			d.abortProbe()
		} else if p.phase == releasing || p.phase == awaitingSnapshot {
			d.windowDeadline = nil
			p.phase = visible
		}
		return nil
	}
	if err := d.submit(r); err != nil {
		return err
	}
	if p.phase == awaitingSnapshot && d.active != nil {
		// 拖动位置等收尾保存使用业务命令自身的时限，回执后再等待快照。
		d.windowDeadline = nil
	}
	return nil
}

func (d *desktop) abortProbe() {
	p := d.window
	id := p.probe.Id
	d.probeTimeout = nil
	d.intent = stay
	p.phase, p.probe = visible, nil
	p.send(d.ctx, &wire.Reply{Id: id, Generation: d.generation, ExitControlsLive: d.controlled})
}

func (d *desktop) trayEvent(event tray.Event) {
	p := d.window
	attached := p != nil && p.phase != detached
	switch event {
	case tray.Available, tray.Unavailable:
		d.probeTimeout = nil
		available := event == tray.Available
		if available != d.available {
			d.available = available
			if attached {
				p.send(d.ctx, &wire.Reply{TrayAvailable: new(available)})
			} else if !available {
				d.intent = max(d.intent, restore)
			} else {
				d.retry = nil
				d.recovery.Reset()
			}
		}
		if attached && p.phase == probing {
			if available {
				r := p.probe
				p.phase, p.probe = releasing, nil
				d.start(r)
			} else {
				d.abortProbe()
			}
		}
	case tray.Enter:
		if attached && p.phase == visible && d.available {
			p.send(d.ctx, &wire.Reply{EnterLite: true})
		}
	case tray.Restore:
		if !attached {
			d.recovery.Reset()
			d.intent = max(d.intent, restore)
		}
	case tray.Quit:
		// 请求退出可能和最后一帧交错；窗口交接成功后仍须恢复确认停播。
		if !attached || p.phase == probing || p.phase == releasing || p.phase == awaitingSnapshot {
			d.intent = confirmQuit
		}
		if attached {
			p.send(d.ctx, &wire.Reply{RequestQuit: true})
		}
	}
}

func (d *desktop) confirm(reply *wire.Reply) {
	if d.generation != reply.Generation || reply.RoomCleared {
		d.live = -1
		d.lastDrop = nil
	}
	d.generation, d.controlled = reply.Generation, reply.ExitControlsLive
	if reply.Room != nil {
		d.live = 0
		if reply.Room.Live {
			d.live = 1
		}
	}
	if d.window != nil {
		switch d.active.Action {
		case wire.Action_INITIALIZE, wire.Action_RESTORE_WINDOW:
			if d.active.Action == wire.Action_INITIALIZE || reply.Error == "" {
				d.window.phase, d.phase = visible, windowed
				d.recovery.Reset()
				// 启动帧已消费，不能让旧的解锁快照覆盖窗口内后续保存的设置。
				d.state = new(wire.WindowState)
			}
		case wire.Action_RELEASE_WINDOW:
			if d.window.phase == releasing {
				d.window.phase = awaitingSnapshot
				if reply.Error != "" {
					d.window.phase, d.intent = visible, stay
				}
			}
		}
		d.window.send(d.ctx, reply)
		if d.window.phase == awaitingSnapshot {
			d.windowDeadline = time.After(windowTimeout)
		}
		if d.active.Action == wire.Action_UNLOCK_OVERLAY && d.lastDrop.GetOperationId() == reply.Id && reply.Error == "" {
			d.window.send(d.ctx, d.lastDrop)
		}
	} else {
		d.record(reply)
	}
}

func (d *desktop) closed() error {
	p := d.window
	d.window, d.windowDeadline, d.probeTimeout = nil, nil, nil
	if d.ctx.Err() != nil {
		return nil
	}
	if p.phase != detached {
		err := p.err
		if err == nil {
			err = errors.New("window closed unexpectedly")
		}
		if d.generation == 0 && d.active == nil {
			return fmt.Errorf("start window: %w", err)
		}
		// 崩溃或开窗失败不是退出指令，尤其不能自动停播。
		d.b.chatView.set(&wire.Request{})
		if d.active != nil {
			d.cancel()
		}
		d.queued = nil
		d.openFailed(err)
		if p.phase != opening || d.active != nil {
			d.phase = cleaning
		}
	} else {
		d.phase = lite
		if !d.available {
			d.intent = max(d.intent, restore)
		}
	}
	d.saveDrop()
	return nil
}

func (d *desktop) openFailed(err error) {
	logger.Warn("window unavailable", "err", err)
	d.phase, d.intent = recovering, stay
	if !d.available {
		d.retry = d.recovery.Next()
		if d.retry == nil {
			// 没有托盘时保留低频恢复入口，避免持续失败形成重启风暴。
			d.retry = time.After(time.Minute)
		}
	}
}

func (d *desktop) notify(r *wire.Reply) {
	if r.Generation != 0 && r.Generation != d.generation {
		return
	}
	// 松手可能与交接帧交错。窗口已保存时快照不再携带对应解锁号。
	if r.OverlayOffset != nil {
		d.lastDrop = r
		// 浮层可能早于解锁回执报告松手；窗口必须先登记该次解锁号。
		if d.active.GetAction() == wire.Action_UNLOCK_OVERLAY && d.active.Id == r.OperationId {
			return
		}
	}
	if d.window != nil && d.window.phase != detached {
		d.window.send(d.ctx, r)
	} else {
		d.record(r)
		if d.window == nil {
			d.saveDrop()
		}
	}
}

func (d *desktop) saveDrop() {
	s, r := d.state, d.lastDrop
	if r == nil || d.active != nil || s.UnlockId == 0 || s.UnlockId != r.OperationId || s.Outputs.GetOverlay() == nil {
		return
	}
	d.lastDrop = nil
	outputs := s.Outputs
	s.UnlockId, s.Outputs = 0, nil
	outputs.Overlay.X, outputs.Overlay.Y = r.OverlayOffset.X, r.OverlayOffset.Y
	d.sequence++
	d.start(&wire.Request{Id: d.sequence, Generation: d.generation, Action: wire.Action_SAVE_OUTPUTS, Outputs: outputs})
}

func (d *desktop) record(r *wire.Reply) {
	if r.UpdateUrl != "" {
		d.state.UpdateUrl, d.state.UpdateResult = r.UpdateUrl, r.Notice
	}
	appendRecord := func(message string, warning bool) {
		if message == "" {
			return
		}
		const limit = 200
		records := d.state.Records
		if len(records) >= limit {
			records[0] = nil
			records = records[1:]
		}
		d.state.Records = append(records, &wire.ActivityRecord{Time: time.Now().Format("[15:04:05]"), Message: message, Warning: warning})
	}
	appendRecord(r.Error, true)
	appendRecord(r.Notice, r.Id == 0)
}
