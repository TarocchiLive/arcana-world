package presentation

import (
	"strings"
	"unicode"
	"unicode/utf8"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/overlay"
)

// OverlayLines 将最新优先的历史记录转为从旧到新的浮层文本及角色。
func (t *TemplateSet) OverlayLines(entries []danmaku.Event, disabled []string, blocked BlockMatcher, limit int) (string, string, error) {
	var lines [overlay.MaxChatMessages]string
	var roles [overlay.MaxChatMessages]byte
	count := 0
	for _, event := range entries {
		if event.Deleted || !Enabled(disabled, event) || blocked.Blocks(event) {
			continue
		}
		rendered, err := t.RenderOverlay(event)
		if err != nil {
			return "", "", err
		}
		text := PlainText(rendered, 200)
		if text == "" {
			continue
		}
		lines[count] = text
		roles[count] = OverlayRole(event)
		count++
		if count == overlay.MaxChatMessages || count >= limit {
			break
		}
	}
	var b strings.Builder
	var orderedRoles [overlay.MaxChatMessages]byte
	for i := count - 1; i >= 0; i-- {
		if b.Len() != 0 {
			b.WriteByte('\n')
		}
		b.WriteString(lines[i])
		orderedRoles[count-1-i] = roles[i]
	}
	return b.String(), string(orderedRoles[:count]), nil
}

// 移除控制及方向格式字符，保留 ZWJ/ZWNJ，将每个字段限制为有界的单行纯文本。
func PlainText(value string, limit int) string {
	if limit < 0 {
		return ""
	}
	// 常规消息直接复用原字符串，只有需要清洗时才创建副本。
	var b strings.Builder
	count, start := 0, 0
	for i, r := range value {
		if count > limit {
			value = value[:i]
			break
		}
		if unicode.IsControl(r) || (unicode.Is(unicode.Cf, r) && r != '\u200c' && r != '\u200d') || r == '\u2028' || r == '\u2029' || r == utf8.RuneError {
			b.WriteString(value[start:i])
			_, size := utf8.DecodeRuneInString(value[i:])
			start = i + size
			switch {
			case r == utf8.RuneError:
				b.WriteRune(r)
			case unicode.IsSpace(r):
				b.WriteByte(' ')
			default:
				continue
			}
		}
		count++
	}
	if start != 0 {
		b.WriteString(value[start:])
		value = b.String()
	}
	if count > limit {
		value = TruncateText(value, limit) + "…"
	}
	return strings.TrimSpace(value)
}
