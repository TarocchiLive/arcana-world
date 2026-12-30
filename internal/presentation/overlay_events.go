package presentation

import (
	"strconv"
	"strings"

	"arcana-world/internal/bili/media"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/ipc/wire"
)

// B 站卡片按下方金额档位配色，零档用于免费或未知金额。
var biliCardPalette = [8]string{"#53657B", "#197AC8", "#007E91", "#087D58", "#A96300", "#C24C13", "#C51D67", "#CA263A"}

// 文案与色阶必须使用同一个金额。SC 直接传整元，避免大额整数乘千溢出。
type cardAmount struct {
	text string
	role byte
}

func yuan(whole, milli int64) cardAmount {
	if whole <= 0 && milli <= 0 {
		return cardAmount{role: '0'}
	}
	s := "¥" + strconv.FormatInt(whole, 10)
	if milli > 0 {
		s += "." + strings.TrimRight(strconv.FormatInt(1000+milli, 10)[1:], "0")
	}
	role := byte('1')
	for _, threshold := range [...]int64{1, 10, 30, 100, 500, 1000} {
		if whole < threshold {
			break
		}
		role++
	}
	return cardAmount{text: s, role: role}
}

func price(milli int64) cardAmount { return yuan(milli/1000, milli%1000) }

// 每条事件只投影一次。卡片必须有明确的购买信息；不完整的广播按通知显示。
func (d eventData) overlayEvent(row *wire.OverlayMessage, pictures bool) byte {
	id := ID(*d.Event)
	switch id {
	case "chat":
		row.Event = &wire.OverlayMessage_Chat{Chat: &wire.OverlayChat{}}
		return 'n'
	case "enter", "follow", "like":
		action := wire.OverlayInteraction_ENTER
		switch id {
		case "follow":
			action = wire.OverlayInteraction_FOLLOW
		case "like":
			action = wire.OverlayInteraction_LIKE
		}
		row.Event = &wire.OverlayMessage_Interaction{Interaction: &wire.OverlayInteraction{Action: action}}
		return 'n'
	case "sc":
		amount := yuan(d.Amount, 0)
		row.Event = &wire.OverlayMessage_PaidMessage{PaidMessage: &wire.OverlayPaidMessage{
			Label: localized(d.english, "醒目留言", "Super Chat"), Price: amount.text,
		}}
		return amount.role
	case "gift", "LIVE_OPEN_PLATFORM_SEND_GIFT":
		if d.Purchase != nil {
			return d.overlayGift(row, d.Purchase, pictures)
		}
		if id == "gift" {
			// 旧历史可能只保留了原始币种和总额。
			var legacy danmaku.Purchase
			if d.CoinType == "gold" {
				legacy.Price = d.Amount
			}
			return d.overlayGift(row, &legacy, pictures)
		}
	case "guard", "USER_TOAST_MSG", "LIVE_OPEN_PLATFORM_GUARD":
		if d.Purchase != nil {
			return d.overlayMembership(row, d.Purchase, pictures)
		}
		if d.Kind == "guard" && d.Event.Gift != "" {
			return d.overlayMembership(row, &danmaku.Purchase{Tier: d.Event.Gift}, pictures)
		}
	}
	row.Event = &wire.OverlayMessage_Notice{Notice: &wire.OverlayNotice{Label: localized(d.english, "通知", "Notice")}}
	return 'n'
}

func (d eventData) overlayMembership(row *wire.OverlayMessage, p *danmaku.Purchase, pictures bool) byte {
	amount := price(p.Price)
	m := &wire.OverlayMembership{
		Label: localized(d.english, "大航海", "Membership"), Price: amount.text,
		Tier: PlainText(p.Tier, 80), Duration: PlainText(d.GuardDuration(), 32),
	}
	if m.Tier == "" {
		m.Tier = PlainText(d.Guard(), 80)
	}
	switch p.Action {
	case "purchase":
		m.Action = wire.OverlayMembership_PURCHASE
	case "renew":
		m.Action = wire.OverlayMembership_RENEW
	case "gift":
		m.Action = wire.OverlayMembership_GIFT
	}
	if pictures {
		m.Icon = media.MembershipIcon(m.Tier)
	}
	row.Event = &wire.OverlayMessage_Membership{Membership: m}
	return amount.role
}

