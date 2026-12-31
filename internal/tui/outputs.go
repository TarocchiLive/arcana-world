package tui

import (
	"context"
	"errors"
	"fmt"
	"maps"
	"slices"
	"sync"

	"arcana-world/internal/app"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay/style"
	"arcana-world/internal/tts/models"
	"arcana-world/internal/tts/provider"
	tea "charm.land/bubbletea/v2"
)

// outputsUI 把界面状态整理成输出请求，由后台命令逐个应用，不阻塞事件循环。
type outputsUI struct {
	feed   app.LiveOutput // 配置和关闭须持有 mu；状态查询和中断播报不受限制。
	mu     sync.Mutex
	ctx    context.Context
	cancel context.CancelFunc
	events chan app.OutputErrors

	sent                   outputsRequest
	inflight               bool
	preview                bool
	executable             string
	lastOverlay, lastVoice string // 已提示的错误，避免重复打扰。
}

// outputsRequest 附带监听来源，监听换代或就绪后也会重新应用。
type outputsRequest struct {
	app.OutputRequest
	source     danmaku.Snapshot // 只含来源字段。
	voiceEpoch uint64           // 密钥更新后递增，强制重建播报器。
}

type outputsAppliedMsg struct {
	errs       app.OutputErrors
	wasRunning bool
}

type outputEventMsg app.OutputErrors

func (o *outputsUI) init(ctx context.Context) {
	o.ctx, o.cancel = context.WithCancel(ctx)
	o.events = make(chan app.OutputErrors, 4)
	// 轮询协程不等待界面，积压时丢弃最早的提示。
	o.feed.Report = func(errs app.OutputErrors, _ bool) {
		for {
			select {
			case o.events <- errs:
				return
			default:
			}
			select {
			case <-o.events:
			default:
			}
		}
	}
}

// ConfigureOverlay 在 Init 前配置原生子进程；开关仅影响本次会话。
func (m *Model) ConfigureOverlay(executable string, enabled bool) error {
	if m.initialized {
		return errors.New("overlay must be configured before model initialization")
	}
	m.outputs.executable, m.overlayEnabled = executable, enabled
	return nil
}

func sameRoom(a, b *app.OutputRequest) bool {
	if a.Room == nil || b.Room == nil {
		return a.Room == b.Room
	}
	return a.Room.ID == b.Room.ID && a.Room.Title == b.Room.Title && a.Room.Live == b.Room.Live
}

func sameOverlay(a, b style.Settings) bool {
	return a.Enabled == b.Enabled && a.Content == b.Content && a.Appearance == b.Appearance &&
		a.MessageExpiryEnabled == b.MessageExpiryEnabled && a.MessageLifetimeSeconds == b.MessageLifetimeSeconds &&
		(a.Displays == nil) == (b.Displays == nil) && slices.Equal(a.Displays, b.Displays)
}

func sameVoice(a, b provider.Settings) bool {
	return a.Provider == b.Provider && maps.EqualFunc(a.Providers, b.Providers, maps.Equal[map[string]string, map[string]string])
}

func (r *outputsRequest) equal(other *outputsRequest) bool {
	a, b := &r.Config, &other.Config
	if r.Appearance != other.Appearance && (r.Appearance == nil || other.Appearance == nil || *r.Appearance != *other.Appearance) {
		return false
	}
	return r.Speak == other.Speak && r.Preview == other.Preview && r.voiceEpoch == other.voiceEpoch && r.source == other.source &&
		r.Listener == other.Listener && r.History == other.History && sameRoom(&r.OutputRequest, &other.OutputRequest) &&
		a.ActiveUID == b.ActiveUID && a.Proxy == b.Proxy && a.DanmakuDisabled == b.DanmakuDisabled && a.DanmakuLimit == b.DanmakuLimit &&
		a.TTS.Volume == b.TTS.Volume && sameVoice(a.TTS, b.TTS) && slices.Equal(a.TTS.DisabledEvents, b.TTS.DisabledEvents) &&
		slices.Equal(a.OverlayDisabledEvents, b.OverlayDisabledEvents) && a.Blocklist.Equal(b.Blocklist) && sameOverlay(a.Overlay, b.Overlay)
}

// speaking 表示应当实时播报；语音任务和密钥保存期间让出播报器。
func (m *Model) speaking() bool { return m.tts.enabled && !m.tts.secretSaving && m.voiceJob == nil }

