package tui

import (
	"context"
	"errors"
	"strings"
	"sync"
	"time"
	"unicode"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/broadcast"
	"arcana-world/internal/config"
	"arcana-world/internal/coverimage"
	"arcana-world/internal/domain"
	"arcana-world/internal/helperpath"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/obs"
	"arcana-world/internal/overlay"
	"arcana-world/internal/presentation"
	"arcana-world/internal/store"

	"charm.land/bubbles/v2/textarea"
	"charm.land/bubbles/v2/textinput"
	"charm.land/bubbles/v2/viewport"
	tea "charm.land/bubbletea/v2"
	uv "github.com/charmbracelet/ultraviolet"
	"github.com/charmbracelet/x/ansi"
)

const (
	livePage = iota
	chatPage
	overlayPage
	ttsPage
	accountsPage
	roomPage
	obsPage
	settingsPage
	logsPage
	helpPage
	pageCount
)

const (
	operationTimeout = 60 * time.Second
	qrPollInterval   = 2 * time.Second
	logEntryLimit    = 200
)

var logger = journal.Logger("tui")

func pageNames() [pageCount]string {
	return [pageCount]string{
		livePage:     i18n.T(i18n.TUIPageLive),
		chatPage:     i18n.T(i18n.DanmakuPage),
		overlayPage:  i18n.T(i18n.OutputOverlayPage),
		ttsPage:      i18n.T(i18n.OutputTTSPage),
		accountsPage: i18n.T(i18n.TUIPageAccounts),
		roomPage:     i18n.T(i18n.TUIPageRoom),
		obsPage:      "OBS",
		settingsPage: i18n.T(i18n.TUIPageSettings),
		logsPage:     i18n.T(i18n.TUIPageLogs),
		helpPage:     i18n.T(i18n.TUIPageHelp),
	}
}

type pollTick struct{ generation int }
type choice struct{ label, value string }

type Model struct {
	ctx                      context.Context
	store                    *store.Store
	storageReminder          i18n.Key
	appDir                   string
	client                   *bili.Client
	config                   config.Config
	displayBlocked           presentation.BlockMatcher
	theme                    tuiTheme
	themeID                  string
	darkBackground           bool
	showcase                 showcaseState
	zoom                     bool
	blurred                  bool
	mouseTargets             []mouseTarget
	manualScroll             bool
	mouseX, mouseY           int
	mouseKnown               bool
	pointerShape             string
	frame                    renderFrame
	exitPrompt               *exitConfirmation
	backdrop                 string
	backdropWidth            int
	backdropHeight           int
	backdropFooterHeight     int
	account                  *domain.Account
	room                     *domain.Room
	stream                   *domain.Stream
	obsClient                *obs.Client
	obsState                 obs.Snapshot
	obsBusy                  bool
	obsCancel                context.CancelFunc
	obsOperation             int
	session                  *app.Session
	initialized              bool
	overlay                  *overlayRuntime
	tts                      *ttsRuntime
	ttsOverride              *bool
	overlayEnabled           bool
	overlayAppearancePreview *overlay.Config
	overlaySettings          *overlaySettingsNavigation
	overlayChat              overlayChatState
	outputTemplates          *presentation.TemplateSet
	templateLanguage         string
	selection                *roomSelection
	textSelection            *textSelection
	cover                    *coverimage.Prepared
	moderation               *moderationState
	members                  *roomMembersState
	speaker                  *chatSpeaker
	inlineImage              inlineImage
	previewing               bool
	page                     int
	cursors                  [pageCount]int
	settingsDetail           string
	settingsDetailSelected   int
	settingsPageOffset       int
	websocketTokenState      i18n.Key
	width, height            int
	mode, editKind, prompt   string
	input                    textinput.Model
	chatInput                textarea.Model
	chatTargetRoom           int64
	choices                  []choice
	selected                 int
	pickerTop                int
	pickerLeft               int
	overlayDisplays          []overlay.Display
	confirmAction            string
	busy                     bool
	canceled                 bool
	cancel                   context.CancelFunc
	operation                int
	qrGeneration             int
	qr                       *domain.QR
	qrText                   string
	qrPollCode               int // 上一次登录轮询状态码，仅用于记录状态变化
	qrImageOpening           bool
	faceURL                  string
	pendingAccount           *domain.Account
	pendingTags              *tagRemoval
	status                   string
	statusWarning            bool
	notification             notificationState
	noticeLayer              floatingLayer
	logs                     []string
	journal                  *journal.Log
	closeOnce                sync.Once
	closeErr                 error
	clearDataOnExit          bool
	reveal                   bool
	view                     viewport.Model
	chat                     *danmakuUI
	audience                 audienceUI
	websocket                *broadcast.Server
	websocketAddr            string
	websocketSessionEnabled  bool
	updateCheck              app.UpdateCheck
	updateVersion            string
	updateChecking           bool
	updateCheckManual        bool
	newRelease               app.UpdateResult
}

