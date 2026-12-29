package app

import (
	"context"
	"errors"
	"net/url"

	"arcana-world/internal/bili"
	"arcana-world/internal/config"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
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

func ConfirmClearData(text string) error {
	if text != "arcanaworldclear" {
		return errors.New(i18n.T(i18n.TUISettingsClearDataMismatch))
	}
	return nil
}

// SaveSettings 仅在有效代理变化时替换客户端。新客户端只继承界面已经验证的身份。
func (m *Session) SaveSettings(ctx context.Context, account *domain.Account, cfg config.Config) (*bili.Client, error) {
	if err := m.Lock(ctx); err != nil {
		return nil, err
	}
	defer m.Unlock()
	current := m.store.Config()
	if cfg.ActiveUID != current.ActiveUID || account != nil && account.UID != current.ActiveUID {
		return nil, errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	if cfg.Proxy == current.Proxy || m.store.Overrides().Proxy != nil {
		return nil, m.store.SaveConfig(cfg)
	}
	return m.rebuildClientAndSave(account, cfg.Proxy, func() error { return m.store.SaveConfig(cfg) })
}

// ResetSettings 仍使用本次启动指定的代理；持久化时保留账号、OBS 和整理过的内容。
func (m *Session) ResetSettings(ctx context.Context, account *domain.Account) (*bili.Client, error) {
	if err := m.Lock(ctx); err != nil {
		return nil, err
	}
	defer m.Unlock()
	if account != nil && account.UID != m.store.Config().ActiveUID {
		return nil, errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	proxy := store.DefaultConfig().Proxy
	if override := m.store.Overrides().Proxy; override != nil {
		proxy = *override
	}
	return m.rebuildClientAndSave(account, proxy, func() error {
		_, err := m.store.ResetSettings()
		return err
	})
}

// 持有会话锁。先验证新客户端，持久化成功后再把所有权交给会话。
func (m *Session) rebuildClientAndSave(account *domain.Account, proxy string, save func() error) (*bili.Client, error) {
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