func (m *Model) wantOutputs() outputsRequest {
	speak := m.speaking()
	if !m.overlayEnabled && !speak {
		return outputsRequest{}
	}
	r := outputsRequest{OutputRequest: app.OutputRequest{
		Store: m.store, Config: m.config, Room: m.room, Speak: speak,
		Preview: m.outputs.preview, Executable: m.outputs.executable, Appearance: m.overlayAppearancePreview,
	}}
	r.Config.Overlay.Enabled = m.overlayEnabled
	if speak {
		r.voiceEpoch = m.tts.epoch
	}
	if c := m.chat; c != nil && c.listener != nil {
		r.Listener, r.History = c.listener, c.history
		s := c.listener.Snapshot()
		r.source = danmaku.Snapshot{RoomID: s.RoomID, AccountUID: s.AccountUID, Generation: s.Generation}
		if s.Phase == danmaku.PhaseDisabled {
			r.source.Phase = s.Phase
		}
	}
	return r
}

// syncOutputs 每次只应用一个请求。期间的连续修改在完成后合并，失败后等请求变化才重试。
func (m *Model) syncOutputs() tea.Cmd {
	o := &m.outputs
	m.syncVoiceProvider()
	if o.preview && (m.page != overlayPage || !m.overlayEnabled) {
		o.preview = false
	}
	if o.inflight {
		return nil
	}
	want := m.wantOutputs()
	if want.equal(&o.sent) {
		// 实时播报此时已经释放，等待中的语音任务可以开始。
		m.startVoiceJob()
		return nil
	}
	if want.Room != nil {
		room := *want.Room
		want.Room = &room
	}
	restart := want.Speak && o.sent.Speak && want.voiceEpoch != o.sent.voiceEpoch
	if restart || want.Speak != o.sent.Speak || !sameVoice(want.Config.TTS, o.sent.Config.TTS) {
		o.lastVoice = ""
	}
	wasRunning := o.feed.Status().Running
	o.sent, o.inflight = want, true
	return func() tea.Msg {
		o.mu.Lock()
		defer o.mu.Unlock()
		if o.ctx.Err() != nil {
			return nil
		}
		var stopped error
		if restart {
			stopped = o.feed.StopVoice()
		}
		errs := o.feed.Configure(o.ctx, want.OutputRequest)
		errs.Voice = errors.Join(stopped, errs.Voice)
		return outputsAppliedMsg{errs: errs, wasRunning: wasRunning}
	}
}

func (m *Model) handleOutputsApplied(msg outputsAppliedMsg) {
	o := &m.outputs
	o.inflight = false
	status := o.feed.Status()
	if err := msg.errs.Err(); err != nil {
		logger.Error("outputs apply failed", "err", err)
	} else {
		logger.Debug("outputs applied", "overlay", status.Running, "voice", status.Voice != nil)
	}
	if status.Running && !msg.wasRunning {
		m.log(i18n.T(i18n.TUILogOverlayStarted))
	}
	if msg.errs.Overlay == nil && (status.Running || !o.sent.Config.Overlay.Enabled) {
		o.lastOverlay = ""
	}
	m.reportOutputs(msg.errs)
	o.settlePreview(status)
}

// 仅由一个命令消费输出事件；Init 防止重复进入。
func (m *Model) watchOutputs() tea.Cmd {
	events, done := m.outputs.events, m.outputs.ctx.Done()
	return func() tea.Msg {
		select {
		case errs := <-events:
			return outputEventMsg(errs)
		case <-done:
			return nil
		}
	}
}

func (m *Model) handleOutputEvent(msg outputEventMsg) tea.Cmd {
	m.reportOutputs(app.OutputErrors(msg))
	if o := &m.outputs; !o.inflight {
		o.settlePreview(o.feed.Status())
	}
	return m.watchOutputs()
}

// 浮层退出会一并结束示例。同时改写已应用的请求，避免因此自动重启浮层。
func (o *outputsUI) settlePreview(status app.OutputStatus) {
	if o.sent.Preview && !status.Preview {
		o.preview, o.sent.Preview = false, false
	}
}

func (m *Model) reportOutputs(errs app.OutputErrors) {
	if errs.Templates != nil {
		m.warnOutputTemplates(errs.Templates)
	}
	if errs.Overlay != nil {
		// 浮层错误已是完整的本地化提示，不再套用前缀模板。
		if text := m.safe(errs.Overlay.Error()); text != m.outputs.lastOverlay {
			m.outputs.lastOverlay = text
			m.warn(text)
		}
	}
	m.ttsError(errs.Voice)
}

func (m *Model) warnOutputTemplates(err error) {
	prior := ""
	if m.notification.persistent && !m.notification.dismissed {
		prior = m.notification.text + "\n\n"
	}
	m.warn(err.Error())
	m.notification.text = prior + m.safe(err.Error())
	m.notification.persistent = true
	m.noticeLayer = floatingLayer{}
}

func (m *Model) ttsError(err error) {
	if err == nil {
		return
	}
	detail := m.safe(err.Error())
	if m.outputs.lastVoice == detail {
		return
	}
	m.outputs.lastVoice = detail
	m.warn(fmt.Sprintf(i18n.T(i18n.TTSLogFailed), detail))
}

