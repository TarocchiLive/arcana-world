package app

import (
	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"context"
	"errors"
)

// AccountOutcome 保留刚获取的旧直播间状态，即使清理或提交失败。
type AccountOutcome struct {
	Account domain.Account
	Client  *bili.Client
	OldRoom *domain.Room
}

// PreviousRoom 合并切换前的停播检查结果；该查询没有重新获取标签，不能跨房间沿用标签。
func (out AccountOutcome) PreviousRoom(current *domain.Room) *domain.Room {
	if out.OldRoom != nil && current != nil && current.ID == out.OldRoom.ID {
		out.OldRoom.Tags = current.Tags
	}
	return out.OldRoom
}

func (m *Session) client(source *bili.Client, account *domain.Account, proxy string) (*bili.Client, error) {
	c, err := bili.New(proxy, m.store.DeviceID())
	if err != nil {
		return nil, err
	}
	c.APIBase, c.LiveBase, c.PassportBase = source.APIBase, source.LiveBase, source.PassportBase
	if account != nil {
		c.SetAccount(*account)
	}
	return c, nil
}

// detach 查询已提交的身份，绝不使用可能过期的 UI 直播间状态。
func (m *Session) detach(ctx context.Context, source *bili.Client, out *AccountOutcome) error {
	cfg := m.store.Config()
	if cfg.ActiveUID == "" {
		return nil
	}
	old, err := m.store.Load(cfg.ActiveUID)
	if err != nil {
		logger.Error("previous account load failed", "uid", cfg.ActiveUID, "err", err)
		return err
	}
	c, err := m.client(source, &old, cfg.Proxy)
	if err != nil {
		logger.Error("previous account client init failed", "uid", old.UID, "err", err)
		return err
	}
	defer c.HTTP.CloseIdleConnections()
	room, err := c.Room(ctx)
	if err != nil {
		logger.Error("previous account room query failed", "uid", old.UID, "err", err)
		return err
	}
	out.OldRoom = &room
	if _, err = m.stopControlledOBS(ctx, cfg, room.Live); err != nil {
		logger.Error("previous account obs stop failed", "uid", old.UID, "room", room.ID, "err", err)
		return err
	}
	if room.Live {
		if err = c.Stop(ctx, room.ID); err != nil {
			logger.Error("previous account live stop failed", "uid", old.UID, "room", room.ID, "err", err)
			return err
		}
		logger.Info("previous account live stopped", "uid", old.UID, "room", room.ID)
		room.Live = false
	}
	return nil
}

// Switch 先验证，再清理旧身份，最后提交 ActiveUID。
// 提交前取消会保留旧身份；已确认的远端操作结果
// 不受后续错误影响，始终返回。提交成功后不会回滚。
func (m *Session) Switch(ctx context.Context, source *bili.Client, uid string, login *domain.Account) (AccountOutcome, error) {
	out := AccountOutcome{}
	if err := m.Lock(ctx); err != nil {
		return out, err
	}
	defer m.Unlock()
	var a domain.Account
	var err error
	if login != nil {
		a = *login
	} else {
		a, err = m.store.Load(uid)
		if err != nil {
			logger.Error("account load failed", "uid", uid, "err", err)
			return out, err
		}
	}
	c, err := m.client(source, &a, m.store.Config().Proxy)
	if err != nil {
		logger.Error("account client init failed", "uid", a.UID, "err", err)
		return out, err
	}
	committed := false
	defer func() {
		if !committed {
			c.HTTP.CloseIdleConnections()
		}
	}()
	info, err := c.Validate(ctx)
	if err != nil {
		logger.Error("account validate failed", "uid", a.UID, "err", err)
		return out, err
	}
	if (a.UID != "" && info.UID != a.UID) || (a.Cookies["DedeUserID"] != "" && info.UID != a.Cookies["DedeUserID"]) {
		logger.Error("account uid mismatch", "expected_uid", a.UID, "cookie_uid", a.Cookies["DedeUserID"], "validated_uid", info.UID)
		return out, errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	a.UID, a.Name = info.UID, info.Name
	cfg := m.store.Config()
	if cfg.ActiveUID != "" && cfg.ActiveUID != a.UID {
		if err = m.detach(ctx, source, &out); err != nil {
			logger.Error("previous account detach failed", "uid", a.UID, "previous_uid", cfg.ActiveUID, "err", err)
			return out, err
		}
	}
	if err = ctx.Err(); err != nil {
		return out, err
	}
	if m.closing.Load() {
		return out, context.Canceled
	}
	if err = m.store.Save(a); err != nil {
		logger.Error("account save failed", "uid", a.UID, "err", err)
		return out, err
	}
	cfg = m.store.Config()
	cfg.ActiveUID = a.UID
	if err = m.store.SaveConfig(cfg); err != nil {
		logger.Error("active account save failed", "uid", a.UID, "err", err)
		return out, err
	}
	committed = true
	m.Track(c)
	out.Account, out.Client = a, c
	logger.Info("account committed", "uid", a.UID, "from_login", login != nil)
	return out, nil
}

func (m *Session) Delete(ctx context.Context, source *bili.Client, uid string) (AccountOutcome, error) {
	out := AccountOutcome{}
	if err := m.Lock(ctx); err != nil {
		return out, err
	}
	defer m.Unlock()
	active := m.store.Config().ActiveUID == uid
	if active {
		if err := m.detach(ctx, source, &out); err != nil {
			logger.Error("account delete detach failed", "uid", uid, "err", err)
			return out, err
		}
	}
	if err := ctx.Err(); err != nil {
		return out, err
	}
	if m.closing.Load() {
		return out, context.Canceled
	}
	var c *bili.Client
	if active {
		var err error
		c, err = m.client(source, nil, m.store.Config().Proxy)
		if err != nil {
			return out, err
		}
	}
	if err := m.store.Delete(uid); err != nil {
		logger.Error("account delete failed", "uid", uid, "err", err)
		if c != nil {
			c.HTTP.CloseIdleConnections()
		}
		return out, err
	}
	if c != nil {
		m.Track(c)
		out.Client = c
	}
	logger.Info("account removed", "uid", uid, "was_active", active)
	return out, nil
}
