package main

import (
	"context"
	"strings"
	"time"

	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
)

// 两种后端共用同一组示例，便于比较文字排版和动态更新。
func loadDemoLines() []string {
	_ = i18n.SetLanguage("auto")
	return strings.Split(i18n.T(i18n.OverlayDemoText), "\n")
}

func setDemoChat(cfg *overlay.Config, lines []string, first, count int) {
	var text strings.Builder
	for i := range count {
		if i != 0 {
			text.WriteByte('\n')
		}
		text.WriteString(lines[(first+i)%len(lines)])
	}
	cfg.Text, cfg.TextRoles = text.String(), strings.Repeat("n", count)
}

func streamDemo(ctx context.Context, cfg overlay.Config, lines []string, updates chan<- overlay.Config) {
	defer close(updates)
	ticker := time.NewTicker(1800 * time.Millisecond)
	defer ticker.Stop()
	// 保留最近六条，不插入空白帧；最后内容一直显示到下一次更新。
	first, count := 0, 1
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			if count < len(lines) {
				count++
			} else {
				first = (first + 1) % len(lines)
			}
			next := cfg
			setDemoChat(&next, lines, first, count)
			select {
			case updates <- next:
			case <-ctx.Done():
				return
			}
		}
	}
}
