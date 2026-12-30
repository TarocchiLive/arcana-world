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

// LiveOutput 从历史库按修订读取，浮层和播报共享一次查询。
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
}

// 播报游标由轮询协程独占。重新配置浮层不重播历史，替换播报器则重新建立基线。
type liveVoice struct {
	manager         *tts.Manager
	generation      uint64
	identity, proxy string
	volume          int
	disabled        []string
	words           presentation.Blocklist
	muted           presentation.BlockMatcher
	cursor          VoiceCursor
	lastError       string
}

// panelChat 只保留合成弹幕快照所需的静态内容，避免每次更新重新编码显示器选择。
type panelChat struct {
	base     overlay.Config
	limit    int
	disabled []string
	blocked  presentation.BlockMatcher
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

func (f *LiveOutput) Close() error {
	f.pause()
	err := f.StopVoice()
	f.Preview = false
	f.previewChat = presentation.ChatPreview{}
	f.templates = nil
	if f.panel != nil {
		err = errors.Join(err, f.panel.Close())
		f.panel = nil
	}
	return err
}

func (f *LiveOutput) Configure(ctx context.Context, s *store.Store, c config.Config, room *domain.Room, l *danmaku.Listener, h *danmaku.History, speak bool, executable string) error {
	f.pause()
	if err := ctx.Err(); err != nil {
		return errors.Join(err, f.Close())
	}
	var source danmaku.Snapshot
	if l != nil && h != nil && !c.DanmakuDisabled && c.ActiveUID != "" {
		source = l.Snapshot()
	}
	listening := source.AccountUID != "" && source.AccountUID == c.ActiveUID
	voiceErr := f.configureVoice(ctx, s, &c, source.Generation, speak && listening)
	var templateErr error
	needsChat := c.Overlay.Enabled && (f.Preview || listening && c.Overlay.Content != "status")
	if (needsChat || f.voice != nil) && f.templates == nil {
		templates, problems := presentation.LoadTemplates(s.Dir(), i18n.Language() == "en")
		f.templates = templates
		templateErr = errors.Join(problems...)
	}
	base, panelErr := f.configurePanel(ctx, c.Overlay, room, executable, c.Proxy)
	result := errors.Join(voiceErr, templateErr, panelErr)
	if f.panel == nil && f.voice == nil {
		return result
	}
	var chat *panelChat
	if listening && f.panel != nil && !f.Preview && c.Overlay.Content != "status" {
		chat = &panelChat{base: base, limit: c.DanmakuLimit, disabled: c.OverlayDisabledEvents, blocked: c.Blocklist.DisplayMatcher()}
	}
	poll, cancel := context.WithCancel(ctx)
	f.stop, f.done = cancel, make(chan struct{})
	go f.watch(poll, l, h, source.Generation, f.Preview, chat, f.voice)
	return result
}

func (f *LiveOutput) configureVoice(ctx context.Context, s *store.Store, c *config.Config, generation uint64, speak bool) error {
	if !speak {
		return f.StopVoice()
	}
	identity := c.TTS.Identity()
	if v := f.voice; v != nil && v.generation == generation && v.identity == identity && v.proxy == c.Proxy && v.volume == c.TTS.Volume &&
		slices.Equal(v.disabled, c.TTS.DisabledEvents) && v.words.Equal(c.Blocklist) && v.manager.Snapshot().Phase != tts.PhaseClosed {
		return nil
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
		manager: manager, generation: generation, identity: identity, proxy: c.Proxy, volume: c.TTS.Volume,
		disabled: c.TTS.DisabledEvents, words: c.Blocklist, muted: c.Blocklist.TTSMatcher(),
	}
	return previous
}

func (f *LiveOutput) configurePanel(ctx context.Context, settings overlay.Settings, room *domain.Room, executable, proxy string) (overlay.Config, error) {
	var previous error
	if f.panel != nil {
		switch {
		case !f.panelRunning():
			// 退出原因由轮询报告。已经回收的进程不能复用，也不再返回旧故障。
			f.panel = nil
			f.Preview = false
		case !settings.Enabled || f.panel.Snapshot().Backend != settings.Backend:
			previous = f.panel.Close()
			f.panel = nil
		}
	}
	if !settings.Enabled {
		f.Preview = false
		f.previewChat = presentation.ChatPreview{}
		return overlay.Config{}, previous
	}
	base := settings.Config("")
	if f.Preview {
		previous = errors.Join(previous, f.previewChat.Apply(&base, time.Now(), f.templates))
	} else {
		f.previewChat = presentation.ChatPreview{}
		if settings.Content != "danmaku" {
			base.CopyChatContent(presentation.OverlayStatus(room))
		}
	}
	var err error
	if f.panel == nil {
		f.panel, err = StartOverlay(ctx, overlay.Options{Executable: executable, Config: base, Moved: f.OverlayMoved}, proxy)
	} else if err = f.panel.SetConfig(base); err != nil {
		// 配置被拒绝时不能继续展示上一账号的内容。
		err = errors.Join(err, f.panel.Close())
		f.panel = nil
	}
	if err != nil {
		f.Preview = false
		f.previewChat = presentation.ChatPreview{}
	}
	return base, errors.Join(previous, err)
}

func (chat *panelChat) render(templates *presentation.TemplateSet, entries []danmaku.Event, report func(error)) overlay.Config {
	cfg := chat.base
	withSpeakers := cfg.Backend == overlay.BackendGPUI
	content, err := templates.OverlayLines(entries, chat.disabled, chat.blocked, chat.limit, withSpeakers)
	if err != nil {
		report(err)
	}
	cfg.AppendChat(content)
	return cfg
}

const voiceBatch = 64

// VoiceCursor 在房间切换或播报器重启时建立基线，禁止重播历史。
// 终端任务在副本上读取，代次仍有效时才接收新游标。
type VoiceCursor struct {
	room   int64
	latest uint64
}

func (v VoiceCursor) Ready(room int64) bool { return v.room == room && room > 0 }

func (v *VoiceCursor) Read(h *danmaku.History, room int64) ([]danmaku.Event, error) {
	if !v.Ready(room) {
		latest, err := h.LatestSequence(room)
		if err == nil {
			v.room, v.latest = room, latest
		}
		return nil, err
	}
	entries, err := h.PageAfter(room, 0, v.latest, voiceBatch)
	if err == nil && len(entries) != 0 {
		v.latest = entries[0].Sequence
	}
	return entries, err
}

// 与浮层共用一次查询时，从完整快照切出新事件。入队前推进游标，避免被中止、屏蔽或队列满的消息重播。
func (v *VoiceCursor) fresh(room int64, entries []danmaku.Event) []danmaku.Event {
	if v.room != room {
		v.room, v.latest = room, 0
		if len(entries) != 0 {
			v.latest = entries[0].Sequence
		}
		return nil
	}
	count := 0
	for count < min(len(entries), voiceBatch) && entries[count].Sequence > v.latest {
		count++
	}
	if count != 0 {
		v.latest = entries[0].Sequence
	}
	return entries[:count]
}

// Speak 按接收顺序交付本批消息。模板错误不影响回退文本，但与播放错误分开提示。
func (v VoiceCursor) Speak(manager *tts.Manager, templates *presentation.TemplateSet, entries []danmaku.Event, disabled []string, muted presentation.BlockMatcher, templateError, playbackError func(error)) {
	for _, e := range slices.Backward(entries) {
		if e.RoomID != v.room || e.Deleted || !presentation.Enabled(disabled, e) || muted.Blocks(e) {
			continue
		}
		rendered, err := templates.RenderTTS(e)
		if err != nil {
			templateError(err)
		}
		text := presentation.PlainText(rendered, tts.MaxTextRunes-1)
		if text == "" {
			continue
		}
		switch err := manager.Enqueue(text); err {
		case tts.ErrClosed, tts.ErrStopping:
			return
		case nil, tts.ErrQueueFull:
		default:
			playbackError(err)
		}
	}
}

func (f *LiveOutput) publish(h *danmaku.History, room int64, chat *panelChat, voice *liveVoice, report func(error)) error {
	var entries []danmaku.Event
	var err error
	if chat == nil {
		entries, err = voice.cursor.Read(h, room)
	} else {
		// 浮层仍需回看被撤回、被屏蔽的历史记录，即使本批只有一条新增。
		count := max(voiceBatch, min(overlay.MaxChatMessages, chat.limit))
		entries, err = h.Page(room, 0, count)
		if err == nil {
			report(f.panel.SetConfig(chat.render(f.templates, entries, report)))
			if voice != nil {
				entries = voice.cursor.fresh(room, entries)
			}
		}
	}
	if err == nil && voice != nil {
		voice.cursor.Speak(voice.manager, f.templates, entries, voice.disabled, voice.muted, report, report)
	}
	return err
}

func (f *LiveOutput) watch(ctx context.Context, l *danmaku.Listener, h *danmaku.History, generation uint64, preview bool, chat *panelChat, voice *liveVoice) {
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
	var poll *time.Ticker
	if preview {
		previewTimer = time.NewTimer(time.Until(f.previewChat.Next()))
		defer previewTimer.Stop()
		rotate = previewTimer.C
	}
	if voice != nil || chat != nil {
		poll = time.NewTicker(ChatRefreshInterval)
		defer poll.Stop()
		tick = poll.C
	}
	var prev danmaku.Snapshot
	var lastError string
	report := func(err error) {
		if err == nil || ctx.Err() != nil {
			return
		}
		if message := err.Error(); message != lastError {
			lastError = message
			logger.Warn("live output failed", "err", err)
			if f.Report != nil {
				f.Report(err, preview && exited == nil)
			}
		}
	}
	for exited != nil || stopped != nil {
		select {
		case <-ctx.Done():
			return
		case <-stopped:
			stopped, voice = nil, nil
			if chat == nil {
				poll.Stop()
				tick = nil
			}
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
			lastError = ""
			report(err)
			preview = false
		case <-rotate:
			cfg := f.panel.Snapshot()
			report(f.previewChat.Apply(&cfg, time.Now(), f.templates))
			report(f.panel.SetConfig(cfg))
			previewTimer.Reset(time.Until(f.previewChat.Next()))
		case <-tick:
			if voice != nil {
				// Manager 保留最后一次失败；不要在之后的浮层或历史错误间反复提示。
				if err := voice.manager.Snapshot().LastError; err != nil {
					if message := err.Error(); message != voice.lastError {
						voice.lastError = message
						report(err)
					}
				}
			}
			snap := l.Snapshot()
			if snap.Generation != generation {
				if !preview {
					return
				}
				// 停止读取旧弹幕代次，独立的示例轮播不随其结束。
				poll.Stop()
				tick = nil
				continue
			}
			if snap.RoomID == 0 || snap.RoomID == prev.RoomID && snap.Revision == prev.Revision {
				continue
			}
			if err := f.publish(h, snap.RoomID, chat, voice, report); err != nil {
				report(err)
				continue
			}
			prev = snap
		}
	}
}
