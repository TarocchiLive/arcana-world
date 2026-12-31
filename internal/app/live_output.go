package app

import (
	"context"
	"errors"
	"slices"
	"sync/atomic"
	"time"

	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"
	"arcana-world/internal/tts"
)

// LiveOutput 从历史库按修订读取，浮层和播报各自推进游标，互不影响。
// 命令协程负责配置和关闭；轮询只使用当前代次的输出和筛选条件。
type LiveOutput struct {
	Report       func(errs OutputErrors, previewEnded bool)
	OverlayMoved func(id uint64, x, y float64)

	live        atomic.Pointer[liveHandles]
	stop        context.CancelFunc
	done        chan struct{}
	panel       *overlay.Manager
	voice       *liveVoice
	templates   *presentation.TemplateSet
	previewChat presentation.ChatPreview
	source      outputSource
	settings    panelSettings
	chat        *panelChat

	// 轮询进度只在 watch 或 pause 返回后的命令协程中读写。
	poll      *time.Ticker
	lastError string
}

// OutputRequest 是一次完整的输出配置。调用方此后不得改动其中的切片和映射。
type OutputRequest struct {
	Store          *store.Store
	Config         config.Config
	Room           *domain.Room
	Listener       *danmaku.Listener
	History        *danmaku.History
	Speak, Preview bool
	Executable     string
	Appearance     *overlay.Config // 正在编辑的外观草稿；nil 使用已保存的设置。
}

// OutputErrors 按来源区分失败，界面据此决定提示方式。
type OutputErrors struct{ Templates, Overlay, Voice error }

func (e OutputErrors) Err() error { return errors.Join(e.Templates, e.Overlay, e.Voice) }

type OutputStatus struct {
	Running, Preview bool
	Overlay          error
	Voice            *tts.Snapshot // nil 表示没有播报器。
}

// liveHandles 供其他协程查询状态和中断播报，发布后不再改动。
type liveHandles struct {
	panel   *overlay.Manager
	voice   *tts.Manager
	preview bool
}

func (f *LiveOutput) share() {
	live := &liveHandles{panel: f.panel, preview: f.settings.preview}
	if f.voice != nil {
		live.voice = f.voice.manager
	}
	f.live.Store(live)
}

// Status 可从任意协程调用，不等待正在进行的配置。
func (f *LiveOutput) Status() OutputStatus {
	var status OutputStatus
	live := f.live.Load()
	if live == nil {
		return status
	}
	if live.panel != nil {
		status.Running, status.Overlay = overlayRunning(live.panel), live.panel.Err()
		status.Preview = live.preview && status.Running
	}
	if live.voice != nil {
		snapshot := live.voice.Snapshot()
		status.Voice = &snapshot
	}
	return status
}

// InterruptVoice 可从任意协程调用：丢弃队列并中断播放，不等待音频设备。
func (f *LiveOutput) InterruptVoice() {
	if live := f.live.Load(); live != nil && live.voice != nil {
		live.voice.Interrupt()
	}
}

// 播报游标由轮询协程独占。重新配置浮层不重播历史，替换播报器则重新建立基线。
type liveVoice struct {
	manager         *tts.Manager
	identity, proxy string
	volume          int
	disabled        []string
	words           domain.Blocklist
	muted           presentation.BlockMatcher
	cursor          VoiceCursor
	applied         outputRevision
	lastError       string
}

type outputRevision struct {
	room     int64
	revision uint64
}

type outputSource struct {
	listener   *danmaku.Listener
	history    *danmaku.History
	uid        string
	generation uint64
	room       int64
}

func newOutputSource(c *config.Config, room *domain.Room, l *danmaku.Listener, h *danmaku.History) outputSource {
	if l == nil || h == nil || c.DanmakuDisabled || c.ActiveUID == "" {
		return outputSource{}
	}
	snap := l.Snapshot()
	if snap.AccountUID != c.ActiveUID || snap.Phase == danmaku.PhaseDisabled {
		return outputSource{}
	}
	s := outputSource{listener: l, history: h, uid: c.ActiveUID, generation: snap.Generation}
	if room != nil {
		s.room = room.ID
	}
	return s
}

func (s outputSource) current() (danmaku.Snapshot, bool) {
	if s.listener == nil {
		return danmaku.Snapshot{}, false
	}
	snap := s.listener.Snapshot()
	return snap, s.valid(snap) && snap.RoomID > 0 && (s.room == 0 || s.room == snap.RoomID)
}

func (s outputSource) valid(snap danmaku.Snapshot) bool {
	return s.uid == snap.AccountUID && s.generation == snap.Generation && snap.Phase != danmaku.PhaseDisabled
}

