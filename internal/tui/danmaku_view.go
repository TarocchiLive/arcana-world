package tui

import (
	"fmt"
	"strings"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/presentation"
	"charm.land/lipgloss/v2"
	"github.com/charmbracelet/x/ansi"
)

func (m *Model) chatStatus() string {
	if m.chat == nil {
		return i18n.T(i18n.DanmakuWaiting)
	}
	c := m.chat
	if c.err != nil {
		return fmt.Sprintf(i18n.T(i18n.DanmakuHistoryError), m.safe(c.err.Error()))
	}
	if c.history == nil {
		return i18n.T(i18n.DanmakuError)
	}
	key := i18n.DanmakuWaiting
	switch c.state.Phase {
	case danmaku.PhaseDisabled:
		key = i18n.DanmakuDisabled
	case danmaku.PhaseConnecting:
		key = i18n.DanmakuConnecting
	case danmaku.PhaseConnected:
		key = i18n.DanmakuConnected
	case danmaku.PhaseReconnecting:
		key = i18n.DanmakuReconnecting
	case danmaku.PhaseStorageError:
		key = i18n.DanmakuStorageError
	case danmaku.PhaseError:
		key = i18n.DanmakuError
	}
	return i18n.T(key)
}
func (m *Model) chatHeader() string {
	return m.theme.muted.Render(m.chatStatus())
}

func (m *Model) chatView(width int) string {
	if m.chat == nil {
		return m.theme.hintText(i18n.T(i18n.DanmakuEmpty), max(1, width))
	}
	return m.chatEventsView(m.chat.entries, width, &m.chat.speakerSpans)
}

func (m *Model) chatEventsView(entries []danmaku.Event, width int, target *[]chatSpeakerSpan) string {
	width = max(1, width)
	surface := lipgloss.NewStyle().Background(m.theme.surfaceColor).Width(width)
	var b strings.Builder
	var spans []chatSpeakerSpan
	// 点击区域归属于实际渲染的数据，测量行高时不写入任何视图。
	if target != nil {
		spans = (*target)[:0]
	}
	row := 0
	for index := len(entries) - 1; index >= 0; index-- {
		e := entries[index]
		line := presentation.ChatEventText(e)
		style := m.theme.textStyle
		switch e.Kind {
		case "sc", "guard":
			style = m.theme.accent
		case "gift", "follow", "mutual_follow", "special_follow", "live":
			style = m.theme.positive
		case "cut_off", "room_block":
			style = m.theme.warning
		case "gap":
			style = m.theme.muted
			if e.Text == "connection_lost" {
				style = m.theme.warning
			}
		case "enter", "like", "likes", "watched", "detail", "preparing":
			style = m.theme.muted
		}
		if e.Kind == "chat" {
			user := presentation.ChatText(e.User, 128)
			boundary := ""
			if e.UID != "" && e.UID != "0" && !e.Mystery && user != "" {
				boundary = chatSpeakerBoundary
			}
			line = m.theme.textStyle.Bold(true).Render(user) + boundary + m.theme.textStyle.Render(line[len(user):])
		} else {
			line = style.Render(line)
		}
		if b.Len() > 0 {
			b.WriteByte('\n')
		}
		stamp := m.theme.muted.Render(e.Time.Local().Format("01-02 15:04:05"))
		textWidth := width
		if width >= 32 {
			textWidth -= 16
		}
		line = ansi.Wrap(line, textWidth, "")
		if end := strings.Index(line, chatSpeakerBoundary); end >= 0 {
			nameRow, column := row, 16
			if width < 32 {
				nameRow += strings.Count(ansi.Wrap(stamp, width, ""), "\n") + 1
				column = 0
			}
			for offset, part := range strings.Split(line[:end], "\n") {
				if cells := ansi.StringWidth(part); target != nil && cells > 0 {
					spans = append(spans, chatSpeakerSpan{event: e, row: nameRow + offset, column: column, width: cells})
				}
			}
			line = strings.ReplaceAll(line, chatSpeakerBoundary, "")
		}
		row += strings.Count(line, "\n") + 1
		if width < 32 {
			row += strings.Count(ansi.Wrap(stamp, width, ""), "\n") + 1
		}
		if width >= 32 {
			b.WriteString(lipgloss.JoinHorizontal(lipgloss.Top,
				m.theme.muted.Width(16).Render(stamp),
				lipgloss.NewStyle().Width(width-16).Render(line)))
		} else {
			b.WriteString(lipgloss.JoinVertical(lipgloss.Left,
				ansi.Wrap(stamp, width, ""), lipgloss.NewStyle().Width(width).Render(line)))
		}
	}
	if target != nil {
		*target = spans
	}
	if b.Len() == 0 {
		b.WriteString(m.theme.hintText(i18n.T(i18n.DanmakuEmpty), width))
	}
	return surface.Render(b.String())
}
