//go:build nativegui && cgo

package native

import (
	"context"
	"errors"
	"strings"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/broadcast"
	"arcana-world/internal/config"
	"arcana-world/internal/i18n"
	"arcana-world/internal/native/wire"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
)

func (b *backend) settingsSnapshot() *wire.Settings {
	c, o := b.store.Config(), b.store.Overrides()
	if b.options.WebSocketAddr != "" {
		c.WebSocketAddr, c.WebSocketEnabled = b.options.WebSocketAddr, true
	}
	hidden := strings.ContainsAny(c.Proxy, "@?#")
	if hidden {
		c.Proxy = ""
	}
	return &wire.Settings{
		Theme:  c.GUITheme,
		ObsUrl: c.OBSURL, AutoConnect: c.OBSAutoConnect, AutoStream: c.OBSAutoStream, Protocol: c.Protocol, Proxy: c.Proxy,
		Broadcast: c.WebSocketEnabled, BroadcastAddr: c.WebSocketAddr, Listen: !c.DanmakuDisabled, OtherEvents: c.DanmakuShowOther, ChatLimit: int32(c.DanmakuLimit),
		StopObs: !c.ExitOBSStopDisabled, StopLive: !c.ExitLiveStopDisabled, CheckUpdates: !c.UpdateCheckDisabled,
		ProxyLocked: o.Proxy != nil, AutoConnectLocked: o.OBSAutoConnect != nil, AutoStreamLocked: o.OBSAutoStream != nil, BroadcastLocked: b.options.WebSocketAddr != "", ProxyHidden: hidden,
	}
}

func (b *backend) words() *wire.Blocklist {
	w := b.store.Config().Blocklist
	return &wire.Blocklist{Global: w.Global, Tts: w.TTS}
}

func (b *backend) listen(addr string) (*broadcast.Server, error) {
	if b.listener == nil {
		return nil, errors.New(i18n.T(i18n.DanmakuError))
	}
	token, err := b.store.WebSocketToken()
	if err != nil {
		return nil, err
	}
	return app.ListenBroadcast(addr, token)
}

func (b *backend) changeSettings(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	switch r.Action {
	case wire.Action_SAVE_THEME:
		if r.Theme != "" && r.Theme != "light" && r.Theme != "dark" {
			return errors.New(i18n.T(i18n.NativeInvalidTheme))
		}
		c := b.store.Config()
		c.GUITheme = r.Theme
		return b.store.SaveConfig(c)
	case wire.Action_SAVE_OBS_PASSWORD:
		status := b.obs.Snapshot().Status
		if status.Active || status.Reconnecting || b.controlledLive {
			return errors.New(i18n.T(i18n.TUIErrorOBSDestinationActive))
		}
		if err := b.session.SaveOBSSetting(ctx, func() error { return b.store.SetOBSSecret(r.Secret) }); err != nil {
			return err
		}
	case wire.Action_SAVE_BROADCAST_TOKEN:
		if err := b.store.SetWebSocketToken(r.Secret); err != nil {
			return err
		}
		if b.broadcast != nil {
			b.broadcast.SetToken(r.Secret)
		}
	case wire.Action_SAVE_BLOCKLIST:
		if r.Blocklist == nil {
			return errors.New(i18n.T(i18n.NativeMissingWords))
		}
		words, err := (presentation.Blocklist{Global: r.Blocklist.Global, TTS: r.Blocklist.Tts}).Normalize()
		if err != nil {
			return err
		}
		if err = b.session.SaveBlocklist(ctx, words); err != nil {
			return err
		}
		out.Blocklist = b.words()
	case wire.Action_RESET_SETTINGS:
		client, err := b.session.RebuildClientAndSave(ctx, b.verified, store.DefaultConfig().Proxy, func() error { _, err := b.store.ResetSettings(); return err })
		if err != nil {
			return err
		}
		b.replaceClient(client, out)
		b.voiceEnabled = b.options.TTS != nil && *b.options.TTS
		if b.options.WebSocketAddr == "" && b.broadcast != nil {
			b.replaceBroadcast(nil)
		}
		out.Settings = b.settingsSnapshot()
		out.Outputs = b.outputsSnapshot()
		out.Notice = i18n.T(i18n.TUISettingsResetDone)
	case wire.Action_SAVE_SETTINGS:
		if err := b.saveSettings(ctx, r.Settings, out); err != nil {
			return err
		}
		out.Settings = b.settingsSnapshot()
	}
	if out.Notice == "" {
		out.Notice = i18n.T(i18n.TUILogSettingsSaved)
	}
	if r.Action == wire.Action_SAVE_OBS_PASSWORD || r.Action == wire.Action_SAVE_BROADCAST_TOKEN {
		return nil
	}
	if err := b.syncFeed(); err != nil {
		out.Notice += " · " + err.Error()
	}
	return nil
}