func (s outputSource) stillCurrent(ctx context.Context, room int64) bool {
	snap, ok := s.current()
	return ok && snap.RoomID == room && ctx.Err() == nil
}

// 房间资料可能晚于监听就绪。同一代次补齐房间号时保留已确认的内容和队列。
func (s outputSource) sameRoom(old outputSource) bool {
	if s == old {
		return true
	}
	if s.room != 0 && old.room != 0 {
		return false
	}
	snap, ok := s.current()
	if !ok || old.room != 0 && old.room != snap.RoomID {
		return false
	}
	old.room = s.room
	return s == old
}

func (f *LiveOutput) pause() {
	if f.stop != nil {
		f.stop()
		<-f.done
		f.stop, f.done = nil, nil
	}
}

func overlayRunning(panel *overlay.Manager) bool {
	select {
	case <-panel.Done():
		return false
	default:
		return true
	}
}

func (f *LiveOutput) panelRunning() bool { return f.panel != nil && overlayRunning(f.panel) }

// UnlockOverlay 只向正在运行的精美浮层发送一次拖动请求。
func (f *LiveOutput) UnlockOverlay(id uint64) error {
	if !f.panelRunning() {
		return errors.New(i18n.T(i18n.TUIOverlayPreviewNeedsRunning))
	}
	return f.panel.Unlock(id)
}

// ClearVoiceQueue 中断当前播报并丢弃排队的消息，保留已经加载的音色和模型。
func (f *LiveOutput) ClearVoiceQueue() error {
	if f.voice == nil {
		return nil
	}
	return f.voice.manager.Stop()
}

// StopVoice 在试听、安装或校验模型前释放播报器。浮层继续更新，不等待耗时操作完成。
func (f *LiveOutput) StopVoice() error {
	if f.voice == nil {
		return nil
	}
	defer f.share()
	v := f.voice
	f.voice = nil
	return v.manager.Close()
}

func (f *LiveOutput) stopPoll() {
	if f.poll != nil {
		f.poll.Stop()
		f.poll = nil
	}
}

func (f *LiveOutput) Close() error { return f.release().Err() }

func (f *LiveOutput) release() OutputErrors {
	f.pause()
	f.stopPoll()
	errs := OutputErrors{Voice: f.StopVoice()}
	if f.panel != nil {
		errs.Overlay = f.panel.Close()
	}
	f.panel, f.templates, f.chat = nil, nil, nil
	f.previewChat, f.source, f.settings = presentation.ChatPreview{}, outputSource{}, panelSettings{}
	f.lastError = ""
	f.share()
	return errs
}

func (f *LiveOutput) cancelled(err error) OutputErrors {
	errs := f.release()
	errs.Overlay = errors.Join(err, errs.Overlay)
	return errs
}

func (v *liveVoice) sameFilter(c *config.Config) bool {
	return v != nil && slices.Equal(v.disabled, c.TTS.DisabledEvents) && v.words.Equal(c.Blocklist)
}

// 调用方已核对数据源。音量和筛选条件变化时保留当前播放、队列和游标。
func (v *liveVoice) reuse(c *config.Config, identity string) (bool, error) {
	if v == nil || v.identity != identity || v.proxy != c.Proxy {
		return false, nil
	}
	if v.volume == c.TTS.Volume {
		return v.manager.Snapshot().Phase != tts.PhaseClosed, nil
	}
	if err := v.manager.SetVolume(c.TTS.Volume); err != nil {
		if errors.Is(err, tts.ErrClosed) {
			return false, nil
		}
		return false, err
	}
	v.volume = c.TTS.Volume
	return true, nil
}

func (f *LiveOutput) watching() bool {
	if f.done == nil {
		return f.panel == nil && f.voice == nil
	}
	select {
	case <-f.done:
		return false
	default:
		return true
	}
}

