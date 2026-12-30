package presentation

import (
	"errors"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"arcana-world/internal/bili/media"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay"
)

// OverlayStatus 生成合并模式和纯状态模式共用的单行标题与状态区。
func OverlayStatus(room *domain.Room) overlay.Config {
	cfg := overlay.Config{Text: "Arcana World", TextRoles: "n"}
	if room != nil {
		state := i18n.TUILiveOffline
		if room.Live {
			state = i18n.TUILiveOnline
		}
		cfg.Text += "\n" + PlainText(room.Title, 200) + "\n" + i18n.T(state)
		cfg.TextRoles = "nnn"
	}
	rows := make([]*wire.OverlayMessage, len(cfg.TextRoles))
	for i := range rows {
		rows[i] = &wire.OverlayMessage{Event: &wire.OverlayMessage_Status{Status: &wire.OverlayStatus{}}}
	}
	cfg.SetChatMessages(rows, "", nil)
	return cfg
}

// OverlayLines 将最新优先的历史记录转换为从旧到新的消息快照。
func (t *TemplateSet) OverlayLines(entries []danmaku.Event, disabled []string, blocked BlockMatcher, limit int, pictures bool) (overlay.Config, error) {
	if limit <= 0 || len(entries) == 0 {
		return overlay.Config{}, nil
	}
	if t == nil {
		t = DefaultTemplates(i18n.Language() == "en")
	}
	batch, err := t.overlayLines(entries, disabled, blocked, limit, pictures)
	if err != nil {
		// 自定义模板执行失败会停用整份文件，整屏按内置模板重排一次，避免混用两种格式。
		var fallbackErr error
		batch, fallbackErr = DefaultTemplates(t.english).overlayLines(entries, disabled, blocked, limit, pictures)
		err = errors.Join(err, fallbackErr)
	}
	cfg := overlay.Config{Text: batch.text, TextRoles: batch.roles}
	cfg.SetChatMessages(batch.rows, batch.custom, &biliCardPalette)
	return cfg, err
}

// 独立演示在构建时保留公开素材地址；托管快照发布时才将地址替换为素材标识。
type overlayBatch struct {
	text, roles, custom string
	rows                []*wire.OverlayMessage
}

func (t *TemplateSet) overlayLines(entries []danmaku.Event, disabled []string, blocked BlockMatcher, limit int, pictures bool) (overlayBatch, error) {
	limit = min(limit, len(entries), overlay.MaxChatMessages)
	var lines [overlay.MaxChatMessages]string
	var roles, custom [overlay.MaxChatMessages]byte
	hasCustom := false
	rows := make([]*wire.OverlayMessage, 0, limit)
	for i := range entries {
		event := &entries[i]
		if event.Deleted || !Enabled(disabled, *event) || blocked.Blocks(*event) {
			continue
		}
		data := eventData{Event: event, english: t.english}
		row := &wire.OverlayMessage{RoomId: event.RoomID, Sequence: event.Sequence}
		if !event.Time.IsZero() {
			row.ReceivedAtMs = event.Time.UnixMilli()
		}
		role := data.overlayEvent(row, pictures)
		if row.GetNotice() == nil {
			row.Sender = data.overlaySpeaker(pictures)
		}
		text, err := t.renderOverlay(data, row, pictures)
		if err != nil {
			return overlayBatch{}, err
		}
		if text == "" {
			continue
		}
		at := len(rows)
		lines[at], roles[at] = text, role
		custom[at] = customRole(row)
		hasCustom = hasCustom || custom[at] != 0
		rows = append(rows, row)
		if len(rows) == limit {
			break
		}
	}
	slices.Reverse(rows)
	slices.Reverse(lines[:len(rows)])
	slices.Reverse(roles[:len(rows)])
	batch := overlayBatch{rows: rows, text: strings.Join(lines[:len(rows)], "\n"), roles: string(roles[:len(rows)])}
	if hasCustom {
		slices.Reverse(custom[:len(rows)])
		batch.custom = string(custom[:len(rows)])
	}
	return batch, nil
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

func (d eventData) overlaySpeaker(pictures bool) *wire.OverlaySender {
	username := d.Event.User
	if d.Kind == "detail" {
		username = d.field(detailSpeakerField(d.Event.Text))
	}
	sender := &wire.OverlaySender{Name: fallback(PlainText(username, 80), localized(d.english, "观众", "Viewer"))}
	if pictures && !d.Mystery {
		if badge := PlainText(d.MedalName, 80); badge != "" && d.MedalLevel > 0 {
			sender.Badge = &wire.OverlayBadge{Name: badge, Level: d.MedalLevel}
		}
		sender.Avatar = media.PublicURL(d.Face)
	}
	return sender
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
