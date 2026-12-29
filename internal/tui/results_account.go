package tui

import (
	"arcana-world/internal/app"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	tea "charm.land/bubbletea/v2"
)

func qrOperation() operation[domain.QR] {
	return operation[domain.QR]{label: i18n.TUIOperationGenerateQR, discardOnCancel: true, handle: (*Model).handleQRResult}
}

func (m *Model) handleQRResult(value domain.QR, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	qr := value
	m.qr = &qr
	m.mode = "qr"
	m.qrGeneration++
	m.qrScanned = false
	logger.Info("login qr generated", "generation", m.qrGeneration)
	m.view.GotoTop()
	m.progressStatus(i18n.T(i18n.TUIStatusScanQR))
	return tea.Batch(m.prepareQR(qr.URL), m.nextPoll())
}

func pollOperation() operation[app.LoginProgress] {
	return operation[app.LoginProgress]{label: i18n.TUIOperationWaitQR, discardOnCancel: true, periodic: true, handle: (*Model).handlePollResult}
}

func (m *Model) handlePollResult(poll app.LoginProgress, err error, label i18n.Key) tea.Cmd {
	if m.mode != "qr" {
		return nil
	}
	if err != nil || poll.Account != nil {
		m.qr = nil
		m.qrText = ""
		m.qrGeneration++
		if err != nil {
			m.mode = ""
			cmd, _ := m.resultError(label, err)
			return cmd
		}
		m.pendingAccount = poll.Account
		return m.saveLogin(*poll.Account)
	}
	if m.qrScanned != poll.Scanned {
		m.qrScanned = poll.Scanned
		logger.Info("login poll state changed", "scanned", poll.Scanned)
	}
	if poll.Scanned {
		m.progressStatus(i18n.T(i18n.TUIStatusConfirmLogin))
	} else {
		m.progressStatus(i18n.T(i18n.TUIStatusWaitingQR))
	}
	return m.nextPoll()
}

func (m *Model) setAccount(account *domain.Account) {
	if account == nil || m.account == nil || m.account.UID != account.UID {
		m.setChatTarget(0)
	}
	m.account = account
	m.syncChat()
}

func (m *Model) handleRestoreResult(account *domain.Account, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	m.setAccount(account)
	return m.refresh()
}

func accountOperation() operation[app.AccountOutcome] {
	return operation[app.AccountOutcome]{label: i18n.TUIOperationLoadAccount, discardOnCancel: false, handle: (*Model).handleAccountResult}
}

func (m *Model) handleAccountResult(value app.AccountOutcome, err error, label i18n.Key) tea.Cmd {
	m.applyOldRoom(value)
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	return m.adoptAccount(value)
}

func loginSaveOperation() operation[app.AccountOutcome] {
	return operation[app.AccountOutcome]{label: i18n.TUIOperationSaveLogin, discardOnCancel: false, handle: (*Model).handleLoginSaveResult}
}

func (m *Model) handleLoginSaveResult(value app.AccountOutcome, err error, label i18n.Key) tea.Cmd {
	m.applyOldRoom(value)
	if cmd, failed := m.resultError(label, err); failed {
		if cmd != nil {
			return cmd
		}
		if m.canceled {
			m.pendingAccount = nil
		} else {
			m.mode = "login-save"
		}
		return nil
	}
	cmd := m.adoptAccount(value)
	m.logCredentialStorage()
	return cmd
}

func deleteOperation() operation[app.AccountOutcome] {
	return operation[app.AccountOutcome]{label: i18n.TUIOperationRemoveAccount, discardOnCancel: false, handle: (*Model).handleDeleteResult}
}

func (m *Model) handleDeleteResult(value app.AccountOutcome, err error, label i18n.Key) tea.Cmd {
	m.applyOldRoom(value)
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	out := value
	if out.Client != nil {
		m.room = nil
		m.stream = nil
		m.reveal = false
		m.session.Release(m.client)
		m.client = out.Client
		m.setAccount(nil)
	}
	m.log(i18n.T(i18n.TUILogAccountRemoved))
	return m.finishResult()
}

func faceOperation() operation[string] {
	return operation[string]{label: i18n.TUIOperationIdentityLink, discardOnCancel: true, handle: (*Model).handleFaceResult}
}

func (m *Model) handleFaceResult(value string, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	logger.Info("identity verification required", "challenge_ready", value != "")
	m.faceURL = value
	m.mode = "face"
	m.view.GotoTop()
	m.warnStatus(i18n.T(i18n.TUIStatusIdentityRequired))
	open := m.prepareQR(m.faceURL)
	return tea.Batch(open, m.finishResult())
}

// 切换或删除账号可能已停止旧直播，但后续本地操作仍可能失败。
func (m *Model) applyOldRoom(value app.AccountOutcome) {
	if room := value.PreviousRoom(m.room); room != nil {
		m.adoptRoom(room)
		m.obsState = m.obsClient.Snapshot()
	}
}
func (m *Model) adoptAccount(value app.AccountOutcome) tea.Cmd {
	a := value
	logger.Info("account switched", "uid", a.Account.UID, "previous_room_stopped", a.OldRoom != nil)
	m.session.Release(m.client)
	m.client = a.Client
	m.setAccount(&a.Account)
	m.room = nil
	m.stream = nil
	m.reveal = false
	m.pendingAccount = nil
	m.mode = ""
	m.qr = nil
	m.qrText = ""
	m.qrGeneration++
	m.log(i18n.T(i18n.TUILogAccountSwitched) + a.Account.Name + " / " + a.Account.UID)
	return m.refresh()
}
