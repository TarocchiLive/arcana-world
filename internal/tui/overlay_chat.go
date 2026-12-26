package tui

import (
	"slices"
	"strings"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/presentation"
)

// 浮层只投影主弹幕列表的快照，不单独读取或累积历史。
type overlayChatState struct {
	entries       []danmaku.Event
	disabled      []string
	text          string
	roles         string
	cached        bool
	cachedSummary overlaySummary
	cachedMode    string
	cachedChat    string
	cachedRoles   string
	content       string
	contentRoles  string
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
	if len(entries) > 0 && len(c.entries) == len(entries) && &c.entries[0] == &entries[0] && slices.Equal(c.disabled, m.config.OverlayDisabledEvents) {
		return
	}
	c.entries = entries
	c.disabled = slices.Clone(m.config.OverlayDisabledEvents)
	c.text, c.roles = "", ""
	if len(entries) == 0 {
		return
	}
	var err error
	c.text, c.roles, err = m.outputTemplates.OverlayLines(entries, c.disabled, nil, len(entries))
	if err != nil {
		m.warnOutputTemplates(err)
		// 模板已整体回退，重新生成本批内容。
		c.entries = nil
		m.syncOverlayChatSource()
	}
}

func (m *Model) overlayContentText() string {
	m.syncOverlayChatSource()
	c := &m.overlayChat
	summary := m.overlaySummary()
	mode := m.config.Overlay.Content
	if c.cached && c.cachedSummary == summary && c.cachedMode == mode && c.cachedChat == c.text && c.cachedRoles == c.roles {
		return c.content
	}
	c.cached, c.cachedSummary, c.cachedMode, c.cachedChat = true, summary, mode, c.text
	c.cachedRoles = c.roles
	if mode == "danmaku" {
		c.content = c.text
		c.contentRoles = c.roles
		return c.content
	}
	summary.title = presentation.PlainText(summary.title, 200)
	c.content = overlayText(summary)
	c.contentRoles = strings.Repeat("n", strings.Count(c.content, "\n")+1)
	if mode == "combined" && c.text != "" {
		c.content += "\n\n" + c.text
		c.contentRoles += "n" + c.roles
	}
	return c.content
}
