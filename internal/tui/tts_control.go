package tui

import (
	"errors"
	"fmt"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/tts"
	"arcana-world/internal/tts/models"
	tea "charm.land/bubbletea/v2"
)

type ttsUI struct {
	enabled              bool
	secretSaving         bool
	epoch                uint64
	provider             string // modelStatus 对应的供应商。
	modelStatus          models.Status
	modelPromptShown     map[string]bool
	modelConfirmProvider string
}

// ConfigureTTS 在模型初始化前设置仅限本次会话的覆盖值。
func (m *Model) ConfigureTTS(enabled bool) error {
	if m.initialized || m.ttsOverride != nil {
		return errors.New("TTS must be configured once before model initialization")
	}
	m.ttsOverride = &enabled
	m.tts.enabled = enabled
	return nil
}

func (m *Model) performTTS(action string) tea.Cmd {
	if m.ttsOverride != nil && (action == "tts-toggle" || action == "tts-preview" && !*m.ttsOverride) {
		rejectAction("tts overridden by command line for this session")
		m.warn(i18n.T(i18n.TUISessionOverride))
		return nil
	}
	switch action {
	case "tts-model-install", "tts-model-install-confirmed", "tts-model-verify", "tts-model-cancel":
		return m.performTTSModel(action)
	case "tts-toggle":
		m.tts.enabled = !m.tts.enabled
		if !m.tts.enabled && m.voiceJob.preview() {
			m.voiceJob.cancel()
		}
	case "tts-stop":
		if m.voiceJob.preview() {
			m.voiceJob.cancel()
		} else {
			m.outputs.feed.InterruptVoice()
		}
	case "tts-preview":
		if m.voiceJob != nil {
			m.warnStatus(i18n.T(i18n.NativeVoiceJobRunning))
			return nil
		}
		m.outputs.lastVoice = ""
		m.beginVoiceJob(action)
	}
	return nil
}

// listening 表示当前账号的监听已经确认直播间。
func (m *Model) listening() bool {
	if m.config.DanmakuDisabled || m.account == nil || m.chat == nil || m.chat.listener == nil {
		return false
	}
	s := m.chat.listener.Snapshot()
	return s.AccountUID == m.account.UID && s.Phase != danmaku.PhaseDisabled && s.RoomID > 0
}

func (m *Model) ttsStateText() string {
	voice := m.outputs.feed.Status().Voice
	var state string
	switch {
	case m.voiceJob.preview() && m.voiceJob.done != nil:
		state = i18n.T(i18n.OutputTTSPreview)
	case voice != nil && (!m.speaking() || voice.Phase == tts.PhaseStopping):
		state = i18n.T(i18n.TTSStopping)
	case voice != nil && voice.Phase == tts.PhaseSynthesizing:
		state = i18n.T(i18n.TTSSynthesizing)
	case voice != nil && voice.Phase == tts.PhasePlaying:
		state = i18n.T(i18n.TTSPlaying)
	case !m.tts.enabled:
		state = i18n.T(i18n.TTSOff)
	case m.listening():
		state = i18n.T(i18n.TTSWaitingForEvents)
	default:
		state = i18n.T(i18n.TTSWaitingForListener)
	}
	if voice != nil {
		state += fmt.Sprintf(i18n.T(i18n.TTSQueueCounts), voice.Pending, voice.Dropped)
	}
	if m.outputs.lastVoice != "" {
		state += fmt.Sprintf(i18n.T(i18n.TTSLastError), m.outputs.lastVoice)
	}
	return fmt.Sprintf(i18n.T(i18n.TTSState), state)
}
