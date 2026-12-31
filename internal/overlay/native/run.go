// Package native 在浮层子进程的主 OS 线程上运行平台图形循环。
// 核心程序只依赖父包 overlay，避免将 cgo 和图形库引入 TUI。
package native

import (
	"context"
	"errors"
	"sync"
	"sync/atomic"
	"time"

	"arcana-world/internal/overlay"
	"arcana-world/internal/overlay/style"
)

var started atomic.Bool

// ListDisplays 枚举原生显示器；调用者与 Run 一样必须锁定主 OS 线程。
func ListDisplays(ctx context.Context, cfg overlay.Config) ([]overlay.Display, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if cfg.Backend != "" && cfg.Backend != style.BackendNative {
		return nil, errors.New("overlay: native host requires the native backend")
	}
	return listDisplaysPlatform(ctx, cfg)
}

// Run 每进程仅调用一次，且调用者必须锁定主 OS 线程。
// updates 是完整状态快照；关闭通道保留最后状态，上下文取消则退出。
// ready 在初始原生窗口/表面及首帧提交成功后通知，回调不得阻塞 UI 线程。
func Run(ctx context.Context, cfg overlay.Config, updates <-chan overlay.Config, ready func()) error {
	cfg, err := cfg.Normalize()
	if err != nil {
		return err
	}
	if cfg.Backend != style.BackendNative {
		return errors.New("overlay: native host requires the native backend")
	}
	if err = ctx.Err(); err != nil {
		return err
	}
	if !started.CompareAndSwap(false, true) {
		return errors.New("overlay: native host may run only once per process")
	}
	var once sync.Once
	notify := func() {
		if ready != nil {
			once.Do(ready)
		}
	}
	frames := frameStream{updates: updates}
	frames.current, frames.wake = cfg.NativeFrame(time.Now())
	return runPlatform(ctx, &frames, notify)
}

// 三个平台复用原有的生产者线程和唤醒机制。没有将要渐隐的消息时不启动计时器；
// 输入关闭后仍按最后一份快照的接收时间完成动画。
type frameStream struct {
	updates <-chan overlay.Config
	current overlay.Config
	wake    time.Time
}

func (s *frameStream) run(ctx context.Context, done <-chan struct{}, apply func(overlay.Config) error) error {
	var timer *time.Timer
	defer func() {
		if timer != nil {
			timer.Stop()
		}
	}()
	for {
		var tick <-chan time.Time
		if !s.wake.IsZero() {
			delay := time.Until(s.wake)
			if timer == nil {
				timer = time.NewTimer(delay)
			} else {
				timer.Reset(delay)
			}
			tick = timer.C
		} else if timer != nil {
			timer.Stop()
		}
		next := s.current
		select {
		case <-done:
			return nil
		case <-ctx.Done():
			return nil
		case cfg, ok := <-s.updates:
			if !ok {
				s.updates = nil
				continue
			}
			var err error
			next, err = cfg.Normalize()
			if err != nil {
				return err
			}
		case <-tick:
		}
		next, s.wake = next.NativeFrame(time.Now())
		if next == s.current {
			continue
		}
		if err := apply(next); err != nil {
			return err
		}
		s.current = next
	}
}