func (m *Model) overlayState() i18n.Key {
	o := &m.outputs
	running := o.feed.Status().Running
	switch {
	case running && m.overlayEnabled:
		return i18n.TUIOverlayRunning
	case running:
		return i18n.TUIOverlayStopping
	case !m.overlayEnabled:
		return i18n.TUIOverlayOff
	case o.inflight || !o.sent.Config.Overlay.Enabled:
		return i18n.TUIOverlayStarting
	default:
		return i18n.TUIOverlayFailed
	}
}

// haltOutputs 结束语音任务，并通知播报和浮层停止，不等待它们退出。
func (m *Model) haltOutputs() {
	m.stopVoiceJob()
	m.outputs.cancel()
}

// closeOutputs 在 haltOutputs 之后等待辅助进程全部退出。
func (m *Model) closeOutputs() error {
	m.outputs.mu.Lock()
	defer m.outputs.mu.Unlock()
	return m.outputs.feed.Close()
}

// voiceJob 是试听、安装或校验模型的一次性任务，与实时播报互斥，独立于账号。
type voiceJob struct {
	action, provider string
	ctx              context.Context
	cancel           context.CancelFunc
	run              func(context.Context, func(models.Progress)) error
	done             chan struct{} // 播报器释放、任务启动后才创建。

	mu       sync.Mutex
	progress models.Progress // 只保留最新值，不让下载等待界面。
	err      error           // done 关闭后可读。
}

func (j *voiceJob) preview() bool { return j != nil && j.action == "tts-preview" }
func (j *voiceJob) model() bool   { return j != nil && j.action != "tts-preview" }

func (j *voiceJob) snapshot() models.Progress {
	j.mu.Lock()
	defer j.mu.Unlock()
	return j.progress
}

// 任务登记后 speaking 即为 false；syncOutputs 确认播报器释放后才真正启动。
func (m *Model) beginVoiceJob(action string) {
	settings, proxy, appDir, credentials := m.config.TTS, m.config.Proxy, m.appDir, m.store
	job := &voiceJob{action: action, provider: settings.Provider, progress: models.Progress{Stage: "installing"}}
	if action == "tts-model-verify" {
		job.progress.Stage = "verifying"
	}
	job.ctx, job.cancel = context.WithCancel(m.ctx)
	job.run = func(ctx context.Context, progress func(models.Progress)) error {
		if err := ctx.Err(); err != nil {
			return err
		}
		var task *app.VoiceJob
		var err error
		if job.preview() {
			// 密钥环可能等待系统授权，只在任务协程中读取。
			task, err = app.NewPreviewJob(credentials, settings, proxy)
		} else {
			task, err = app.NewModelJob(appDir, proxy, job.provider, action == "tts-model-install-confirmed")
		}
		if err != nil {
			return err
		}
		return task.Run(ctx, progress)
	}
	m.voiceJob = job
}

func (m *Model) startVoiceJob() {
	job := m.voiceJob
	if job == nil || job.done != nil {
		return
	}
	job.done = make(chan struct{})
	go func() {
		defer close(job.done)
		defer job.cancel()
		job.err = job.run(job.ctx, func(p models.Progress) {
			job.mu.Lock()
			job.progress = p
			job.mu.Unlock()
		})
	}()
}

func (m *Model) pollVoiceJob() {
	if job := m.voiceJob; job != nil && job.done != nil {
		select {
		case <-job.done:
			m.voiceJob = nil
			m.finishVoiceJob(job)
		default:
		}
	}
	m.refreshTTSModelChoices()
}

func (m *Model) finishVoiceJob(job *voiceJob) {
	if job.model() {
		m.tts.modelStatus = models.Inspect(m.appDir, m.config.TTS.Provider)
	}
	switch {
	case errors.Is(job.err, context.Canceled):
		m.log(i18n.T(i18n.TTSModelCanceled))
	case job.err != nil && job.preview():
		logger.Error("voice preview failed", "err", job.err)
		m.ttsError(job.err)
	case job.err != nil:
		logger.Error("voice model job failed", "action", job.action, "provider", job.provider, "err", job.err)
		m.warn(fmt.Sprintf(i18n.T(i18n.TTSModelFailed), m.safe(job.err.Error())))
	case job.action == "tts-model-verify":
		m.log(i18n.T(i18n.TTSModelVerifyDone))
	case job.model():
		m.log(i18n.T(i18n.TTSModelDone))
	}
}

func (m *Model) stopVoiceJob() {
	job := m.voiceJob
	if job == nil {
		return
	}
	job.cancel()
	if job.done != nil {
		<-job.done
	}
	m.voiceJob = nil
}
