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

// LiveOutput 从历史库按修订读取；通常复用浮层快照，播报落后时按序补读。
// 命令协程负责配置和关闭；轮询只使用当前代次的输出和筛选条件。
type LiveOutput struct {
	Report  func(err error, previewEnded bool)
	Preview bool

	stop        context.CancelFunc
	done        chan struct{}
	panel       *overlay.Manager
	voice       *liveVoice
	templates   *presentation.TemplateSet
	previewChat overlay.ChatPreview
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
	clearQueue      chan chan error
	room            int64
	latest          uint64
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

// ClearVoiceQueue 中断当前播报并丢弃排队的消息，保留已经加载的音色和模型。
func (f *LiveOutput) ClearVoiceQueue() error {
	if f.voice == nil {
		return nil
	}
	result := make(chan error, 1)
	select {
	case f.voice.clearQueue <- result:
		return <-result
	case <-f.done:
		return f.voice.manager.Stop()
	case <-f.voice.manager.Done():
		return f.voice.manager.Stop()
	}
}

// 停止时一并跳过本轮还没入队的旧事件，由轮询协程独占游标。
func (v *liveVoice) clear(h *danmaku.History) error {
	err := v.manager.Stop()
	if v.room != 0 {
		latest, readErr := h.LatestSequence(v.room)
		if readErr != nil {
			v.room = 0
			return errors.Join(err, readErr)
		}
		v.latest = latest
	}
	return err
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
	f.previewChat = overlay.ChatPreview{}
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
	var blocked presentation.BlockMatcher
	// 异常退出的预览可能在本次配置中恢复为正常浮层。
	if c.Overlay.Enabled {
		blocked = c.Blocklist.DisplayMatcher()
	}
	base, panelErr := f.configurePanel(ctx, c.Overlay, room, blocked, executable)
	result := errors.Join(voiceErr, panelErr)
	if f.panel == nil && f.voice == nil {
		return result
	}
	var chat *panelChat
	if listening && f.panel != nil && !f.Preview && c.Overlay.Content != "status" {
		chat = &panelChat{base: base, limit: c.DanmakuLimit, disabled: c.OverlayDisabledEvents, blocked: blocked}
	}
	if (chat != nil || f.voice != nil) && f.templates == nil {
		templates, problems := presentation.LoadTemplates(s.Dir(), i18n.Language() == "en")
		f.templates = templates
		result = errors.Join(result, errors.Join(problems...))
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
	synth, player, err := NewVoice(s, c.TTS, c.Proxy)
	if err != nil {
		return errors.Join(previous, err)
	}
	manager, err := tts.New(ctx, tts.Options{Synthesizer: synth, Player: player})
	if err != nil {
		return errors.Join(previous, err, synth.Close(), player.Close())
	}
	f.voice = &liveVoice{
		manager: manager, generation: generation, identity: identity, proxy: c.Proxy, volume: c.TTS.Volume,
		disabled: c.TTS.DisabledEvents, words: c.Blocklist, muted: c.Blocklist.TTSMatcher(),
		clearQueue: make(chan chan error),
	}
	return previous
}

func (f *LiveOutput) configurePanel(ctx context.Context, settings overlay.Settings, room *domain.Room, blocked presentation.BlockMatcher, executable string) (overlay.Config, error) {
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
		f.previewChat = overlay.ChatPreview{}
		return overlay.Config{}, previous
	}
	base := settings.Config("")
	if f.Preview {
		base.SetPreviewChat(&f.previewChat, time.Now())
	} else {
		f.previewChat = overlay.ChatPreview{}
		if settings.Content != "danmaku" {
			base.Text, base.TextRoles = presentation.OverlayStatus(room, blocked)
		}
	}
	var err error
	if f.panel == nil {
		f.panel, err = overlay.Start(ctx, overlay.Options{Executable: executable, Config: base})
	} else if err = f.panel.SetConfig(base); err != nil {
		// 配置被拒绝时不能继续展示上一账号的内容。
		err = errors.Join(err, f.panel.Close())
		f.panel = nil
	}
	if err != nil {
		f.Preview = false
		f.previewChat = overlay.ChatPreview{}
	}
	return base, errors.Join(previous, err)
}

func (chat *panelChat) render(templates *presentation.TemplateSet, entries []danmaku.Event, report func(error)) overlay.Config {
	cfg := chat.base
	withSpeakers := cfg.Backend == overlay.BackendGPUI
	text, roles, messages, err := templates.OverlayLines(entries, chat.disabled, chat.blocked, chat.limit, withSpeakers)
	if err != nil {
		report(err)
	}
	cfg.AppendChat(text, roles, messages)
	return cfg
}

const voiceBatch = 64

// 先消费本批序号，避免已屏蔽、被中止或队列满的事件下次重播。
func (v *liveVoice) speak(templates *presentation.TemplateSet, entries []danmaku.Event, report func(error)) {
	if len(entries) == 0 {
		return
	}
	v.latest = entries[len(entries)-1].Sequence
	for _, e := range entries {
		if e.Deleted || !presentation.Enabled(v.disabled, e) || v.muted.Blocks(e) {
			continue
		}
		rendered, err := templates.RenderTTS(e)
		report(err)
		text := presentation.PlainText(rendered, tts.MaxTextRunes-1)
		if text == "" {
			continue
		}
		switch err := v.manager.Enqueue(text); err {
		case tts.ErrClosed, tts.ErrStopping:
			return
		case nil, tts.ErrQueueFull:
		default:
			report(err)
		}
	}
}

func (f *LiveOutput) publish(h *danmaku.History, room int64, chat *panelChat, voice *liveVoice, report func(error)) (uint64, error) {
	if chat != nil {
		// 浮层始终展示最新快照，即使播报尚未追上。
		count := max(voiceBatch, min(overlay.MaxChatMessages, chat.limit))
		entries, err := h.Page(room, 0, count)
		if err != nil {
			return 0, err
		}
		report(f.panel.SetConfig(chat.render(f.templates, entries, report)))
		if voice == nil {
			return 0, nil
		}
		if voice.room != room {
			voice.room, voice.latest = room, 0
			if len(entries) != 0 {
				voice.latest = entries[0].Sequence
			}
			return 0, nil
		}
		// 先渲染，再复用最新的一页；未读消息超过一批时改从旧游标向前读。
		unread := 0
		for unread < len(entries) && entries[unread].Sequence > voice.latest {
			unread++
		}
		if unread > voiceBatch || (unread == count && entries[unread-1].Sequence > voice.latest+1) {
			return entries[0].Sequence, nil
		}
		slices.Reverse(entries[:unread])
		voice.speak(f.templates, entries[:unread], report)
		return 0, nil
	}
	if voice.room != room {
		latest, err := h.LatestSequence(room)
		if err == nil {
			voice.room, voice.latest = room, latest
		}
		return 0, err
	}
	return voice.read(h, 0, f.templates, report)
}

func (v *liveVoice) read(h *danmaku.History, through uint64, templates *presentation.TemplateSet, report func(error)) (uint64, error) {
	entries, next, err := h.NextEvents(v.room, v.latest, through, voiceBatch)
	if err != nil {
		return 0, err
	}
	v.speak(templates, entries, report)
	return next, nil
}

func (f *LiveOutput) watch(ctx context.Context, l *danmaku.Listener, h *danmaku.History, generation uint64, preview bool, chat *panelChat, voice *liveVoice) {
	defer close(f.done)
	defer f.stop()
	var exited, stopped <-chan struct{}
	var clearQueue <-chan chan error
	if f.panel != nil {
		exited = f.panel.Done()
	}
	if voice != nil {
		stopped, clearQueue = voice.manager.Done(), voice.clearQueue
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
		poll = time.NewTicker(500 * time.Millisecond)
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
		case result := <-clearQueue:
			result <- voice.clear(h)
		case <-stopped:
			stopped, clearQueue, voice = nil, nil, nil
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
			cfg.SetPreviewChat(&f.previewChat, time.Now())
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
			through, err := f.publish(h, snap.RoomID, chat, voice, report)
			for through != 0 && ctx.Err() == nil {
				select {
				case result := <-clearQueue:
					result <- voice.clear(h)
					through = 0
					continue
				case <-stopped:
					through = 0
					continue
				default:
				}
				// 每批释放读事务并检查目标，后到的消息留给下次轮询。
				next := l.Snapshot()
				if next.Generation != generation || next.RoomID != snap.RoomID {
					break
				}
				through, err = voice.read(h, through, f.templates, report)
			}
			if err != nil {
				report(err)
			} else if through == 0 {
				prev = snap
			}
		}
	}
}