// New 接管已锁定数据目录的日志；初始化失败或模型关闭时释放。
func New(ctx context.Context, s *store.Store, disk *journal.Log) (*Model, error) {
	appDir, err := helperpath.ApplicationDir()
	if err != nil {
		return nil, errors.Join(err, disk.Close())
	}
	cfg := s.Config()
	c, err := bili.New(cfg.Proxy, s.DeviceID())
	if err != nil {
		logger.Error("bilibili client init failed", "err", err)
		return nil, errors.Join(err, disk.Close())
	}
	in := textinput.New()
	in.SetVirtualCursor(false)
	in.CharLimit = 4096
	m := &Model{ctx: ctx, store: s, config: cfg, client: c, journal: disk, obsClient: obs.NewClient(), width: 100, height: 32, input: in, status: i18n.T(i18n.TUIStatusReady), view: viewport.New(viewport.WithWidth(96), viewport.WithHeight(24))}
	m.appDir = appDir
	m.displayBlocked = cfg.Blocklist.DisplayMatcher()
	m.chatInput = textarea.New()
	m.chatInput.SetVirtualCursor(false)
	m.chatInput.Prompt = "› "
	m.chatInput.ShowLineNumbers = false
	m.chatInput.EndOfBufferCharacter = ' '
	m.chatInput.CharLimit = 0 // 组件按显示格数计数，字符数限制由 updateChatInput 处理。
	m.chatInput.MaxHeight = 0
	m.chatInput.KeyMap.InsertNewline.SetEnabled(false)
	m.darkBackground = true
	m.session = app.New(s, m.obsClient, c)
	m.openChat()
	// 显式后端沿用启动及保存后的提醒；自动后端在首次选定时另行告知。
	switch s.CredentialStorage() {
	case store.StorageFile:
		m.storageReminder = i18n.StoreFileStorageFallback
	case store.StorageMemory:
		m.storageReminder = i18n.StoreMemoryStorage
	}
	m.logCredentialStorage()
	m.syncOutputTemplates()
	m.syncWorkspace()
	return m, nil
}
func (m *Model) Init() tea.Cmd {
	if m.initialized {
		return nil
	}
	m.initialized = true
	cmds := []tea.Cmd{m.watchOBS(), chatTickCmd()}
	if !m.config.UpdateCheckDisabled {
		cmds = append(cmds, m.checkUpdate(false))
	}
	cmds = append(cmds, tea.RequestBackgroundColor, m.syncShowcase(), m.notificationCommand(), m.pointerCommand(), m.initInlineImage())
	if m.overlay != nil && m.overlayEnabled {
		cmds = append(cmds, m.startOverlay())
	}
	if m.config.OBSAutoConnect {
		cmds = append(cmds, m.connectOBS())
	}
	if m.config.ActiveUID != "" {
		cmds = append(cmds, m.loadAccount(m.config.ActiveUID))
	}
	return tea.Batch(cmds...)
}

func (m *Model) reportAutomaticStorage() {
	if !m.store.TakeFileStorageNotice() {
		return
	}
	message := i18n.T(i18n.StoreFileStorageFallback)
	m.appendLog(message)
	m.frame = renderFrame{}
	// 保留操作结果在前；持久通知和正在选择的文字不被后台提示替换。
	if m.notificationVisible() {
		if m.notification.persistent || m.selectingNotice() {
			return
		}
		message = m.notification.text + "\n" + message
	}
	m.warnStatus(message)
}

