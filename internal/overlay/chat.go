package overlay

import (
	"encoding/json"
	"errors"
	"slices"
	"strings"
	"unicode/utf8"

	"arcana-world/internal/ipc/wire"
	"google.golang.org/protobuf/proto"
)

// MaxEmotesPerLine 限制精美浮层每行的图片数，超出部分继续显示文字。
const MaxEmotesPerLine = 8

const maxEmotesPerSnapshot = 64
const maxEmoteURLBytes = 512

// ChatMessage 为 Text 中一条逻辑行附加发言者和表情资料，不重复正文。
// NameStart、NameEnd 是该行中的半开 UTF-8 字节区间；0/0 表示模板未输出昵称。
// 历史序号只在房间内唯一；跨房间展示时用 RoomID 和 Sequence 共同标识事件。
type ChatMessage struct {
	Line       int     `json:"line"`
	Username   string  `json:"username,omitempty"`
	AvatarURL  string  `json:"avatar_url,omitempty"`
	MedalName  string  `json:"medal_name,omitempty"`
	MedalLevel int64   `json:"medal_level,omitempty"`
	NameStart  int     `json:"name_start"`
	NameEnd    int     `json:"name_end"`
	RoomID     int64   `json:"room_id,omitempty"`
	Sequence   uint64  `json:"sequence,omitempty"`
	Emotes     []Emote `json:"emotes,omitempty"`
}

// Emote 用逻辑行内的 UTF-8 半开字节区间指向图片对应的回退文字。
type Emote struct {
	Start int    `json:"start"`
	End   int    `json:"end"`
	URL   string `json:"url"`
}

// 不向调用方暴露可变切片，保持配置可按值传递。
type chatMessages struct{ rows []*wire.OverlayMessage }

// JSON 仅供独立配置使用；托管模式直接复用生成的消息。
func (m *chatMessages) MarshalJSON() ([]byte, error) { return json.Marshal(m.rows) }

func (m *chatMessages) wireMessages() []*wire.OverlayMessage {
	if m == nil {
		return nil
	}
	return m.rows
}

// 内容来源变化时可能生成等价的新快照，避免仅因指针变化而重绘。
func (cfg Config) equal(other Config) bool {
	if cfg.ChatMessages == other.ChatMessages {
		return cfg == other
	}
	left, right := cfg.ChatMessages, other.ChatMessages
	cfg.ChatMessages, other.ChatMessages = nil, nil
	return cfg == other && slices.EqualFunc(left.wireMessages(), right.wireMessages(), func(a, b *wire.OverlayMessage) bool { return proto.Equal(a, b) })
}

// 按行顺序一次扫描正文，既不要跨行，也不能切开 UTF-8 字符。
func validateChatMessages(text string, rows []ChatMessage) error {
	if len(rows) == 0 {
		return nil
	}
	if len(rows) > MaxChatMessages {
		return errors.New("overlay: too many chat messages")
	}
	// Normalize 会移除 NUL；带字节区间的快照不能在校验后再改变原文。
	if strings.IndexByte(text, 0) >= 0 {
		return errors.New("overlay: chat text contains NUL")
	}
	index, remaining := -1, maxEmotesPerSnapshot
	for line := range strings.SplitSeq(text, "\n") {
		index++
		row := &rows[0]
		if row.Line > index {
			continue
		}
		if row.Line < index || row.MedalLevel < 0 {
			return errors.New("overlay: invalid chat message indices or medal level")
		}
		if (row.NameStart != 0 || row.NameEnd != 0) && !validChatSpan(line, row.NameStart, row.NameEnd) {
			return errors.New("overlay: invalid chat username span")
		}
		if len(row.Emotes) > min(MaxEmotesPerLine, remaining) {
			return errors.New("overlay: too many chat emotes")
		}
		remaining -= len(row.Emotes)
		end := 0
		for _, emote := range row.Emotes {
			if emote.Start < end || !validChatSpan(line, emote.Start, emote.End) || emote.URL == "" || len(emote.URL) > maxEmoteURLBytes ||
				(row.NameEnd > row.NameStart && emote.Start < row.NameEnd && emote.End > row.NameStart) {
				return errors.New("overlay: invalid chat emote span or URL")
			}
			end = emote.End
		}
		rows = rows[1:]
		if len(rows) == 0 {
			return nil
		}
	}
	return errors.New("overlay: missing chat line")
}

func validChatSpan(line string, start, end int) bool {
	return start >= 0 && start < end && end <= len(line) && utf8.RuneStart(line[start]) && (end == len(line) || utf8.RuneStart(line[end]))
}

