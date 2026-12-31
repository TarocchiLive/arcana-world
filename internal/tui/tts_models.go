package tui

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/i18n"
	"arcana-world/internal/tts"
	"arcana-world/internal/tts/models"
	tea "charm.land/bubbletea/v2"
)

// 切换供应商时刷新模型状态，并取消旧供应商的语音任务。
func (m *Model) syncVoiceProvider() {
	provider := m.config.TTS.Provider
	if m.tts.provider != provider {
		m.tts.provider = provider
		if m.ttsProvider().Model {
			m.tts.modelStatus = models.Inspect(m.appDir, provider)
		}
	}
	if job := m.voiceJob; job != nil && job.provider != provider {
		job.cancel()
	}
}

// 只在用户主动选择且保存成功后提示；本次运行取消后不重复打扰。
func (m *Model) selectTTSProvider(provider string) tea.Cmd {
	cfg := m.config
	cfg.TTS.Provider = provider
	op := configOperation()
	saved := op.handle
	op.handle = func(m *Model, client *bili.Client, err error, label i18n.Key) tea.Cmd {
		cmd := saved(m, client, err, label)
		_, local := models.SpecFor(provider)
		if err != nil || m.canceled || !local || m.config.TTS.Provider != provider {
			return cmd
		}
		m.syncVoiceProvider()
		r := &m.tts
		if r.modelPromptShown[provider] || m.voiceJob != nil {
			return cmd
		}
		if !r.modelStatus.Installed {
			if r.modelPromptShown == nil {
				r.modelPromptShown = make(map[string]bool)
			}
			r.modelPromptShown[provider] = true
			return tea.Batch(cmd, m.confirmTTSModelInstall(true))
		}
		return cmd
	}
	account := m.account
	return work(m, op, func(ctx context.Context) (*bili.Client, error) {
		return m.session.SaveSettings(ctx, account, cfg)
	})
}

// 确认前只检查本地安装文件，不创建目录、不启动下载或模型任务。
func (m *Model) confirmTTSModelInstall(firstChoice bool) tea.Cmd {
	provider := m.config.TTS.Provider
	spec, ok := models.SpecFor(provider)
	if !ok {
		return nil
	}
	archive := models.ArchivePath(m.appDir, provider)
	sizeMB := (spec.ArchiveSize + 500000) / 1000000
	weights := provider + ".bpk"
	local := true
	for _, file := range []string{archive, filepath.Join(filepath.Dir(archive), weights)} {
		if _, err := os.Lstat(file); errors.Is(err, os.ErrNotExist) {
			local = false
		} else if err != nil {
			m.warn(m.safe(err.Error()))
			return nil
		}
	}
	prompt := fmt.Sprintf(i18n.T(i18n.TTSModelInstallDownloadConfirm), weights, sizeMB)
	if local {
		prompt = fmt.Sprintf(i18n.T(i18n.TTSModelInstallLocalConfirm), weights)
	} else if firstChoice {
		info, _ := tts.ProviderByID(provider)
		prompt = fmt.Sprintf(i18n.T(i18n.TTSModelDownloadConfirm), sizeMB, i18n.T(info.SettingsTitle))
	}
	m.tts.modelConfirmProvider = provider
	return m.confirm(prompt, "tts-model-install-confirmed")
}

func (m *Model) performTTSModel(action string) tea.Cmd {
	if action == "tts-model-cancel" {
		if m.voiceJob.model() {
			m.voiceJob.cancel()
		}
		return nil
	}
	provider, ok := tts.ProviderByID(m.config.TTS.Provider)
	if !ok || !provider.Model {
		return nil
	}
	if m.voiceJob != nil {
		m.warnStatus(i18n.T(i18n.NativeVoiceJobRunning))
		return nil
	}
	if action == "tts-model-install" {
		return m.confirmTTSModelInstall(false)
	}
	if action == "tts-model-install-confirmed" {
		confirmed := m.tts.modelConfirmProvider
		m.tts.modelConfirmProvider = ""
		if confirmed != provider.ID {
			return nil
		}
	} else {
		m.log(i18n.T(i18n.TTSModelVerifying))
	}
	m.beginVoiceJob(action)
	return nil
}

func (m *Model) ttsModelText() string {
	if m.voiceJob.model() {
		return app.VoiceModelProgress(m.voiceJob.snapshot())
	}
	// 渲染只读缓存；供应商变化与模型任务完成时刷新文件状态。
	return m.tts.modelStatus.String()
}

// 取消按钮只描述当前阶段。
func (m *Model) ttsModelActions() []choice {
	if m.voiceJob.model() {
		label := i18n.TTSModelCancelInstall
		switch m.voiceJob.snapshot().Stage {
		case "downloading":
			label = i18n.TTSModelCancelDownload
		case "verifying":
			label = i18n.TTSModelCancelVerify
		}
		return []choice{{i18n.T(label), "tts-model-cancel"}}
	}
	return []choice{
		{i18n.T(i18n.TTSModelInstall), "tts-model-install"},
		{i18n.T(i18n.TTSModelVerify), "tts-model-verify"},
	}
}

// 保留设置字段和光标位置，只替换任务变化影响的模型动作。
func (m *Model) refreshTTSModelChoices() {
	if m.mode != "pick" || m.editKind != "tts-settings" || !m.ttsProvider().Model {
		return
	}
	offset := len(m.ttsProvider().Fields)
	actions := m.ttsModelActions()
	unchanged := len(m.choices) == offset+len(actions)
	if unchanged {
		for i, action := range actions {
			if m.choices[offset+i] != action {
				unchanged = false
				break
			}
		}
	}
	if unchanged {
		return
	}
	m.choices = append(m.choices[:offset], actions...)
	if m.selected >= len(m.choices) {
		m.selected = len(m.choices) - 1
	}
}
