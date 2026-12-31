package tui

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"

	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	tea "charm.land/bubbletea/v2"
)

func TestAccountSwitchConfirmationCoversSavedAndQRAccounts(t *testing.T) {
	m := lifecycleModel(t, t.Context())
	old := exitAccount()
	persistExitAccount(t, m, old)
	m.account = &old
	m.client.SetAccount(old)
	cfg := m.store.Config()
	cfg.OBSAutoConnect, cfg.OBSAutoStream = false, false
	cfg.ExitOBSStopDisabled = true
	cfg.ExitLiveStopDisabled = true
	if err := m.store.SaveConfig(cfg); err != nil {
		t.Fatal(err)
	}
	m.config = cfg
	target := domain.Account{UID: "7", Name: "target", Cookies: map[string]string{"DedeUserID": "7", "SESSDATA": "new", "bili_jct": "new-csrf"}}
	if err := m.store.Save(target); err != nil {
		t.Fatal(err)
	}
	var requests, stops atomic.Int32
	m.client.LiveBase = exitLiveServer(t, "", &requests, &stops)
	api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/x/web-interface/nav" {
			t.Errorf("unexpected request %s", r.URL.Path)
		}
		fmt.Fprint(w, `{"code":0,"data":{"isLogin":true,"mid":7,"uname":"target"}}`)
	}))
	t.Cleanup(api.Close)
	m.client.APIBase = api.URL
	// 故意保留过期状态：切换必须查询旧账号，不能信任界面缓存。
	m.room = &domain.Room{ID: 101, Live: false}
	state := &lifecycleOBS{}
	state.active.Store(true)
	endpoint := lifecycleServer(t, state)
	if err := m.obsClient.Connect(context.Background(), endpoint, ""); err != nil {
		t.Fatal(err)
	}
	m.chatInput.SetValue("message for the old account")
	if cmd := m.perform("account:" + target.UID); cmd != nil || m.mode != "confirm" {
		t.Fatal("saved account switched without confirmation")
	}
	m.modalKey(tea.KeyPressMsg{Code: tea.KeyEnter}) // 默认取消。
	if m.store.Config().ActiveUID != "42" || stops.Load() != 0 || !state.active.Load() || state.stops.Load() != 0 {
		t.Fatal("cancel changed identity or broadcast")
	}
	if m.chatInput.Value() != "message for the old account" {
		t.Fatal("cancel lost the current account's draft")
	}
	m.mode = "qr"
	cmd := (taskResult[app.LoginProgress]{operation: pollOperation(), value: app.LoginProgress{Scanned: true, Account: &target}}).apply(m)
	if cmd != nil || m.mode != "confirm" {
		t.Fatal("QR login bypassed switch confirmation")
	}
	m.selected = 1
	cmd = m.modalKey(tea.KeyPressMsg{Code: tea.KeyEnter})
	if cmd == nil {
		t.Fatal("confirmed login did not run")
	}
	result := cmd().(taskMessage)
	if result.taskError() != nil {
		t.Fatal(result.taskError())
	}
	m.busy = false
	result.apply(m)
	if m.account.UID != "7" || m.store.Config().ActiveUID != "7" || stops.Load() != 1 || state.active.Load() || state.stops.Load() != 1 {
		t.Fatal("confirmed switch did not stop old live/OBS streams and commit new identity")
	}
	if m.chatInput.Value() != "" {
		t.Fatal("new account inherited the previous account's draft")
	}
}