func (f *LiveOutput) Configure(ctx context.Context, r OutputRequest) (errs OutputErrors) {
	if err := ctx.Err(); err != nil {
		return f.cancelled(err)
	}
	c, speak := &r.Config, r.Speak
	source := newOutputSource(c, r.Room, r.Listener, r.History)
	settings := newPanelSettings(&r)
	var identity string
	if speak && source.listener != nil {
		identity = c.TTS.Identity()
	}
	if source == f.source && settings.equal(f.settings) && settings.enabled == f.panelRunning() && f.watching() {
		if !speak || source.listener == nil {
			if f.voice == nil {
				return errs
			}
		} else if f.voice.sameFilter(c) {
			if reused, err := f.voice.reuse(c, identity); reused || err != nil {
				return OutputErrors{Voice: err}
			}
		}
	}

	f.pause()
	if err := ctx.Err(); err != nil {
		return f.cancelled(err)
	}
	defer f.share()
	source = newOutputSource(c, r.Room, r.Listener, r.History)
	speak = speak && source.listener != nil
	if speak && identity == "" {
		identity = c.TTS.Identity()
	}
	changed := !source.sameRoom(f.source)
	if changed {
		errs.Voice = f.StopVoice()
		f.chat = nil
		f.lastError = ""
	}
	f.source = source
	needsChat := settings.enabled && (settings.preview || source.listener != nil && settings.content != "status")
	if (needsChat || speak) && f.templates == nil {
		templates, problems := presentation.LoadTemplates(r.Store.Dir(), i18n.Language() == "en")
		f.templates = templates
		errs.Templates = errors.Join(problems...)
	}
	// 先建立播报基线，避免把等待浮层启动期间收到的弹幕当成历史。
	errs.Voice = errors.Join(errs.Voice, f.configureVoice(ctx, r.Store, c, identity, speak))
	if changed || !settings.equal(f.settings) || settings.enabled != f.panelRunning() {
		chat, panelErrs := f.configurePanel(ctx, settings, source)
		f.chat, f.settings = chat, settings
		errs.Overlay = panelErrs.Overlay
		errs.Templates = errors.Join(errs.Templates, panelErrs.Templates)
		if f.panel == nil {
			f.settings = panelSettings{}
		}
	}
	if f.voice == nil && f.chat == nil {
		f.stopPoll()
	} else if f.poll == nil {
		f.poll = time.NewTicker(ChatRefreshInterval)
	}
	if f.panel != nil || f.voice != nil {
		poll, cancel := context.WithCancel(ctx)
		f.stop, f.done = cancel, make(chan struct{})
		go f.watch(poll, source, f.settings.preview, f.chat, f.voice)
	}
	return errs
}

func (f *LiveOutput) configureVoice(ctx context.Context, s *store.Store, c *config.Config, identity string, speak bool) error {
	if !speak {
		return f.StopVoice()
	}
	if reused, err := f.voice.reuse(c, identity); reused || err != nil {
		// 轮询已暂停，可以直接替换筛选条件，不必重载模型或丢弃队列。
		if v := f.voice; reused && !v.sameFilter(c) {
			v.disabled, v.words, v.muted = c.TTS.DisabledEvents, c.Blocklist, presentation.TTSMatcher(c.Blocklist)
		}
		return err
	}
	previous := f.StopVoice()
	voice, err := NewVoice(s, c.TTS, c.Proxy)
	if err != nil {
		return errors.Join(previous, err)
	}
	manager, err := tts.New(ctx, tts.Options{Voice: voice})
	if err != nil {
		return errors.Join(previous, err, voice.Close())
	}
	f.voice = &liveVoice{
		manager: manager, identity: identity, proxy: c.Proxy, volume: c.TTS.Volume,
		disabled: c.TTS.DisabledEvents, words: c.Blocklist, muted: presentation.TTSMatcher(c.Blocklist),
	}
	if snap, ok := f.source.current(); ok {
		previous = errors.Join(previous, f.voice.begin(ctx, f.source, snap))
	}
	return previous
}

func (v *liveVoice) begin(ctx context.Context, source outputSource, snap danmaku.Snapshot) error {
	var cursor VoiceCursor
	_, err := cursor.Read(source.history, snap.RoomID)
	if err == nil && source.stillCurrent(ctx, snap.RoomID) {
		v.cursor, v.applied = cursor, outputRevision{snap.RoomID, snap.Revision}
	}
	return err
}

func (f *LiveOutput) publish(ctx context.Context, source outputSource, snap danmaku.Snapshot, chat *panelChat, voice *liveVoice, report func(OutputErrors)) {
	target := outputRevision{snap.RoomID, snap.Revision}
	if chat != nil && (chat.applied != target || chat.expired(time.Now())) {
		f.publishChat(ctx, source, target, chat, report)
	}
	if voice != nil && voice.applied != target {
		f.publishVoice(ctx, source, target, voice, report)
	}
}

func (f *LiveOutput) publishChat(ctx context.Context, source outputSource, target outputRevision, chat *panelChat, report func(OutputErrors)) {
	if err := chat.advance(ctx, source.history, target.room); err != nil {
		report(OutputErrors{Overlay: err})
		return
	}
	content, err := chat.render(f.templates)
	report(OutputErrors{Templates: err})
	if !source.stillCurrent(ctx, target.room) {
		return
	}
	if err := f.panel.SetConfig(chat.compose(content)); err != nil {
		report(OutputErrors{Overlay: err})
		return
	}
	chat.content, chat.applied = content, target
}

