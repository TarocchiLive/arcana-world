package tui

import (
	"slices"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
)

// 浮层只投影主弹幕列表的快照，不单独读取或累积历史。
type overlayChatState struct {
	entries       []danmaku.Event
	disabled      []string
	text          string
	roles         string
	messages      []overlay.ChatMessage
	speakers      bool
	cached        bool
	cachedSummary overlaySummary
	cachedMode    string
	content       overlay.Config
}

func (m *Model) syncOverlayChatSource() {
	c := &m.overlayChat
	var entries []danmaku.Event
	mode := m.config.Overlay.Content
	if m.overlayEnabled && !m.config.DanmakuDisabled && (mode == "danmaku" || mode == "combined") &&
		m.overlay != nil && (m.overlay.state == "starting" || m.overlay.state == "running") && m.chat != nil {
		entries = m.chat.entries
	}
	// 主列表每次接受查询结果都会替换快照；未变化时复用渲染文本。
	if len(c.entries) == 0 && len(entries) == 0 {
		return
	}
	withSpeakers := m.overlay != nil && m.overlay.options.Config.Backend == overlay.BackendGPUI
	if len(entries) > 0 && len(c.entries) == len(entries) && &c.entries[0] == &entries[0] && c.speakers == withSpeakers && slices.Equal(c.disabled, m.config.OverlayDisabledEvents) {
		return
	}
	c.entries = entries
	c.disabled = slices.Clone(m.config.OverlayDisabledEvents)
	c.text, c.roles, c.messages = "", "", nil
	c.cached, c.speakers = false, withSpeakers
	if len(entries) == 0 {
		return
	}
	// 保存屏蔽词后，主列表可能还在等待重读，旧快照需要按新规则再筛一次。
	var blocked presentation.BlockMatcher
	if !slices.Equal(m.chat.blocklist.Global, m.config.Blocklist.Global) {
		blocked = m.displayBlocked
	}
	var err error
	c.text, c.roles, c.messages, err = m.outputTemplates.OverlayLines(entries, c.disabled, blocked, len(entries), withSpeakers)
	if err != nil {
		m.warnOutputTemplates(err)
	}
}

func (m *Model) overlayContent() overlay.Config {
	m.syncOverlayChatSource()
	c := &m.overlayChat
	summary := m.overlaySummary()
	mode := m.config.Overlay.Content
	if c.cached && c.cachedSummary == summary && c.cachedMode == mode {
		return c.content
	}
	c.cached, c.cachedSummary, c.cachedMode = true, summary, mode
	c.content = overlay.Config{}
	if mode != "danmaku" {
		c.content.Text, c.content.TextRoles = presentation.OverlayStatus(m.room, m.displayBlocked)
	}
	if mode != "status" {
		c.content.AppendChat(c.text, c.roles, c.messages)
	}
	return c.content
}