func (m *Model) logCredentialStorage() {
	if m.storageReminder != "" {
		m.warn(i18n.T(m.storageReminder))
	}
}

// log 与 warn 仅面向界面（状态行与操作记录面板）；调试日志由 logger 单独记录。
func (m *Model) log(s string) { m.logStatus(s, false) }

func (m *Model) appendLog(s string) {
	m.logs = append(m.logs, time.Now().Format("15:04:05")+"  "+s)
	if len(m.logs) > logEntryLimit {
		m.logs = append([]string(nil), m.logs[len(m.logs)-logEntryLimit:]...)
	}
}

func (m *Model) logStatus(s string, warning bool) {
	s = m.safe(s)
	m.appendLog(s)
	m.status, m.statusWarning = s, warning
	m.resetNotification()
}

func (m *Model) setStatus(text string) {
	m.status = text
	m.statusWarning = false
	m.resetNotification()
}

func (m *Model) warnStatus(text string) {
	m.status, m.statusWarning = text, true
	m.resetNotification()
}

func (m *Model) warn(text string) { m.logStatus(text, true) }
func clean(s string) string {
	return strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			if r == '\n' {
				return r
			}
			return -1
		}
		return r
	}, s)
}
func (m *Model) safe(s string) string {
	if m.account != nil {
		for name, v := range m.account.Cookies {
			// UID 是公开身份信息，保留它以便核对操作目标。
			if name != "DedeUserID" && v != "" {
				s = strings.ReplaceAll(s, v, i18n.T(i18n.TUISecurityHidden))
			}
		}
	}
	if m.stream != nil && m.stream.Key != "" {
		s = strings.ReplaceAll(s, m.stream.Key, i18n.T(i18n.TUISecurityHidden))
	}
	return clean(s)
}

