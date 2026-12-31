//go:build nativegui && cgo

package desktop

import (
	"context"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/store"
)

// 只查看外部直播不能误停；平台已受理开播时，无论回执是否完整都须执行退出清理。
func TestNativeExitFollowsConfirmedStart(t *testing.T) {
	for _, test := range []struct {
		name             string
		start, cancelled bool
		stops            int32
	}{
		{name: "external"},
		{name: "confirmed", start: true, stops: 1},
		{name: "cancelled after acceptance", start: true, cancelled: true, stops: 1},
	} {
		t.Run(test.name, func(t *testing.T) {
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
			ctx, cancel := context.WithCancel(t.Context())
			defer cancel()
			var live, starts, stops atomic.Int32
			if !test.start {
				live.Store(1)
			}
			api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				data := "{}"
				switch r.URL.Path {
				case "/room/v1/Room/startLive":
					starts.Add(1)
					live.Store(1)
					if test.cancelled {
						// 读完请求体后，服务端才能察觉客户端已断开。
						io.Copy(io.Discard, r.Body)
						cancel()
						<-r.Context().Done()
						return
					}
				case "/room/v1/Room/stopLive":
					stops.Add(1)
					live.Store(0)
				case "/xlive/app-blink/v1/index/GetRoomPreLiveStatus", "/xlive/app-blink/v1/room/AnnounceInfo":
				case "/xlive/app-blink/v1/preLive/PreLive":
					data = `{"cover":{"auditStatus":1}}`
				case "/xlive/app-blink/v1/room/GetInfo":
					data = fmt.Sprintf(`{"room_id":123,"live_status":%d}`, live.Load())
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
			b.room = &domain.Room{ID: 123, AreaID: 9, Live: !test.start}
			req := &wire.Request{Id: 1, Generation: b.generation - 1, RoomId: 123, Command: &wire.Request_StopLive{StopLive: &wire.Unit{}}}
			if out := b.handle(t.Context(), req); out.Error == "" || stops.Load() != 0 {
				t.Fatal("stale command reached the active room")
			}
			if test.start {
				req = &wire.Request{Id: 2, Generation: b.generation, RoomId: 123, Command: &wire.Request_StartLive{StartLive: &wire.Unit{}}}
				out := b.handle(ctx, req)
				if out.Error == "" || !out.State.ExitControlsLive || starts.Load() != 1 {
					t.Fatal("platform start was lost after the command failed")
				}
				if room := out.State.Room; !test.cancelled && (!room.GetLive() || room.GetStreamAvailable()) {
					t.Fatal("confirmed start was not reported without stream information")
				}
			}
			if err := b.close(log); err != nil {
				t.Fatal(err)
			}
			if stops.Load() != test.stops {
				t.Fatalf("starts=%d stops=%d", starts.Load(), stops.Load())
			}
		})
	}
}
