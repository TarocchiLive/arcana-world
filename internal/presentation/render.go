package presentation

import (
	"errors"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
)

// OverlayStatus 生成合并模式和纯状态模式共用的单行标题与状态区。
func OverlayStatus(room *domain.Room, blocked BlockMatcher) (text, roles string) {
	if room == nil {
		return "Arcana World", "n"
	}
	state := i18n.TUILiveOffline
	if room.Live {
		state = i18n.TUILiveOnline
	}
	title, kept := plainText(room.Title, 200)
	// 匹配完整标题和清洗后的正文，不把界面补上的省略号当作标题内容。
	visible := title[:kept]
	if len(blocked) != 0 && (blocked.contains(room.Title) || visible != room.Title && blocked.contains(visible)) {
		return "Arcana World\n" + i18n.T(state), "nn"
	}
	return "Arcana World\n" + title + "\n" + i18n.T(state), "nnn"
}

// OverlayLines 将最新优先的历史记录转为从旧到新的浮层文本及角色。
// 仅精美浮层需要发言者资料；原生浮层仍使用纯文字快照。
func (t *TemplateSet) OverlayLines(entries []danmaku.Event, disabled []string, blocked BlockMatcher, limit int, withSpeakers bool) (string, string, []overlay.ChatMessage, error) {
	if limit <= 0 || len(entries) == 0 {
		return "", "", nil, nil
	}
	if t == nil {
		t = DefaultTemplates(i18n.Language() == "en")
	}
	text, roles, messages, err := t.overlayLines(entries, disabled, blocked, limit, withSpeakers)
	if err == nil {
		return text, roles, messages, nil
	}
	// 自定义模板执行失败会停用整份文件，整屏按内置模板重排一次，避免混用两种格式。
	text, roles, messages, fallbackErr := DefaultTemplates(t.english).overlayLines(entries, disabled, blocked, limit, withSpeakers)
	return text, roles, messages, errors.Join(err, fallbackErr)
}

func (t *TemplateSet) overlayLines(entries []danmaku.Event, disabled []string, blocked BlockMatcher, limit int, withSpeakers bool) (string, string, []overlay.ChatMessage, error) {
	var lines [overlay.MaxChatMessages]string
	var roles [overlay.MaxChatMessages]byte
	var messages []overlay.ChatMessage
	count := 0
	for _, event := range entries {
		if event.Deleted || !Enabled(disabled, event) || blocked.Blocks(event) {
			continue
		}
		var message overlay.ChatMessage
		var row *overlay.ChatMessage
		if withSpeakers {
			message = overlaySpeaker(event)
			row = &message
		}
		text, err := t.render(event, &t.overlay, row)
		if err != nil {
			return "", "", nil, err
		}
		if text == "" {
			continue
		}
		lines[count] = text
		roles[count] = OverlayRole(event)
		if message.Sequence != 0 || message.Username != "" || message.AvatarURL != "" || message.MedalName != "" || len(message.Emotes) != 0 {
			message.Line = count
			messages = append(messages, message)
		}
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
	for i := range messages {
		messages[i].Line = count - 1 - messages[i].Line
	}
	slices.Reverse(messages)
	return b.String(), string(orderedRoles[:count]), messages, nil
}

func detailSpeakerField(id string) string {
	switch id {
	case "USER_TOAST_MSG":
		return "data.username"
	case "LIVE_OPEN_PLATFORM_SEND_GIFT":
		return "data.uname"
	case "LIVE_OPEN_PLATFORM_GUARD":
		return "data.user_info.uname"
	}
	return ""
}

func overlaySpeaker(event danmaku.Event) overlay.ChatMessage {
	username := event.User
	if event.Kind == "detail" {
		if field := detailSpeakerField(event.Text); field != "" {
			username = (eventData{Event: &event}).field(field)
		}
	}
	row := overlay.ChatMessage{Username: PlainText(username, 80)}
	if event.Sequence != 0 {
		row.RoomID, row.Sequence = event.RoomID, event.Sequence
	}
	if event.Mystery {
		return row
	}
	row.MedalName = PlainText(event.MedalName, 80)
	if row.MedalName != "" {
		row.MedalLevel = max(0, event.MedalLevel)
	}
	if len(event.Face) <= 2048 {
		row.AvatarURL = event.Face
		if strings.HasPrefix(row.AvatarURL, "//") {
			row.AvatarURL = "https:" + row.AvatarURL
		}
	}
	return row
}

// 移除控制及方向格式字符，保留 ZWJ/ZWNJ，将每个字段限制为有界的单行纯文本。
func PlainText(value string, limit int) string {
	text, _ := plainText(value, limit)
	return text
}

// 第二个返回值是实际保留的原文长度（字节），不计截断时补上的省略号。
func plainText(value string, limit int) (string, int) {
	if limit < 0 {
		return "", 0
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
		value = strings.TrimLeftFunc(TruncateText(value, limit), unicode.IsSpace)
		return value + "…", len(value)
	}
	value = strings.TrimSpace(value)
	return value, len(value)
}
