//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"
	"sync/atomic"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/broadcast"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/obs"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
)

var logger = journal.Logger("desktop")

type backend struct {
	roomState
	outputState
	ctx            context.Context
	options        app.DesktopOptions
	store          *store.Store
	session        *app.Session
	client         *bili.Client
	obs            *obs.Client
	room           *domain.Room
	generation     uint64
	clearData      bool
	controlledLive bool
	initialized    bool
	history        *danmaku.History
	listener       *danmaku.Listener
	broadcast      *broadcast.Server
	boundBroadcast *broadcast.Server
	broadcastWords []string
	feed           app.LiveOutput
	chat           *chatStream
	chatView       chatSubscription
	viewers        viewerSelection
}

func newBackend(ctx context.Context, s *store.Store, options app.DesktopOptions) (*backend, error) {
	client, err := bili.New(s.Config().Proxy, s.DeviceID())
	if err != nil {
		return nil, err
	}
	o := obs.NewClient()
	b := &backend{
		ctx: ctx, options: options, store: s, session: app.New(s, o, client),
		client: client, obs: o, generation: 1,
		chatView: chatSubscription{wake: make(chan struct{}, 1)},
	}
	b.voiceEnabled = options.TTS != nil && *options.TTS
	return b, nil
}

// 由接收循环直接更新，不排在安装模型等耗时命令后面。通知可合并，编号始终取最新值。
type chatSubscription struct {
	id   atomic.Uint64
	wake chan struct{}
}

func (v *chatSubscription) set(r *wire.Request) {
	var id uint64
	if r.ChatVisible {
		id = r.Id
	}
	v.id.Store(id)
	select {
	case v.wake <- struct{}{}:
	default:
	}
}

func (b *backend) close(disk *journal.Log) error {
	b.session.BeginClose()
	err := b.feed.Close()
	// 窗口创建失败，或仅浏览配置时，不控制其他应用已开启的直播。
	if b.controlledLive {
		err = errors.Join(err, b.session.Close(b.client, b.room != nil && b.room.Live))
	} else {
		b.session.Release(b.client)
	}
	if b.listener != nil {
		err = errors.Join(err, b.listener.Close())
	}
	if b.broadcast != nil {
		err = errors.Join(err, b.broadcast.Close())
	}
	if b.history != nil {
		err = errors.Join(err, b.history.Close())
	}
	err = errors.Join(err, b.obs.Close())
	logger.Info("application exited", "err", err, "clear_data", b.clearData)
	return b.store.FinishShutdown(disk, err, b.clearData)
}

func (b *backend) obsSnapshot() *wire.Obs {
	state := b.obs.Snapshot()
	return &wire.Obs{Connected: state.Connected, Active: state.Status.Active, Reconnecting: state.Status.Reconnecting}
}

func formatUpdate(update app.UpdateResult) string {
	return fmt.Sprintf(i18n.T(i18n.TUIUpdateFound), update.Latest, update.URL)
}

func (b *backend) handle(ctx context.Context, r *wire.Request) *wire.Reply {
	out := &wire.Reply{Id: r.Id}
	previous := b.chat
	var err error
	if r.Generation != b.generation && r.Action != wire.Action_INITIALIZE {
		err = errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	} else {
		// 示例进程异常退出后，普通保存只恢复实时内容；新的预览请求由 dispatch 设置。
		b.feed.Preview = b.feed.Previewing()
		err = b.dispatch(ctx, r, out)
	}
	out.Generation = b.generation
	out.ExitControlsLive = b.controlledLive
	out.Obs = b.obsSnapshot()
	preview := b.feed.Previewing()
	out.OverlayPreview = &preview
	if b.chat != previous {
		out.Chat = b.chat.status()
		out.Chat.Reset_ = previous == nil || previous.generation != b.chat.generation || previous.room != b.chat.room
	}
	if err != nil {
		logger.Warn("native command failed", "action", r.Action.String(), "id", r.Id, "err", err)
		switch {
		case errors.Is(err, context.Canceled):
			out.Error = i18n.T(i18n.TUIStatusOperationCanceled)
			switch r.Action {
			case wire.Action_SAVE_ROOM, wire.Action_SET_AREA, wire.Action_UPLOAD_COVER, wire.Action_START_LIVE, wire.Action_STOP_LIVE, wire.Action_SWITCH_ACCOUNT, wire.Action_CONFIRM_LOGIN, wire.Action_DELETE_ACCOUNT, wire.Action_SEND_CHAT, wire.Action_MODERATE:
				out.Error = i18n.T(i18n.TUIStatusRemoteCancelWarning)
			}
		case errors.Is(err, context.DeadlineExceeded):
			out.Error = i18n.T(i18n.NativeTimeout)
		default:
			out.Error = presentation.PlainText(journal.Redact(err.Error()), 512)
		}
	}
	out.Notice = presentation.PlainText(journal.Redact(out.Notice), 512)
	return out
}