func (b *backend) replaceClient(client *bili.Client, out *wire.Reply) {
	b.session.Release(b.client)
	b.client = client
	b.invalidateRoom()
	b.room = nil
	b.generation++
	out.RoomCleared = true
	out.Identity = b.identity()
}

func (b *backend) replaceBroadcast(server *broadcast.Server) {
	old := b.broadcast
	b.broadcast = server
	if b.listener != nil {
		app.SetBroadcast(b.listener, server, b.store.Config().Blocklist)
	}
	if old != nil {
		if err := old.Close(); err != nil {
			logger.Warn("broadcast close failed", "err", err)
		}
	}
}

func (b *backend) applySettings(c *config.Config, in *wire.Settings) error {
	if in == nil {
		return errors.New(i18n.T(i18n.NativeMissingSettings))
	}
	if !app.ValidOBSURL(in.ObsUrl) {
		return errors.New(i18n.T(i18n.TUIValidationOBSURL))
	}
	if c.OBSURL != in.ObsUrl && (b.controlledLive || b.obs.Snapshot().Status.Active || b.obs.Snapshot().Status.Reconnecting) {
		return errors.New(i18n.T(i18n.TUIErrorOBSDestinationActive))
	}
	switch in.Protocol {
	case "rtmp", "srt", "srt-fallback", "rtmpsrt":
	default:
		return errors.New(i18n.T(i18n.BiliStreamProtocolInvalid))
	}
	if in.ChatLimit < 1 || in.ChatLimit > 1000 {
		return errors.New(i18n.T(i18n.DanmakuLimitInvalid))
	}
	if b.options.WebSocketAddr == "" {
		if !app.ValidBroadcastAddress(in.BroadcastAddr) {
			return errors.New(i18n.T(i18n.TUISettingsWebSocketAddrInvalid))
		}
		c.WebSocketEnabled, c.WebSocketAddr = in.Broadcast, in.BroadcastAddr
	}
	if in.ReplaceProxy && b.store.Overrides().Proxy == nil {
		c.Proxy = strings.TrimSpace(in.Proxy)
	}
	c.OBSURL, c.OBSAutoConnect, c.OBSAutoStream, c.Protocol = in.ObsUrl, in.AutoConnect, in.AutoStream, in.Protocol
	c.DanmakuDisabled, c.DanmakuShowOther, c.DanmakuLimit = !in.Listen, in.OtherEvents, int(in.ChatLimit)
	c.ExitOBSStopDisabled, c.ExitLiveStopDisabled, c.UpdateCheckDisabled = !in.StopObs, !in.StopLive, !in.CheckUpdates
	return nil
}

func (b *backend) saveSettings(ctx context.Context, in *wire.Settings, out *wire.Reply) error {
	c := b.store.Config()
	oldURL, oldProxy, oldAddr := c.OBSURL, c.Proxy, c.WebSocketAddr
	if err := b.applySettings(&c, in); err != nil {
		return err
	}
	// 新地址监听和配置写入均成功后再更换广播服务。
	var next *broadcast.Server
	var err error
	if b.options.WebSocketAddr == "" && c.WebSocketEnabled && (b.broadcast == nil || oldAddr != c.WebSocketAddr) {
		next, err = b.listen(c.WebSocketAddr)
		if err != nil {
			return err
		}
	}
	save := func() error { return b.store.SaveConfig(c) }
	if oldProxy != c.Proxy {
		var client *bili.Client
		client, err = b.session.RebuildClientAndSave(ctx, b.verified, c.Proxy, save)
		if err == nil {
			b.replaceClient(client, out)
		}
	} else {
		err = save()
	}
	if err != nil {
		if next != nil {
			err = errors.Join(err, next.Close())
		}
		return err
	}
	if next != nil || (b.options.WebSocketAddr == "" && !c.WebSocketEnabled && b.broadcast != nil) {
		b.replaceBroadcast(next)
	}
	if oldURL != c.OBSURL {
		return b.obs.Disconnect()
	}
	return nil
}
