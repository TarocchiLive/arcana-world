package tui

import (
	"context"
	"fmt"

	"arcana-world/internal/i18n"
	tea "charm.land/bubbletea/v2"
)

var ttsSecretOperation = operation[struct{}]{label: i18n.TTSSecretSave, handle: (*Model).handleTTSSecretResult}

func (m *Model) saveTTSSecret(field, value string) tea.Cmd {
	provider := m.config.TTS.Provider
	cmd := work(m, ttsSecretOperation, func(ctx context.Context) (struct{}, error) {
		if err := m.session.Lock(ctx); err != nil {
			return struct{}{}, err
		}
		defer m.session.Unlock()
		return struct{}{}, m.store.SetTTSSecret(provider, field, value)
	})
	if cmd != nil {
		m.tts.secretSaving = true
	}
	return cmd
}

func (m *Model) handleTTSSecretResult(_ struct{}, err error, label i18n.Key) tea.Cmd {
	m.tts.secretSaving = false
	m.tts.epoch++
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.log(fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(label)))
	m.logCredentialStorage()
	return m.finishResult()
}