// AppendChat 在可选的状态区之后追加聊天，空白分隔行也占一个普通颜色角色。
func (cfg *Config) AppendChat(text, roles string, messages []ChatMessage) {
	if text == "" {
		return
	}
	offset := 0
	if cfg.Text == "" {
		cfg.Text, cfg.TextRoles = text, roles
	} else {
		offset = len(cfg.TextRoles) + 1
		cfg.Text += "\n\n" + text
		cfg.TextRoles += "n" + roles
	}
	cfg.SetChatMessages(messages, offset)
}

// SetChatMessages 保存不可变的消息附加信息；offset 是合并状态区的行数。
func (cfg *Config) SetChatMessages(messages []ChatMessage, offset int) {
	cfg.ChatMessages = snapshotMessages(messages, offset)
}

func snapshotMessages(messages []ChatMessage, offset int) *chatMessages {
	if len(messages) == 0 {
		return nil
	}
	// 超额时优先保留最新行的图片，不更改模板渲染器共享的原有消息和正文。
	rows := make([]*wire.OverlayMessage, len(messages))
	remaining := maxEmotesPerSnapshot
	for i := len(messages) - 1; i >= 0; i-- {
		m := &messages[i]
		row := &wire.OverlayMessage{
			Line: int32(m.Line + offset), Username: m.Username, AvatarUrl: m.AvatarURL,
			MedalName: m.MedalName, MedalLevel: m.MedalLevel,
			NameStart: int32(m.NameStart), NameEnd: int32(m.NameEnd), RoomId: m.RoomID, Sequence: m.Sequence,
		}
		count := min(len(m.Emotes), MaxEmotesPerLine, remaining)
		if count > 0 {
			row.Emotes = make([]*wire.OverlayEmote, count)
			for j, e := range m.Emotes[:count] {
				row.Emotes[j] = &wire.OverlayEmote{Start: int32(e.Start), End: int32(e.End), Url: e.URL}
			}
			remaining -= count
		}
		rows[i] = row
	}
	return &chatMessages{rows: rows}
}

// CopyChatContent 在调整外观时保留当前的文本、角色和发言者资料。
func (cfg *Config) CopyChatContent(source Config) {
	cfg.Text, cfg.TextRoles, cfg.ChatMessages = source.Text, source.TextRoles, source.ChatMessages
}

// NewPreviewMessage 从示例正文提取昵称，并附加粉丝牌和表情信息。
func NewPreviewMessage(text string, line int, medalLevel int64) ChatMessage {
	message := ChatMessage{Line: line}
	if end := strings.IndexAny(text, "：: "); end > 0 {
		message.Username, message.NameEnd = text[:end], end
		if medalLevel > 0 {
			message.MedalName, message.MedalLevel = "Arcana", medalLevel
		}
	}
	// 只匹配昵称之后的正文；与真实弹幕一样，区间按整行 UTF-8 字节计，原文用于图片回退。
	for rest := text[message.NameEnd:]; len(message.Emotes) < MaxEmotesPerLine; {
		_, token, found := strings.Cut(rest, "[")
		if !found {
			break
		}
		name, next, found := strings.Cut(token, "]")
		if !found {
			break
		}
		if url := previewEmoteURL(name); url != "" {
			message.Emotes = append(message.Emotes, Emote{
				Start: len(text) - len(token) - 1, End: len(text) - len(next), URL: url,
			})
		}
		rest = next
	}
	return message
}

// 两种语言共用 B 站直播间的官方大表情和行内小表情，不需要登录或查询房间。
func previewEmoteURL(name string) string {
	const live = "https://i0.hdslb.com/bfs/live/"
	switch name {
	case "来了来了", "I'm here":
		return live + "61e790813c51eab55ebe0699df1e9834c90b68ba.png"
	case "稳住能赢", "You've got this":
		return live + "b3495aaa935b045bfc2e1d52738ea7b124e0d552.png"
	case "打call", "Cheering":
		return live + "fa1eb4dce3ad198bb8650499830560886ce1116c.png"
	case "花", "Flower":
		return live + "7dd2ef03e13998575e4d8a803c6e12909f94e72b.png"
	case "笑哭", "LOL":
		return live + "c5436c6806c32b28d471bb23d42f0f8f164a187a.png"
	case "比心", "Heart":
		return live + "4e029593562283f00d39b99e0557878c4199c71d.png"
	case "哇", "Wow":
		return live + "650c3e22c06edcbca9756365754d38952fc019c3.png"
	case "鼓掌", "Clap":
		return live + "d581d0bc30c8f9712b46ec02303579840c72c42d.png"
	}
	return ""
}
