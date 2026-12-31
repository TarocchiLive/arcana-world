//go:build nativegui && cgo

package desktop

import (
	"context"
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
	menu                                tray.Menu  // 由回执和推送更新的房间与输出状态。
	action                              tray.Event // 等待执行的托盘命令，0 表示没有。
	acting                              bool       // 托盘命令正在执行，期间禁用菜单项并在结束后校正勾选。
	controlled, available               bool
	phase                               desktopPhase
	intent                              intent
	recovery                            process.Retry
	lastDrop                            *wire.OverlayMoved
	windowDeadline, retry, probeTimeout <-chan time.Time
}

func (d *desktop) open() error {
	p, err := openWindow(d.ctx, &wire.Launch{
		Window: d.state, English: i18n.Language() == "en", TrayAvailable: d.available,
		Generation: d.generation, Sequence: d.sequence, ExitControlsLive: d.controlled,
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
				d.start(&wire.Request{Id: d.sequence, Generation: d.generation, Command: &wire.Request_ReleaseWindow{ReleaseWindow: &wire.Unit{}}})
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
		var finished <-chan *backgroundJob
		if d.active == nil && (d.window == nil || d.window.phase == visible || d.window.phase == detached) {
			// 交接窗口时不插入收尾，任务结果留到新窗口取得快照之后。
			if d.action != 0 {
				d.runAction()
			} else {
				finished = d.finished
			}
		}
		enabled := d.phase == lite || d.phase == recovering
		if p := d.window; p != nil {
			requests = p.requests
			enabled = p.phase == visible
		}
		enabled = enabled && d.intent == stay
		menu := d.menu
		menu.Lite, menu.Switchable = d.window == nil, d.available && enabled
		menu.Ready, menu.OBS = enabled && d.action == 0 && !d.acting, d.b.obsSnapshot().Connected
		d.tray.Update(menu)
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
			if commandIs[*wire.Request_Quit](r) {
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
		case out := <-d.replies:
			if push := out.frame.GetPush(); push != nil {
				if out.done {
					d.acting = false
					d.advance()
				}
				d.notify(push)
				continue
			}
			reply := out.frame.GetReply()
			if reply.GetQuit() {
				return nil
			}
			d.confirm(reply)
			d.published(reply)
			if d.window == nil {
				d.saveDrop()
			}
		case update := <-d.progress:
			if job := d.jobs[update.Id]; job != nil {
				job.progress = update.Progress
				d.notify(&wire.Push{Body: &wire.Push_Job{Job: update}})
			}
		case job := <-finished:
			delete(d.jobs, job.id)
			if job.kind == wire.JobKind_CHECK_UPDATE {
				d.notify(&wire.Push{Notice: job.update.GetText(), Body: &wire.Push_Job{Job: job.completed()}})
			} else {
				d.execute(nil, func(context.Context) *wire.HostFrame { return pushFrame(d.b.finishVoice(job)) })
			}
		case <-d.obsChanged:
			if d.window != nil {
				d.notify(&wire.Push{Body: &wire.Push_Obs{Obs: d.b.obsSnapshot()}})
			}
		}
	}
	return nil
}

// 托盘命令与窗口命令共用单飞队列，读写配置时不会和窗口保存交错。
func (d *desktop) runAction() {
	action := d.action
	d.action, d.acting = 0, true
	d.execute(nil, func(ctx context.Context) *wire.HostFrame { return pushFrame(d.b.trayCommand(ctx, action)) })
}

func (d *desktop) setOutputs(o *wire.Outputs) {
	if o == nil {
		return
	}
	d.menu.Overlay, d.menu.OverlayLocked = o.Overlay.Enabled, o.OverlayLocked
	d.menu.Voice, d.menu.VoiceLocked = o.Voice.Enabled, o.VoiceLocked
	// 轻量模式下待保存的拖动草稿不能把开关改回交接时的状态。
	if draft := d.state.Outputs; draft != nil {
		draft.Overlay.Enabled, draft.Voice.Enabled = o.Overlay.Enabled, o.Voice.Enabled
	}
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
	switch c := r.Command.(type) {
	case *wire.Request_Handoff:
		if p.phase != awaitingSnapshot || d.active != nil || r.Generation != d.generation {
			return errors.New("invalid window handoff")
		}
		d.b.chatView.set(0)
		d.state = c.Handoff
		d.windowDeadline = nil
		p.phase = detached
		return nil
	case *wire.Request_ReleaseWindow:
		if p.phase != visible || d.queued != nil || d.active != nil && d.active.request != nil {
			return errors.New("concurrent window release")
		}
		// 每次交接重新探测；回执先于允许释放窗口的快照。
		p.phase, p.probe = probing, r
		d.probeTray()
		return nil
	case *wire.Request_CancelRelease:
		d.intent = stay
		if p.phase == probing {
			d.abortProbe()
		} else if p.phase == releasing || p.phase == awaitingSnapshot {
			d.windowDeadline = nil
			p.phase = visible
		}
		return nil
	case *wire.Request_Cancel:
		d.cancel(c.Cancel)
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

func (d *desktop) cancel(id uint64) {
	if a := d.active; a != nil && a.request.GetId() == id {
		a.cancel()
	} else if d.queued.GetId() == id {
		d.queued = nil
		d.answer(id, i18n.T(i18n.TUIStatusOperationCanceled))
	} else if job := d.jobs[id]; job != nil {
		job.cancel()
	}
}

func (d *desktop) abortProbe() {
	p := d.window
	id := p.probe.Id
	d.probeTimeout = nil
	d.intent = stay
	p.phase, p.probe = visible, nil
	d.answer(id, "")
}

// 未执行的命令由事件循环直接回执。
func (d *desktop) answer(id uint64, message string) {
	d.window.send(d.ctx, replyFrame(&wire.Reply{
		Id: id, Generation: d.generation, Error: message, State: &wire.State{ExitControlsLive: d.controlled},
	}))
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
				p.send(d.ctx, pushFrame(&wire.Push{Body: &wire.Push_TrayAvailable{TrayAvailable: available}}))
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
				if err := d.submit(r); err != nil {
					logger.Warn("window release", "err", err)
					p.stop()
				}
			} else {
				d.abortProbe()
			}
		}
	case tray.Enter:
		if attached && p.phase == visible && d.available {
			p.send(d.ctx, pushFrame(&wire.Push{Body: &wire.Push_EnterLite{EnterLite: &wire.Unit{}}}))
		}
	case tray.Restore:
		if !attached {
			d.recovery.Reset()
			d.intent = max(d.intent, restore)
		}
	case tray.ToggleOverlay, tray.ToggleVoice, tray.ConnectOBS:
		d.action = event
	case tray.Silence:
		d.b.feed.InterruptVoice()
	case tray.Quit:
		// 请求退出可能和最后一帧交错；窗口交接成功后仍须恢复确认停播。
		if !attached || p.phase == probing || p.phase == releasing || p.phase == awaitingSnapshot {
			d.intent = confirmQuit
		}
		if attached {
			p.send(d.ctx, pushFrame(&wire.Push{Body: &wire.Push_RequestQuit{RequestQuit: &wire.Unit{}}}))
		}
	}
}

