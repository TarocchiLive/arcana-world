package overlay

import (
	"math"
	"strings"
	"time"

	"arcana-world/internal/i18n"
)

const (
	previewRoles      = "ncagsnnncnnnnncnnnannnnn"
	previewLines      = len(previewRoles)
	previewFirstChat  = 1
	previewAppendWait = 1200 * time.Millisecond
	previewRotateWait = 1500 * time.Millisecond
)

type previewMode uint8

const (
	previewNative previewMode = iota
	previewElegant
	previewAnimated
)

// ChatPreview 保存一次示例的进度和当前帧；零值从头开始，不保存外观设置。
type ChatPreview struct {
	frame Config
	step  int
	next  time.Time
	mode  previewMode
	count int
}

// Next 是下一条示例的展示时间，供两端定时触发轮播。
func (p *ChatPreview) Next() time.Time { return p.next }

// SetPreviewChat 只更新展示内容，保留调整外观时的轮播进度。
func (cfg *Config) SetPreviewChat(p *ChatPreview, now time.Time) {
	mode := previewNative
	interval := previewRotateWait
	count := previewLines
	if cfg.Backend == BackendGPUI {
		mode = previewElegant
		q := cfg.Elegant
		// 最新一条单独计数。历史行至少占一个字号和一段间距，实际换行和头像高度交给渲染器。
		height := cfg.ContentRect(cfg.Width, cfg.Height).Height
		row := max(1, math.Round(cfg.Font.Size*q.HistoryScale)) + q.MessageSpacing
		count = int(min(float64(q.MaxMessages), 1+height/row))
		if q.AnimationEnabled && q.AnimationDurationMS > 0 {
			mode, interval = previewAnimated, previewAppendWait
		}
	}
	due := p.next.IsZero() || !now.Before(p.next)
	if due {
		if !p.next.IsZero() {
			p.step = (p.step + 1) % previewLines
		}
		p.next = now.Add(interval)
	}
	if due || mode != p.mode || count != p.count {
		p.mode, p.count = mode, count
		p.frame = makePreviewFrame(i18n.T(i18n.TUIOverlayPreviewText), mode, p.step, count)
	}
	cfg.CopyChatContent(p.frame)
}

func makePreviewFrame(source string, mode previewMode, step, count int) Config {
	// 按最新一条向前取样，加高时只补入较早的示例，不改变轮播进度。
	end := step
	if mode == previewAnimated {
		end += previewFirstChat + 1
	}
	first := (end + previewLines - count%previewLines) % previewLines
	if mode == previewNative && first == 0 {
		return Config{Text: source, TextRoles: previewRoles}
	}
	lines := strings.Split(source, "\n")
	var text, roles strings.Builder
	text.Grow(len(source) * count / previewLines)
	roles.Grow(count)
	var messages []ChatMessage
	if mode != previewNative {
		messages = make([]ChatMessage, 0, count)
	}
	for line := range count {
		index := (first + line) % previewLines
		if line != 0 {
			text.WriteByte('\n')
		}
		text.WriteString(lines[index])
		roles.WriteByte(previewRoles[index])
		// 醒目留言示例只有金额，没有可充当昵称的发言者。
		if mode == previewNative || previewRoles[index] == 's' {
			continue
		}
		var level int64
		if index > 0 && index < 4 || index == 7 || index == 11 {
			level = int64(8 + index)
		}
		messages = append(messages, NewPreviewMessage(lines[index], line, level))
	}
	cfg := Config{Text: text.String(), TextRoles: roles.String()}
	cfg.SetChatMessages(messages, 0)
	return cfg
}
