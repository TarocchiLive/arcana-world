package app

import (
	"context"
	"errors"
	"fmt"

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
	if uid == "" || m.store.Config().ActiveUID != uid {
		return nil, errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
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

// LoginProgress.Account 仅是待确认的身份，不修改当前客户端或已保存的凭据。
type LoginProgress struct {
	Scanned bool
	Account *domain.Account
}

// PollLogin 在凭据交给界面前统一登记脱敏值，不用登录中的凭据访问当前房间。
func PollLogin(ctx context.Context, client *bili.Client, key string) (LoginProgress, error) {
	poll, err := client.PollQR(ctx, key)
	if err != nil {
		return LoginProgress{}, err
	}
	switch poll.Code {
	case 86101, 86090:
		return LoginProgress{Scanned: poll.Code == 86090}, nil
	case 86038:
		return LoginProgress{}, errors.New(i18n.T(i18n.TUILogQRExpired))
	case 0:
		secrets := make([]string, 0, len(poll.Account.Cookies))
		for name, value := range poll.Account.Cookies {
			if name != "DedeUserID" {
				secrets = append(secrets, value)
			}
		}
		journal.AddSecrets(secrets...)
		return LoginProgress{Scanned: true, Account: poll.Account}, nil
	default:
		return LoginProgress{}, fmt.Errorf(i18n.T(i18n.TUILogLoginStatusUnexpected), poll.Code)
	}
}

// IdentifyLogin 使用独立客户端确认扫码者身份，用户确认前不改变已登录账号。
func (m *Session) IdentifyLogin(ctx context.Context, source *bili.Client, account *domain.Account) error {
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
