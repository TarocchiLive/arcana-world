//go:build nativegui && cgo

package native

import (
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	"arcana-world/internal/journal"
	"arcana-world/internal/native/wire"
	"arcana-world/internal/store"
)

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
			if err := b.close(log, false); err != nil {
				t.Fatal(err)
			}
			if stops.Load() != starts.Load() {
				t.Fatalf("starts=%d stops=%d", starts.Load(), stops.Load())
			}
		})
	}
}
