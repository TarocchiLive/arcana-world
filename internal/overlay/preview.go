package overlay

import (
	"strings"
	"time"

	"arcana-world/internal/i18n"
)

const (
	previewRoles      = "ncagsnnncnnn"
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
}

// Next 是下一条示例的展示时间，供两端定时触发轮播。
func (p *ChatPreview) Next() time.Time { return p.next }

// SetPreviewChat 只更新展示内容。启用动效的精美浮层逐条追加，其余模式保留全屏轮换。
func (cfg *Config) SetPreviewChat(p *ChatPreview, now time.Time) {
	mode := previewNative
	interval := previewRotateWait
	if cfg.Backend == BackendGPUI {
		mode = previewElegant
		if cfg.Elegant.AnimationEnabled && cfg.Elegant.AnimationDurationMS > 0 {
			mode, interval = previewAnimated, previewAppendWait
		}
	}
	due := p.next.IsZero() || !now.Before(p.next)
	if due {
		if !p.next.IsZero() {
			p.step++
			if p.step == 2*previewLines-1 {
				// 只回到已满屏的周期，不再播放逐条展开的首轮。
				p.step -= previewLines
			}
		}
		p.next = now.Add(interval)
	}
	if due || mode != p.mode {
		p.mode = mode
		p.frame = makePreviewFrame(i18n.T(i18n.TUIOverlayPreviewText), mode, p.step)
	}
	cfg.CopyChatContent(p.frame)
}

func makePreviewFrame(source string, mode previewMode, step int) Config {
	first, count := step%previewLines, previewLines
	if mode == previewAnimated {
		if step < previewLines-1 {
			first, count = previewFirstChat, step+1
		} else {
			first = (step + previewFirstChat - (previewLines - 1)) % previewLines
		}
	}
	// 两种内置文案的行数与角色表一致，通过偏移复用单行文本。
	var offsets [previewLines + 1]int
	for i := 1; i < previewLines; i++ {
		start := offsets[i-1]
		offsets[i] = start + strings.IndexByte(source[start:], '\n') + 1
	}
	offsets[previewLines] = len(source) + 1
	end := first + count
	var cfg Config
	if end <= previewLines {
		cfg.Text = source[offsets[first] : offsets[end]-1]
		cfg.TextRoles = previewRoles[first:end]
	} else {
		cfg.Text = source[offsets[first]:] + "\n" + source[:offsets[end-previewLines]-1]
		cfg.TextRoles = previewRoles[first:] + previewRoles[:end-previewLines]
	}
	if mode == previewNative {
		return cfg
	}
	var messages [previewLines]ChatMessage
	n := 0
	for line := range count {
		index := (first + line) % previewLines
		// 醒目留言示例只有金额，没有可充当昵称的发言者。
		if previewRoles[index] == 's' {
			continue
		}
		var level int64
		if index > 0 && index < 4 || index == 7 || index == previewLines-1 {
			level = int64(8 + index)
		}
		messages[n] = NewPreviewMessage(source[offsets[index]:offsets[index+1]-1], line, level)
		n++
	}
	cfg.SetChatMessages(messages[:n], 0)
	return cfg
}
