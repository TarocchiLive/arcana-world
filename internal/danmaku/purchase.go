package danmaku

import (
	"math"
	"strconv"
)

// Purchase 只补充交易数据，不改变原有礼物、金额或明细字段。
// Price 为实付总额，RewardValue 为盲盒开出物品的标称总价值，单位均为千分之一元。
// 未知及免费的金额为零。Name、Count 供未填充 Event.Gift、Count 的明细事件使用。
type Purchase struct {
	GiftID      string `json:",omitempty"`
	Icon        string `json:",omitempty"`
	Box         *Box   `json:",omitempty"`
	Price       int64  `json:",omitempty"`
	RewardValue int64  `json:",omitempty"`
	Action      string `json:",omitempty"`
	Tier        string `json:",omitempty"`
	Name        string `json:",omitempty"`
	Count       int64  `json:",omitempty"`
}

// Box 描述原始盲盒，本条消息中的礼物则是开出的奖励。
type Box struct {
	ID    string `json:",omitempty"`
	Name  string `json:",omitempty"`
	Icon  string `json:",omitempty"`
	Count int64  `json:",omitempty"`
}

func itemID(v any) string {
	if number(v) <= 0 {
		return ""
	}
	return stringValue(v)
}

func totalPrice(unit, count int64) int64 {
	if unit <= 0 || count <= 0 || unit > math.MaxInt64/count {
		return 0
	}
	return unit * count
}

// 网页端 SEND_GIFT 和 SendGiftBroadcast 共用的盲盒来源。
// https://github.com/xfgryujk/blivedm/pull/86#issuecomment-5104705486
// https://unpkg.com/@laplace.live/internal@1.3.51/src/namespaces/bilibili.d.ts
type blindGift struct {
	id, name   string
	price, tip int64
}

func applyWebGift(e *Event, id, icon string, blind blindGift, unit int64, hasTotal bool) {
	p := &Purchase{GiftID: id, Icon: icon}
	e.Purchase = p
	// 批量消息按奖励分组。这里只取本组数量，不能对每组套用整批数量或连击累计值。
	if blind.id != "" || blind.name != "" || blind.price > 0 {
		p.Box = &Box{ID: blind.id, Name: blind.name, Count: e.Count}
	}
	if e.CoinType != "gold" {
		return
	}
	p.Price = max(0, e.Amount)
	if p.Box != nil {
		// total_coin 已包含折扣，明确的零值不能被标价覆盖。
		if !hasTotal {
			p.Price = totalPrice(blind.price, e.Count)
		}
		if blind.tip > 0 {
			unit = blind.tip
		}
		p.RewardValue = totalPrice(unit, e.Count)
	}
}

// V2 的第 12 项是 batch_combo_id，不是旧版 rnd。保留原始重放键，
// 只在跨格式时用相同的交易流水、发送者、礼物及本次增量配对。
func (p *projection) giftReceipt(tid, timestamp string, comboTotal int64) {
	e := &p.event
	if e.UID == "" || e.UID == "0" || e.Purchase.GiftID == "" || timestamp == "" || timestamp == "0" {
		return
	}
	p.receipt = identity("gift-receipt", tid, e.UID, e.Purchase.GiftID, timestamp,
		strconv.FormatInt(e.Count, 10), strconv.FormatInt(e.Amount, 10), strconv.FormatInt(comboTotal, 10))
}

// 互动玩法的 price 和 r_price 都描述开出的道具，不能据此还原盲盒成本。
// https://open-live.bilibili.com/document/f9ce25be-312e-1f4a-85fd-fef21f1637f8
func openGift(data map[string]any) *Purchase {
	name, count := stringValue(data["gift_name"]), number(data["gift_num"])
	id := itemID(data["gift_id"])
	if count <= 0 || name == "" && id == "" {
		return nil
	}
	p := &Purchase{GiftID: id, Name: name, Count: count, Icon: publicImageURL(stringValue(data["gift_icon"]))}
	blind := object(data["blind_gift"])
	if status, _ := blind["status"].(bool); status {
		p.Box = &Box{ID: itemID(blind["blind_gift_id"]), Count: count}
	}
	if paid, _ := data["paid"].(bool); paid {
		if p.Box != nil {
			p.RewardValue = totalPrice(number(data["price"]), count)
		} else {
			p.Price = totalPrice(number(data["r_price"]), count)
		}
	}
	return p
}

// USER_TOAST_MSG 的扁平字段在 V2 中拆成 guard_info、pay_info 和 gift_info。
// 流水金额已包含数量，不再乘以时长。参考上方 bilibili.d.ts 的 USER_TOAST_MSG_V2。
// op_type 1 为开通，2、3 为续费及自动续费。source 2 是活动赠送的额外时长，
// 不是代购；receiver_uinfo 指向主播，不能把它当作获赠用户。
func applyGuardToast(p *projection, guard, pay, gift map[string]any, source int64) {
	tier := guardName(number(guard["guard_level"]))
	if tier == "" {
		tier, _ = guard["role_name"].(string)
	}
	if tier == "" {
		return
	}
	purchase := &Purchase{Tier: tier, GiftID: itemID(gift["gift_id"]), Price: max(0, number(pay["price"]))}
	if p.event.Kind == "detail" {
		purchase.Name, purchase.Count = tier, max(0, number(pay["num"]))
	}
	switch number(guard["op_type"]) {
	case 1:
		purchase.Action = "purchase"
	case 2, 3:
		purchase.Action = "renew"
	}
	if source == 2 {
		purchase.Action, purchase.Price = "gift", 0
	}
	p.setGuardPurchase(purchase, strong(pay["payflow_id"]))
}

func (p *projection) setGuardPurchase(purchase *Purchase, flow string) {
	p.event.Purchase = purchase
	// 旧版通常没有流水号，不能凭用户、价格和秒级时间戳合并。
	if flow != "" {
		kind := "guard"
		if purchase.Action == "gift" {
			kind = "guard-bonus"
		}
		p.identity = identity(kind, flow)
	}
}
