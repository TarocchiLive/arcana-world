package tui

import (
	"fmt"

	"arcana-world/internal/bili"
	"arcana-world/internal/i18n"
	tea "charm.land/bubbletea/v2"
)

func settingsResetOperation() operation[*bili.Client] {
	return operation[*bili.Client]{label: i18n.TUISettingsReset, handle: (*Model).handleSettingsResetResult}
}

func (m *Model) handleSettingsResetResult(value *bili.Client, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.session.Release(m.client)
	m.client = value
	m.overlayEnabled = m.config.Overlay.Enabled
	m.tts.enabled = m.ttsOverride != nil && *m.ttsOverride
	if m.voiceJob != nil {
		m.voiceJob.cancel()
	}
	// 命令行指定的地址仅本次生效，重置设置不关闭。
	if m.websocketAddr == "" {
		if err := m.closeWebSocket(); err != nil {
			m.warn(err.Error())
		}
	}
	m.syncChat()
	m.log(i18n.T(i18n.TUISettingsResetDone))
	return nil
}

func configOperation() operation[*bili.Client] {
	return operation[*bili.Client]{label: i18n.TUIOperationSaveSettings, handle: (*Model).handleConfigResult}
}

func (m *Model) handleConfigResult(value *bili.Client, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	if value != nil {
		m.session.Release(m.client)
		m.client = value
	}
	m.log(i18n.T(i18n.TUILogSettingsSaved))
	m.syncChat()
	return m.finishResult()
}

func appearanceOperation() operation[struct{}] {
	return operation[struct{}]{label: i18n.TUIOperationSaveSettings, handle: (*Model).handleAppearanceResult}
}

func (m *Model) handleAppearanceResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.log(i18n.T(i18n.TUILogSettingsSaved))
	return m.finishResult()
}

func overlayConfigOperation() operation[struct{}] {
	return operation[struct{}]{label: i18n.TUIOperationSaveSettings, handle: (*Model).handleOverlayConfigResult}
}

func overlayToggleOperation() operation[struct{}] {
	return operation[struct{}]{label: i18n.TUIOperationSaveSettings, handle: (*Model).handleOverlayToggleResult}
}

func overlayRestoreOperation() operation[struct{}] {
	return operation[struct{}]{label: i18n.TUIOverlayRestore, handle: (*Model).handleOverlayRestoreResult}
}

func (m *Model) handleOverlayConfigResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	defer func() {
		if m.overlaySettings != nil {
			m.showOverlaySettings()
		}
	}()
	m.overlayAppearancePreview = nil
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.log(i18n.T(i18n.TUILogSettingsSaved))
	return nil
}

func (m *Model) handleOverlayToggleResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.overlayEnabled = m.config.Overlay.Enabled
	m.log(i18n.T(i18n.TUILogSettingsSaved))
	return nil
}

func (m *Model) handleOverlayRestoreResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	defer func() {
		if m.overlaySettings != nil {
			m.showOverlaySettings()
		}
	}()
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.log(i18n.T(i18n.TUIOverlayRestoreDone))
	return nil
}

var (
	obsPasswordOperation = operation[struct{}]{label: i18n.TUIOperationUpdateOBSPassword, handle: (*Model).handleOBSPasswordResult}
	obsURLOperation      = completionOperation(i18n.TUIOperationUpdateOBSURL)
)

func (m *Model) handleOBSPasswordResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.log(fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(label)))
	m.logCredentialStorage()
	return m.finishResult()
}
