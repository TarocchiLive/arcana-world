package tui

import (
	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	tea "charm.land/bubbletea/v2"
	"fmt"
)

func refreshOperation() operation[domain.Room] {
	return operation[domain.Room]{label: i18n.TUIOperationRefreshRoom, discardOnCancel: true, handle: (*Model).handleRefreshResult}
}

func (m *Model) adoptRoom(room *domain.Room) {
	m.setChatTarget(room.ID)
	if !room.Live || (m.room != nil && m.room.ID != room.ID) {
		m.stream = nil
		m.reveal = false
	}
	m.room = room
}

func (m *Model) handleRefreshResult(room domain.Room, err error, label i18n.Key) tea.Cmd {
	if room.ID == 0 {
		cmd, _ := m.resultError(label, err)
		return cmd
	}
	// 标签单独查询，失败也不能丢掉已确认的直播状态。
	m.adoptRoom(&room)
	if err != nil {
		m.warn(i18n.T(i18n.RoomTagsUnavailable))
	} else {
		m.log(i18n.T(i18n.TUILogRoomRefreshed))
	}
	return m.finishResult()
}

func startOperation() operation[app.StartOutcome] {
	return operation[app.StartOutcome]{label: i18n.TUIOperationStartLive, discardOnCancel: false, handle: (*Model).handleStartResult}
}

func (m *Model) handleStartResult(value app.StartOutcome, err error, label i18n.Key) tea.Cmd {
	if m.room != nil {
		if stream, started := value.ApplyStart(m.room, err); started {
			m.stream, m.reveal = stream, false
		}
	}
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	outcome := value
	s := outcome.Stream
	roomID, areaID := int64(0), int64(0)
	if m.room != nil {
		roomID, areaID = m.room.ID, m.room.AreaID
	}
	logger.Info("live start applied", "room", roomID, "area", areaID, "protocol", s.Protocol, "obs_configured", outcome.OBSConfigured, "obs_started", outcome.OBSStarted)
	m.log(i18n.T(i18n.TUILogLiveStarted))
	if outcome.OBSStarted {
		m.log(i18n.T(i18n.TUILogLiveOBSStarted))
	} else if outcome.OBSConfigured {
		m.log(i18n.T(i18n.TUILogLiveOBSConfigured))
	}
	if outcome.OBSErr != nil {
		logger.Warn("obs step failed after live start", "room", roomID, "area", areaID, "obs_configured", outcome.OBSConfigured, "obs_started", outcome.OBSStarted, "err", outcome.OBSErr)
		m.warn(i18n.T(i18n.TUILogLiveOBSFailed) + outcome.OBSErr.Error())
	}
	if s.Warning != "" {
		logger.Warn("live start returned warning", "room", roomID, "area", areaID, "warning", s.Warning)
		m.warn(s.Warning)
	}
	return m.finishResult()
}

func stopOperation() operation[app.StopOutcome] {
	return operation[app.StopOutcome]{label: i18n.TUIOperationStopLive, discardOnCancel: false, handle: (*Model).handleStopResult}
}

func (m *Model) handleStopResult(value app.StopOutcome, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	roomID := int64(0)
	if m.room != nil {
		roomID = m.room.ID
		m.room.Live = false
	}
	m.stream = nil
	m.reveal = false
	logger.Info("live stop applied", "room", roomID, "obs_stopped", value.OBSStopped)
	m.log(i18n.T(i18n.TUILogLiveStopped))
	if value.OBSStopped {
		m.log(i18n.T(i18n.TUILogLiveOBSStopped))
	}
	return m.finishResult()
}

func areasOperation() operation[app.AreaCatalog] {
	return operation[app.AreaCatalog]{label: i18n.TUIOperationFetchCategories, discardOnCancel: true, handle: (*Model).handleAreasResult}
}

func (m *Model) handleAreasResult(value app.AreaCatalog, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	catalog := value
	m.selection = newAreaSelection(catalog.All, catalog.Recent, m.room.AreaID)
	m.mode = "selection"
	m.view.GotoTop()
	m.progressStatus(i18n.T(i18n.TUIStatusCategorySelectHint))
	if catalog.HistoryErr != nil {
		logger.Warn("recent categories load failed", "room", m.room.ID, "err", catalog.HistoryErr)
		m.warn(i18n.T(i18n.TUILogRecentCategoriesFailed) + catalog.HistoryErr.Error())
	}
	return m.selection.Init()
}

func delayOperation() operation[bili.StreamDelay] {
	return operation[bili.StreamDelay]{label: i18n.TUIOperationReadDelay, discardOnCancel: true, handle: (*Model).handleDelayResult}
}

func (m *Model) handleDelayResult(delay bili.StreamDelay, err error, label i18n.Key) tea.Cmd {
	if cmd, failed := m.resultError(label, err); failed {
		return cmd
	}
	return m.form("delay", fmt.Sprintf(i18n.T(i18n.TUIFormDelay), delay.Min, delay.Max), fmt.Sprint(delay.Seconds), false)
}

func areaOperation() operation[*domain.Area] {
	return operation[*domain.Area]{label: i18n.TUIOperationUpdateCategory, discardOnCancel: false, handle: (*Model).handleAreaResult}
}

func (m *Model) handleAreaResult(value *domain.Area, err error, label i18n.Key) tea.Cmd {
	if value != nil && m.room != nil {
		m.room.AreaID = value.ID
		m.room.AreaName = value.Name
		m.room.ParentName = value.Parent
	}
	return m.completeOperation(label, err)
}

func titleOperation() operation[*string] {
	return operation[*string]{label: i18n.TUIOperationUpdateTitle, discardOnCancel: false, handle: (*Model).handleTitleResult}
}

func (m *Model) handleTitleResult(value *string, err error, label i18n.Key) tea.Cmd {
	if value != nil && m.room != nil {
		m.room.Title = *value
	}
	return m.completeOperation(label, err)
}

func announcementOperation() operation[*string] {
	return operation[*string]{label: i18n.TUIOperationUpdateAnnouncement, discardOnCancel: false, handle: (*Model).handleAnnouncementResult}
}

func (m *Model) handleAnnouncementResult(value *string, err error, label i18n.Key) tea.Cmd {
	if value != nil && m.room != nil {
		m.room.Announcement = *value
	}
	return m.completeOperation(label, err)
}

func tagsOperation() operation[[]domain.RoomTag] {
	return operation[[]domain.RoomTag]{label: i18n.RoomTagsOperation, handle: (*Model).handleTagsResult}
}

// 更新可能部分生效，回读失败时不能继续编辑旧列表。
func (m *Model) handleTagsResult(tags []domain.RoomTag, err error, label i18n.Key) tea.Cmd {
	m.room.Tags = tags
	if m.mode == "pick" && m.editKind == tagsKind {
		if tags == nil {
			m.mode = ""
		} else {
			m.showTags()
		}
	}
	return m.completeOperation(label, err)
}

var delaySetOperation = completionOperation(i18n.TUIOperationUpdateDelay)
