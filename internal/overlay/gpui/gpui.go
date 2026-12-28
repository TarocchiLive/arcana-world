//go:build gpui && cgo

// Package gpui 在主 OS 线程运行精美浮层。Go 负责命令行、托管连接和取消。
package gpui

/*
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
typedef struct Overlay Overlay;
extern void arcana_overlay_ready(uintptr_t handle);
extern void arcana_overlay_drop(uintptr_t handle, uint64_t id, double x, double y);
Overlay *arcana_overlay_create(void);
void arcana_overlay_destroy(Overlay *);
char *arcana_overlay_run(Overlay *, const uint8_t *, size_t, uintptr_t, bool, bool *);
void arcana_overlay_free(char *);
void arcana_overlay_update(Overlay *, const uint8_t *, size_t);
void arcana_overlay_stop(Overlay *);
*/
import "C"

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"runtime"
	"runtime/cgo"
	"sync/atomic"
	"unsafe"

	"arcana-world/internal/overlay"
)

var started atomic.Bool

// Options 是本次启动的独立运行选项。初始帧与后台更新使用同一份值快照。
type Options struct {
	ReducedMotion bool `json:"reduced_motion"`
	Unlocked      bool `json:"unlocked"`
}

func (options Options) encode(cfg overlay.Config) ([]byte, error) {
	cfg, err := cfg.Normalize()
	if err != nil {
		return nil, err
	}
	if cfg.Displays == "" {
		if runtime.GOOS == "darwin" && cfg.Output != "" {
			return nil, errors.New("overlay: macOS requires a display ID, not an output name")
		}
		if runtime.GOOS == "linux" && cfg.DisplayID != 0 {
			return nil, errors.New("overlay: Linux requires an output name, not a display ID")
		}
	}
	return json.Marshal(struct {
		overlay.Config
		Options
	}{cfg, options})
}

type callbacks struct {
	ready func()
	moved func(overlay.Drop)
}

//export arcana_overlay_drop
func arcana_overlay_drop(handle C.uintptr_t, id C.uint64_t, x, y C.double) {
	cgo.Handle(handle).Value().(callbacks).moved(overlay.Drop{ID: uint64(id), X: float64(x), Y: float64(y)})
}

//export arcana_overlay_ready
func arcana_overlay_ready(handle C.uintptr_t) {
	if ready := cgo.Handle(handle).Value().(callbacks).ready; ready != nil {
		ready()
	}
}

// Run 在原生窗口完成首次绘制和放置后才通知托管连接。
func (options Options) Run(ctx context.Context, cfg overlay.Config, updates <-chan overlay.Config, ready func(), moved func(overlay.Drop)) error {
	return options.run(ctx, cfg, updates, callbacks{ready, moved}, nil)
}

// ListDisplays 和 Run 均独占本进程的事件循环。
func ListDisplays(ctx context.Context, cfg overlay.Config) ([]overlay.Display, error) {
	var displays []overlay.Display
	err := (Options{}).run(ctx, cfg, nil, callbacks{}, &displays)
	return displays, err
}

func (options Options) run(ctx context.Context, cfg overlay.Config, updates <-chan overlay.Config, events callbacks, displays *[]overlay.Display) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	data, err := options.encode(cfg)
	if err != nil {
		return err
	}
	if !started.CompareAndSwap(false, true) {
		return errors.New("Elegant overlay: host may run only once per process")
	}
	if runtime.GOOS == "linux" {
		// 独立运行也不能继承终端或桌面启动器的激活请求。
		for _, key := range []string{"XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"} {
			if err := os.Unsetenv(key); err != nil {
				return err
			}
		}
	}
	host := C.arcana_overlay_create()
	defer C.arcana_overlay_destroy(host)
	handle := cgo.NewHandle(events)
	defer handle.Delete()
	done := make(chan error, 1)
	ctx, cancel := context.WithCancel(ctx)
	go func() {
		var updateErr error
		defer func() {
			C.arcana_overlay_stop(host)
			done <- updateErr
		}()
		for {
			select {
			case <-ctx.Done():
				return
			case next, ok := <-updates:
				if !ok {
					// 标准输入结束后保留最后一帧。
					updates = nil
					continue
				}
				var bytes []byte
				bytes, updateErr = options.encode(next)
				if updateErr != nil {
					return
				}
				C.arcana_overlay_update(host, (*C.uint8_t)(unsafe.Pointer(&bytes[0])), C.size_t(len(bytes)))
			}
		}
	}()
	var failed C.bool
	result := C.arcana_overlay_run(host, (*C.uint8_t)(unsafe.Pointer(&data[0])), C.size_t(len(data)), C.uintptr_t(handle), C.bool(displays != nil), &failed)
	defer C.arcana_overlay_free(result)
	cancel()
	if err := <-done; err != nil {
		return err
	}
	if failed {
		return errors.New(C.GoString(result))
	}
	if displays != nil {
		return json.Unmarshal([]byte(C.GoString(result)), displays)
	}
	return nil
}
