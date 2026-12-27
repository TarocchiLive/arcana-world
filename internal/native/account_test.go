//go:build nativegui && cgo

package native

import (
	"bytes"
	"fmt"
	"image/png"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/native/wire"
	"arcana-world/internal/store"

	"google.golang.org/protobuf/proto"
)

func TestSavedAccountRequiresVerificationBeforeUse(t *testing.T) {
	dir := t.TempDir()
	opts := store.Options{CredentialBackend: "memory"}
	s, err := store.Open(dir, opts)
	if err != nil {
		t.Fatal(err)
	}
	account := domain.Account{UID: "42", Name: "saved", Cookies: map[string]string{"DedeUserID": "42", "SESSDATA": "session"}}
	if err := s.Save(account); err != nil {
		t.Fatal(err)
	}
	cfg := s.Config()
	cfg.ActiveUID, cfg.Proxy = account.UID, "direct"
	if err := s.SaveConfig(cfg); err != nil {
		t.Fatal(err)
	}
	// 重新打开内存后端，只剩索引；重新验证时平台返回新昵称，但房间查询失败。
	s, err = store.Open(dir, opts)
	if err != nil {
		t.Fatal(err)
	}
	api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/x/web-interface/nav" {
			fmt.Fprint(w, `{"code":0,"data":{"isLogin":true,"mid":42,"uname":"verified"}}`)
			return
		}
		http.Error(w, "offline", http.StatusServiceUnavailable)
	}))
	defer api.Close()
	b, err := newBackend(t.Context(), s, app.DesktopOptions{})
	if err != nil {
		t.Fatal(err)
	}
	defer b.session.Release(b.client)
	defer b.obs.Close()
	b.client.APIBase, b.client.LiveBase = api.URL, api.URL
	out := &wire.Reply{}
	if err := b.queryRoom(t.Context(), true, out); err == nil || out.Identity.GetActiveUid() != "42" || out.Identity.Verified {
		t.Fatal("missing credentials presented as a signed-in account or lost the selection")
	}
	if err := s.Save(account); err != nil {
		t.Fatal(err)
	}
	out = &wire.Reply{}
	if err := b.queryRoom(t.Context(), false, out); err == nil || !out.Identity.GetVerified() || out.Room != nil || out.Identity.Accounts[0].Name != "verified" || s.Accounts()[0].Name != "saved" {
		t.Fatal("room failure lost verified identity or rewrote the saved account")
	}
}

// 关闭接收仍允许发送到本人房间，但切换前排队的旧目标不能触达平台。
func TestSendWithoutListenerRequiresCurrentRoom(t *testing.T) {
	s, err := store.Open(t.TempDir(), store.Options{CredentialBackend: "memory"})
	if err != nil {
		t.Fatal(err)
	}
	a := domain.Account{UID: "42", Cookies: map[string]string{"DedeUserID": "42", "SESSDATA": "session", "bili_jct": "csrf"}}
	if err := s.Save(a); err != nil {
		t.Fatal(err)
	}
	cfg := s.Config()
	cfg.ActiveUID, cfg.Proxy, cfg.DanmakuDisabled = a.UID, "direct", true
	if err := s.SaveConfig(cfg); err != nil {
		t.Fatal(err)
	}
	var sent atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		sent.Add(1)
		uid, err := r.Cookie("DedeUserID")
		if err != nil || uid.Value != a.UID || r.URL.Path != "/msg/send" || r.PostFormValue("roomid") != "123" || r.PostFormValue("msg") != "hello" {
			t.Error("message reached the wrong account or room")
		}
		fmt.Fprint(w, `{"code":0,"data":{}}`)
	}))
	defer server.Close()
	b, err := newBackend(t.Context(), s, app.DesktopOptions{})
	if err != nil {
		t.Fatal(err)
	}
	defer b.session.Release(b.client)
	defer b.obs.Close()
	b.client.LiveBase = server.URL
	b.client.SetAccount(a)
	b.verified, b.room = &a, &domain.Room{ID: 123}
	req := &wire.Request{Id: 1, Action: wire.Action_SEND_CHAT, Generation: b.generation, RoomId: 123, Text: "hello"}
	if out := b.handle(t.Context(), req); out.Error != "" || out.Notice == "" || sent.Load() != 1 {
		t.Fatalf("could not send with receiving off: %s", out.Error)
	}
	b.room = &domain.Room{ID: 456}
	if out := b.handle(t.Context(), req); out.Error == "" || sent.Load() != 1 {
		t.Fatal("stale room request reached the platform")
	}
}

