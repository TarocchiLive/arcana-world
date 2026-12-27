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
	var messages []overlay.ChatMessage
	withSpeakers := cfg.Backend == overlay.BackendGPUI
	if withSpeakers {
		messages = make([]overlay.ChatMessage, 0, count)
	}
	for i := range count {
		index := (first + i) % len(lines)
		line := lines[index]
		if i != 0 {
			text.WriteByte('\n')
		}
		text.WriteString(line)
		if withSpeakers {
			var medalLevel int64
			if index%2 == 0 {
				medalLevel = int64(8 + index)
			}
			messages = append(messages, overlay.NewPreviewMessage(line, i, medalLevel))
		}
	}
	cfg.Text, cfg.TextRoles = text.String(), strings.Repeat("n", count)
	if withSpeakers {
		cfg.SetChatMessages(messages, 0)
	}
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
