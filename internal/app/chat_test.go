package app

import (
	"fmt"
	"testing"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/store"
)

func TestChatAndSpeechCursorsAcrossRecallAndRoomChange(t *testing.T) {
	history, err := danmaku.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer history.Close()
	appendEvent := func(room int64, raw string) {
		t.Helper()
		if inserted, err := history.Append(room, []byte(raw)); err != nil || !inserted {
			t.Fatalf("append event: inserted=%t err=%v", inserted, err)
		}
	}
	message := func(id int, text string) string {
		return fmt.Sprintf(`{"cmd":"SUPER_CHAT_MESSAGE","data":{"id":%d,"uid":42,"message":%q,"price":30,"user_info":{"uname":"alice"}}}`, id, text)
	}
	for id := 1; id <= 12; id++ {
		appendEvent(1, message(id, "old"))
	}
	var chat ChatCursor
	var voice VoiceCursor
	if err := chat.Begin(history, 1); err != nil {
		t.Fatal(err)
	}
	if events, err := voice.Read(history, 1); err != nil || len(events) != 0 {
		t.Fatalf("speech replayed old messages: %v %v", events, err)
	}
	cfg := store.DefaultConfig()
	cfg.Blocklist.Global = []string{"blocked"}
	filter := NewChatFilter(&cfg)
	appendEvent(1, message(13, "fresh"))
	appendEvent(1, message(14, "blocked"))
	events, _, err := chat.Read(t.Context(), history, 1, filter, true)
	if err != nil || len(events) != 11 || events[0].Sequence != 3 || events[10].Text != "fresh" {
		t.Fatalf("incorrect initial boundary or hidden message leaked: %v %v", events, err)
	}
	if events, err := voice.Read(history, 1); err != nil || len(events) != 2 || events[0].Sequence != 14 {
		t.Fatalf("speech dropped new messages: %v %v", events, err)
	}
	appendEvent(1, `{"cmd":"SUPER_CHAT_MESSAGE_DELETE","data":{"ids":[13]}}`)
	events, reset, err := chat.Read(t.Context(), history, 1, filter, false)
	if err != nil || !reset || len(events) != 12 || !events[10].Deleted || events[10].Text != "" {
		t.Fatalf("recall did not replace old text: %v %v", events, err)
	}
	if events, reset, err := chat.Read(t.Context(), history, 1, filter, false); err != nil || reset || len(events) != 0 {
		t.Fatalf("recall replayed: %v %v", events, err)
	}
	appendEvent(2, message(1, "other"))
	if events, err := voice.Read(history, 2); err != nil || len(events) != 0 {
		t.Fatalf("speech crossed room boundary: %v %v", events, err)
	}
	appendEvent(2, message(2, "next"))
	if events, err := voice.Read(history, 2); err != nil || len(events) != 1 || events[0].Text != "next" {
		t.Fatalf("speech reused the old room's high-water mark: %v %v", events, err)
	}
}
