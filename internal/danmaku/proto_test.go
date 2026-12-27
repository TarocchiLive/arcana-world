package danmaku

import (
	"encoding/base64"
	"encoding/json"
	"testing"

	"google.golang.org/protobuf/encoding/protowire"
)

func protoString(b []byte, field protowire.Number, value string) []byte {
	return protowire.AppendString(protowire.AppendTag(b, field, protowire.BytesType), value)
}
func protoNumber(b []byte, field protowire.Number, value uint64) []byte {
	return protowire.AppendVarint(protowire.AppendTag(b, field, protowire.VarintType), value)
}
func giftV2Fixture(items ...[]byte) string {
	b := protoNumber(nil, 1, 42)
	b = protoString(b, 2, "alice")
	b = protoString(b, 3, "https://example.test/avatar.jpg")
	medal := protoString(protoNumber(nil, 5, 16), 6, "far room")
	b = protowire.AppendBytes(protowire.AppendTag(b, 8, protowire.BytesType), medal)
	for _, item := range items {
		b = protowire.AppendBytes(protowire.AppendTag(b, 10, protowire.BytesType), item)
	}
	raw, _ := json.Marshal(map[string]any{"cmd": "SEND_GIFT_V2", "data": map[string]string{"pb": base64.StdEncoding.EncodeToString(b)}})
	return string(raw)
}
func giftV2Item(count uint64) []byte {
	b := protoNumber(nil, 1, 1)
	b = protoString(b, 2, "flower")
	b = protoNumber(b, 3, count)
	b = protoNumber(b, 7, count*1000)
	b = protoString(b, 8, "gold")
	b = protoString(b, 9, "transaction")
	b = protoNumber(b, 10, 1700000000)
	b = protoString(b, 12, "rnd")
	return protoString(b, 99, "future field")
}
func TestGiftV2BatchReplayAndLegacyIdentity(t *testing.T) {
	dir := t.TempDir()
	h := openHistory(t, dir)
	raw := giftV2Fixture(giftV2Item(1), giftV2Item(2))
	appendEvent(t, h, 1, raw, true)
	if err := h.Close(); err != nil {
		t.Fatal(err)
	}
	h = openHistory(t, dir)
	appendEvent(t, h, 1, raw, false)
	appendEvent(t, h, 1, `{"cmd":"SEND_GIFT","data":{"tid":"transaction","rnd":"rnd","uid":42,"giftId":1,"giftName":"flower","num":2,"total_coin":2000,"coin_type":"gold","timestamp":1700000000}}`, false)
	events := page(t, h, 1, 0, 10)
	if len(events) != 2 || events[0].Kind != "gift" || events[0].Count != 2 || events[0].Amount != 2000 || events[0].Gift != "flower" || events[0].CoinType != "gold" || events[0].User != "alice" || events[1].Count != 1 {
		t.Fatalf("batch gifts: %+v", events)
	}
	for _, event := range events {
		if event.Face != "https://example.test/avatar.jpg" || event.MedalName != "far room" || event.MedalLevel != 16 {
			t.Fatalf("batch speaker after reopening: %+v", event)
		}
	}
}

func TestInteractionV2Speaker(t *testing.T) {
	base := protoString(protoString(nil, 1, "星河"), 2, "https://example.test/avatar.jpg")
	base = protoNumber(base, 3, 0xF19A9A)
	user := protoNumber(nil, 1, 42)
	user = protowire.AppendBytes(protowire.AppendTag(user, 2, protowire.BytesType), base)
	user = protowire.AppendBytes(protowire.AppendTag(user, 3, protowire.BytesType), protoString(nil, 1, "星光"))
	medal := protoString(protoNumber(nil, 2, 9), 3, "远方")
	wire := protoNumber(nil, 5, 2)
	wire = protowire.AppendBytes(protowire.AppendTag(wire, 9, protowire.BytesType), medal)
	wire = protowire.AppendBytes(protowire.AppendTag(wire, 22, protowire.BytesType), user)
	decode := func(wire []byte) Event {
		raw, _ := json.Marshal(map[string]any{"cmd": "INTERACT_WORD_V2", "data": map[string]string{"pb": base64.StdEncoding.EncodeToString(wire)}})
		return project(1, raw).event
	}
	event := decode(wire)
	if event.Kind != "follow" || event.UID != "42" || event.User != "星河" || event.Face != "https://example.test/avatar.jpg" || event.MedalName != "星光" {
		t.Fatalf("interaction speaker: %+v", event)
	}
	event = decode(protoNumber(protoNumber(wire, 1, 43), 21, 1))
	if event.UID != "43" || event.User != "" || event.Face != "" || event.MedalName != "远方" || event.MedalLevel != 9 || !event.Mystery {
		t.Fatalf("conflicting interaction speaker: %+v", event)
	}
}
