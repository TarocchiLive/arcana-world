//go:build nativegui && cgo

// Package native 在初始线程运行 GPUI，工作协程串行处理业务命令。
package native

/*
#include "include/arcana_native.h"
*/
import "C"

import (
	"context"
	"errors"
	"sync"
	"time"
	"unsafe"

	"arcana-world/internal/app"
	"arcana-world/internal/helperpath"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/native/wire"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
	"arcana-world/internal/tts/models"
	"google.golang.org/protobuf/proto"
)

const maxFrame = 8 << 20

func next(host *C.ArcanaHost) (*wire.Request, error) {
	var frame C.ArcanaFrame
	if !C.arcana_next(host, &frame) {
		return nil, nil
	}
	defer C.arcana_release(frame)
	if frame.len == 0 || frame.len > maxFrame || frame.data == nil {
		return nil, errors.New("invalid native request length")
	}
	r := new(wire.Request)
	if err := proto.Unmarshal(unsafe.Slice((*byte)(unsafe.Pointer(frame.data)), int(frame.len)), r); err != nil || r.Id == 0 {
		return nil, errors.New("invalid native request")
	}
	return r, nil
}

func send(host *C.ArcanaHost, reply *wire.Reply) bool {
	if proto.Size(reply) > maxFrame {
		reply = &wire.Reply{Id: reply.Id, Generation: reply.Generation, Error: i18n.T(i18n.NativeLargeReply)}
	}
	data, err := proto.Marshal(reply)
	if err != nil || len(data) == 0 {
		return false
	}
	return bool(C.arcana_reply(host, (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(data))), C.size_t(len(data))))
}

// Run 接管日志与目录锁。所有协程结束后才能释放跨语言会话。
func Run(parent context.Context, s *store.Store, disk *journal.Log, options app.DesktopOptions) (err error) {
	if err := helperpath.ConfigurePortableData("libexec"); err != nil {
		return errors.Join(err, disk.Close())
	}
	ctx, cancel := context.WithCancel(parent)
	defer cancel()
	b, err := newBackend(ctx, s, options)
	if err != nil {
		return errors.Join(err, disk.Close())
	}
	if err = ctx.Err(); err != nil {
		return errors.Join(err, b.close(disk, false))
	}
	host := C.arcana_create()
	defer C.arcana_destroy(host)
	var workers sync.WaitGroup
	// 关闭必须和阻塞在 next/reply 的线程并行，不能依赖它们先返回。
	workers.Go(func() { <-ctx.Done(); C.arcana_close(host) })
	workers.Go(func() {
		defer cancel()
		final, serveErr := b.serve(ctx, host)
		if final == nil {
			cancel()
			err = errors.Join(serveErr, b.close(disk, false))
			return
		}
		// 只剩清除结果需要交付。失败时保留窗口，直到用户关闭或收到退出信号。
		err = b.close(disk, true)
		if err != nil {
			final.Error = presentation.PlainText(journal.Redact(err.Error()), 512)
		}
		if send(host, final) {
			<-ctx.Done()
		}
	})
	status := C.arcana_run(host, C.bool(i18n.Language() == "en"))
	cancel()
	workers.Wait()
	if status != 0 {
		return errors.Join(err, errors.New("Arcana World: GPUI initialization failed"))
	}
	return err
}

// 确认清除后停止接收命令，回收后台任务，留出最后一次回执的通道。
func (b *backend) serve(ctx context.Context, host *C.ArcanaHost) (final *wire.Reply, err error) {
	var tasks sync.WaitGroup
	ctx, stop := context.WithCancel(ctx)
	defer tasks.Wait()
	defer stop()
	defer func() {
		if final == nil {
			C.arcana_close(host)
		}
	}()
	emit := func(r *wire.Reply) bool { return send(host, r) }
	b.feed.Report = func(err error, previewEnded bool) {
		reply := &wire.Reply{Notice: journal.Redact(err.Error())}
		if previewEnded {
			reply.OverlayPreview = new(false)
		}
		emit(reply)
	}
	b.progress = func(id uint64, p models.Progress) {
		emit(&wire.Reply{OperationId: id, Progress: app.VoiceModelProgress(p)})
	}
	tasks.Go(func() {
		var last wire.Obs
		for {
			select {
			case <-ctx.Done():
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
				if !emit(&wire.Reply{Obs: snapshot}) {
					return
				}
			}
		}
	})
	var active uint64
	var cancel context.CancelFunc
	var done chan struct{}
	for {
		r, err := next(host)
		if r == nil || ctx.Err() != nil {
			return nil, err
		}
		if r.Action == wire.Action_SET_CHAT_VISIBLE {
			b.chatView.set(r)
			continue
		}
		if r.Action == wire.Action_CANCEL {
			if active == r.OperationId && cancel != nil {
				cancel()
			}
			continue
		}
		// UI 单飞，下一次操作在处理前等待上次发布完成。读队列始终可以接收取消。
		if done != nil {
			<-done
		}
		if ctx.Err() != nil {
			return nil, nil
		}
		if r.Action == wire.Action_CLEAR_DATA {
			// 这里只校验当前代次和确认文字，不能让清理任务等待自身退出。
			reply := b.handle(ctx, r)
			if reply.Quit {
				return reply, nil
			}
			if !emit(reply) {
				return nil, nil
			}
			continue
		}
		budget := 45 * time.Second
		if r.Action == wire.Action_INSTALL_VOICE_MODEL || r.Action == wire.Action_VERIFY_VOICE_MODEL {
			budget = 45 * time.Minute
		}
		if r.Action == wire.Action_PREVIEW_VOICE {
			budget = 3 * time.Minute
		}
		op, finish := context.WithTimeout(ctx, budget)
		active, cancel, done = r.Id, finish, make(chan struct{})
		completed := done
		tasks.Go(func() {
			defer close(completed)
			defer finish()
			reply := b.handle(op, r)
			// 存储方式单独记录，避免覆盖命令的成功结果或失败原因。
			if b.store.TakeFileStorageNotice() && !emit(&wire.Reply{Notice: i18n.T(i18n.StoreFileStorageFallback)}) {
				C.arcana_close(host)
				return
			}
			if !emit(reply) {
				C.arcana_close(host)
				return
			}
			// 新代次和房间必须先由命令回执发布，随后才允许后台推送。
			if reply.Chat != nil && reply.Chat.RoomId != 0 {
				b.chat.start(ctx, &tasks, emit)
			}
			b.publishThumbnail(ctx, &tasks, emit, reply)
			if r.Action == wire.Action_INITIALIZE && reply.Settings != nil && reply.Settings.CheckUpdates {
				proxy := b.store.Config().Proxy
				tasks.Go(func() {
					update, err := b.options.CheckUpdate(ctx, proxy)
					if err == nil && update.Newer {
						emit(&wire.Reply{UpdateUrl: update.URL, Notice: formatUpdate(update)})
					}
				})
			}
		})
	}
}
