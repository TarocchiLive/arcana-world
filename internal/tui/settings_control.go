package tui

import (
	"context"

	"arcana-world/internal/bili"
	"arcana-world/internal/store"
	tea "charm.land/bubbletea/v2"
)

func (m *Model) resetSettings() tea.Cmd {
	return m.rebuildClientAndSave(settingsResetOperation(), store.DefaultConfig().Proxy, func() error {
		_, err := m.store.ResetSettings()
		return err
	})
}

// 在会话锁保护下重建并保存，保存成功后才转移客户端所有权。
func (m *Model) rebuildClientAndSave(op operation[*bili.Client], proxy string, save func() error) tea.Cmd {
	account := m.account
	return work(m, op, func(ctx context.Context) (*bili.Client, error) {
		return m.session.RebuildClientAndSave(ctx, account, proxy, save)
	})
}

// 先在会话锁保护下保存 OBS 设置，再断开连接。
func (m *Model) saveOBSSetting(op operation[struct{}], save func() error) tea.Cmd {
	return work(m, op, func(ctx context.Context) (struct{}, error) {
		return struct{}{}, m.session.SaveOBSSetting(ctx, save)
	})
}