func (b *backend) dispatch(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	switch r.Action {
	case wire.Action_INITIALIZE:
		return b.initialize(out)
	case wire.Action_RESTORE_WINDOW:
		b.windowSnapshot(out)
		out.Room = b.roomSnapshot()
		if out.Room.GetHasCover() {
			out.OperationId = out.Id
		}
		// 运行中的推送协程独占人数缓存，恢复只需要连接状态。
		if c := b.chat; c != nil && out.Room != nil && c.room == out.Room.Id {
			out.Chat = &wire.ChatFeed{RoomId: c.room, Connected: c.connected()}
		}
		return nil
	case wire.Action_RELEASE_WINDOW:
		b.cancelThumbnail()
		b.viewers = viewerSelection{}
		b.areas = nil
		b.cover = coverOperation{}
		b.login = loginOperation{}
		if b.feed.Preview {
			b.feed.Preview = false
			return b.syncFeed()
		}
		return nil
	case wire.Action_SAVE_SETTINGS, wire.Action_RESET_SETTINGS, wire.Action_SAVE_BLOCKLIST, wire.Action_SAVE_OBS_PASSWORD, wire.Action_SAVE_BROADCAST_TOKEN, wire.Action_SAVE_THEME:
		return b.changeSettings(ctx, r, out)
	case wire.Action_CLEAR_DATA:
		if err := app.ConfirmClearData(r.Confirmation); err != nil {
			return err
		}
		b.clearData, out.Quit = true, true
		return nil
	case wire.Action_CHECK_UPDATE:
		update, err := b.options.CheckUpdate(ctx, b.store.Config().Proxy)
		if err != nil {
			return err
		}
		if update.Newer {
			out.Notice = formatUpdate(update)
			out.UpdateUrl = update.URL
		} else {
			out.Notice = fmt.Sprintf(i18n.T(i18n.TUIUpdateLatest), b.options.Version, update.Latest)
		}
		return nil
	case wire.Action_CONNECT_OBS, wire.Action_DISCONNECT_OBS:
		return b.connectOBS(ctx, r.Action, out)
	case wire.Action_SEND_CHAT, wire.Action_LIST_VIEWERS, wire.Action_SEARCH_VIEWERS, wire.Action_MODERATE:
		return b.chatCommand(ctx, r, out)
	case wire.Action_UNLOCK_OVERLAY:
		return b.feed.UnlockOverlay(r.Id)
	case wire.Action_PREVIEW_OVERLAY:
		b.feed.Preview = r.Preview
		if err := b.syncFeed(); err != nil {
			if b.feed.Previewing() != r.Preview {
				return err
			}
			out.Notice = strings.TrimSpace(out.Notice + " " + err.Error())
		}
		return nil
	case wire.Action_SAVE_OUTPUTS, wire.Action_CHOOSE_DISPLAYS, wire.Action_PREVIEW_VOICE, wire.Action_STOP_VOICE, wire.Action_INSTALL_VOICE_MODEL, wire.Action_VERIFY_VOICE_MODEL, wire.Action_SAVE_VOICE_KEY:
		return b.applyOutput(ctx, r, out)
	case wire.Action_SAVE_ROOM, wire.Action_COVER, wire.Action_REFRAME_COVER, wire.Action_VIEW_COVER, wire.Action_UPLOAD_COVER, wire.Action_CATEGORY, wire.Action_STREAM_INFO, wire.Action_SET_AREA, wire.Action_START_LIVE, wire.Action_STOP_LIVE:
		if b.room == nil || b.room.ID != r.RoomId {
			return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
		}
	case wire.Action_QUERY_ROOM, wire.Action_LOGIN, wire.Action_LOGIN_LINK, wire.Action_POLL_LOGIN, wire.Action_CANCEL_LOGIN, wire.Action_CONFIRM_LOGIN, wire.Action_SWITCH_ACCOUNT, wire.Action_DELETE_ACCOUNT, wire.Action_REFRESH_ROOM, wire.Action_CANCEL_COVER:
	default:
		return errors.New(i18n.T(i18n.NativeUnknown))
	}
	err := b.roomCommand(ctx, r, out)
	if out.Room != nil && !out.Room.Live || b.generation != r.Generation {
		b.controlledLive = false
	}
	if r.Action == wire.Action_START_LIVE && out.Room != nil && out.Room.Live {
		b.controlledLive = true
	}
	if out.Room != nil || out.RoomCleared || out.Identity != nil || r.Action == wire.Action_QUERY_ROOM {
		if syncErr := b.syncFeed(); syncErr != nil {
			out.Notice = strings.TrimSpace(out.Notice + " " + syncErr.Error())
		}
	}
	return err
}

