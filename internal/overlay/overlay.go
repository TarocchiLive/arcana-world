// Package overlay 管理浮层的配置、控制连接和子进程，不依赖图形库。
//
// 浮层按完整显示器边界定位，更新文字不改变窗口尺寸或焦点。
// macOS 使用 AppKit 面板；Windows 支持 amd64、arm64 的分层窗口。
// Linux 原生浮层要求 Wayland layer-shell；精美浮层还支持 GNOME Shell 扩展和独立 X11 会话。
// 所有平台均不保证覆盖锁屏、安全桌面或独占全屏。
package overlay
