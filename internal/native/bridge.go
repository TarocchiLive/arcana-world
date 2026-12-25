//go:build nativegui && cgo

// Package native 管理同一进程内的 GPUI 窗口及其命令队列。
package native

/*
#include "include/arcana_native.h"
*/
import "C"

import (
	"context"
	"errors"
	"unsafe"
)

// Run 必须在进程的初始线程上调用。工作协程可阻塞等待队列，窗口线程不等待回执。
func Run(ctx context.Context, version string) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	host := C.arcana_create()
	defer C.arcana_destroy(host)
	stopped := make(chan struct{})
	cancelled := make(chan struct{})
	stop := context.AfterFunc(ctx, func() {
		C.arcana_close(host)
		close(cancelled)
	})
	go func() {
		defer close(stopped)
		defer C.arcana_close(host)
		var cmd C.ArcanaCommand
		for C.arcana_next(host, &cmd) {
			var data *C.char
			var size C.size_t
			if C.GoString(cmd.name) == "app.version" {
				data = (*C.char)(unsafe.Pointer(unsafe.StringData(version)))
				size = C.size_t(len(version))
			}
			if !C.arcana_reply(host, cmd.id, data, size) {
				return
			}
		}
	}()
	status := C.arcana_run(host)
	C.arcana_close(host)
	if !stop() {
		<-cancelled
	}
	<-stopped
	if status != 0 {
		return errors.New("Arcana World: GPUI initialization failed")
	}
	return nil
}
