package danmaku

import (
	"encoding/base64"
	"math"
	"strconv"
	"unicode/utf8"

	"google.golang.org/protobuf/encoding/protowire"
)

// 字段编号遵循 blivedm dev 的 blivedm/models/pb.py 中的 SendGiftBroadcast
// 和 SendGiftV2GiftItem（https://github.com/xfgryujk/blivedm/blob/dev/blivedm/models/pb.py）。
// 使用 protobuf 线格式解码器跳过未知字段，不作猜测。
func wireFields(raw []byte, field func(protowire.Number, protowire.Type, []byte, uint64) bool) bool {
	for len(raw) != 0 {
		num, typ, n := protowire.ConsumeTag(raw)
		if n < 0 || !num.IsValid() {
			return false
		}
		raw = raw[n:]
		var data []byte
		var value uint64
		switch typ {
		case protowire.BytesType:
			data, n = protowire.ConsumeBytes(raw)
		case protowire.VarintType:
			value, n = protowire.ConsumeVarint(raw)
		default:
			n = protowire.ConsumeFieldValue(num, typ, raw)
		}
		if n < 0 || !field(num, typ, data, value) {
			return false
		}
		raw = raw[n:]
	}
	return true
}
func projectGiftV2(base Event, encoded string) []projection {
	raw, err := base64.StdEncoding.DecodeString(encoded)
	if err != nil {
		return nil
	}
	var uid, user string
	var sender Event
	var blind blindGift
	var items [][]byte
	valid := wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
		switch num {
		case 1:
			if typ != protowire.VarintType {
				return false
			}
			uid = strconv.FormatUint(value, 10)
		case 2:
			if typ != protowire.BytesType || !utf8.Valid(data) {
				return false
			}
			user = string(data)
		case 3:
			if typ == protowire.BytesType && utf8.Valid(data) {
				base.Face = string(data)
			}
		case 8:
			if typ == protowire.BytesType {
				applyProtoMedal(&base, data, 6, 5)
			}
		case 9:
			return typ == protowire.BytesType && decodeProtoBlind(data, &blind)
		case 10:
			if typ != protowire.BytesType {
				return false
			}
			items = append(items, data)
		case 15:
			if typ == protowire.BytesType {
				var nested Event
				if decodeProtoUser(data, &nested) {
					sender = nested
				}
			}
		}
		return true
	})
	if !valid || len(items) == 0 {
		return nil
	}
	if sender.UID == "" || uid == "" || sender.UID == uid {
		applyProtoSpeaker(&base, sender)
	} else if sender.Mystery {
		// 匿名用户与顶层 UID 可能不相同，不得因此丢掉匿名标志。
		base.Mystery = true
	}
	// 多种奖励不能共用同一份批次提示价。
	if len(items) > 1 {
		blind.tip = 0
	}
	result := make([]projection, 0, len(items))
	for _, item := range items {
		p := projection{event: base}
		p.event.Kind, p.event.UID, p.event.User = "gift", uid, user
		var giftID, tid, timestamp, combo, icon string
		itemBlind := blind
		var unit, comboTotal int64
		var hasTotal bool
		valid = wireFields(item, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
			switch num {
			case 1, 3, 5, 7, 10, 14, 36:
				if typ != protowire.VarintType || value > math.MaxInt64 {
					return false
				}
				switch num {
				case 1:
					giftID = strconv.FormatUint(value, 10)
				case 3:
					p.event.Count = int64(value)
				case 5:
					unit = int64(value)
				case 7:
					p.event.Amount, hasTotal = int64(value), true
				case 10:
					timestamp = strconv.FormatUint(value, 10)
				case 14:
					comboTotal = int64(value)
				case 36:
					itemBlind.tip = int64(value)
				}
			case 2, 8, 9, 12:
				if typ != protowire.BytesType || !utf8.Valid(data) {
					return false
				}
				switch num {
				case 2:
					p.event.Gift = string(data)
				case 8:
					p.event.CoinType = string(data)
				case 9:
					tid = string(data)
				case 12:
					combo = string(data)
				}
			case 35:
				return typ == protowire.BytesType && wireFields(data, func(num protowire.Number, typ protowire.Type, data []byte, _ uint64) bool {
					if num == 1 && typ == protowire.BytesType && len(data) <= maxImageURLBytes && utf8.Valid(data) {
						icon = publicImageURL(string(data))
					}
					return true
				})
			}
			return true
		})
		// 无效批次保留为一条原始未知记录：不得静默忽略损坏的条目。
		if !valid || p.event.Count <= 0 {
			return nil
		}
		applyWebGift(&p.event, strong(giftID), icon, itemBlind, unit, hasTotal)
		if tid != "" && tid != "0" {
			p.giftReceipt(tid, timestamp, comboTotal)
			p.identity = identity("gift", tid, combo, uid, giftID, timestamp, strconv.FormatInt(p.event.Count, 10), strconv.FormatInt(p.event.Amount, 10), "", "", "", "")
		}
		result = append(result, p)
	}
	return result
}

func decodeProtoBlind(raw []byte, blind *blindGift) bool {
	return wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
		switch num {
		case 2, 6, 7:
			if typ != protowire.VarintType || value > math.MaxInt64 {
				return false
			}
			switch num {
			case 2:
				if value > 0 {
					blind.id = strconv.FormatUint(value, 10)
				}
			case 6:
				blind.price = int64(value)
			case 7:
				blind.tip = int64(value)
			}
		case 3:
			if typ != protowire.BytesType || !utf8.Valid(data) {
				return false
			}
			blind.name = string(data)
		}
		return true
	})
}

