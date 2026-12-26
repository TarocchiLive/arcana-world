package app

import (
	"context"
	"net/url"

	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/presentation"
)

type UpdateResult struct {
	Latest string
	URL    string
	Newer  bool
}

type UpdateCheck func(ctx context.Context, proxy string) (UpdateResult, error)

type DesktopOptions struct {
	Version           string
	CheckUpdate       UpdateCheck
	WebSocketAddr     string
	OverlayExecutable string
	Overlay, TTS      *bool
}

func ValidOBSURL(value string) bool {
	u, err := url.Parse(value)
	return err == nil && (u.Scheme == "ws" || u.Scheme == "wss") && u.Hostname() != "" && u.User == nil && u.RawQuery == "" && u.Fragment == ""
}

// RebuildClientAndSave 先验证新客户端，持久化成功后再把所有权交给会话。
func (m *Session) RebuildClientAndSave(ctx context.Context, account *domain.Account, proxy string, save func() error) (*bili.Client, error) {
	if override := m.store.Overrides().Proxy; override != nil {
		proxy = *override
	}
	if err := m.Lock(ctx); err != nil {
		return nil, err
	}
	defer m.Unlock()
	client, err := bili.New(proxy, m.store.DeviceID())
	if err != nil {
		return nil, err
	}
	if account != nil {
		client.SetAccount(*account)
	}
	if err := save(); err != nil {
		client.HTTP.CloseIdleConnections()
		return nil, err
	}
	m.Track(client)
	return client, nil
}

// SaveBlocklist 基于最新快照保存，避免旧草稿覆盖无关配置。
func (m *Session) SaveBlocklist(ctx context.Context, words presentation.Blocklist) error {
	if err := m.Lock(ctx); err != nil {
		return err
	}
	defer m.Unlock()
	cfg := m.store.Config()
	cfg.Blocklist = words
	return m.store.SaveConfig(cfg)
}

// SaveOBSSetting 仅在配置写入成功后断开旧连接。
func (m *Session) SaveOBSSetting(ctx context.Context, save func() error) error {
	if err := m.Lock(ctx); err != nil {
		return err
	}
	defer m.Unlock()
	if err := save(); err != nil {
		return err
	}
	return m.obsClient.Disconnect()
}
