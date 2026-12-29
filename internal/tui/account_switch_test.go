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
	"arcana-world/internal/journal"
	"arcana-world/internal/store"
	tea "charm.land/bubbletea/v2"
)

type switchSecrets struct {
	lifecycleSecrets
	reject bool
}

func (s *switchSecrets) Set(key, value string) error {
	if s.reject && key == "account:7" {
		return fmt.Errorf("credential store rejected target")
	}
	return s.lifecycleSecrets.Set(key, value)
}

func switchModel(t *testing.T, failure string) (*Model, domain.Account, *atomic.Int32, *switchSecrets) {
	t.Helper()
	secrets := &switchSecrets{lifecycleSecrets: lifecycleSecrets{}}
	dir := t.TempDir()
	disk, err := journal.Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = disk.Close() })
	storage, err := store.OpenWithBackend(dir, secrets)
	if err != nil {
		t.Fatal(err)
	}
	m, err := New(context.Background(), storage, disk)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = m.Close() })
	old := exitAccount()
	persistExitAccount(t, m, old)
	m.account = &old
	m.client.SetAccount(old)
	cfg := m.store.Config()
	// 切换账号的测试仅在需要时显式连接模拟 OBS。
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
	m.client.LiveBase = exitLiveServer(t, true, failure, &requests, &stops)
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
	return m, target, &stops, secrets
}

func TestRestoreAccountKeepsSavedIdentityReadOnly(t *testing.T) {
	m := lifecycleModel(t, t.Context())
	saved := exitAccount()
	persistExitAccount(t, m, saved)
	cfg := m.store.Config()
	cfg.DanmakuDisabled, cfg.ExitLiveStopDisabled = true, true
	if err := m.store.SaveConfig(cfg); err != nil {
		t.Fatal(err)
	}
	m.config = cfg
	api := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/x/web-interface/nav" {
			t.Errorf("unexpected request %s", r.URL.Path)
		}
		fmt.Fprint(w, `{"code":0,"data":{"isLogin":true,"mid":42,"uname":"renamed"}}`)
	}))
	defer api.Close()
	m.client.APIBase = api.URL
	m.Update(m.loadAccount(saved.UID)())
	if m.account == nil || m.account.UID != saved.UID || m.account.Name != "renamed" {
		t.Fatal("saved identity was not restored with the verified display name")
	}
	stored, err := m.store.Load(saved.UID)
	if err != nil || stored.Name != saved.Name || stored.Cookies["SESSDATA"] != saved.Cookies["SESSDATA"] {
		t.Fatal("restoration changed the saved account")
	}
}

func TestAccountSwitchConfirmationCoversSavedAndQRAccounts(t *testing.T) {
	m, target, stops, _ := switchModel(t, "")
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

func TestAccountSwitchFailureRetainsFreshOldRoomAndIdentity(t *testing.T) {
	m, target, stops, _ := switchModel(t, "/room/v1/Room/stopLive")
	m.perform("account:" + target.UID)
	m.selected = 1
	result := m.modalKey(tea.KeyPressMsg{Code: tea.KeyEnter})().(taskMessage)
	if result.taskError() == nil {
		t.Fatal("failed remote stop accepted")
	}
	m.busy = false
	result.apply(m)
	if m.store.Config().ActiveUID != "42" || m.account.UID != "42" {
		t.Fatal("failed cleanup committed target identity")
	}
	if m.room == nil || !m.room.Live || m.room.ID != 202 || stops.Load() != 0 {
		t.Fatal("failure lost fresh old-account room state")
	}
}

func TestQueuedAccountSwitchCannotCommitAfterQuit(t *testing.T) {
	m, target, stops, _ := switchModel(t, "")
	m.perform("account:" + target.UID)
	m.selected = 1
	queued := m.modalKey(tea.KeyPressMsg{Code: tea.KeyEnter})
	m.Update(tea.KeyPressMsg{Code: 'c', Mod: tea.ModCtrl})
	m.Update(tea.KeyPressMsg{Code: tea.KeyRight})
	m.Update(tea.KeyPressMsg{Code: tea.KeyEnter})
	result := queued().(taskMessage)
	if result.taskError() == nil || m.store.Config().ActiveUID != "42" || stops.Load() != 0 {
		t.Fatal("queued account switch escaped quit barrier")
	}
}

func TestAccountSwitchSaveFailureKeepsConfirmedStopVisible(t *testing.T) {
	m, target, stops, secrets := switchModel(t, "")
	secrets.reject = true
	m.perform("account:" + target.UID)
	m.selected = 1
	result := m.modalKey(tea.KeyPressMsg{Code: tea.KeyEnter})().(taskMessage)
	if result.taskError() == nil {
		t.Fatal("credential failure accepted")
	}
	m.busy = false
	result.apply(m)
	if m.account.UID != "42" || m.store.Config().ActiveUID != "42" {
		t.Fatal("failed save changed active identity")
	}
	if stops.Load() != 1 || m.room == nil || m.room.Live || m.room.ID != 202 {
		t.Fatal("confirmed old-account stop was lost after local save failure")
	}
}
