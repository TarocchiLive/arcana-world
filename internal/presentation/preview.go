package presentation

import (
	_ "embed"
	"encoding/json"
	"errors"
	"io"
	"math"
	"slices"
	"sync"
	"time"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
	"arcana-world/internal/overlay/style"
)

//go:embed preview.json
var previewData []byte

var previewEvents = sync.OnceValue(func() []danmaku.Event {
	var events []danmaku.Event
	if err := json.Unmarshal(previewData, &events); err != nil {
		panic(err)
	}
	if len(events) == 0 {
		panic("浮层示例不能为空")
	}
	return events
})

// WriteOverlayDemo 在构建精美浮层时用内置模板生成一轮演示，运行时无需宿主。
func WriteOverlayDemo(w io.Writer, english bool) error {
	events := slices.Clone(previewEvents())
	slices.Reverse(events)
	batch, err := DefaultTemplates(english).overlayLines(events, len(events), true)
	if err != nil {
		return err
	}
	if len(batch.rows) != len(events) {
		return errors.New("浮层示例包含无法显示的事件或超出快照上限")
	}
	return overlay.WriteDemo(w, batch.text, batch.roles, batch.rows, &biliCardPalette)
}

// ChatPreview 保存本次预览的进度，不写入历史或触发播报。
type ChatPreview struct {
	history   []danmaku.Event
	step      int
	next      time.Time
	frame     overlay.Config
	templates *TemplateSet
}

func (p *ChatPreview) Next() time.Time { return p.next }

func previewTiming(cfg *overlay.Config, limit int) (int, time.Duration) {
	interval := 1500 * time.Millisecond
	if cfg.Backend != style.BackendGPUI {
		return limit, interval
	}
	q := cfg.Elegant
	height := cfg.ContentRect(cfg.Width, cfg.Height).Height
	row := max(1, math.Round(cfg.Font.Size*q.HistoryScale)) + q.MessageSpacing
	if height < float64(limit)*row {
		limit = 1 + int(height/row)
	}
	if q.AnimationEnabled && q.AnimationDurationMS > 0 {
		// 给上一条消息留出完整入场时间，避免长动画合并多次演示更新。
		interval = max(1200*time.Millisecond, time.Duration(q.AnimationDurationMS+400)*time.Millisecond)
	}
	return min(limit, q.MaxMessages), interval
}

// Apply 只模拟事件到达，正文、卡片和发言者信息均由实时浮层模板生成。
func (p *ChatPreview) Apply(cfg *overlay.Config, now time.Time, templates *TemplateSet) error {
	if templates == nil {
		templates = DefaultTemplates(i18n.Language() == "en")
	}
	events := previewEvents()
	limit, interval := previewTiming(cfg, min(len(events), style.MaxChatMessages))
	if !now.Before(p.next) {
		// 与历史查询一样最新在前，先腾出一个位置，旧消息保留各自的到达时间。
		event := events[p.step]
		event.Time = now
		p.history = slices.Insert(p.history[:min(len(p.history), limit-1)], 0, event)
		p.step = (p.step + 1) % len(events)
		p.next = now.Add(interval)
	} else if len(p.history) > limit {
		p.history = p.history[:limit]
	} else if p.frame.Backend == cfg.Backend && p.templates == templates {
		cfg.CopyChatContent(p.frame)
		return nil
	}
	frame, err := templates.OverlayLines(p.history, limit, cfg.Backend == style.BackendGPUI)
	frame.Backend = cfg.Backend
	p.frame, p.templates = frame, templates
	cfg.CopyChatContent(frame)
	return err
}
