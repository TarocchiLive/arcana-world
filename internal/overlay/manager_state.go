package overlay

import (
	"errors"

	"arcana-world/internal/overlay/style"
)

// 持锁提交值快照，避免回调导致每次更新逃逸分配。
func (m *Manager) setLocked(cfg Config) error {
	if m.closed {
		return errors.New("overlay: manager is closed")
	}
	if cfg == m.cfg {
		return nil
	}
	normalized, err := cfg.Normalize()
	if err != nil {
		logger.Warn("overlay config update rejected", "reason", "invalid config", "err", err)
		return err
	}
	if normalized.Backend != m.cfg.Backend {
		logger.Warn("overlay config update rejected", "reason", "backend change", "from", m.cfg.Backend, "to", normalized.Backend)
		return errors.New("overlay: backend changes require restarting the manager")
	}
	if normalized.equal(m.cfg) {
		return nil
	}
	m.cfg = normalized
	select {
	case m.dirty <- struct{}{}:
	default:
	}
	return nil
}

// Unlock 的请求号随快照合并，避免紧随其后的弹幕覆盖一次性操作。
func (m *Manager) Unlock(id uint64) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.cfg.Backend != style.BackendGPUI || id == 0 {
		return errors.New("overlay: unlocking requires the Elegant overlay and a request ID")
	}
	cfg := m.cfg
	cfg.UnlockID = id
	return m.setLocked(cfg)
}

func (m *Manager) SetConfig(cfg Config) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	cfg.UnlockID = m.cfg.UnlockID
	return m.setLocked(cfg)
}
func (m *Manager) Snapshot() Config {
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.cfg
}
