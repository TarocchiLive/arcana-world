//go:build nativegui && cgo

// Package tray 在初始线程运行轻量托盘；只传递菜单快照和用户操作。
package tray

/*
#include "tray.h"
*/
import "C"

import (
	"context"
	"sync"
)

type Event int

const (
	Enter       Event = C.TRAY_ENTER
	Restore     Event = C.TRAY_RESTORE
	Quit        Event = C.TRAY_QUIT
	Available   Event = C.TRAY_AVAILABLE
	Unavailable Event = C.TRAY_UNAVAILABLE
)

type Menu struct {
	Live          int
	Lite, Enabled bool
}

type Tray struct {
	host *C.ArcanaTray
	menu Menu
}

func (t *Tray) Update(m Menu) {
	if t.menu != m {
		t.menu = m
		C.arcana_tray_set(t.host, C.int32_t(m.Live), C.bool(m.Lite), C.bool(m.Enabled))
	}
}

func (t *Tray) Probe() { C.arcana_tray_probe(t.host) }

// Run 先停止事件循环，再等待事件读取和业务协程退出，最后释放不透明句柄。
func Run(parent context.Context, english bool, serve func(context.Context, *Tray, <-chan Event) error) (err error) {
	ctx, cancel := context.WithCancel(parent)
	defer cancel()
	t := &Tray{host: C.arcana_tray_create(), menu: Menu{Live: -1}}
	defer C.arcana_tray_destroy(t.host)
	events := make(chan Event)
	var workers sync.WaitGroup
	workers.Go(func() {
		for {
			event := C.arcana_tray_next(t.host)
			if event == C.TRAY_STOPPED {
				return
			}
			select {
			case events <- Event(event):
			case <-ctx.Done():
				return
			}
		}
	})
	workers.Go(func() {
		defer C.arcana_tray_stop(t.host)
		defer cancel()
		err = serve(ctx, t, events)
	})
	C.arcana_tray_run(t.host, C.bool(english))
	cancel()
	workers.Wait()
	return err
}