// 字段编号遵循 Akegarasu/blivedm-go 的 pb/events.proto；互动与礼物的
// EventUserInfo 和弹幕 dm_v2 的 EventDmUser 是不同的结构。
func decodeProtoUser(raw []byte, user *Event) bool {
	return wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
		switch num {
		case 1:
			if typ != protowire.VarintType {
				return false
			}
			user.UID = strconv.FormatUint(value, 10)
		case 2:
			if typ != protowire.BytesType {
				return false
			}
			return wireFields(data, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
				switch num {
				case 1, 2:
					if typ != protowire.BytesType || !utf8.Valid(data) {
						return false
					}
					if num == 1 {
						user.User = string(data)
					} else {
						user.Face = string(data)
					}
				case 4:
					user.Mystery = user.Mystery || typ == protowire.VarintType && value != 0
				}
				return true
			})
		case 3:
			if typ == protowire.BytesType {
				applyProtoMedal(user, data, 1, 2)
			}
		case 9:
			// 只读 UserInfo.anon.masked，绝不解析匿名身份内容。
			if typ == protowire.BytesType {
				return wireFields(data, func(num protowire.Number, typ protowire.Type, _ []byte, value uint64) bool {
					if num == 5 && typ == protowire.VarintType && value != 0 {
						user.Mystery = true
					}
					return true
				})
			}
		}
		return true
	})
}

func applyProtoMedal(event *Event, raw []byte, nameField, levelField protowire.Number) {
	var name string
	var level int64
	if wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
		switch num {
		case nameField:
			if typ == protowire.BytesType && utf8.Valid(data) {
				name = string(data)
			}
		case levelField:
			if typ == protowire.VarintType && value <= math.MaxInt64 {
				level = int64(value)
			}
		}
		return true
	}) {
		applyMedal(event, name, level)
	}
}

func applyProtoSpeaker(event *Event, speaker Event) {
	if speaker.Face != "" {
		event.Face = speaker.Face
	}
	applyMedal(event, speaker.MedalName, speaker.MedalLevel)
	event.Mystery = event.Mystery || speaker.Mystery
}

func applyDanmakuProto(event *Event, encoded string) {
	needSpeaker := event.Face == "" || event.MedalName == ""
	needEmotes := len(event.Emotes) == 0 || event.Emotes[0].Label != "" && len(event.Emotes) < maxProjectedEmotes
	if encoded == "" || !needSpeaker && !needEmotes {
		return
	}
	var buf [2048]byte
	raw, err := base64.StdEncoding.AppendDecode(buf[:0], []byte(encoded))
	if err != nil {
		return
	}
	var speaker Event
	var dmType uint64
	var emotes []Emote
	if !wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, value uint64) bool {
		switch num {
		case 13:
			if typ == protowire.VarintType {
				dmType = value
			}
		case 14:
			if needEmotes && typ == protowire.BytesType && len(emotes) < maxEmoteCatalog {
				if emote := decodeProtoEmote(data); emote.URL != "" {
					emotes = append(emotes, emote)
				}
			}
		case 20:
			if needSpeaker && typ == protowire.BytesType {
				return wireFields(data, func(num protowire.Number, typ protowire.Type, data []byte, _ uint64) bool {
					if typ == protowire.BytesType {
						switch num {
						case 4:
							if event.Face == "" && utf8.Valid(data) {
								speaker.Face = string(data)
							}
						case 11:
							if event.MedalName == "" {
								applyProtoMedal(&speaker, data, 2, 1)
							}
						}
					}
					return true
				})
			}
		}
		return true
	}) {
		return
	}
	applyProtoSpeaker(event, speaker)
	if len(emotes) == 0 {
		return
	}
	if dmType == 1 {
		// 大表情覆盖完整正文；有多个候选时只采用正文明确指向的资源。
		for _, emote := range emotes {
			if len(emotes) == 1 || emote.Label == event.Text {
				event.Emotes = append(event.Emotes[:0], Emote{URL: emote.URL})
				return
			}
		}
		return
	}
	text := emoteText(event)
	for i := range emotes {
		emotes[i].Label = webEmoteLabel(text, emotes[i].Label, "")
	}
	appendInlineEmotes(event, text, emotes)
}

// EventDm.emoticons 的 map 项使用 1 表示键、2 表示嵌套资源；其中 url 为 2。
func decodeProtoEmote(raw []byte) Emote {
	var label, url string
	if wireFields(raw, func(num protowire.Number, typ protowire.Type, data []byte, _ uint64) bool {
		if typ == protowire.BytesType {
			switch num {
			case 1:
				if len(data) <= maxEmoteLabelBytes && utf8.Valid(data) {
					label = string(data)
				}
			case 2:
				return wireFields(data, func(num protowire.Number, typ protowire.Type, data []byte, _ uint64) bool {
					if num == 2 && typ == protowire.BytesType && len(data) <= maxImageURLBytes && utf8.Valid(data) {
						url = publicImageURL(string(data))
					}
					return true
				})
			}
		}
		return true
	}) {
		return Emote{Label: label, URL: url}
	}
	return Emote{}
}
