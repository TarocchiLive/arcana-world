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

const commandBudget = 45 * time.Second

// 后台推送不持有窗口管道。业务命令单飞，命令完成后才读取新的账号和房间状态。
type session struct {
	ctx        context.Context
	b          *backend
	tasks      sync.WaitGroup
	replies    chan outgoing
	progress   chan *wire.Job
	obsChanged chan struct{}
	active     *command
	queued     *wire.Request
	jobs       map[uint64]*backgroundJob // 仅事件循环访问。
	finished   chan *backgroundJob
}

// done 表示当前命令已经交回业务状态。它与通知共用一个队列，完成不会越过先发出的通知。
type outgoing struct {
	frame *wire.HostFrame
	done  bool
}

// request 为空表示宿主自己的收尾命令，窗口并不知情。
type command struct {
	request *wire.Request
	cancel  context.CancelFunc
}

// backgroundJob 不占用业务命令；需要共享状态的收尾由事件循环另起内部命令完成。
type backgroundJob struct {
	id                 uint64
	kind               wire.JobKind
	provider, progress string
	budget             time.Duration
	run                func(context.Context, func(models.Progress)) error
	cancel             context.CancelFunc
	err                error
	update             *wire.Update
}

// 帧会交给窗口写入协程，每次都返回新消息。
func (j *backgroundJob) snapshot() *wire.Job {
	return &wire.Job{Id: j.id, Kind: j.kind, Provider: j.provider, Progress: j.progress}
}

func (j *backgroundJob) completed() *wire.Job {
	job := &wire.Job{Id: j.id, Kind: j.kind, Provider: j.provider, Done: true, Update: j.update}
	if j.err != nil {
		logger.Warn("background job failed", "kind", j.kind, "id", j.id, "err", j.err)
		job.Error = errorText(j.err)
	}
	return job
}

func (s *session) emit(o outgoing) bool {
	select {
	case s.replies <- o:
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

func (s *session) push(p *wire.Push) bool { return s.emit(outgoing{frame: pushFrame(p)}) }

func (s *session) listen() {
	b := s.b
	b.feed.OverlayMoved = func(id uint64, x, y float64) {
		s.push(&wire.Push{Body: &wire.Push_OverlayMoved{OverlayMoved: &wire.OverlayMoved{UnlockId: id, X: x, Y: y}}})
	}
	b.feed.Report = func(errs app.OutputErrors, previewEnded bool) {
		push := &wire.Push{Notice: journal.Redact(errs.Err().Error())}
		if previewEnded {
			push.Body = &wire.Push_OverlayPreview{}
		}
		s.push(push)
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
	if c, ok := r.Command.(*wire.Request_ChatVisible); ok {
		var visit uint64
		if c.ChatVisible {
			visit = r.Id
		}
		s.b.chatView.set(visit)
		return nil
	}
	if s.active != nil {
		// 窗口不知道内部命令正在运行；登录弹窗关闭时紧随取消命令提交清理请求。
		if s.queued != nil || s.active.request != nil && !commandIs[*wire.Request_CancelLogin](r) {
			return errors.New("concurrent native commands")
		}
		s.queued = r
		return nil
	}
	s.start(r)
	return nil
}

func (s *session) start(r *wire.Request) {
	s.execute(r, func(op context.Context) *wire.HostFrame { return replyFrame(s.b.handle(op, r)) })
}

func (s *session) execute(r *wire.Request, run func(context.Context) *wire.HostFrame) {
	op, cancel := context.WithTimeout(s.ctx, commandBudget)
	s.active = &command{request: r, cancel: cancel}
	s.tasks.Go(func() {
		defer cancel()
		// 与后台通知共用有界队列。旧监听器退出前发出的状态必须排在配置回执之前。
		s.emit(outgoing{frame: run(op), done: true})
	})
}

// 当前命令已交回业务状态，继续执行等待中的请求。
func (s *session) advance() {
	s.active = nil
	if r := s.queued; r != nil {
		s.queued = nil
		s.start(r)
	}
}

func (s *session) launch(j *backgroundJob) {
	ctx, cancel := context.WithTimeout(s.ctx, j.budget)
	j.cancel = cancel
	s.jobs[j.id] = j
	s.tasks.Go(func() {
		defer cancel()
		j.err = j.run(ctx, func(p models.Progress) {
			// 同时只有一个任务报告进度，慢窗口只需看到最新值。
			select {
			case <-s.progress:
			default:
			}
			select {
			case s.progress <- &wire.Job{Id: j.id, Kind: j.kind, Provider: j.provider, Progress: app.VoiceModelProgress(p)}:
			default:
			}
		})
		select {
		case s.finished <- j:
		case <-s.ctx.Done():
		}
	})
}

// 回执排在新代次的推送前；恢复时只取快照，不重启已有的弹幕和更新任务。
func (s *session) published(reply *wire.Reply) {
	b, state, request := s.b, reply.State, s.active.request
	if !commandIs[*wire.Request_RestoreWindow](request) && state.Chat.GetRoomId() != 0 {
		b.chat.start(s.ctx, &s.tasks, s.push)
	}
	b.publishThumbnail(s.ctx, &s.tasks, s.push, reply)
	if commandIs[*wire.Request_Initialize](request) && state.Settings.GetCheckUpdates() {
		proxy := b.store.Config().Proxy
		s.tasks.Go(func() {
			update, err := b.options.CheckUpdate(s.ctx, proxy)
			if err == nil && update.Newer {
				text := formatUpdate(update)
				s.push(&wire.Push{Notice: text, Body: &wire.Push_Update{Update: &wire.Update{Url: update.URL, Text: text}}})
			}
		})
	}
	if job := b.prepared; job != nil {
		b.prepared = nil
		s.launch(job)
	}
	s.advance()
}

func (b *backend) serve(parent context.Context, t *tray.Tray, events <-chan tray.Event) error {
	ctx, cancel := context.WithCancel(parent)
	s := &session{ctx: ctx, b: b, replies: make(chan outgoing, 4),
		progress: make(chan *wire.Job, 1), obsChanged: make(chan struct{}, 1),
		jobs: make(map[uint64]*backgroundJob), finished: make(chan *backgroundJob, 2)}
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
