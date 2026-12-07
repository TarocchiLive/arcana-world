package tui

import (
	"context"
	"fmt"
	"slices"
	"strconv"
	"strings"

	"arcana-world/internal/bili"
	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
	tea "charm.land/bubbletea/v2"
)

// 标签弹层用 editKind 区分列表与添加表单；Esc 从表单或删除确认回到列表。
const (
	tagsKind         = "tags"
	tagsAddKind      = "tags-add"
	tagsAddItem      = "+add"
	tagsRemoveAction = "tags-remove"
)

// roomTagContents 返回标签文字，始终为非 nil 切片，便于网页序列化为数组。
func roomTagContents(tags []domain.RoomTag) []string {
	contents := make([]string, 0, len(tags))
	for _, t := range tags {
		contents = append(contents, t.Content)
	}
	return contents
}

func roomTagsRules() string {
	return fmt.Sprintf(i18n.T(i18n.RoomTagsRules), bili.MaxRoomTags, bili.MaxRoomTagRunes)
}

// showTags 打开或刷新标签列表，并保留可用的选中位置。
func (m *Model) showTags() tea.Cmd {
	if m.room == nil {
		return nil
	}
	selected := m.selected
	m.input.SetValue("")
	m.input.Blur()
	m.choices = []choice{{i18n.T(i18n.RoomTagsAdd), tagsAddItem}}
	for _, t := range m.room.Tags {
		m.choices = append(m.choices, choice{clean(t.Content), strconv.FormatInt(t.ID, 10)})
	}
	cmd := m.pick(tagsKind, i18n.T(i18n.RoomTagsTitle))
	m.selected = min(selected, len(m.choices)-1)
	return cmd
}

func (m *Model) chooseTag(value string) tea.Cmd {
	if value == tagsAddItem {
		if len(m.room.Tags) >= bili.MaxRoomTags {
			m.warnStatus(fmt.Sprintf(i18n.T(i18n.RoomTagsTooMany), bili.MaxRoomTags))
			return nil
		}
		return m.form(tagsAddKind, i18n.T(i18n.RoomTagsAddPrompt), "", false)
	}
	id, err := strconv.ParseInt(value, 10, 64)
	if err != nil {
		return nil
	}
	i := slices.IndexFunc(m.room.Tags, func(t domain.RoomTag) bool { return t.ID == id })
	if i < 0 {
		return nil
	}
	return m.confirmTagRemoval(tagRemoval{remove: []domain.RoomTag{m.room.Tags[i]}, list: true, selected: m.selected})
}

// tagRemoval 是等待确认的标签修改；list 表示从终端标签列表发起，确认或取消后回到该列表。
type tagRemoval struct {
	remove   []domain.RoomTag
	add      []string
	list     bool
	selected int
}

// confirmTagRemoval 删除会立即同步到平台且重新添加需再次审核，因此先确认。
func (m *Model) confirmTagRemoval(change tagRemoval) tea.Cmd {
	m.pendingTags = &change
	return m.confirm(fmt.Sprintf(i18n.T(i18n.RoomTagsRemoveConfirm), clean(strings.Join(roomTagContents(change.remove), "、"))), tagsRemoveAction)
}

// applyTagRemoval 执行已确认的修改；从终端列表发起时先回到列表等待结果。
func (m *Model) applyTagRemoval() tea.Cmd {
	change := m.pendingTags
	m.pendingTags = nil
	if change == nil {
		return nil
	}
	if change.list {
		m.selected = change.selected
		m.showTags()
	}
	return m.updateTags(change.remove, change.add)
}

// cancelTagRemoval 放弃待确认的删除；从终端列表发起时回到列表并选中原标签。
func (m *Model) cancelTagRemoval() tea.Cmd {
	change := m.pendingTags
	m.pendingTags = nil
	m.mode = ""
	if change == nil || !change.list {
		return nil
	}
	m.selected = change.selected
	return m.showTags()
}

func (m *Model) submitTags(value string) tea.Cmd {
	added, err := bili.NormalizeRoomTags([]string{value})
	if err != nil {
		m.warnStatus(clean(err.Error()))
		return nil
	}
	if len(added) == 0 {
		m.warnStatus(i18n.T(i18n.RoomTagsEmpty))
		return nil
	}
	existing := roomTagContents(m.room.Tags)
	added = slices.DeleteFunc(added, func(tag string) bool { return slices.Contains(existing, tag) })
	if len(added) == 0 {
		m.selected = 0
		m.showTags()
		m.log(i18n.T(i18n.RoomTagsDuplicate))
		return nil
	}
	if len(m.room.Tags)+len(added) > bili.MaxRoomTags {
		m.warnStatus(fmt.Sprintf(i18n.T(i18n.RoomTagsTooMany), bili.MaxRoomTags))
		return nil
	}
	m.selected = 0
	m.showTags()
	return m.updateTags(nil, added)
}

// updateTags 立即保存到直播间；部分失败时仍以重新读取的列表更新界面。
func (m *Model) updateTags(remove []domain.RoomTag, add []string) tea.Cmd {
	return work(m, tagsOperation(), func(ctx context.Context) (*[]domain.RoomTag, error) {
		tags, err := m.client.UpdateRoomTags(ctx, remove, add)
		if tags == nil {
			return nil, err
		}
		return &tags, err
	})
}

// tagsBack 处理 Esc：添加表单与删除确认回到标签列表；列表交给通用关闭逻辑。
func (m *Model) tagsBack() (tea.Cmd, bool) {
	if m.mode == "form" && m.editKind == tagsAddKind {
		m.selected = 0
		return m.showTags(), true
	}
	if m.mode == "confirm" && m.confirmAction == tagsRemoveAction {
		return m.cancelTagRemoval(), true
	}
	return nil, false
}
