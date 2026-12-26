package app

import (
	"context"
	"errors"

	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
)

// RestoreAccount 仅为当前客户端恢复已提交的身份，不保存配置、不切换账号或停止直播。
func (m *Session) RestoreAccount(ctx context.Context, client *bili.Client, uid string) (*domain.Account, error) {
	if err := m.Lock(ctx); err != nil {
		return nil, err
	}
	defer m.Unlock()
	account, err := m.store.Load(uid)
	if err != nil {
		return nil, err
	}
	if account.Cookies["DedeUserID"] != uid {
		return nil, errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	client.SetAccount(account)
	info, err := client.Validate(ctx)
	if err != nil {
		client.SetAccount(domain.Account{})
		return nil, err
	}
	account.Name = info.Name
	return &account, nil
}

// IdentifyLogin 使用独立客户端确认扫码者身份，用户确认前不改变已登录账号。
func (m *Session) IdentifyLogin(ctx context.Context, source *bili.Client, account *domain.Account) error {
	secrets := make([]string, 0, len(account.Cookies))
	for name, value := range account.Cookies {
		if name != "DedeUserID" {
			secrets = append(secrets, value)
		}
	}
	journal.AddSecrets(secrets...)
	client, err := m.client(source, account, m.store.Config().Proxy)
	if err != nil {
		return err
	}
	defer client.HTTP.CloseIdleConnections()
	info, err := client.Validate(ctx)
	if err != nil {
		return err
	}
	account.Name = info.Name
	return nil
}
