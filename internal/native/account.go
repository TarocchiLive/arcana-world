//go:build nativegui && cgo

package native

import (
	"context"
	"errors"
	"fmt"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/native/wire"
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
	out.OperationId = id
	out.Login = &wire.Login{QrPng: image, Polling: true}
	out.Notice = i18n.T(i18n.TUIStatusScanQR)
	return nil
}

func (b *backend) pendingLogin(out *wire.Reply) {
	account := b.login.pending
	name := account.UID
	if account.Name != "" {
		name = presentation.PlainText(journal.Redact(account.Name), 128) + " / " + account.UID
	}
	out.OperationId = b.login.id
	out.Login = &wire.Login{PendingName: name, Scanned: true}
}

func (b *backend) continueLogin(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	if req.Action == wire.Action_CANCEL_LOGIN && b.login.id == 0 {
		out.Notice = i18n.T(i18n.TUIStatusOperationCanceled)
		return nil
	}
	if req.OperationId == 0 || req.OperationId != b.login.id {
		return errors.New(i18n.T(i18n.TUILogQRExpired))
	}
	if req.Action == wire.Action_CANCEL_LOGIN {
		b.login = loginOperation{}
		out.Notice = i18n.T(i18n.TUIStatusOperationCanceled)
		return nil
	}
	if time.Now().After(b.login.expires) {
		b.login = loginOperation{}
		return errors.New(i18n.T(i18n.TUILogQRExpired))
	}
	if req.Action == wire.Action_LOGIN_LINK {
		if b.login.link == "" {
			return errors.New(i18n.T(i18n.TUILogQRExpired))
		}
		out.OperationId = b.login.id
		out.Login = &wire.Login{Url: b.login.link, Polling: true}
		return nil
	}
	if b.login.pending != nil {
		if req.Action == wire.Action_POLL_LOGIN {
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
	if req.Action != wire.Action_POLL_LOGIN {
		return errors.New(i18n.T(i18n.TUILogLoginCredentialsMissing))
	}
	poll, err := b.client.PollQR(ctx, b.login.key)
	if err != nil {
		b.login = loginOperation{}
		return err
	}
	switch poll.Code {
	case 86101, 86090:
		out.OperationId = b.login.id
		out.Login = &wire.Login{Polling: true, Scanned: poll.Code == 86090}
		return nil
	case 86038:
		b.login = loginOperation{}
		return errors.New(i18n.T(i18n.TUILogQRExpired))
	case 0:
		if err := b.session.IdentifyLogin(ctx, b.client, poll.Account); err != nil {
			b.login = loginOperation{}
			return err
		}
		b.login = loginOperation{id: req.OperationId, pending: poll.Account, expires: time.Now().Add(3 * time.Minute)}
		b.pendingLogin(out)
		return nil
	default:
		b.login = loginOperation{}
		return fmt.Errorf(i18n.T(i18n.TUILogLoginStatusUnexpected), poll.Code)
	}
}

func (b *backend) changeAccount(ctx context.Context, req *wire.Request, out *wire.Reply) error {
	previous := b.store.Config().ActiveUID
	var result app.AccountOutcome
	var err error
	switch req.Action {
	case wire.Action_DELETE_ACCOUNT:
		result, err = b.session.Delete(ctx, b.client, req.Uid)
	case wire.Action_CONFIRM_LOGIN:
		result, err = b.session.Switch(ctx, b.client, "", b.login.pending)
	case wire.Action_SWITCH_ACCOUNT:
		result, err = b.session.Switch(ctx, b.client, req.Uid, nil)
	}
	// 返回时再投影身份，包含验证结果和失败时仍然有效的旧账号。
	defer func() { out.Identity = b.identity() }()
	if err != nil {
		if result.OldRoom != nil {
			if b.room != nil && b.room.ID == result.OldRoom.ID {
				result.OldRoom.Tags = b.room.Tags
			}
			b.adoptRoom(result.OldRoom)
			out.Room = b.roomSnapshot()
		}
		return err
	}
	if req.Action == wire.Action_DELETE_ACCOUNT {
		out.Notice = i18n.T(i18n.TUILogAccountRemoved)
		if result.Client == nil {
			return nil
		}
	}
	b.session.Release(b.client)
	b.client = result.Client
	if previous != result.Account.UID {
		b.generation++
		b.invalidateRoom()
		b.room = nil
	}
	b.login = loginOperation{}
	if req.Action == wire.Action_DELETE_ACCOUNT {
		out.RoomCleared = true
		return nil
	}
	b.verified = &result.Account
	out.Notice = i18n.T(i18n.TUILogAccountSwitched) + result.Account.Name + " / " + result.Account.UID
	return b.fetchRoom(ctx, out)
}
