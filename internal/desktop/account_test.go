//go:build nativegui && cgo

package desktop

import (
	"bytes"
	"fmt"
	"image/png"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/store"

	"google.golang.org/protobuf/proto"
)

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
	run := func(r *wire.Request, wantErr bool) *wire.Reply {
		t.Helper()
		seq++
		r.Id = seq
		out := &wire.Reply{State: &wire.State{}}
		err := b.roomCommand(t.Context(), r, out)
		if (err != nil) != wantErr {
			t.Fatalf("command %T, expected failure %v, got %v", r.Command, wantErr, err)
		}
		data, err := proto.Marshal(out)
		if err != nil || bytes.Contains(data, []byte(secret)) || bytes.Contains(data, []byte("test-login-key")) {
			t.Fatal("invalid login projection or leaked credentials")
		}
		return out
	}
	confirm := func(id uint64) *wire.Reply {
		t.Helper()
		return run(&wire.Request{Command: &wire.Request_ConfirmLogin{ConfirmLogin: id}}, true)
	}
	begin := func() uint64 {
		t.Helper()
		qr := run(&wire.Request{Command: &wire.Request_Login{Login: &wire.Unit{}}}, false).GetLogin()
		if _, err := png.DecodeConfig(bytes.NewReader(qr.GetQrPng())); err != nil || qr.Id != seq {
			t.Fatal("login did not issue a scannable operation")
		}
		poll := run(&wire.Request{Command: &wire.Request_PollLogin{PollLogin: qr.Id}}, false).GetLogin()
		if poll.GetPendingName() == "" || poll.Id != qr.Id {
			t.Fatal("scan did not enter explicit confirmation state")
		}
		return qr.Id
	}
	expired := begin()
	b.login.expires = time.Time{}
	confirm(expired)
	replaced := begin()
	current := begin()
	run(&wire.Request{Command: &wire.Request_CancelLogin{CancelLogin: replaced}}, true)
	confirm(replaced)
	if b.verified != nil || b.generation != 1 || len(storage.Accounts()) != 0 || storage.Config().ActiveUID != "" {
		t.Fatal("scan or stale confirmation committed credentials")
	}
	out := confirm(current)
	if identity := out.State.Identity; b.generation != 2 || identity.GetActiveUid() != "42" || !identity.GetVerified() || !out.State.RoomCleared || out.Result != nil || storage.Config().ActiveUID != "42" {
		t.Fatal("room lookup failure lost the explicitly confirmed identity")
	}
	confirm(current)
}
