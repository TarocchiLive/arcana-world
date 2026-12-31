package danmaku

import (
	"encoding/json"
	"fmt"
	"testing"
)

func openHistory(t *testing.T, dir string) *History {
	t.Helper()
	h, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := h.Close(); err != nil {
			t.Error(err)
		}
	})
	return h
}
func appendEvent(t *testing.T, h *History, room int64, raw string, want bool) {
	t.Helper()
	got, err := h.Append(room, json.RawMessage(raw))
	if err != nil || got != want {
		t.Fatalf("Append inserted=%v err=%v, want %v", got, err, want)
	}
}
func page(t *testing.T, h *History, room int64, before uint64, limit int) []Event {
	t.Helper()
	events, err := h.PageAfter(room, before, 0, limit)
	if err != nil {
		t.Fatal(err)
	}
	return events
}
func chat(id string) string {
	return fmt.Sprintf(`{"cmd":"DANMU_MSG:4:0:2:2:2:0","info":[[0,1,25,0,1700000000000,1700000000,0,0,0,0,0,0,0,0,0,{"extra":"{\"id_str\":\"%s\"}"}],"hello",[42,"alice"]]}`, id)
}

func TestReplayAcrossReopenAndRoomIsolation(t *testing.T) {
	dir := t.TempDir()
	h := openHistory(t, dir)
	appendEvent(t, h, 1, chat("server-id"), true)
	if err := h.Close(); err != nil {
		t.Fatal(err)
	}
	h = openHistory(t, dir)
	appendEvent(t, h, 1, chat("server-id"), false)
	appendEvent(t, h, 2, chat("server-id"), true)
	for _, room := range []int64{1, 2} {
		events := page(t, h, room, 0, 10)
		if len(events) != 1 || events[0].Text != "hello" || events[0].User != "alice" || events[0].RoomID != room {
			t.Fatalf("room %d: %+v", room, events)
		}
	}
	rooms, err := h.Rooms()
	if err != nil || len(rooms) != 2 || rooms[0] != 1 || rooms[1] != 2 {
		t.Fatalf("rooms=%v err=%v", rooms, err)
	}
}
