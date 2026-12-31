package overlay

import (
	"context"
	"errors"
	"io"
	"strings"
	"sync"
	"time"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay/style"
)

// Serve 独占输入管道，在当前 OS 线程上运行原生窗口。父进程关闭输入即请求停止。
func Serve(ctx context.Context, input io.ReadCloser, output io.Writer, run func(context.Context, Config, <-chan Config, func()) error) error {
	hello := ipc.Hello(component(style.BackendNative), snapshotCapability)
	if err := ipc.Write(output, ipc.OverlayLimit, &wire.OverlayFrame{Body: &wire.OverlayFrame_Hello{Hello: hello}}); err != nil {
		_ = input.Close()
		return err
	}
	ctx, cancel := context.WithCancelCause(ctx)
	initial := make(chan Config)
	updates := make(chan Config, 1)
	go func() {
		defer close(updates)
		err := readConfigs(ctx, input, initial, updates)
		if errors.Is(err, io.EOF) {
			err = nil
		}
		cancel(err)
	}()
	// 此入口独占辅助进程。继承的 stdin 可能阻塞在系统读取中，退出不等待宿主关闭写端。
	defer input.Close()
	defer cancel(nil)
	var ready sync.WaitGroup
	var runErr error
	timer := time.NewTimer(defaultStartupTimeout)
	select {
	case <-ctx.Done():
	case <-timer.C:
		runErr = context.DeadlineExceeded
	case cfg := <-initial:
		// 首帧通知不得阻塞 UI 线程，但必须先于尾帧写完。
		runErr = run(ctx, cfg, updates, func() {
			ready.Go(func() {
				if err := ipc.Write(output, ipc.OverlayLimit, &wire.OverlayFrame{Body: &wire.OverlayFrame_Ready{Ready: true}}); err != nil {
					cancel(err)
				}
			})
		})
	}
	timer.Stop()
	ready.Wait()
	if cause := context.Cause(ctx); cause != nil && !errors.Is(cause, context.Canceled) {
		runErr = cause
	} else if errors.Is(runErr, context.Canceled) && ctx.Err() != nil {
		runErr = nil
	}
	if runErr != nil {
		const maxErrorBytes = 8 << 10
		msg := runErr.Error()
		msg = strings.ToValidUTF8(msg[:min(len(msg), maxErrorBytes)], "�")
		_ = ipc.Write(output, ipc.OverlayLimit, &wire.OverlayFrame{Body: &wire.OverlayFrame_Error{Error: msg}})
		return runErr
	}
	return ipc.Write(output, ipc.OverlayLimit, &wire.OverlayFrame{Body: &wire.OverlayFrame_Stopped{Stopped: true}})
}

func readConfigs(ctx context.Context, input io.Reader, initial chan<- Config, updates chan Config) error {
	cfg, err := readNativeConfig(input)
	if err != nil {
		return err
	}
	select {
	case initial <- cfg:
	case <-ctx.Done():
		return ctx.Err()
	}
	for ctx.Err() == nil {
		cfg, err = readNativeConfig(input)
		if err != nil {
			return err
		}
		// 单一生产者：清空尚未绘制的旧快照后，下一次提交一定有空位。
		select {
		case <-updates:
		default:
		}
		updates <- cfg
	}
	return ctx.Err()
}
