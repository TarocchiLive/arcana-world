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
