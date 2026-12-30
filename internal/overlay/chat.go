package overlay

import (
	"crypto/sha256"
	"encoding/hex"
	"slices"

	"arcana-world/internal/ipc/wire"
	"google.golang.org/protobuf/proto"
)

// MaxEmotesPerLine 限制精美浮层每行的图片数，超出部分继续显示文字。
const MaxEmotesPerLine = 8
const maxEmotesPerSnapshot = 64

// 事件与素材索引发布后只读，调整外观时复用。子进程只能索取快照引用的素材。
type chatMessages struct {
	rows   []*wire.OverlayMessage
	assets map[string]string
	// 非空时与 TextRoles 按逻辑行对齐，包括状态区及其后的空行。
	customRoles string
	cardPalette *[8]string
}

func (m *chatMessages) wireMessages() []*wire.OverlayMessage {
	if m == nil {
		return nil
	}
	return m.rows
}

func (m *chatMessages) asset(source string) string {
	if source == "" {
		return ""
	}
	if m.assets == nil {
		m.assets = make(map[string]string)
	}
	sum := sha256.Sum256([]byte(source))
	key := hex.EncodeToString(sum[:16])
	m.assets[key] = source
	return key
}

// SetChatMessages 接管新构建的行及其子消息。卡片色阶由事件来源提供，发布后只读。
func (cfg *Config) SetChatMessages(rows []*wire.OverlayMessage, customRoles string, palette *[8]string) {
	if len(rows) == 0 {
		cfg.ChatMessages = nil
		return
	}
	m := &chatMessages{rows: rows, customRoles: customRoles, cardPalette: palette}
	remaining := maxEmotesPerSnapshot
	for i, row := range slices.Backward(rows) {
		row.Line = int32(i)
		if row.Sender != nil {
			row.Sender.Avatar = m.asset(row.Sender.Avatar)
		}
		row.Emotes = row.Emotes[:min(len(row.Emotes), MaxEmotesPerLine, remaining)]
		remaining -= len(row.Emotes)
		for _, e := range row.Emotes {
			e.Asset = m.asset(e.Asset)
		}
		switch event := row.Event.(type) {
		case *wire.OverlayMessage_Gift:
			item := event.Gift.Item
			item.Icon = m.asset(item.Icon)
		case *wire.OverlayMessage_MysteryBox:
			box := event.MysteryBox
			box.Box.Icon = m.asset(box.Box.Icon)
			box.Reward.Icon = m.asset(box.Reward.Icon)
		case *wire.OverlayMessage_Membership:
			event.Membership.Icon = m.asset(event.Membership.Icon)
		}
	}
	cfg.ChatMessages = m
}

// 内容来源变化时可能生成等价的新快照，避免仅因指针变化而重绘。
func (cfg Config) equal(other Config) bool {
	if cfg.ChatMessages == other.ChatMessages {
		return cfg == other
	}
	left, right := cfg.ChatMessages, other.ChatMessages
	if left == nil || right == nil || left.customRoles != right.customRoles || left.cardPalette != right.cardPalette {
		return false
	}
	cfg.ChatMessages, other.ChatMessages = nil, nil
	return cfg == other && slices.EqualFunc(left.rows, right.rows, func(a, b *wire.OverlayMessage) bool { return proto.Equal(a, b) })
}

// AppendChat 在可选的状态区之后追加聊天。只偏移行号，不复制图片、事件和发言者。
func (cfg *Config) AppendChat(chat Config) {
	if chat.Text == "" {
		return
	}
	if cfg.Text == "" {
		cfg.CopyChatContent(chat)
		return
	}
	offset := len(cfg.TextRoles) + 1
	cfg.Text += "\n\n" + chat.Text
	cfg.TextRoles += "n" + chat.TextRoles
	status, feed := cfg.ChatMessages.wireMessages(), chat.ChatMessages.wireMessages()
	if len(feed) == 0 {
		return
	}
	rows := make([]*wire.OverlayMessage, len(status), len(status)+len(feed))
	copy(rows, status)
	for _, row := range feed {
		rows = append(rows, &wire.OverlayMessage{
			Line: row.Line + int32(offset), Sender: row.Sender, Event: row.Event,
			ReceivedAtMs: row.ReceivedAtMs,
			RoomId:       row.RoomId, Sequence: row.Sequence, NameStart: row.NameStart, NameEnd: row.NameEnd, Emotes: row.Emotes,
		})
	}
	custom := chat.ChatMessages.customRoles
	if custom != "" {
		custom = cfg.TextRoles[:offset] + custom
	}
	messages := *chat.ChatMessages
	messages.rows, messages.customRoles = rows, custom
	cfg.ChatMessages = &messages
}

// CopyChatContent 在调整外观时保留当前的文本、角色和事件资料。
func (cfg *Config) CopyChatContent(source Config) {
	cfg.Text, cfg.TextRoles, cfg.ChatMessages = source.Text, source.TextRoles, source.ChatMessages
}
