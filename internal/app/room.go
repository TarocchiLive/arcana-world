package app

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"

	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/presentation"
)

// FetchRoom 在标签读取失败时仍返回已确认的房间状态；nil 标签表示未读取成功。
func FetchRoom(ctx context.Context, client *bili.Client) (domain.Room, error) {
	room, err := client.Room(ctx)
	if err != nil {
		return room, err
	}
	room.Tags, err = client.RoomTags(ctx)
	return room, err
}

type AreaCatalog struct {
	All, Recent []domain.Area
	HistoryErr  error
}

func LoadAreas(ctx context.Context, client *bili.Client, roomID int64, local []domain.Area) (AreaCatalog, error) {
	all, err := client.Areas(ctx)
	if err != nil {
		return AreaCatalog{}, err
	}
	recent, historyErr := client.RecentAreas(ctx, roomID, all)
	catalog := areaCatalog(all, recent, local)
	catalog.HistoryErr = historyErr
	return catalog, nil
}

// 目录和远端历史由本次请求独占。仅使用目录中的编号和名称，按远端、本地顺序去重。
func areaCatalog(all, recent, local []domain.Area) AreaCatalog {
	index := make(map[int64]int, len(all))
	catalog := AreaCatalog{All: all[:0], Recent: recent[:0]}
	for _, area := range all {
		if _, exists := index[area.ID]; exists {
			continue
		}
		index[area.ID] = len(catalog.All)
		catalog.All = append(catalog.All, area)
	}
	for _, history := range [][]domain.Area{recent, local} {
		for _, area := range history {
			if i, ok := index[area.ID]; ok {
				catalog.Recent = append(catalog.Recent, catalog.All[i])
				delete(index, area.ID)
			}
		}
	}
	return catalog
}

// ApplyStart 在平台确认后才更新直播状态。解析推流信息失败也已开播，但不能沿用旧密钥；
// OBS 失败不影响已取得的推流信息。
func (out *StartOutcome) ApplyStart(room *domain.Room, err error) (*domain.Stream, bool) {
	if err != nil && !bili.Committed(err) {
		return nil, false
	}
	room.Live = true
	if err != nil {
		return nil, true
	}
	return &out.Stream, true
}

// ApplyCover 只有发布成功才能丢弃草稿；平台审核状态解析失败时也保留刚提交的封面。
func ApplyCover(room *domain.Room, update bili.CoverUpdate, err error) bool {
	if err != nil && !bili.Committed(err) {
		return false
	}
	room.CoverURL = update.URL
	room.CoverStatus = presentation.PlainText(journal.Redact(update.Status), 64)
	if update.Reason != "" {
		room.CoverStatus += " · " + presentation.PlainText(journal.Redact(update.Reason), 200)
	}
	return true
}

// prependRecent 保留其他所有条目，包括它们之间的重复项。
func prependRecent[T any, K comparable](history []T, value T, limit int, identity func(T) K) []T {
	recent := make([]T, 1, min(limit, len(history)+1))
	recent[0] = value
	key := identity(value)
	for _, old := range history {
		if len(recent) == limit {
			break
		}
		if identity(old) != key {
			recent = append(recent, old)
		}
	}
	return recent
}

// SetArea 和 SetTitle 在远端成功后才保存历史；本地保存失败也要返回远端已采用的值。
func (m *Session) SetArea(ctx context.Context, client *bili.Client, roomID int64, area domain.Area) (*domain.Area, error) {
	if err := client.SetArea(ctx, roomID, area.ID); err != nil {
		return nil, err
	}
	cfg := m.store.Config()
	cfg.RecentAreas = prependRecent(cfg.RecentAreas, area, 10, func(a domain.Area) int64 { return a.ID })
	return &area, m.store.SaveConfig(cfg)
}

func (m *Session) SetTitle(ctx context.Context, client *bili.Client, roomID int64, title string) (*string, error) {
	title = strings.TrimSpace(title)
	if err := client.SetTitle(ctx, roomID, title); err != nil {
		return nil, err
	}
	cfg := m.store.Config()
	cfg.RecentTitles = prependRecent(cfg.RecentTitles, title, 5, func(s string) string { return s })
	return &title, m.store.SaveConfig(cfg)
}

func SetAnnouncement(ctx context.Context, client *bili.Client, roomID int64, text string) (*string, error) {
	text = strings.TrimSpace(text)
	if err := client.SetAnnouncement(ctx, roomID, text); err != nil {
		return nil, err
	}
	return &text, nil
}

// RoomChanges 只包含用户提交的字段。公告和标签的空字符串表示清空，延时可为零。
type RoomChanges struct {
	Title, Announcement, Tags *string
	Delay                     *int32
}

type RoomSaveOutcome struct {
	Notice string
	Delay  *int32
}

func (o *RoomSaveOutcome) applied(label i18n.Key) {
	if o.Notice != "" {
		o.Notice += " · "
	}
	o.Notice += fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(label))
}

// SaveRoom 先校验本地输入，再逐项提交。出错时保留之前的提交和标签接口回读的实际结果。
func (m *Session) SaveRoom(ctx context.Context, client *bili.Client, room *domain.Room, changes RoomChanges) (RoomSaveOutcome, error) {
	var out RoomSaveOutcome
	if changes.Title != nil && strings.TrimSpace(*changes.Title) == "" {
		return out, errors.New(i18n.T(i18n.BiliRoomTitleInvalid))
	}
	if changes.Delay != nil && *changes.Delay < 0 {
		return out, errors.New(i18n.T(i18n.TUIValidationDelay))
	}
	var remove []domain.RoomTag
	var add []string
	if changes.Tags != nil {
		if room.Tags == nil {
			return out, errors.New(i18n.T(i18n.TUIStatusRoomRequired))
		}
		desired, err := bili.NormalizeRoomTags([]string{*changes.Tags})
		if err != nil {
			return out, err
		}
		// 仅删除确认时可见的标签，不在提交前重新拉取并删除别处新增的标签。
		for _, tag := range room.Tags {
			if !slices.Contains(desired, tag.Content) {
				remove = append(remove, tag)
			}
		}
		for _, name := range desired {
			if !slices.ContainsFunc(room.Tags, func(t domain.RoomTag) bool { return t.Content == name }) {
				add = append(add, name)
			}
		}
	}
	if changes.Title != nil {
		value, err := m.SetTitle(ctx, client, room.ID, *changes.Title)
		if value != nil {
			room.Title = *value
			out.applied(i18n.TUIOperationUpdateTitle)
		}
		if err != nil {
			return out, err
		}
	}
	if changes.Announcement != nil {
		value, err := SetAnnouncement(ctx, client, room.ID, *changes.Announcement)
		if err != nil {
			return out, err
		}
		room.Announcement = *value
		out.applied(i18n.TUIOperationUpdateAnnouncement)
	}
	if changes.Tags != nil {
		if len(remove) != 0 || len(add) != 0 {
			tags, err := client.UpdateRoomTags(ctx, remove, add)
			room.Tags = tags
			if err != nil {
				return out, err
			}
		}
		out.applied(i18n.RoomTagsOperation)
	}
	if changes.Delay != nil {
		if err := client.SetTimeShift(ctx, int(*changes.Delay)); err != nil {
			return out, err
		}
		out.Delay = changes.Delay
		out.applied(i18n.TUIOperationUpdateDelay)
	}
	return out, nil
}
