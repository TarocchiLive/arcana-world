//go:build nativegui && cgo

package main

import (
	"runtime"

	"arcana-world/internal/native"
)

func init() {
	// AppKit 要求窗口事件循环运行在进程初始线程；进入 main 后再锁可能已经换线程。
	runtime.LockOSThread()
	runNativeGUI = native.Run
}