func (d *desktop) confirm(reply *wire.Reply) {
	state, request := reply.State, d.active.request
	if d.generation != reply.Generation || state.RoomCleared {
		d.menu.Room, d.menu.Live = 0, tray.LiveUnknown
		d.lastDrop = nil
	}
	d.setOutputs(state.Outputs)
	d.generation, d.controlled = reply.Generation, state.ExitControlsLive
	if state.Room != nil {
		d.menu.Room, d.menu.Live = state.Room.Id, tray.OffAir
		if state.Room.Live {
			d.menu.Live = tray.Live
		}
	}
	if d.window != nil {
		switch request.GetCommand().(type) {
		case *wire.Request_Initialize, *wire.Request_RestoreWindow:
			if commandIs[*wire.Request_Initialize](request) || reply.Error == "" {
				d.window.phase, d.phase = visible, windowed
				d.recovery.Reset()
				// 启动帧已消费，不能让旧的解锁快照覆盖窗口内后续保存的设置。
				d.state = new(wire.WindowState)
				for _, job := range d.jobs {
					if job.kind != wire.JobKind_CHECK_UPDATE {
						state.Job = job.snapshot()
					}
				}
			}
		case *wire.Request_ReleaseWindow:
			if d.window.phase == releasing {
				d.window.phase = awaitingSnapshot
				if reply.Error != "" {
					d.window.phase, d.intent = visible, stay
				}
			}
		}
		d.window.send(d.ctx, replyFrame(reply))
		if d.window.phase == awaitingSnapshot {
			d.windowDeadline = time.After(windowTimeout)
		}
		if commandIs[*wire.Request_UnlockOverlay](request) && d.lastDrop.GetUnlockId() == reply.Id && reply.Error == "" {
			d.window.send(d.ctx, pushFrame(&wire.Push{Body: &wire.Push_OverlayMoved{OverlayMoved: d.lastDrop}}))
		}
	} else {
		d.record(reply.Error, true)
		d.record(reply.Notice, false)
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
		d.b.chatView.set(0)
		if d.active != nil && d.active.request != nil {
			d.active.cancel()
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

func (d *desktop) notify(p *wire.Push) {
	if p.Generation != 0 && p.Generation != d.generation {
		return
	}
	d.setOutputs(p.GetOutputs())
	// 松手可能与交接帧交错。窗口已保存时快照不再携带对应解锁号。
	if moved := p.GetOverlayMoved(); moved != nil {
		d.lastDrop = moved
		// 浮层可能早于解锁回执报告松手；窗口必须先登记该次解锁号。
		if d.active != nil && commandIs[*wire.Request_UnlockOverlay](d.active.request) && d.active.request.Id == moved.UnlockId {
			return
		}
	}
	if d.window != nil && d.window.phase != detached {
		d.window.send(d.ctx, pushFrame(p))
	} else {
		job := p.GetJob()
		d.record(job.GetError(), true)
		d.recordUpdate(job.GetUpdate())
		d.recordUpdate(p.GetUpdate())
		d.record(p.Notice, job == nil)
		if d.window == nil {
			d.saveDrop()
		}
	}
}

func (d *desktop) saveDrop() {
	s, moved := d.state, d.lastDrop
	if moved == nil || d.active != nil || s.UnlockId == 0 || s.UnlockId != moved.UnlockId || s.Outputs.GetOverlay() == nil {
		return
	}
	d.lastDrop = nil
	outputs := s.Outputs
	s.UnlockId, s.Outputs = 0, nil
	outputs.Overlay.X, outputs.Overlay.Y = moved.X, moved.Y
	d.sequence++
	r := &wire.Request{Id: d.sequence, Generation: d.generation, Command: &wire.Request_SaveOutputs{SaveOutputs: outputs}}
	d.execute(nil, func(ctx context.Context) *wire.HostFrame { return replyFrame(d.b.handle(ctx, r)) })
}

// 窗口不在时由宿主保留操作记录和更新结果，恢复时随启动帧交回。
func (d *desktop) recordUpdate(update *wire.Update) {
	if update.GetUrl() != "" {
		d.state.UpdateUrl, d.state.UpdateResult = update.Url, update.Text
	}
}

func (d *desktop) record(message string, warning bool) {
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
