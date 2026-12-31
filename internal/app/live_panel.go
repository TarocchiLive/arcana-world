package app

import (
	"context"
	"errors"
	"slices"
	"time"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/overlay"
	"arcana-world/internal/overlay/style"
	"arcana-world/internal/presentation"
)

// 只保留当前模式实际使用的配置。显示器选择已由 Config 编码，区分默认和全部隐藏。
type panelSettings struct {
	base                       overlay.Config
	enabled, preview           bool
	content, executable, proxy string
	roomID                     int64
	title                      string
	live                       bool
	limit                      int
	disabled, global           []string
}

func newPanelSettings(r *OutputRequest) panelSettings {
	c, room := &r.Config, r.Room
	if !c.Overlay.Enabled {
		return panelSettings{}
	}
	p := panelSettings{enabled: true, preview: r.Preview, executable: r.Executable}
	if r.Appearance != nil {
		p.base = *r.Appearance
	} else {
		p.base = overlay.NewConfig(c.Overlay, "")
	}
	if p.base.Backend == style.BackendGPUI {
		p.proxy = c.Proxy
	}
	if !p.preview {
		p.content = c.Overlay.Content
		if p.content != "danmaku" && room != nil {
			p.roomID, p.title, p.live = room.ID, room.Title, room.Live
		}
		if p.content != "status" {
			p.limit = min(c.DanmakuLimit, style.MaxChatMessages)
			p.disabled, p.global = c.OverlayDisabledEvents, c.Blocklist.Global
		}
	}
	return p
}

func (p panelSettings) sameStatus(other panelSettings) bool {
	return p.content == other.content && p.roomID == other.roomID && p.title == other.title && p.live == other.live
}

func (p panelSettings) sameFilter(other panelSettings) bool {
	return p.limit == other.limit && slices.Equal(p.disabled, other.disabled) && slices.Equal(p.global, other.global)
}

func (p panelSettings) equal(other panelSettings) bool {
	return p.enabled == other.enabled && p.preview == other.preview && p.base == other.base && p.executable == other.executable && p.proxy == other.proxy && p.sameStatus(other) && p.sameFilter(other)
}

func (p panelSettings) backdrop() overlay.Config {
	base := p.base
	if p.content != "danmaku" {
		var room *domain.Room
		if p.roomID != 0 {
			room = &domain.Room{ID: p.roomID, Title: p.title, Live: p.live}
		}
		base.CopyChatContent(presentation.OverlayStatus(room))
	}
	return base
}

// 底稿可含状态区；缓存的正文永远只含弹幕，避免重复追加标题。
type panelChat struct {
	base     overlay.Config
	limit    int
	disabled []string
	blocked  presentation.BlockMatcher
	content  overlay.Config
	applied  outputRevision

	// 只累积可见事件，点赞和人数等高频事件不会把弹幕挤出浮层。
	room    int64
	cursor  ChatCursor
	entries []danmaku.Event // 从新到旧
	reset   bool
}

func (chat *panelChat) visible(e danmaku.Event) bool {
	return !e.Deleted && presentation.Enabled(chat.disabled, e) && !chat.blocked.Blocks(e)
}

// advance 读取新增的可见事件；失败时保留原内容和游标，留待下一轮重试。
func (chat *panelChat) advance(ctx context.Context, h *danmaku.History, room int64) error {
	if chat.room != room {
		chat.room, chat.cursor, chat.entries, chat.reset = room, ChatCursor{}, nil, false
	}
	events, reset, err := chat.cursor.Read(ctx, h, room, chat.limit, chat.visible, chat.reset)
	if err != nil {
		return err
	}
	slices.Reverse(events)
	if reset {
		chat.entries = events
	} else if len(events) != 0 {
		events = append(events, chat.entries...)
		chat.entries = events[:min(len(events), chat.limit)]
	}
	now := time.Now()
	for chat.expired(now) {
		chat.entries = chat.entries[:len(chat.entries)-1]
	}
	chat.reset = false
	return nil
}

func (chat *panelChat) expired(now time.Time) bool {
	n := len(chat.entries)
	return n != 0 && now.Sub(chat.entries[n-1].Time) > ChatLifetime
}

