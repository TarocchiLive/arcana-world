package overlay

import "arcana-world/internal/ipc/wire"

// Message 是一行聊天或状态的资料，图片字段保存原始地址。区间为正文中的 UTF-8 字节偏移。
type Message struct {
	RoomID             int64
	Sequence           uint64
	ReceivedAt         int64 // Unix 毫秒，0 表示无接收时间。
	Sender             *Sender
	NameStart, NameEnd int
	Emotes             []Emote
	Event              Event
}

type Sender struct {
	Name, Avatar string
	Badge        *Badge
}

type Badge struct {
	Name  string
	Level int64
}

type Emote struct {
	Start, End int
	Image      string
}

type Item struct {
	Name, Icon string
	Count      uint64
}

// Event 决定布局，渲染器不从文字推断类型。金额已按币种和语言格式化，未知时留空。
type Event interface{ overlayEvent() }

type (
	Chat   struct{}
	Status struct{}
	Notice struct{ Label string }
	Gift   struct {
		Item         Item
		Price, Label string
	}
	MysteryBox struct {
		Box, Reward        Item
		RewardValue, Label string
	}
	Membership struct {
		Action                             MembershipAction
		Tier, Icon, Duration, Price, Label string
	}
	PaidMessage struct{ Price, Label string }
	Interaction struct{ Action InteractionAction }
)

func (Chat) overlayEvent()        {}
func (Status) overlayEvent()      {}
func (Notice) overlayEvent()      {}
func (Gift) overlayEvent()        {}
func (MysteryBox) overlayEvent()  {}
func (Membership) overlayEvent()  {}
func (PaidMessage) overlayEvent() {}
func (Interaction) overlayEvent() {}

type MembershipAction int32

const (
	MembershipPurchase = MembershipAction(wire.OverlayMembership_PURCHASE)
	MembershipRenew    = MembershipAction(wire.OverlayMembership_RENEW)
	MembershipGift     = MembershipAction(wire.OverlayMembership_GIFT)
)

type InteractionAction int32

const (
	InteractionEnter  = InteractionAction(wire.OverlayInteraction_ENTER)
	InteractionFollow = InteractionAction(wire.OverlayInteraction_FOLLOW)
	InteractionLike   = InteractionAction(wire.OverlayInteraction_LIKE)
)

// wireRow 转换为协议行，不改动传入的消息。asset 把图片地址换成素材标识。
func (m *Message) wireRow(line int, emotes []Emote, asset func(string) string) *wire.OverlayMessage {
	row := &wire.OverlayMessage{
		Line: int32(line), RoomId: m.RoomID, Sequence: m.Sequence, ReceivedAtMs: m.ReceivedAt,
		NameStart: int32(m.NameStart), NameEnd: int32(m.NameEnd),
	}
	if s := m.Sender; s != nil {
		row.Sender = &wire.OverlaySender{Name: s.Name, Avatar: asset(s.Avatar)}
		if s.Badge != nil {
			row.Sender.Badge = &wire.OverlayBadge{Name: s.Badge.Name, Level: s.Badge.Level}
		}
	}
	if len(emotes) != 0 {
		row.Emotes = make([]*wire.OverlayEmote, len(emotes))
		for i, e := range emotes {
			row.Emotes[i] = &wire.OverlayEmote{Start: int32(e.Start), End: int32(e.End), Asset: asset(e.Image)}
		}
	}
	item := func(i Item) *wire.OverlayItem {
		return &wire.OverlayItem{Name: i.Name, Icon: asset(i.Icon), Count: i.Count}
	}
	switch e := m.Event.(type) {
	case Chat:
		row.Event = &wire.OverlayMessage_Chat{Chat: &wire.OverlayChat{}}
	case Status:
		row.Event = &wire.OverlayMessage_Status{Status: &wire.OverlayStatus{}}
	case Notice:
		row.Event = &wire.OverlayMessage_Notice{Notice: &wire.OverlayNotice{Label: e.Label}}
	case Gift:
		row.Event = &wire.OverlayMessage_Gift{Gift: &wire.OverlayGift{Item: item(e.Item), Price: e.Price, Label: e.Label}}
	case MysteryBox:
		row.Event = &wire.OverlayMessage_MysteryBox{MysteryBox: &wire.OverlayMysteryBox{
			Box: item(e.Box), Reward: item(e.Reward), RewardValue: e.RewardValue, Label: e.Label,
		}}
	case Membership:
		row.Event = &wire.OverlayMessage_Membership{Membership: &wire.OverlayMembership{
			Action: wire.OverlayMembership_Action(e.Action), Tier: e.Tier, Icon: asset(e.Icon), Duration: e.Duration, Price: e.Price, Label: e.Label,
		}}
	case PaidMessage:
		row.Event = &wire.OverlayMessage_PaidMessage{PaidMessage: &wire.OverlayPaidMessage{Price: e.Price, Label: e.Label}}
	case Interaction:
		row.Event = &wire.OverlayMessage_Interaction{Interaction: &wire.OverlayInteraction{Action: wire.OverlayInteraction_Action(e.Action)}}
	}
	return row
}
