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
	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/obs"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
	"arcana-world/internal/tts/models"
)

var logger = journal.Logger("desktop")

// liveClaim 记录本会话是否需要在退出时停播。
type liveClaim uint8

const (
	liveUnclaimed liveClaim = iota
	liveUncertain           // 开播请求可能已生效，尚未查到结果
	liveClaimed
)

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
	claim          liveClaim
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
	prepared       *backgroundJob // 命令回执发出后由事件循环启动。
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

// 由接收循环直接更新，不排在业务命令后面。通知可合并，编号始终取最新值。
type chatSubscription struct {
	id   atomic.Uint64
	wake chan struct{}
}

// id 为进入弹幕页的请求号，离开时为零。
func (v *chatSubscription) set(id uint64) {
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
	if b.claim != liveUnclaimed {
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

func commandIs[T any](r *wire.Request) bool {
	_, ok := r.GetCommand().(T)
	return ok
}

func errorText(err error) string {
	switch {
	case errors.Is(err, context.Canceled):
		return i18n.T(i18n.TUIStatusOperationCanceled)
	case errors.Is(err, context.DeadlineExceeded):
		return i18n.T(i18n.NativeTimeout)
	default:
		return presentation.PlainText(journal.Redact(err.Error()), 512)
	}
}

func (b *backend) handle(ctx context.Context, r *wire.Request) *wire.Reply {
	state := &wire.State{}
	out := &wire.Reply{Id: r.Id, State: state}
	previous := b.chat
	var err error
	if r.Generation != b.generation && !commandIs[*wire.Request_Initialize](r) {
		err = errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	} else {
		// 示例进程异常退出后，普通保存只恢复实时内容；新的预览请求由 dispatch 设置。
		b.overlayPreview = b.feed.Status().Preview
		err = b.dispatch(ctx, r, out)
	}
	out.Generation = b.generation
	state.ExitControlsLive = b.claim != liveUnclaimed
	state.Obs = b.obsSnapshot()
	state.OverlayPreview = new(b.feed.Status().Preview)
	if b.chat != previous {
		state.Chat = b.chat.status()
		state.Chat.Reset_ = previous == nil || previous.generation != b.chat.generation || previous.room != b.chat.room
	}
	if err != nil {
		action := strings.TrimPrefix(fmt.Sprintf("%T", r.Command), "*wire.Request_")
		logger.Warn("native command failed", "action", action, "id", r.Id, "err", err)
		out.Error = errorText(err)
		if errors.Is(err, context.Canceled) {
			switch r.Command.(type) {
			case *wire.Request_SaveRoom, *wire.Request_SetArea, *wire.Request_UploadCover, *wire.Request_StartLive, *wire.Request_StopLive,
				*wire.Request_SwitchAccount, *wire.Request_ConfirmLogin, *wire.Request_DeleteAccount, *wire.Request_SendChat, *wire.Request_Moderate:
				out.Error = i18n.T(i18n.TUIStatusRemoteCancelWarning)
			}
		}
	}
	out.Notice = presentation.PlainText(journal.Redact(out.Notice), 512)
	return out
}

func (b *backend) dispatch(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	state := out.State
	switch c := r.Command.(type) {
	case *wire.Request_Initialize:
		return b.initialize(out)
	case *wire.Request_RestoreWindow:
		b.windowSnapshot(state)
		state.Room = b.roomSnapshot()
		if state.Room.GetHasCover() {
			state.ThumbnailId = r.Id
		}
		// 运行中的推送协程独占人数缓存，恢复只需要连接状态。
		if c := b.chat; c != nil && state.Room != nil && c.room == state.Room.Id {
			state.Chat = &wire.ChatFeed{RoomId: c.room, Connected: c.connected()}
		}
		return nil
	case *wire.Request_ReleaseWindow:
		b.cancelThumbnail()
		b.viewers = viewerSelection{}
		b.areas = nil
		b.cover = coverOperation{}
		b.login = loginOperation{}
		if b.overlayPreview {
			b.overlayPreview = false
			return b.syncFeed()
		}
		return nil
	case *wire.Request_SaveSettings, *wire.Request_ResetSettings, *wire.Request_SaveBlocklist, *wire.Request_SaveObsPassword, *wire.Request_SaveBroadcastToken, *wire.Request_SaveTheme:
		return b.changeSettings(ctx, r, out)
	case *wire.Request_ClearData:
		if err := app.ConfirmClearData(c.ClearData); err != nil {
			return err
		}
		b.clearData = true
		out.Result = &wire.Reply_Quit{Quit: true}
		return nil
	case *wire.Request_CheckUpdate:
		b.prepared = b.updateJob(r.Id)
		state.Job = b.prepared.snapshot()
		return nil
	case *wire.Request_ConnectObs, *wire.Request_DisconnectObs:
		return b.connectOBS(ctx, commandIs[*wire.Request_ConnectObs](r), out)
	case *wire.Request_SendChat, *wire.Request_ListViewers, *wire.Request_FindViewer, *wire.Request_ViewSpeaker, *wire.Request_ViewListed, *wire.Request_Moderate:
		return b.chatCommand(ctx, r, out)
	case *wire.Request_UnlockOverlay:
		return b.feed.UnlockOverlay(r.Id)
	case *wire.Request_PreviewOverlay:
		b.overlayPreview = c.PreviewOverlay
		if err := b.syncFeed(); err != nil {
			if b.feed.Status().Preview != c.PreviewOverlay {
				return err
			}
			out.Notice = strings.TrimSpace(out.Notice + " " + err.Error())
		}
		return nil
	case *wire.Request_SaveOutputs, *wire.Request_ChooseDisplays, *wire.Request_PreviewVoice, *wire.Request_StopVoice, *wire.Request_InstallVoiceModel, *wire.Request_VerifyVoiceModel, *wire.Request_SaveVoiceKey:
		return b.applyOutput(ctx, r, out)
	case *wire.Request_SaveRoom, *wire.Request_OpenCover, *wire.Request_ReframeCover, *wire.Request_ViewCover, *wire.Request_UploadCover,
		*wire.Request_ListAreas, *wire.Request_StreamInfo, *wire.Request_SetArea, *wire.Request_StartLive, *wire.Request_StopLive:
		if b.room == nil || b.room.ID != r.RoomId {
			return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
		}
	case *wire.Request_QueryRoom, *wire.Request_RefreshRoom, *wire.Request_Login, *wire.Request_LoginLink, *wire.Request_PollLogin,
		*wire.Request_CancelLogin, *wire.Request_ConfirmLogin, *wire.Request_SwitchAccount, *wire.Request_DeleteAccount, *wire.Request_CancelCover:
	default:
		return errors.New(i18n.T(i18n.NativeUnknown))
	}
	err := b.roomCommand(ctx, r, out)
	if state.Room != nil || state.RoomCleared || state.Identity != nil || commandIs[*wire.Request_QueryRoom](r) {
		if syncErr := b.syncFeed(); syncErr != nil {
			out.Notice = strings.TrimSpace(out.Notice + " " + syncErr.Error())
		}
	}
	return err
}

func (b *backend) updateJob(id uint64) *backgroundJob {
	job := &backgroundJob{id: id, kind: wire.JobKind_CHECK_UPDATE, budget: commandBudget}
	check, version, proxy := b.options.CheckUpdate, b.options.Version, b.store.Config().Proxy
	job.run = func(ctx context.Context, _ func(models.Progress)) error {
		update, err := check(ctx, proxy)
		if err != nil {
			return err
		}
		job.update = &wire.Update{Text: fmt.Sprintf(i18n.T(i18n.TUIUpdateLatest), version, update.Latest)}
		if update.Newer {
			job.update.Url, job.update.Text = update.URL, formatUpdate(update)
		}
		return nil
	}
	return job
}

func (b *backend) windowSnapshot(out *wire.State) {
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
	b.windowSnapshot(out.State)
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
		if settings := out.State.Settings; settings.Broadcast {
			b.broadcast, err = b.listen(settings.BroadcastAddr)
		}
	}
	return errors.Join(err, b.syncFeed())
}

func (b *backend) connectOBS(ctx context.Context, connect bool, out *wire.Reply) error {
	if err := b.session.Lock(ctx); err != nil {
		return err
	}
	defer b.session.Unlock()
	if !connect {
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
	switch r.Command.(type) {
	case *wire.Request_ChooseDisplays, *wire.Request_StopVoice:
		return b.outputCommand(ctx, r, out)
	case *wire.Request_PreviewVoice, *wire.Request_VerifyVoiceModel, *wire.Request_InstallVoiceModel:
		return b.prepareVoice(ctx, r, out)
	case *wire.Request_SaveVoiceKey:
		if err := b.feed.StopVoice(); err != nil {
			// 旧进程清理失败也已移除播报器，按已保存的设置恢复实时输出。
			return errors.Join(err, b.syncFeed())
		}
	}
	err := b.outputCommand(ctx, r, out)
	// 仅保存成功后再应用设置。辅助进程故障不应把已经写入的偏好或密钥报告为保存失败。
	if err != nil && commandIs[*wire.Request_SaveOutputs](r) {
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
	return b.syncOutput(cfg)
}

func (b *backend) syncOutput(cfg config.Config) error {
	if b.options.Overlay != nil {
		cfg.Overlay.Enabled = *b.options.Overlay
	}
	return b.feed.Configure(b.ctx, app.OutputRequest{
		Store: b.store, Config: cfg, Room: b.room, Listener: b.listener, History: b.history,
		Speak: b.voiceEnabled && !b.voiceHeld, Preview: b.overlayPreview, Executable: b.options.OverlayExecutable,
	}).Err()
}
