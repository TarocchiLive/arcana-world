package app

import (
	"context"
	"errors"
	"slices"
	"time"

	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/overlay"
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

func newPanelSettings(c *config.Config, room *domain.Room, preview bool, executable string) panelSettings {
	if !c.Overlay.Enabled {
		return panelSettings{}
	}
	p := panelSettings{base: c.Overlay.Config(""), enabled: true, preview: preview, executable: executable}
	if p.base.Backend == overlay.BackendGPUI {
		p.proxy = c.Proxy
	}
	if !preview {
		p.content = c.Overlay.Content
		if p.content != "danmaku" && room != nil {
			p.roomID, p.title, p.live = room.ID, room.Title, room.Live
		}
		if p.content != "status" {
			p.limit = min(c.DanmakuLimit, overlay.MaxChatMessages)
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
}

func (chat *panelChat) render(templates *presentation.TemplateSet, entries []danmaku.Event) (overlay.Config, error) {
	return templates.OverlayLines(entries, chat.disabled, chat.blocked, chat.limit, chat.base.Backend == overlay.BackendGPUI)
}

func (chat *panelChat) compose(content overlay.Config) overlay.Config {
	cfg := chat.base
	cfg.AppendChat(content)
	return cfg
}

// 配置交接只确认浮层。筛选或来源改变时读取失败也要撤下旧内容，留待下一轮重试。
func (f *LiveOutput) panelFrame(ctx context.Context, p panelSettings, source outputSource) (overlay.Config, *panelChat, error) {
	if p.preview {
		cfg := p.base
		err := f.previewChat.Apply(&cfg, time.Now(), f.templates)
		return cfg, nil, err
	}
	if p.content == "status" || source.listener == nil {
		return p.backdrop(), nil, nil
	}
	chat := &panelChat{limit: p.limit, disabled: p.disabled}
	if f.chat != nil && slices.Equal(p.global, f.settings.global) {
		chat.blocked = f.chat.blocked
	} else {
		chat.blocked = presentation.Blocklist{Global: p.global}.DisplayMatcher()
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
		return chat.base, chat, nil
	}
	if f.panel != nil && f.chat != nil && f.chat.applied.room == snap.RoomID && p.sameFilter(f.settings) {
		chat.content, chat.applied = f.chat.content, f.chat.applied
		if sameStatus {
			cfg := p.base
			cfg.CopyChatContent(f.panel.Snapshot())
			return cfg, chat, nil
		}
		return chat.compose(chat.content), chat, nil
	}
	entries, err := source.history.Page(snap.RoomID, 0, max(voiceBatch, chat.limit))
	if err != nil || !source.stillCurrent(ctx, snap.RoomID) {
		return chat.base, chat, err
	}
	content, err := chat.render(f.templates, entries)
	if !source.stillCurrent(ctx, snap.RoomID) {
		return chat.base, chat, err
	}
	chat.content, chat.applied = content, outputRevision{snap.RoomID, snap.Revision}
	return chat.compose(content), chat, err
}

func (f *LiveOutput) configurePanel(ctx context.Context, settings panelSettings, source outputSource) (*panelChat, error) {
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
		return nil, previous
	}
	cfg, chat, frameErr := f.panelFrame(ctx, settings, source)
	var err error
	if f.panel == nil {
		f.panel, err = StartOverlay(ctx, overlay.Options{Executable: settings.executable, Config: cfg, Moved: f.OverlayMoved}, settings.proxy)
	} else if err = f.panel.SetConfig(cfg); err != nil {
		// 配置被拒绝时不能继续展示上一账号的内容。
		err = errors.Join(err, f.panel.Close())
		f.panel = nil
	}
	if err != nil {
		f.Preview = false
		f.previewChat = presentation.ChatPreview{}
		chat = nil
	}
	return chat, errors.Join(previous, frameErr, err)
}
