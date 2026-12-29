//go:build nativegui && cgo

package main

import (
	"runtime"

	"arcana-world/internal/desktop"
)

func init() {
	// AppKit 托盘事件循环必须在进程初始线程运行。
	runtime.LockOSThread()
	runNativeGUI = desktop.Run
}
