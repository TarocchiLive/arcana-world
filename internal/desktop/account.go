//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"strings"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/presentation"

	"github.com/skip2/go-qrcode"
)

func (b *backend) identity() *wire.Identity {
	cfg := b.store.Config()
	identity := &wire.Identity{
		ActiveUid: cfg.ActiveUID,
		Verified:  b.verified != nil && b.verified.UID == cfg.ActiveUID,
		Accounts:  make([]*wire.Account, len(cfg.Accounts)),
	}
	for i, account := range cfg.Accounts {
		if identity.Verified && account.UID == cfg.ActiveUID {
			account.Name = b.verified.Name
		}
		identity.Accounts[i] = &wire.Account{Uid: account.UID, Name: presentation.PlainText(journal.Redact(account.Name), 128)}
	}
	return identity
}

type loginOperation struct {
	id      uint64
	key     string
	link    string
	pending *domain.Account
	expires time.Time
}

func loginImage(link string) ([]byte, error) {
	data, err := qrcode.Encode(link, qrcode.Low, -8)
	if err != nil {
		return nil, errors.New(i18n.T(i18n.BiliLoginQrIncomplete))
	}
	return data, nil
}

func loginResult(login *wire.Login) *wire.Reply_Login { return &wire.Reply_Login{Login: login} }

func (b *backend) beginLogin(ctx context.Context, id uint64, out *wire.Reply) error {
	b.login = loginOperation{}
	qr, err := b.client.GenerateQR(ctx)
	if err != nil {
		return err
	}
	image, err := loginImage(qr.URL)
	if err != nil {
		return err
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	// 登录链接仅在用户主动复制时返回，随二维码过期或扫码完成而清除。
	b.login = loginOperation{id: id, key: qr.Key, link: qr.URL, expires: time.Now().Add(3 * time.Minute)}
	out.Result = loginResult(&wire.Login{Id: id, Step: &wire.Login_QrPng{QrPng: image}})
	out.Notice = i18n.T(i18n.TUIStatusScanQR)
	return nil
}

func (b *backend) pendingLogin(out *wire.Reply) {
	account := b.login.pending
	name := account.UID
	if account.Name != "" {
		name = presentation.PlainText(journal.Redact(account.Name), 128) + " / " + account.UID
	}
	out.Result = loginResult(&wire.Login{Id: b.login.id, Step: &wire.Login_PendingName{PendingName: name}})
}

func (b *backend) continueLogin(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	var id uint64
	switch c := req.Command.(type) {
	case *wire.Request_PollLogin:
		id = c.PollLogin
	case *wire.Request_LoginLink:
		id = c.LoginLink
	case *wire.Request_ConfirmLogin:
		id = c.ConfirmLogin
	case *wire.Request_CancelLogin:
		if b.login.id != 0 && c.CancelLogin != b.login.id {
			return errors.New(i18n.T(i18n.TUILogQRExpired))
		}
		b.login = loginOperation{}
		out.Notice = i18n.T(i18n.TUIStatusOperationCanceled)
		return nil
	}
	if id == 0 || id != b.login.id {
		return errors.New(i18n.T(i18n.TUILogQRExpired))
	}
	if time.Now().After(b.login.expires) {
		b.login = loginOperation{}
		return errors.New(i18n.T(i18n.TUILogQRExpired))
	}
	if commandIs[*wire.Request_LoginLink](req) {
		if b.login.link == "" {
			return errors.New(i18n.T(i18n.TUILogQRExpired))
		}
		out.Result = loginResult(&wire.Login{Id: id, Step: &wire.Login_Link{Link: b.login.link}})
		return nil
	}
	polling := commandIs[*wire.Request_PollLogin](req)
	if b.login.pending != nil {
		if polling {
			b.pendingLogin(out)
			return nil
		}
		err := b.changeAccount(ctx, req, out)
		if err != nil && b.login.pending != nil {
			if ctx.Err() != nil || time.Now().After(b.login.expires) {
				b.login = loginOperation{}
			} else {
				b.pendingLogin(out)
			}
		}
		return err
	}
	if !polling {
		return errors.New(i18n.T(i18n.TUILogLoginCredentialsMissing))
	}
	poll, err := app.PollLogin(ctx, b.client, b.login.key)
	if err != nil {
		b.login = loginOperation{}
		return err
	}
	if poll.Account == nil {
		out.Result = loginResult(&wire.Login{Id: id, Step: &wire.Login_Scanned{Scanned: poll.Scanned}})
		return nil
	}
	b.login = loginOperation{}
	if err := b.session.IdentifyLogin(ctx, b.client, poll.Account); err != nil {
		return err
	}
	b.login = loginOperation{id: id, pending: poll.Account, expires: time.Now().Add(3 * time.Minute)}
	b.pendingLogin(out)
	return nil
}

func (b *backend) changeAccount(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	previous := b.store.Config().ActiveUID
	var result app.AccountOutcome
	var err error
	switch c := req.Command.(type) {
	case *wire.Request_DeleteAccount:
		result, err = b.session.Delete(ctx, b.client, c.DeleteAccount)
	case *wire.Request_ConfirmLogin:
		result, err = b.session.Switch(ctx, b.client, "", b.login.pending)
	case *wire.Request_SwitchAccount:
		result, err = b.session.Switch(ctx, b.client, c.SwitchAccount, nil)
	}
	// 返回时再投影身份，包含验证结果和失败时仍然有效的旧账号。
	defer func() { out.State.Identity = b.identity() }()
	if err != nil {
		if room := result.PreviousRoom(b.room); room != nil {
			b.adoptRoom(room)
			out.State.Room = b.roomSnapshot()
		}
		return err
	}
	removed := commandIs[*wire.Request_DeleteAccount](req)
	if removed {
		out.Notice = i18n.T(i18n.TUILogAccountRemoved)
		if result.Client == nil {
			return nil
		}
	} else {
		out.Notice = i18n.T(i18n.TUILogAccountSwitched) + result.Account.Name + " / " + result.Account.UID
	}
	b.session.Release(b.client)
	b.client = result.Client
	if previous != result.Account.UID {
		b.generation++
		b.invalidateRoom()
		b.room, b.claim = nil, liveUnclaimed
		if previous != "" {
			// 账号已提交。先隔离旧房间，再等待新房间的网络请求。
			if b.listener != nil {
				b.listener.Configure(nil, b.store.Config().Proxy, false)
			}
			b.chat.halt()
			if err := b.feed.Close(); err != nil {
				out.Notice = strings.TrimSpace(out.Notice + " " + err.Error())
			}
		}
	}
	b.login = loginOperation{}
	if removed {
		out.State.RoomCleared = true
		return nil
	}
	b.verified = &result.Account
	return b.fetchRoom(ctx, out)
}