func (d eventData) overlayGift(row *wire.OverlayMessage, p *danmaku.Purchase, pictures bool) byte {
	item := &wire.OverlayItem{Name: PlainText(p.Name, 80), Count: uint64(max(0, d.Count, p.Count))}
	if item.Name == "" {
		item.Name = PlainText(d.Gift(), 80)
	}
	if pictures {
		item.Icon = media.GiftIcon(p.Icon, p.GiftID)
	}
	if p.Box == nil {
		amount := price(p.Price)
		row.Event = &wire.OverlayMessage_Gift{Gift: &wire.OverlayGift{Item: item, Price: amount.text, Label: localized(d.english, "礼物", "Gift")}}
		return amount.role
	}
	amount := price(p.RewardValue)
	label := localized(d.english, "盲盒", "Mystery box")
	box := &wire.OverlayItem{Name: fallback(PlainText(p.Box.Name, 80), label), Count: uint64(max(0, p.Box.Count))}
	if pictures {
		box.Icon = media.GiftIcon(p.Box.Icon, p.Box.ID)
	}
	row.Event = &wire.OverlayMessage_MysteryBox{MysteryBox: &wire.OverlayMysteryBox{
		Box: box, Reward: item, RewardValue: amount.text, Label: label,
	}}
	return amount.role
}

// 等级名称只在适配层解释。协议与两个渲染后端只需要知道调色板槽位。
func customRole(row *wire.OverlayMessage) byte {
	switch e := row.Event.(type) {
	case *wire.OverlayMessage_PaidMessage:
		return 's'
	case *wire.OverlayMessage_Membership:
		switch e.Membership.Tier {
		case "舰长", "Captain":
			return 'c'
		case "提督", "Admiral":
			return 'a'
		case "总督", "Governor":
			return 'g'
		}
	}
	return 0
}

func itemText(item *wire.OverlayItem) string {
	if item.Count == 0 {
		return item.Name
	}
	return item.Name + " × " + strconv.FormatUint(item.Count, 10)
}

// 卡片头部已包含发言者和金额，正文只保留动作与内容。原生浮层按相同结构合成单行。
func (d eventData) cardBody(row *wire.OverlayMessage, pictures bool) string {
	switch e := row.Event.(type) {
	case *wire.OverlayMessage_PaidMessage:
		return d.MarkBody(d.Text())
	case *wire.OverlayMessage_Gift:
		if pictures {
			return localized(d.english, "送来了", "Sent ") + e.Gift.Item.Name
		}
		return localized(d.english, "赠送了 ", "Sent ") + itemText(e.Gift.Item)
	case *wire.OverlayMessage_MysteryBox:
		b := e.MysteryBox
		source := b.Box.Name
		if b.Box.Count > 1 {
			source = itemText(b.Box)
		}
		reward := b.Reward.Name
		if !pictures {
			reward = itemText(b.Reward)
		}
		if d.english {
			return "Unboxed " + reward + " from " + source
		}
		return "从 " + source + " 中开出了 " + reward
	case *wire.OverlayMessage_Membership:
		m := e.Membership
		action := ""
		switch m.Action {
		case wire.OverlayMembership_PURCHASE:
			action = localized(d.english, "开通了 ", "Purchased ")
		case wire.OverlayMembership_RENEW:
			action = localized(d.english, "续费了 ", "Renewed ")
		case wire.OverlayMembership_GIFT:
			action = localized(d.english, "获赠 ", "Received ")
		}
		s := action + m.Tier
		if m.Duration != "" {
			s += " · " + m.Duration
		}
		return s
	}
	return ""
}
