//go:build nativegui && cgo

// Package desktop 在宿主保留业务会话，按需创建独立窗口进程。
package desktop

import (
	"context"
	"errors"

	"arcana-world/internal/app"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/store"
	"arcana-world/internal/tray"
)

// Run 接管日志和目录锁。托盘和窗口均结束后再释放业务会话。
func Run(parent context.Context, s *store.Store, disk *journal.Log, options app.DesktopOptions) error {
	ctx, cancel := context.WithCancel(parent)
	defer cancel()
	b, err := newBackend(ctx, s, options)
	if err != nil {
		return errors.Join(err, disk.Close())
	}
	err = tray.Run(ctx, i18n.Language() == "en", b.serve)
	cancel()
	return errors.Join(err, b.close(disk))
}
