//go:build nativegui && cgo

package desktop

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/store"
)

// 关联的旧事件不能越过一次弹幕页访问；新分片也不能提前授权未送出的发言人。
func TestChatVisitEndsMidBatch(t *testing.T) {
	cfg := store.DefaultConfig()
	cfg.DanmakuLimit = 200
	view := &chatSubscription{}
	view.id.Store(8)
	c := &chatStream{generation: 3, room: 42, filter: app.NewChatFilter(&cfg), view: view}
	events := make([]danmaku.Event, cfg.DanmakuLimit)
	for i := range events {
		events[i] = danmaku.Event{Sequence: uint64(i + 1), Kind: "chat", UID: "123", RoomID: 42, Text: fmt.Sprint(i), Time: time.Now()}
	}
	var delivered int
	c.publish(t.Context(), 8, events, true, true, "", func(reply *wire.Reply) bool {
		if reply.OperationId != 8 || reply.Generation != 3 || !reply.Chat.Reset_ || delivered != 0 {
			t.Fatal("sent a frame outside its visit")
		}
		for _, m := range reply.Chat.Messages {
			delivered++
			if m.Sequence != uint64(delivered) || m.Text != fmt.Sprint(delivered-1) {
				t.Fatal("messages were reordered or overwritten within a frame")
			}
		}
		if _, ok := c.speaker(1, 123); !ok {
			t.Fatal("the current speaker was not available")
		}
		if _, ok := c.speaker(uint64(delivered+1), 123); ok {
			t.Fatal("an unsent speaker was authorized")
		}
		view.id.Store(9)
		return true
	})
	if delivered == 0 || delivered == len(events) {
		t.Fatal("the entire visit was dropped or sent as one unbounded frame")
	}
	if _, ok := c.speaker(1, 123); ok {
		t.Fatal("a previous visit authorized a speaker")
	}
	var status *wire.Reply
	c.publish(t.Context(), 8, events, false, false, "", func(r *wire.Reply) bool { status = r; return true })
	if status.GetChat().GetRoomId() != 42 || status.Chat.Connected || len(status.Chat.Messages) != 0 {
		t.Fatal("disconnect lost or old messages forwarded after leaving chat")
	}
}

// 只查看外部直播不能误停；已在平台开播但未拿到推流地址时仍须执行退出清理。
func TestNativeExitFollowsConfirmedStart(t *testing.T) {
	for _, start := range []bool{false, true} {
		t.Run(fmt.Sprintf("start=%t", start), func(t *testing.T) {
			dir := t.TempDir()
			log, err := journal.Open(dir)
			if err != nil {
				t.Fatal(err)
			}
			defer log.Close()
			s, err := store.Open(dir, store.Options{CredentialBackend: "memory"})
			if err != nil {
				t.Fatal(err)
			}
			a := domain.Account{UID: "42", Name: "Alice", Cookies: map[string]string{"DedeUserID": "42", "SESSDATA": "session", "bili_jct": "csrf", "bili_ticket": "ticket", "bili_ticket_expires": "4102444800", "buvid3": "v3", "buvid4": "v4"}}
			if err = s.Save(a); err != nil {
				t.Fatal(err)
			}
			cfg := s.Config()
			cfg.ActiveUID = a.UID
			cfg.Proxy = "direct"
			cfg.OBSAutoConnect = false
			cfg.OBSAutoStream = false
			cfg.DanmakuDisabled = true
			if err = s.SaveConfig(cfg); err != nil {
				t.Fatal(err)
			}
			var starts, stops atomic.Int32
			api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				data := "{}"
				switch r.URL.Path {
				case "/room/v1/Room/startLive":
					starts.Add(1)
				case "/room/v1/Room/stopLive":
					stops.Add(1)
				case "/xlive/app-blink/v1/index/GetRoomPreLiveStatus", "/xlive/app-blink/v1/room/AnnounceInfo":
				case "/xlive/app-blink/v1/preLive/PreLive":
					data = `{"cover":{"auditStatus":1}}`
				case "/xlive/app-blink/v1/room/GetInfo":
					data = `{"room_id":123,"live_status":1}`
				default:
					t.Errorf("unexpected request: %s", r.URL.Path)
					http.NotFound(w, r)
					return
				}
				fmt.Fprintf(w, `{"code":0,"data":%s}`, data)
			}))
			defer api.Close()
			b, err := newBackend(t.Context(), s, app.DesktopOptions{})
			if err != nil {
				t.Fatal(err)
			}
			b.client.APIBase, b.client.LiveBase = api.URL, api.URL
			b.client.SetAccount(a)
			b.verified = &a
			b.room = &domain.Room{ID: 123, AreaID: 9, Live: !start}
			req := &wire.Request{Id: 1, Generation: b.generation - 1, RoomId: 123, Action: wire.Action_STOP_LIVE}
			if out := b.handle(t.Context(), req); out.Error == "" || stops.Load() != 0 {
				t.Fatal("stale command reached the active room")
			}
			if start {
				req = &wire.Request{Id: 2, Generation: b.generation, RoomId: 123, Action: wire.Action_START_LIVE}
				out := b.handle(t.Context(), req)
				if out.Error == "" || !out.GetRoom().GetLive() || out.Room.StreamAvailable || !out.ExitControlsLive || starts.Load() != 1 {
					t.Fatal("confirmed platform start was lost after stream information failed")
				}
			}
			if err := b.close(log); err != nil {
				t.Fatal(err)
			}
			if stops.Load() != starts.Load() {
				t.Fatalf("starts=%d stops=%d", starts.Load(), stops.Load())
			}
		})
	}
}