func TestLoginCannotCommitExpiredOrReplacedOperation(t *testing.T) {
	storage, err := store.Open(t.TempDir(), store.Options{CredentialBackend: "memory"})
	if err != nil {
		t.Fatal(err)
	}
	const secret = "test-login-private-session"
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/x/passport-login/web/qrcode/generate":
			fmt.Fprint(w, `{"code":0,"data":{"qrcode_key":"test-login-key","url":"https://passport.bilibili.com/login?key=test-login-key"}}`)
		case "/x/passport-login/web/qrcode/poll":
			http.SetCookie(w, &http.Cookie{Name: "SESSDATA", Value: secret})
			http.SetCookie(w, &http.Cookie{Name: "bili_jct", Value: "test-login-csrf"})
			http.SetCookie(w, &http.Cookie{Name: "DedeUserID", Value: "42"})
			fmt.Fprint(w, `{"code":0,"data":{"code":0}}`)
		case "/x/web-interface/nav":
			fmt.Fprint(w, `{"code":0,"data":{"isLogin":true,"mid":42,"uname":"Alice"}}`)
		case "/xlive/app-blink/v1/index/GetRoomPreLiveStatus":
			// 已提交新身份，但第一次读取房间失败，不能退回原身份或再次提交登录。
			fmt.Fprint(w, `{"code":-1}`)
		default:
			t.Errorf("unexpected login request: %s", r.URL.Path)
			http.NotFound(w, r)
		}
	}))
	defer server.Close()
	client, err := bili.New("direct", storage.DeviceID())
	if err != nil {
		t.Fatal(err)
	}
	client.PassportBase, client.APIBase, client.LiveBase = server.URL, server.URL, server.URL
	b := &backend{store: storage, client: client, session: app.New(storage, nil, client), generation: 1}
	defer func() { b.session.Release(b.client) }()

	var seq uint64
	run := func(action wire.Action, op uint64, wantErr bool) *wire.Reply {
		t.Helper()
		seq++
		out := &wire.Reply{}
		err := b.roomCommand(t.Context(), &wire.Request{Id: seq, Action: action, OperationId: op}, out)
		if (err != nil) != wantErr {
			t.Fatalf("action %v, expected failure %v, got %v", action, wantErr, err)
		}
		data, err := proto.Marshal(out)
		if err != nil || bytes.Contains(data, []byte(secret)) || bytes.Contains(data, []byte("test-login-key")) {
			t.Fatal("invalid login projection or leaked credentials")
		}
		return out
	}
	begin := func() uint64 {
		t.Helper()
		qr := run(wire.Action_LOGIN, 0, false)
		if _, err := png.DecodeConfig(bytes.NewReader(qr.GetLogin().GetQrPng())); err != nil || qr.OperationId != seq {
			t.Fatal("login did not issue a scannable operation")
		}
		poll := run(wire.Action_POLL_LOGIN, qr.OperationId, false)
		if poll.GetLogin().GetPendingName() == "" || poll.GetLogin().GetPolling() || len(poll.GetLogin().GetQrPng()) != 0 {
			t.Fatal("scan did not enter explicit confirmation state")
		}
		return qr.OperationId
	}
	expired := begin()
	b.login.expires = time.Time{}
	run(wire.Action_CONFIRM_LOGIN, expired, true)
	replaced := begin()
	current := begin()
	run(wire.Action_CANCEL_LOGIN, replaced, true)
	run(wire.Action_CONFIRM_LOGIN, replaced, true)
	if b.verified != nil || b.generation != 1 || len(storage.Accounts()) != 0 || storage.Config().ActiveUID != "" {
		t.Fatal("scan or stale confirmation committed credentials")
	}
	out := run(wire.Action_CONFIRM_LOGIN, current, true)
	if b.generation != 2 || out.GetIdentity().GetActiveUid() != "42" || !out.GetIdentity().GetVerified() || !out.RoomCleared || out.Login != nil || storage.Config().ActiveUID != "42" {
		t.Fatal("room lookup failure lost the explicitly confirmed identity")
	}
	run(wire.Action_CONFIRM_LOGIN, current, true)
}