func (b *backend) windowSnapshot(out *wire.Reply) {
	out.Version = b.options.Version
	out.Identity = b.identity()
	out.Settings = b.settingsSnapshot()
	out.Blocklist = b.words()
	out.Outputs = b.outputsSnapshot()
}

func (b *backend) initialize(out *wire.Reply) error {
	if b.initialized {
		return errors.New(i18n.T(i18n.NativeInitialized))
	}
	b.initialized = true
	b.windowSnapshot(out)
	switch b.store.CredentialStorage() {
	case store.StorageFile:
		out.Notice = i18n.T(i18n.StoreFileStorageFallback)
	case store.StorageMemory:
		out.Notice = i18n.T(i18n.StoreMemoryStorage)
	}
	var err error
	b.history, err = danmaku.Open(b.store.Dir())
	if err == nil {
		b.listener = danmaku.NewListener(b.ctx, b.history, b.store.DeviceID())
		if out.Settings.Broadcast {
			b.broadcast, err = b.listen(out.Settings.BroadcastAddr)
		}
	}
	return errors.Join(err, b.syncFeed())
}

func (b *backend) connectOBS(ctx context.Context, action wire.Action, out *wire.Reply) error {
	if err := b.session.Lock(ctx); err != nil {
		return err
	}
	defer b.session.Unlock()
	if action == wire.Action_DISCONNECT_OBS {
		if err := b.obs.Disconnect(); err != nil {
			return err
		}
		out.Notice = i18n.T(i18n.TUILogOBSDisconnected)
		return nil
	}
	if err := b.session.ConnectOBS(ctx, b.store.Config().OBSURL); err != nil {
		return err
	}
	out.Notice = i18n.T(i18n.TUILogOBSConnected)
	return nil
}

func (b *backend) applyOutput(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if r.Action == wire.Action_CHOOSE_DISPLAYS || r.Action == wire.Action_STOP_VOICE {
		return b.outputCommand(ctx, r, out)
	}
	if r.Action == wire.Action_PREVIEW_VOICE || r.Action == wire.Action_VERIFY_VOICE_MODEL || r.Action == wire.Action_INSTALL_VOICE_MODEL || r.Action == wire.Action_SAVE_VOICE_KEY {
		if err := b.feed.StopVoice(); err != nil {
			// 旧进程清理失败也已移除播报器，按已保存的设置恢复实时输出。
			return errors.Join(err, b.syncFeed())
		}
	}
	err := b.outputCommand(ctx, r, out)
	// 仅保存成功后再应用设置。辅助进程故障不应把已经写入的偏好或密钥报告为保存失败。
	if err != nil && r.Action == wire.Action_SAVE_OUTPUTS {
		return err
	}
	if syncErr := b.syncFeed(); syncErr != nil {
		out.Notice = strings.TrimSpace(out.Notice + " " + syncErr.Error())
	}
	return err
}

func (b *backend) syncBroadcast(words presentation.Blocklist) {
	if b.listener == nil || b.broadcast == b.boundBroadcast && (b.broadcast == nil || slices.Equal(words.Global, b.broadcastWords)) {
		return
	}
	app.SetBroadcast(b.listener, b.broadcast, words)
	b.boundBroadcast = b.broadcast
	b.broadcastWords = nil
	if b.broadcast != nil {
		b.broadcastWords = words.Global
	}
}

func (b *backend) syncFeed() error {
	cfg := b.store.Config()
	if b.listener != nil {
		b.listener.Configure(b.verified, cfg.Proxy, !cfg.DanmakuDisabled)
		b.syncBroadcast(cfg.Blocklist)
	}
	b.syncChat(cfg)
	if b.options.Overlay != nil {
		cfg.Overlay.Enabled = *b.options.Overlay
	}
	return b.feed.Configure(b.ctx, b.store, cfg, b.room, b.listener, b.history, b.voiceEnabled, b.options.OverlayExecutable)
}
