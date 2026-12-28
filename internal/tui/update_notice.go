package tui

import (
	"errors"
	"fmt"

	"arcana-world/internal/app"
	"arcana-world/internal/i18n"

	tea "charm.land/bubbletea/v2"
)

type updateCheckResultMsg struct {
	result app.UpdateResult
	err    error
}

// ConfigureUpdateCheck 在模型初始化前设置当前版本与版本检查。
func (m *Model) ConfigureUpdateCheck(current string, check app.UpdateCheck) error {
	if m.initialized {
		return errors.New("update check must be configured before model initialization")
	}
	m.updateVersion = current
	m.updateCheck = check
	return nil
}

// checkUpdate 在后台查询一次；检查进行中不重复请求，进度由设置行显示。
func (m *Model) checkUpdate(manual bool) tea.Cmd {
	if m.updateCheck == nil {
		return nil
	}
	// 启动检查进行中时按下手动检查，沿用该次请求并在完成后通知结果。
	m.updateCheckManual = m.updateCheckManual || manual
	if m.updateChecking {
		return nil
	}
	m.updateChecking = true
	// 使用当前配置中的代理，设置保存后的手动检查立即生效。
	check, ctx, proxy := m.updateCheck, m.ctx, m.config.Proxy
	return func() tea.Msg {
		result, err := check(ctx, proxy)
		return updateCheckResultMsg{result: result, err: err}
	}
}

// 启动检查失败时保持安静；手动请求（含复用在途检查）始终反馈结果。
func (m *Model) handleUpdateCheckResult(msg updateCheckResultMsg) {
	manual := m.updateCheckManual
	m.updateChecking, m.updateCheckManual = false, false
	if msg.err != nil {
		logger.Info("update check failed", "manual", manual, "err", msg.err)
		if manual {
			m.warn(msg.err.Error())
		}
		return
	}
	if msg.result.Newer {
		m.newRelease = msg.result
		logger.Info("update available", "version", msg.result.Latest)
		if manual {
			m.logStatus(fmt.Sprintf(i18n.T(i18n.TUIUpdateFound), msg.result.Latest, msg.result.URL), false)
		}
		return
	}
	m.newRelease = app.UpdateResult{}
	if manual {
		m.logStatus(fmt.Sprintf(i18n.T(i18n.TUIUpdateLatest), m.updateVersion, msg.result.Latest), false)
	}
}

// updateHint 是标题旁的新版本小标签，无更新时为空。
func (m *Model) updateHint() string {
	if m.newRelease.Latest == "" {
		return ""
	}
	return m.theme.warning.Background(m.theme.elevatedColor).Padding(0, 1).Render(fmt.Sprintf(i18n.T(i18n.TUIUpdateAvailable), m.newRelease.Latest))
}

// updateCheckState 是设置页检查更新行的当前状态。
func (m *Model) updateCheckState() string {
	switch {
	case m.updateChecking:
		return i18n.T(i18n.TUIUpdateChecking)
	case m.newRelease.Latest != "":
		return fmt.Sprintf(i18n.T(i18n.TUIUpdateAvailable), m.newRelease.Latest)
	}
	return fmt.Sprintf(i18n.T(i18n.TUISettingsUpdateCurrent), m.updateVersion)
}