func (f *LiveOutput) publishVoice(ctx context.Context, source outputSource, target outputRevision, voice *liveVoice, report func(OutputErrors)) {
	cursor := voice.cursor
	entries, err := cursor.Read(source.history, target.room)
	if !source.stillCurrent(ctx, target.room) {
		return
	}
	if err != nil {
		report(OutputErrors{Voice: err})
		return
	}
	voice.cursor, voice.applied = cursor, target
	voice.cursor.Speak(voice.manager, f.templates, entries, voice.disabled, voice.muted,
		func(err error) { report(OutputErrors{Templates: err}) }, func(err error) { report(OutputErrors{Voice: err}) })
}

func (f *LiveOutput) tick(ctx context.Context, source outputSource, chat *panelChat, voice *liveVoice, report func(OutputErrors)) {
	if ctx.Err() != nil {
		return
	}
	snap, ok := source.current()
	if !source.valid(snap) {
		f.stopPoll()
	}
	if voice != nil && voice.applied.room != 0 && (!ok || voice.applied.room != snap.RoomID) {
		voice.cursor, voice.applied = VoiceCursor{}, outputRevision{}
		report(OutputErrors{Voice: voice.manager.Stop()})
	}
	if chat != nil && chat.room != 0 && (!ok || chat.room != snap.RoomID) {
		chat.content, chat.applied = overlay.Config{}, outputRevision{}
		chat.room, chat.cursor, chat.entries, chat.reset = 0, ChatCursor{}, nil, false
		report(OutputErrors{Overlay: f.panel.SetConfig(chat.base)})
	}
	if !ok {
		return
	}
	if voice != nil {
		if err := voice.manager.Snapshot().LastError; err != nil && err.Error() != voice.lastError {
			voice.lastError = err.Error()
			report(OutputErrors{Voice: err})
		}
		if !voice.cursor.Ready(snap.RoomID) {
			report(OutputErrors{Voice: voice.begin(ctx, source, snap)})
			voice = nil
		}
	}
	f.publish(ctx, source, snap, chat, voice, report)
}

func (f *LiveOutput) watch(ctx context.Context, source outputSource, preview bool, chat *panelChat, voice *liveVoice) {
	defer close(f.done)
	defer f.stop()
	var exited, stopped <-chan struct{}
	if f.panel != nil {
		exited = f.panel.Done()
	}
	if voice != nil {
		stopped = voice.manager.Done()
	}
	var rotate, tick <-chan time.Time
	var previewTimer *time.Timer
	if preview {
		previewTimer = time.NewTimer(time.Until(f.previewChat.Next()))
		defer previewTimer.Stop()
		rotate = previewTimer.C
	}
	report := func(errs OutputErrors) {
		err := errs.Err()
		if err == nil || ctx.Err() != nil {
			return
		}
		if message := err.Error(); message != f.lastError {
			f.lastError = message
			logger.Warn("live output failed", "err", err)
			if f.Report != nil {
				f.Report(errs, preview && exited == nil)
			}
		}
	}
	// 交接期间已到期的轮询先执行一次，不因频繁保存而重新倒计时。
	if f.poll != nil {
		select {
		case <-f.poll.C:
			f.tick(ctx, source, chat, voice, report)
		default:
		}
	}
	for exited != nil || stopped != nil {
		if f.poll != nil {
			tick = f.poll.C
		} else {
			tick = nil
		}
		select {
		case <-ctx.Done():
			return
		case <-stopped:
			stopped, voice = nil, nil
		case <-exited:
			if previewTimer != nil {
				previewTimer.Stop()
			}
			err := f.panel.Err()
			if err == nil {
				err = errors.New(i18n.T(i18n.TUIOverlayUnexpectedExit))
			}
			exited, rotate, chat = nil, nil, nil
			// 即使终止原因与上一条运行错误相同，窗口也要收到预览已结束的状态。
			f.lastError = ""
			report(OutputErrors{Overlay: err})
			preview = false
		case <-rotate:
			cfg := f.panel.Snapshot()
			report(OutputErrors{Templates: f.previewChat.Apply(&cfg, time.Now(), f.templates)})
			report(OutputErrors{Overlay: f.panel.SetConfig(cfg)})
			previewTimer.Reset(time.Until(f.previewChat.Next()))
		case <-tick:
			f.tick(ctx, source, chat, voice, report)
		}
		if chat == nil && voice == nil {
			f.stopPoll()
		}
	}
}
