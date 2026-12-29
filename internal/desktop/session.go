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
	replies    chan *wire.Reply
	progress   chan *wire.Reply
	obsChanged chan struct{}
	active     *wire.Request
	cancel     context.CancelFunc
	queued     *wire.Request
}

func (s *session) emit(r *wire.Reply) bool {
	select {
	case s.replies <- r:
		return true
	case <-s.ctx.Done():
		return false
	}
}

func (s *session) listen() {
	b := s.b
	b.feed.OverlayMoved = func(id uint64, x, y float64) {
		s.emit(&wire.Reply{OperationId: id, OverlayOffset: &wire.OverlayOffset{X: x, Y: y}})
	}
	b.feed.Report = func(err error, previewEnded bool) {
		reply := &wire.Reply{Notice: journal.Redact(err.Error())}
		if previewEnded {
			reply.OverlayPreview = new(false)
		}
		s.emit(reply)
	}
	b.progress = func(id uint64, p models.Progress) {
		// 单飞命令只有一个进度源，慢窗口只需看到最新进度。
		select {
		case <-s.progress:
		default:
		}
		select {
		case s.progress <- &wire.Reply{OperationId: id, Progress: app.VoiceModelProgress(p)}:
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
	switch r.Action {
	case wire.Action_SET_CHAT_VISIBLE:
		s.b.chatView.set(r)
		return nil
	case wire.Action_CANCEL:
		if s.active != nil && s.active.Id == r.OperationId {
			s.cancel()
		}
		return nil
	}
	if s.active != nil {
		// 登录弹窗关闭时紧随取消命令提交清理请求。
		if s.queued != nil || r.Action != wire.Action_CANCEL_LOGIN {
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
	switch r.Action {
	case wire.Action_INSTALL_VOICE_MODEL, wire.Action_VERIFY_VOICE_MODEL:
		budget = 45 * time.Minute
	case wire.Action_PREVIEW_VOICE:
		budget = 3 * time.Minute
	}
	op, finish := context.WithTimeout(s.ctx, budget)
	s.active, s.cancel = r, finish
	s.tasks.Go(func() {
		defer finish()
		// 与后台通知共用有界队列。旧监听器退出前发出的状态必须排在配置回执之前。
		s.emit(s.b.handle(op, r))
	})
}

// 回执排在新代次的推送前；恢复时只取快照，不重启已有的弹幕和更新任务。
func (s *session) published(reply *wire.Reply) {
	b, action := s.b, s.active.Action
	if action != wire.Action_RESTORE_WINDOW && reply.Chat.GetRoomId() != 0 {
		b.chat.start(s.ctx, &s.tasks, s.emit)
	}
	b.publishThumbnail(s.ctx, &s.tasks, s.emit, reply)
	if action == wire.Action_INITIALIZE && reply.Settings.GetCheckUpdates() {
		proxy := b.store.Config().Proxy
		s.tasks.Go(func() {
			update, err := b.options.CheckUpdate(s.ctx, proxy)
			if err == nil && update.Newer {
				s.emit(&wire.Reply{UpdateUrl: update.URL, Notice: formatUpdate(update)})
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
	s := &session{ctx: ctx, b: b, replies: make(chan *wire.Reply, 4),
		progress: make(chan *wire.Reply, 1), obsChanged: make(chan struct{}, 1)}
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
