//go:build nativegui && cgo

package desktop

import (
	"context"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/process"

	"google.golang.org/protobuf/proto"
)

const maxFrame = 8 << 20
const windowTimeout = 20 * time.Second

// 窗口状态只由桌面事件循环推进；进程状态和管道由 process 管理。
type windowPhase uint8

const (
	opening windowPhase = iota
	visible
	probing
	releasing
	awaitingSnapshot
	detached
)

type windowProcess struct {
	phase    windowPhase
	probe    *wire.Request
	requests chan *wire.Request
	replies  chan *wire.Reply
	stop     context.CancelFunc
	done     chan struct{}
	err      error
}

func openWindow(parent context.Context, bootstrap *wire.Reply) (*windowProcess, error) {
	path, err := process.Resolve(process.GUI, "")
	if err != nil {
		return nil, fmt.Errorf(i18n.T(i18n.NativeMissingGUI), path)
	}
	ctx, cancel := context.WithCancel(parent)
	child, err := process.Start(ctx, exec.Command(path))
	if err != nil {
		cancel()
		return nil, err
	}
	p := &windowProcess{
		requests: make(chan *wire.Request), replies: make(chan *wire.Reply, 16),
		stop: cancel, done: make(chan struct{}),
	}
	go func() {
		defer close(p.done)
		defer close(p.requests)
		defer cancel()
		defer child.Out.Close()
		p.err = child.WithTimeout(windowTimeout, func() error {
			var hello wire.Hello
			if err := ipc.Read(child.Out, 4096, &hello); err != nil {
				return err
			}
			if err := ipc.Check(&hello, "gui", "window-v1", "handoff-v1"); err != nil {
				logger.Warn("window handshake failed", "err", err)
				return errors.New(i18n.T(i18n.NativeIncompatible))
			}
			return ipc.Write(child.In, maxFrame, bootstrap)
		})
		if p.err != nil {
			cancel()
			_ = child.Wait()
			return
		}
		writerDone := make(chan struct{})
		go func() {
			defer close(writerDone)
			defer cancel()
			p.write(ctx, child)
		}()
		p.err = p.read(ctx, child, bootstrap.Generation == 0)
		if p.err != nil {
			cancel()
		}
		// 最后一帧已经写完，允许窗口自行结束；卡死的退出钩子不能占住托盘。
		err := child.Stop(3 * time.Second)
		cancel()
		<-writerDone
		p.err = errors.Join(p.err, err)
	}()
	return p, nil
}

func (p *windowProcess) read(ctx context.Context, child *process.Child, initial bool) error {
	var buf []byte
	first := true
	for {
		r := new(wire.Request)
		var err error
		buf, err = ipc.ReadFrame(child.Out, binary.BigEndian, maxFrame, buf)
		if err != nil {
			if errors.Is(err, io.EOF) || ctx.Err() != nil {
				return nil
			}
			return fmt.Errorf("window pipe: %w", err)
		}
		if err := proto.Unmarshal(buf, r); err != nil || (r.Id == 0 && !r.Quit) || (r.Quit && (r.Id != 0 || r.Window != nil)) {
			return errors.New("invalid window request")
		}
		if first {
			if initial && r.Action != wire.Action_INITIALIZE || !initial && r.Action != wire.Action_RESTORE_WINDOW {
				return errors.New("invalid window initialization")
			}
			first = false
			child.Ready()
		}
		select {
		case p.requests <- r:
		case <-ctx.Done():
			return nil
		}
		if r.Quit || r.Window != nil {
			return nil
		}
	}
}

func (p *windowProcess) write(ctx context.Context, child *process.Child) {
	var enc ipc.Encoder
	for {
		select {
		case <-ctx.Done():
			return
		case reply := <-p.replies:
			err := child.WithTimeout(windowTimeout, func() error {
				err := enc.Write(child.In, maxFrame, reply)
				if errors.Is(err, ipc.ErrTooLarge) {
					return enc.Write(child.In, maxFrame, &wire.Reply{Id: reply.Id, Generation: reply.Generation, ExitControlsLive: reply.ExitControlsLive, Error: i18n.T(i18n.NativeLargeReply)})
				}
				return err
			})
			if err != nil {
				if ctx.Err() == nil {
					logger.Warn("window pipe closed", "err", err)
				}
				return
			}
		}
	}
}

func (p *windowProcess) send(ctx context.Context, reply *wire.Reply) {
	select {
	case p.replies <- reply:
		return
	default:
	}
	// 可靠消息保持顺序；慢窗口耗尽预算时只回收窗口，不阻塞后台业务。
	select {
	case p.replies <- reply:
	case <-ctx.Done():
	case <-p.done:
	case <-time.After(time.Second):
		p.stop()
	}
}