// 业务轮询始终运行；仅可见状态变化时才使整页缓存失效。
func (m *Model) updatePolling() tea.Cmd {
	m.reportAutomaticStorage()
	cmds := []tea.Cmd{m.updateChat(), m.updateTTS(), m.updateAudience()}
	m.publishOverlay()
	if m.frame.base != "" && m.frame.poll == m.pollViewState() {
		m.frame.reuse = true
	} else {
		m.frame = renderFrame{}
		m.mouseTargets = m.mouseTargets[:0]
		m.noticeLayer = floatingLayer{}
		m.syncWorkspace()
		if m.initialized {
			cmds = append(cmds, refreshPointer)
		}
	}
	return tea.Batch(append(cmds, m.notificationCommand())...)
}
func (m *Model) Update(msg tea.Msg) (model tea.Model, cmd tea.Cmd) {
	m.syncOutputTemplates()
	// 原始终端输出已由 Bubble Tea 执行，不改变界面状态，也不再次设置指针。
	switch msg.(type) {
	case pointerRefreshMsg:
		m.frame.reuse = m.frame.base != ""
		return m, tea.Batch(m.pointerCommand(), m.syncInlineImage())
	case tea.RawMsg:
		m.frame.reuse = m.frame.base != ""
		return m, nil
	}
	refocusAction := false
	switch event := msg.(type) {
	case tea.KeyPressMsg:
		// 清空上一帧的点击区域前，检查手动滚动是否让选中项离开视口。
		if m.manualScroll && m.mode == "" && (event.Code == tea.KeyEnter || event.Code == tea.KeySpace) {
			refocusAction = !m.selectedActionVisible()
		}
		if m.textSelection != nil {
			if m.textSelection.active && event.String() == "y" {
				m.frame.reuse = m.frame.base != ""
				return m, m.copyTextSelection()
			}
			m.clearTextSelection()
			if event.String() == "esc" {
				m.frame.reuse = m.frame.base != ""
				return m, tea.Batch(m.notificationCommand(), m.pointerCommand())
			}
		}
	case tea.WindowSizeMsg, tea.BackgroundColorMsg, tea.PasteMsg:
		m.clearTextSelection()
	case tea.BlurMsg:
		if m.textSelection != nil {
			m.textSelection.dragging = false
			if !m.textSelection.active {
				m.clearTextSelection()
			}
		}
	}
	if mouse, ok := msg.(tea.MouseMsg); ok {
		mode := m.mode
		if handled, cmd := m.textSelectionMouse(mouse); handled {
			m.frame.reuse = mode == m.mode && m.frame.base != ""
			if mode != m.mode {
				m.syncWorkspace()
			}
			return m, tea.Batch(cmd, m.pointerCommand())
		}
	}
	if motion, ok := msg.(tea.MouseMotionMsg); ok {
		m.mouseX, m.mouseY, m.mouseKnown = motion.X, motion.Y, true
		m.frame.reuse = m.frame.base != ""
		return m, m.pointerCommand()
	}
	if tick, ok := msg.(showcaseTick); ok {
		frame := m.showcase.frame
		cmd := m.updateShowcase(tick)
		m.frame.reuse = m.frame.base != ""
		m.frame.separatorDirty = m.frame.separatorDirty || frame != m.showcase.frame
		return m, cmd
	}
	switch msg.(type) {
	case tea.BlurMsg:
		m.blurred = true
		m.frame.reuse = m.frame.base != ""
		return m, m.syncShowcase()
	case tea.FocusMsg:
		m.blurred = false
		m.frame.reuse = m.frame.base != ""
		return m, m.syncShowcase()
	}
	if m.deferUntilQuitResolved(msg) {
		m.frame.reuse = m.frame.base != ""
		return m, nil
	}
	if _, ok := msg.(chatTick); ok {
		return m, m.updatePolling()
	}
	if tick, ok := msg.(overlayPreviewTick); ok {
		m.frame.reuse = m.frame.base != ""
		return m, m.handleOverlayPreviewTick(tick)
	}
	// 输入和业务结果可能改变布局；只有无变化的轮询与装饰更新复用画面。
	m.frame = renderFrame{}
	if _, mouse := msg.(tea.MouseMsg); !mouse {
		m.mouseTargets = m.mouseTargets[:0]
		m.noticeLayer = floatingLayer{}
	}
	defer func() {
		m.syncWorkspace()
		if m.confirmationAvatar() != m.inlineImage.thumbnail || !m.nativeAvatar() {
			cmd = tea.Batch(cmd, m.clearInlineImage())
		}
		if _, resized := msg.(tea.WindowSizeMsg); resized {
			cmd = tea.Batch(cmd, tea.Raw(ansi.WindowOp(16)))
		}
		if next := m.syncShowcase(); next != nil {
			cmd = tea.Batch(cmd, next)
		}
		if m.initialized {
			cmd = tea.Batch(cmd, m.notificationCommand(), refreshPointer)
		}
	}()
	if m.clearDataOnExit {
		return m, m.quitCommand()
	}
	defer m.publishOverlay()
	defer m.syncTTS()
	switch msg := msg.(type) {
	case uv.CellSizeEvent:
		if msg.Width > 0 && msg.Height > 0 {
			m.inlineImage.cellWidth, m.inlineImage.cellHeight = msg.Width, msg.Height
			m.inlineImage.invalidatePlacement()
		}
		return m, nil
	case uv.KittyGraphicsEvent:
		return m, m.handleImageResponse(msg)
	case imageTimeout:
		return m, m.handleImageTimeout(msg)
	case speakerAvatarMsg:
		if m.speakerValid(msg.speaker) {
			msg.speaker.avatar = msg.avatar
		}
		return m, nil
	case speakerHomepageMsg:
		if m.speakerValid(msg.speaker) && msg.err != nil {
			msg.speaker.result = m.safe(msg.err.Error())
			m.warnStatus(msg.speaker.result)
		}
		return m, nil
	case audienceMsg:
		m.applyAudience(msg)
		return m, nil
	case updateCheckResultMsg:
		m.handleUpdateCheckResult(msg)
		return m, nil
	case notificationExpired:
		return m, m.updateNotification(msg)
	case tea.BackgroundColorMsg:
		if dark := msg.IsDark(); dark != m.darkBackground {
			m.darkBackground = dark
			m.theme = themeFor(m.config.TUITheme, dark)
			m.themeID = m.config.TUITheme
			m.backdrop = ""
		}
		return m, nil
	case tea.PasteMsg:
		if m.busy || m.previewing {
			return m, nil
		}
	case qrImageOpened:
		m.qrImageOpening = false
		if msg.err != nil {
			logger.Warn("qr image open failed", "err", msg.err)
			m.warn(i18n.T(i18n.TUIQROpenFailed) + msg.err.Error())
		}
		return m, nil
	case overlayStartedMsg:
		return m, m.handleOverlayStarted(msg)
	case overlayStoppedMsg:
		return m, m.handleOverlayStopped(msg)
	case ttsEventsMsg:
		return m, m.handleTTSEvents(msg)
	case chatPageMsg:
		return m, m.applyChatPage(msg)
	case chatHistoryMsg:
		return m, m.applyChatHistory(msg)
	case coverPreviewFinished:
		m.previewing = false
		if msg.err != nil {
			logger.Warn("cover preview failed", "err", msg.err)
			m.warn(i18n.T(i18n.TUILogCoverPreviewFailed) + msg.err.Error())
		} else {
			m.setStatus(i18n.T(i18n.TUIStatusPreviewClosed))
		}
		return m, nil
	case obsEventMsg:
		return m, m.handleOBSEvent(msg)
	case obsResultMsg:
		defer m.reportAutomaticStorage()
		return m, m.handleOBSResult(msg)
	case tea.WindowSizeMsg:
		if m.page == chatPage && m.mode == "" && m.chat != nil && m.view.AtBottom() {
			m.chat.scrollToLatest = true
		}
		m.width, m.height = msg.Width, msg.Height
		m.syncWorkspace()
		m.inlineImage.invalidatePlacement()
	case taskMessage:
		defer m.reportAutomaticStorage()
		if msg.taskID() != m.operation {
			return m, nil
		}
		m.busy = false
		m.cancel = nil
		return m, msg.apply(m)
	case pollTick:
		if msg.generation == m.qrGeneration && m.mode == "qr" && !m.busy && m.qr != nil {
			key := m.qr.Key
			return m, work(m, pollOperation(), func(ctx context.Context) (domain.LoginPoll, error) { return m.client.PollQR(ctx, key) })
		}
	case tea.MouseMsg:
		return m, m.mouse(msg)
	case tea.KeyPressMsg:
		m.manualScroll = false
		key := msg.String()
		if key == "ctrl+c" || (key == "q" && m.mode == "" && !m.chatInputActive()) {
			return m, m.requestQuit()
		}
		if m.exitPrompt != nil {
			return m, m.quitKey(msg)
		}
		if m.previewing {
			return m, nil
		}
		if key == "o" && (m.mode == "qr" || m.mode == "face") {
			return m, m.openQRImage()
		}
		if m.busy {
			if m.mode == "speaker" {
				return m, nil
			}
			if key == "esc" && m.cancel != nil {
				logger.Info("operation cancel requested", "id", m.operation)
				m.canceled = true
				m.cancel()
				if m.settingsDetail != "" {
					return m, m.modalKey(msg)
				}
				if m.mode == "members" {
					m.closeRoomMembers()
				}
				m.qrGeneration++
				if m.mode == "cover-review" {
					m.cover = nil
				}
				m.mode = ""
				m.qr = nil
				m.qrText = ""
				m.faceURL = ""
				m.progressStatus(i18n.T(i18n.TUIStatusCancelRequested))
				m.clearOverlayAppearancePreview()
				if m.overlaySettings != nil {
					return m, m.showOverlaySettings()
				}
			}
			return m, nil
		}
		if m.chatInputActive() {
			switch key {
			case "enter":
				return m, m.sendChat()
			case "esc", "tab", "shift+tab":
				m.chatInput.Blur()
				return m, nil
			default:
				return m, m.updateChatInput(msg)
			}
		}
		if m.obsBusy && key == "esc" && m.mode == "" {
			if m.obsCancel != nil {
				m.obsCancel()
			}
			_ = m.obsClient.Disconnect()
			m.progressStatus(i18n.T(i18n.TUIStatusOBSCancelRequested))
			return m, nil
		}
		if key == "esc" && m.mode == "" && m.dismissNotification() {
			return m, nil
		}
		// 缩放切换在弹窗分发之前处理，聊天历史结果页也可以用 z 双向切换。
		if key == "z" && (m.mode == "" || m.mode == "chat-history") {
			m.toggleZoom()
			return m, nil
		}
		if m.mode != "" {
			return m, m.modalKey(msg)
		}
		if m.page == chatPage {
			if handled, cmd := m.chatKey(key); handled {
				return m, cmd
			}
		}
		switch key {
		case "tab", "right":
			m.page = (m.page + 1) % len(m.cursors)
			m.view.GotoTop()
		case "shift+tab", "left":
			m.page = (m.page + len(m.cursors) - 1) % len(m.cursors)
			m.view.GotoTop()
		case "1", "2", "3", "4", "5", "6", "7", "8", "9":
			m.page = int(key[0] - '1')
			m.view.GotoTop()
		case "0":
			m.page = helpPage
			m.view.GotoTop()
		case "up", "k":
			if m.cursors[m.page] > 0 {
				m.cursors[m.page]--
			}
		case "down", "j":
			if m.cursors[m.page]+1 < len(m.menu()) {
				m.cursors[m.page]++
			}
		case "pgup", "pgdown":
			// 翻页由下方视口处理，保持阅读位置直到下一次选择。
			m.manualScroll = m.page != chatPage
		case "home":
			m.manualScroll = true
			m.view.GotoTop()
			return m, nil
		case "end":
			m.manualScroll = true
			m.view.GotoBottom()
			return m, nil
		case "enter", "space":
			if key == "enter" || m.page == overlayPage || m.page == ttsPage {
				if refocusAction {
					return m, nil
				}
				return m, m.activate()
			}
		case "r":
			if m.account != nil {
				return m, m.refresh()
			}
		}
	}
	if m.mode == "selection" && m.selection != nil {
		return m, m.updateSelection(msg)
	}
	if m.chatInputActive() && !m.busy && m.exitPrompt == nil && !m.previewing {
		return m, m.updateChatInput(msg)
	}
	if m.mode == "chat-history-range" && m.chat != nil && m.chat.historyBrowser != nil {
		b := m.chat.historyBrowser
		b.inputs[b.focus], cmd = b.inputs[b.focus].Update(msg)
		return m, cmd
	}
	if m.mode != "form" {
		m.view.SetContent(m.content())
		var cmd tea.Cmd
		m.view, cmd = m.view.Update(msg)
		return m, cmd
	}
	m.input, cmd = m.input.Update(msg)
	m.updateOverlayAppearancePreview()
	return m, cmd
}
func (m *Model) modalKey(msg tea.KeyPressMsg) tea.Cmd {
	if m.exitPrompt != nil {
		return m.quitKey(msg)
	}
	if m.mode == "speaker" {
		return m.speakerKey(msg)
	}
	if m.mode == "confirm" && m.confirmAction == "speaker-apply" && msg.String() == "esc" {
		return m.speakerConfirmationBack()
	}
	if msg.String() == "esc" && (m.mode == "pick" || m.mode == "form") && (m.editKind == "mute-duration" || m.editKind == "mute-hours") {
		return m.muteDurationBack()
	}
	if msg.String() == "esc" && m.moderation != nil {
		if m.mode == "confirm" && m.confirmAction == "moderation-apply" {
			return m.moderationBack()
		}
		if (m.mode == "pick" || m.mode == "form") && strings.HasPrefix(m.editKind, "moderation-") {
			m.input.Blur()
			if m.editKind == "moderation-menu" {
				m.view = m.moderation.parentView
				if m.chat != nil {
					m.chat.scrollToLatest = m.view.AtBottom()
					m.chat.shown = true
				}
				m.moderation = nil
				m.mode = ""
				return nil
			}
			if m.editKind == "moderation-search" {
				m.moderation.query = m.input.Value()
			}
			return m.moderationMenu()
		}
	}
	if m.mode == "cover" || m.mode == "cover-review" {
		return m.coverKey(msg)
	}
	if m.mode == "form" && m.editKind == "cover-path" && msg.String() == "esc" {
		m.mode = "cover"
		m.input.SetValue("")
		m.input.Blur()
		m.view.GotoTop()
		return nil
	}
	if m.mode == "selection" && m.selection != nil {
		return m.updateSelection(msg)
	}
	key := msg.String()
	if key == "esc" && m.settingsDetail != "" {
		m.input.SetValue("")
		m.input.Blur()
		if m.mode == "pick" && m.editKind == "settings-detail" {
			m.settingsDetail = ""
			m.mode = ""
			m.view.SetYOffset(m.settingsPageOffset)
			return nil
		}
		return m.showSettingsDetail()
	}
	if m.mode == "chat-history-range" || m.mode == "chat-history" {
		return m.chatHistoryKey(msg)
	}
	if m.mode == "members" {
		return m.roomMembersKey(msg)
	}
	if key == "esc" {
		if cmd, handled := m.blocklistBack(); handled {
			return cmd
		}
		if cmd, handled := m.tagsBack(); handled {
			return cmd
		}
	}
	if key == "esc" && m.overlaySettings != nil {
		if m.mode == "pick" && m.editKind == "overlay-fields" {
			if navigation := m.overlaySettings; navigation.group != overlaySettingsRoot {
				navigation.positions[navigation.group] = overlaySettingsPosition{m.selected, m.view.YOffset()}
				navigation.group = overlaySettingsRoot
				return m.showOverlaySettings()
			}
			m.overlaySettings = nil
		} else {
			m.clearOverlayAppearancePreview()
			return m.showOverlaySettings()
		}
	}
	if key == "esc" {
		m.mode = ""
		m.qrGeneration++
		m.qr = nil
		m.qrText = ""
		m.faceURL = ""
		m.pendingAccount = nil
		m.input.SetValue("")
		m.input.Blur()
		if m.page == settingsPage {
			m.view.SetYOffset(m.settingsPageOffset)
		} else {
			m.view.GotoTop()
		}
		m.clearOverlayAppearancePreview()
		return nil
	}
	switch m.mode {
	case "form":
		if key == "enter" {
			return m.submitForm()
		}
		if m.stepOverlayNumber(key) {
			return nil
		}
		var cmd tea.Cmd
		m.input, cmd = m.input.Update(msg)
		m.updateOverlayAppearancePreview()
		return cmd
	case "pick":
		switch key {
		case "r":
			if m.editKind == "overlay-displays" {
				return m.pickOverlayDisplays()
			}
		case "up", "k":
			m.selected = max(0, m.selected-1)
		case "down", "j":
			m.selected = min(len(m.choices)-1, m.selected+1)
		case "pgup":
			m.selected = max(0, m.selected-m.pickerWindow())
		case "pgdown":
			m.selected = min(len(m.choices)-1, m.selected+m.pickerWindow())
		case "home":
			m.selected = 0
		case "end":
			m.selected = len(m.choices) - 1
		case "enter":
			return m.choose()
		case "space":
			if m.editKind == "output-events" || m.editKind == "overlay-displays" {
				return m.choose()
			}
		}
	case "confirm":
		switch key {
		case "left", "right", "up", "down", "tab", "h", "l", "j", "k":
			m.selected = 1 - m.selected
		case "enter":
			action := m.confirmAction
			m.mode = ""
			if m.selected == 1 {
				return m.perform(action)
			}
			if action == "speaker-apply" {
				return m.speakerConfirmationBack()
			}
			if action == "moderation-apply" {
				return m.moderationBack()
			}
			if action == tagsRemoveAction {
				return m.cancelTagRemoval()
			}
			m.pendingAccount = nil
			if m.overlaySettings != nil {
				return m.showOverlaySettings()
			}
		}
	case "login-save":
		if key == "enter" && m.pendingAccount != nil {
			return m.saveLogin(*m.pendingAccount)
		}
	case "qr", "face":
		if key == "enter" {
			m.mode = ""
			m.qrGeneration++
			m.qr = nil
			m.qrText = ""
			m.faceURL = ""
		}
	}
	m.view.SetContent(m.content())
	m.view, _ = m.view.Update(msg)
	return nil
}
func (m *Model) nextPoll() tea.Cmd {
	id := m.qrGeneration
	return tea.Tick(qrPollInterval, func(time.Time) tea.Msg { return pollTick{id} })
}