func (chat *panelChat) render(templates *presentation.TemplateSet) (overlay.Config, error) {
	return templates.OverlayLines(chat.entries, chat.limit, chat.base.Backend == style.BackendGPUI)
}

func (chat *panelChat) compose(content overlay.Config) overlay.Config {
	cfg := chat.base
	cfg.AppendChat(content)
	return cfg
}

// 配置交接只确认浮层。筛选或来源改变时读取失败也要撤下旧内容，留待下一轮重试。
func (f *LiveOutput) panelFrame(ctx context.Context, p panelSettings, source outputSource) (overlay.Config, *panelChat, OutputErrors) {
	if p.preview {
		cfg := p.base
		err := f.previewChat.Apply(&cfg, time.Now(), f.templates)
		return cfg, nil, OutputErrors{Templates: err}
	}
	if p.content == "status" || source.listener == nil {
		return p.backdrop(), nil, OutputErrors{}
	}
	chat := &panelChat{limit: p.limit, disabled: p.disabled}
	if f.chat != nil && slices.Equal(p.global, f.settings.global) {
		chat.blocked = f.chat.blocked
	} else {
		chat.blocked = presentation.DisplayMatcher(domain.Blocklist{Global: p.global})
	}
	sameStatus := f.chat != nil && p.sameStatus(f.settings)
	if sameStatus {
		chat.base = p.base
		chat.base.CopyChatContent(f.chat.base)
	} else {
		chat.base = p.backdrop()
	}
	snap, ok := source.current()
	if !ok {
		return chat.base, chat, OutputErrors{}
	}
	if old := f.chat; old != nil && old.room == snap.RoomID {
		chat.room, chat.cursor = old.room, old.cursor
		if !p.sameFilter(f.settings) {
			chat.reset = true
		} else if chat.entries, chat.reset = old.entries, old.reset; f.panel != nil && old.applied.room == old.room {
			chat.content, chat.applied = old.content, old.applied
			if sameStatus {
				cfg := p.base
				cfg.CopyChatContent(f.panel.Snapshot())
				return cfg, chat, OutputErrors{}
			}
			return chat.compose(chat.content), chat, OutputErrors{}
		}
	}
	if err := chat.advance(ctx, source.history, snap.RoomID); err != nil || !source.stillCurrent(ctx, snap.RoomID) {
		return chat.base, chat, OutputErrors{Overlay: err}
	}
	content, err := chat.render(f.templates)
	if !source.stillCurrent(ctx, snap.RoomID) {
		return chat.base, chat, OutputErrors{Templates: err}
	}
	chat.content, chat.applied = content, outputRevision{snap.RoomID, snap.Revision}
	return chat.compose(content), chat, OutputErrors{Templates: err}
}

func (f *LiveOutput) configurePanel(ctx context.Context, settings panelSettings, source outputSource) (*panelChat, OutputErrors) {
	var previous error
	if f.panel != nil {
		switch {
		case !f.panelRunning():
			// 退出原因由轮询报告，后续同步重建进程。
			f.panel = nil
		case !settings.enabled || settings.base.Backend != f.settings.base.Backend || settings.executable != f.settings.executable || settings.proxy != f.settings.proxy:
			previous = f.panel.Close()
			f.panel = nil
		}
	}
	if !settings.preview {
		f.previewChat = presentation.ChatPreview{}
	}
	if !settings.enabled {
		return nil, OutputErrors{Overlay: previous}
	}
	cfg, chat, errs := f.panelFrame(ctx, settings, source)
	var err error
	if f.panel == nil {
		f.panel, err = StartOverlay(ctx, overlay.Options{Executable: settings.executable, Config: cfg, Moved: f.OverlayMoved}, settings.proxy)
	} else if err = f.panel.SetConfig(cfg); err != nil {
		// 配置被拒绝时不能继续展示上一账号的内容。
		err = errors.Join(err, f.panel.Close())
		f.panel = nil
	}
	if err != nil {
		f.previewChat = presentation.ChatPreview{}
		chat = nil
	}
	errs.Overlay = errors.Join(previous, errs.Overlay, err)
	return chat, errs
}
