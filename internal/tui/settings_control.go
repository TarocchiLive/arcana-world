package tui

import (
	"context"

	"arcana-world/internal/bili"
	tea "charm.land/bubbletea/v2"
)

func (m *Model) resetSettings() tea.Cmd {
	account := m.account
	return work(m, settingsResetOperation(), func(ctx context.Context) (*bili.Client, error) {
		return m.session.ResetSettings(ctx, account)
	})
}

// 先在会话锁保护下保存 OBS 设置，再断开连接。
func (m *Model) saveOBSSetting(op operation[struct{}], save func() error) tea.Cmd {
	return work(m, op, func(ctx context.Context) (struct{}, error) {
		return struct{}{}, m.session.SaveOBSSetting(ctx, save)
	})
}
