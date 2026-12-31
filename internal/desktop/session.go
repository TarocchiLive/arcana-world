//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/process"
	"arcana-world/internal/tray"
	"arcana-world/internal/tts/models"

	"google.golang.org/protobuf/proto"
)

// 后台推送不持有窗口管道。业务命令单飞，命令完成后才读取新的账号和房间状态。
type session struct {
	ctx        context.Context
	b          *backend
	tasks      sync.WaitGroup
	replies    chan *wire.HostFrame
	progress   chan *wire.Push
	obsChanged chan struct{}
	active     *wire.Request
	cancel     context.CancelFunc
	queued     *wire.Request
}

func (s *session) emit(f *wire.HostFrame) bool {
	select {
	case s.replies <- f:
		return true
	case <-s.ctx.Done():
		return false
	}
}

func replyFrame(r *wire.Reply) *wire.HostFrame {
	return &wire.HostFrame{Body: &wire.HostFrame_Reply{Reply: r}}
}

func pushFrame(p *wire.Push) *wire.HostFrame {
	return &wire.HostFrame{Body: &wire.HostFrame_Push{Push: p}}
}

func (s *session) push(p *wire.Push) bool { return s.emit(pushFrame(p)) }

func (s *session) listen() {
	b := s.b
	b.feed.OverlayMoved = func(id uint64, x, y float64) {
		s.push(&wire.Push{Body: &wire.Push_OverlayMoved{OverlayMoved: &wire.OverlayMoved{UnlockId: id, X: x, Y: y}}})
	}
	b.feed.Report = func(err error, previewEnded bool) {
		push := &wire.Push{Notice: journal.Redact(err.Error())}
		if previewEnded {
			push.Body = &wire.Push_OverlayPreview{}
		}
		s.push(push)
	}
	b.progress = func(id uint64, p models.Progress) {
		// 单飞命令只有一个进度源，慢窗口只需看到最新进度。
		select {
		case <-s.progress:
		default:
		}
		select {
		case s.progress <- &wire.Push{Body: &wire.Push_Job{Job: &wire.Job{Id: id, Kind: wire.JobKind_INSTALL_MODEL, Progress: app.VoiceModelProgress(p)}}}:
		default:
		}
	}
	s.tasks.Go(func() {
		var last wire.Obs
		for {
			select {
			case <-s.ctx.Done():
				return
			case _, ok := <-b.obs.Events():
				if !ok {
					return
				}
				snapshot := b.obsSnapshot()
				if proto.Equal(snapshot, &last) {
					continue
				}
				last.Connected, last.Active, last.Reconnecting = snapshot.Connected, snapshot.Active, snapshot.Reconnecting
				select {
				case s.obsChanged <- struct{}{}:
				default:
				}
			}
		}
	})
}

func (s *session) submit(r *wire.Request) error {
	switch c := r.Command.(type) {
	case *wire.Request_ChatVisible:
		var visit uint64
		if c.ChatVisible {
			visit = r.Id
		}
		s.b.chatView.set(visit)
		return nil
	case *wire.Request_Cancel:
		if s.active != nil && s.active.Id == c.Cancel {
			s.cancel()
		}
		return nil
	}
	if s.active != nil {
		// 登录弹窗关闭时紧随取消命令提交清理请求。
		if s.queued != nil || !commandIs[*wire.Request_CancelLogin](r) {
			return errors.New("concurrent native commands")
		}
		s.queued = r
		return nil
	}
	s.start(r)
	return nil
}

func (s *session) start(r *wire.Request) {
	budget := 45 * time.Second
	switch r.Command.(type) {
	case *wire.Request_InstallVoiceModel, *wire.Request_VerifyVoiceModel:
		budget = 45 * time.Minute
	case *wire.Request_PreviewVoice:
		budget = 3 * time.Minute
	}
	op, finish := context.WithTimeout(s.ctx, budget)
	s.active, s.cancel = r, finish
	s.tasks.Go(func() {
		defer finish()
		// 与后台通知共用有界队列。旧监听器退出前发出的状态必须排在配置回执之前。
		s.emit(replyFrame(s.b.handle(op, r)))
	})
}

// 回执排在新代次的推送前；恢复时只取快照，不重启已有的弹幕和更新任务。
func (s *session) published(reply *wire.Reply) {
	b, state := s.b, reply.State
	if !commandIs[*wire.Request_RestoreWindow](s.active) && state.Chat.GetRoomId() != 0 {
		b.chat.start(s.ctx, &s.tasks, s.push)
	}
	b.publishThumbnail(s.ctx, &s.tasks, s.push, reply)
	if commandIs[*wire.Request_Initialize](s.active) && state.Settings.GetCheckUpdates() {
		proxy := b.store.Config().Proxy
		s.tasks.Go(func() {
			update, err := b.options.CheckUpdate(s.ctx, proxy)
			if err == nil && update.Newer {
				text := formatUpdate(update)
				s.push(&wire.Push{Notice: text, Body: &wire.Push_Update{Update: &wire.Update{Url: update.URL, Text: text}}})
			}
		})
	}
	s.active, s.cancel = nil, nil
	if r := s.queued; r != nil {
		s.queued = nil
		s.start(r)
	}
}

func (b *backend) serve(parent context.Context, t *tray.Tray, events <-chan tray.Event) error {
	ctx, cancel := context.WithCancel(parent)
	s := &session{ctx: ctx, b: b, replies: make(chan *wire.HostFrame, 4),
		progress: make(chan *wire.Push, 1), obsChanged: make(chan struct{}, 1)}
	d := desktop{session: s, tray: t, live: -1, state: new(wire.WindowState),
		recovery: process.Retry{Limit: 4, Delay: time.Second}}
	defer func() {
		cancel()
		if d.window != nil {
			d.window.stop()
			<-d.window.done
		}
		s.tasks.Wait()
	}()
	s.listen()
	if err := d.open(); err != nil {
		return fmt.Errorf("start window: %w", err)
	}
	return d.run(events)
}
