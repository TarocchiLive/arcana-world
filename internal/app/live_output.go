package app

import (
	"context"
	"errors"
	"slices"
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
	Report       func(err error, previewEnded bool)
	OverlayMoved func(id uint64, x, y float64)
	Preview      bool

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

// 播报游标由轮询协程独占。重新配置浮层不重播历史，替换播报器则重新建立基线。
type liveVoice struct {
	manager         *tts.Manager
	identity, proxy string
	volume          int
	disabled        []string
	words           presentation.Blocklist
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

func (f *LiveOutput) panelRunning() bool {
	if f.panel == nil {
		return false
	}
	select {
	case <-f.panel.Done():
		return false
	default:
		return true
	}
}

// Previewing 区分命令请求的预览与依然在运行的预览，不让轮询协程改写 Preview。
func (f *LiveOutput) Previewing() bool { return f.Preview && f.panelRunning() }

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

func (f *LiveOutput) Close() error {
	f.pause()
	f.stopPoll()
	err := f.StopVoice()
	if f.panel != nil {
		err = errors.Join(err, f.panel.Close())
	}
	*f = LiveOutput{Report: f.Report, OverlayMoved: f.OverlayMoved}
	return err
}

// 调用方已核对数据源。仅音量变化时保留当前播放、队列和游标。
func (v *liveVoice) reuse(c *config.Config, identity string) (bool, error) {
	if v == nil || v.identity != identity || v.proxy != c.Proxy ||
		!slices.Equal(v.disabled, c.TTS.DisabledEvents) || !v.words.Equal(c.Blocklist) {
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

func (f *LiveOutput) Configure(ctx context.Context, s *store.Store, c config.Config, room *domain.Room, l *danmaku.Listener, h *danmaku.History, speak bool, executable string) error {
	if err := ctx.Err(); err != nil {
		return errors.Join(err, f.Close())
	}
	source := newOutputSource(&c, room, l, h)
	settings := newPanelSettings(&c, room, f.Preview, executable)
	f.Preview = settings.preview
	var identity string
	if speak && source.listener != nil {
		identity = c.TTS.Identity()
	}
	if source == f.source && settings.equal(f.settings) && settings.enabled == f.panelRunning() && f.watching() {
		if !speak || source.listener == nil {
			if f.voice == nil {
				return nil
			}
		} else if reused, err := f.voice.reuse(&c, identity); reused || err != nil {
			return err
		}
	}

	f.pause()
	if err := ctx.Err(); err != nil {
		return errors.Join(err, f.Close())
	}
	source = newOutputSource(&c, room, l, h)
	speak = speak && source.listener != nil
	if speak && identity == "" {
		identity = c.TTS.Identity()
	}
	var result error
	changed := !source.sameRoom(f.source)
	if changed {
		result = f.StopVoice()
		f.chat = nil
		f.lastError = ""
	}
	f.source = source
	needsChat := settings.enabled && (settings.preview || source.listener != nil && settings.content != "status")
	if (needsChat || speak) && f.templates == nil {
		templates, problems := presentation.LoadTemplates(s.Dir(), i18n.Language() == "en")
		f.templates = templates
		result = errors.Join(result, errors.Join(problems...))
	}
	// 先建立播报基线，避免把等待浮层启动期间收到的弹幕当成历史。
	result = errors.Join(result, f.configureVoice(ctx, s, &c, identity, speak))
	if changed || !settings.equal(f.settings) || settings.enabled != f.panelRunning() {
		chat, err := f.configurePanel(ctx, settings, source)
		f.chat, f.settings = chat, settings
		result = errors.Join(result, err)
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
		go f.watch(poll, source, f.Preview, f.chat, f.voice)
	}
	return result
}

func (f *LiveOutput) configureVoice(ctx context.Context, s *store.Store, c *config.Config, identity string, speak bool) error {
	if !speak {
		return f.StopVoice()
	}
	if reused, err := f.voice.reuse(c, identity); reused || err != nil {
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
		disabled: c.TTS.DisabledEvents, words: c.Blocklist, muted: c.Blocklist.TTSMatcher(),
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

func (f *LiveOutput) publish(ctx context.Context, source outputSource, snap danmaku.Snapshot, chat *panelChat, voice *liveVoice, report func(error)) {
	target := outputRevision{snap.RoomID, snap.Revision}
	if chat != nil && (chat.applied != target || chat.expired(time.Now())) {
		f.publishChat(ctx, source, target, chat, report)
	}
	if voice != nil && voice.applied != target {
		f.publishVoice(ctx, source, target, voice, report)
	}
}

func (f *LiveOutput) publishChat(ctx context.Context, source outputSource, target outputRevision, chat *panelChat, report func(error)) {
	if err := chat.advance(ctx, source.history, target.room); err != nil {
		report(err)
		return
	}
	content, err := chat.render(f.templates)
	report(err)
	if !source.stillCurrent(ctx, target.room) {
		return
	}
	if err := f.panel.SetConfig(chat.compose(content)); err != nil {
		report(err)
		return
	}
	chat.content, chat.applied = content, target
}

func (f *LiveOutput) publishVoice(ctx context.Context, source outputSource, target outputRevision, voice *liveVoice, report func(error)) {
	cursor := voice.cursor
	entries, err := cursor.Read(source.history, target.room)
	if !source.stillCurrent(ctx, target.room) {
		return
	}
	if err != nil {
		report(err)
		return
	}
	voice.cursor, voice.applied = cursor, target
	voice.cursor.Speak(voice.manager, f.templates, entries, voice.disabled, voice.muted, report, report)
}

func (f *LiveOutput) tick(ctx context.Context, source outputSource, chat *panelChat, voice *liveVoice, report func(error)) {
	if ctx.Err() != nil {
		return
	}
	snap, ok := source.current()
	if !source.valid(snap) {
		f.stopPoll()
	}
	if voice != nil && voice.applied.room != 0 && (!ok || voice.applied.room != snap.RoomID) {
		voice.cursor, voice.applied = VoiceCursor{}, outputRevision{}
		report(voice.manager.Stop())
	}
	if chat != nil && chat.room != 0 && (!ok || chat.room != snap.RoomID) {
		chat.content, chat.applied = overlay.Config{}, outputRevision{}
		chat.room, chat.cursor, chat.entries, chat.reset = 0, ChatCursor{}, nil, false
		report(f.panel.SetConfig(chat.base))
	}
	if !ok {
		return
	}
	if voice != nil {
		if err := voice.manager.Snapshot().LastError; err != nil && err.Error() != voice.lastError {
			voice.lastError = err.Error()
			report(err)
		}
		if !voice.cursor.Ready(snap.RoomID) {
			report(voice.begin(ctx, source, snap))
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
	report := func(err error) {
		if err == nil || ctx.Err() != nil {
			return
		}
		if message := err.Error(); message != f.lastError {
			f.lastError = message
			logger.Warn("live output failed", "err", err)
			if f.Report != nil {
				f.Report(err, preview && exited == nil)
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
			report(err)
			preview = false
		case <-rotate:
			cfg := f.panel.Snapshot()
			report(f.previewChat.Apply(&cfg, time.Now(), f.templates))
			report(f.panel.SetConfig(cfg))
			previewTimer.Reset(time.Until(f.previewChat.Next()))
		case <-tick:
			f.tick(ctx, source, chat, voice, report)
		}
		if chat == nil && voice == nil {
			f.stopPoll()
		}
	}
}
