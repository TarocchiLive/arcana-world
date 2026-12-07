// SPDX-License-Identifier: GPL-3.0-only
package bili

import (
	"cmp"
	"context"
	"errors"
	"fmt"
	"net/http"
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"arcana-world/internal/domain"
	"arcana-world/internal/i18n"
)

const (
	// MaxRoomTags 是平台允许的标签总数。
	MaxRoomTags = 20
	// MaxRoomTagRunes 是单个标签的字符上限，中英文都按字符计。
	MaxRoomTagRunes = 20
)

const roomTagService = "/xlive/app-blink/v1/liveTagService/"

// 以下代码只在 liveTagService 中使用，不得跨接口复用。
const (
	codeRoomTagsTooMany = 10004
	codeRoomTagMissing  = 10005
	codeRoomTagRejected = 10007
	codeRoomTagExists   = 10008
)

// NormalizeRoomTags 按常见分隔符拆分输入，清理控制字符与首尾空白并去重，保留首次出现的顺序。
// 平台会拒绝含逗号的标签，因此逗号只作分隔符。
func NormalizeRoomTags(items []string) ([]string, error) {
	var tags []string
	for _, item := range items {
		for _, part := range strings.FieldsFunc(item, func(r rune) bool {
			switch r {
			case '\n', '\r', ',', '，', '、', ';', '；':
				return true
			}
			return false
		}) {
			part = strings.ToValidUTF8(part, "")
			part = strings.Map(func(r rune) rune {
				if unicode.IsControl(r) {
					return -1
				}
				return r
			}, part)
			part = strings.TrimSpace(part)
			if part == "" || slices.Contains(tags, part) {
				continue
			}
			if utf8.RuneCountInString(part) > MaxRoomTagRunes {
				return nil, fmt.Errorf(i18n.T(i18n.RoomTagsTooLong), MaxRoomTagRunes)
			}
			tags = append(tags, part)
		}
	}
	if len(tags) > MaxRoomTags {
		return nil, fmt.Errorf(i18n.T(i18n.RoomTagsTooMany), MaxRoomTags)
	}
	return tags, nil
}

// RoomTags 读取当前账号的直播间标签，按创建时间升序返回；无标签时返回空切片。
func (c *Client) RoomTags(ctx context.Context) ([]domain.RoomTag, error) {
	type entry struct {
		ID      integer `json:"tag_id"`
		Content string  `json:"tag_content"`
		Created integer `json:"create_time"`
	}
	var d struct {
		Tags []entry `json:"tags"`
	}
	if err := c.call(ctx, http.MethodGet, c.LiveBase, roomTagService+"GetLiveTags", nil, nil, false, false, &d); err != nil {
		return nil, err
	}
	// 接口按创建时间倒序返回；改为升序，使新标签排在末尾。
	slices.SortStableFunc(d.Tags, func(a, b entry) int {
		return cmp.Or(cmp.Compare(a.Created, b.Created), cmp.Compare(a.ID, b.ID))
	})
	tags := make([]domain.RoomTag, 0, len(d.Tags))
	for _, t := range d.Tags {
		tags = append(tags, domain.RoomTag{ID: int64(t.ID), Content: t.Content})
	}
	return tags, nil
}

func (c *Client) addRoomTag(ctx context.Context, content string) error {
	p, err := c.csrf(values("tag_content", content))
	if err != nil {
		return err
	}
	return c.call(ctx, http.MethodPost, c.LiveBase, roomTagService+"AddLiveTag", nil, p, false, false, nil)
}

func (c *Client) deleteRoomTag(ctx context.Context, id int64) error {
	p, err := c.csrf(values("tag_id", decimal(id)))
	if err != nil {
		return err
	}
	return c.call(ctx, http.MethodPost, c.LiveBase, roomTagService+"DeleteLiveTag", nil, p, false, false, nil)
}

// UpdateRoomTags 按 remove 的 tag_id 删除，再按顺序添加 add，最后重新读取标签列表。
// 只操作调用方明确给出的标签，不删除界面未见过的标签。
// 部分失败时仍返回重新读取到的列表；读取也失败时列表为 nil。
func (c *Client) UpdateRoomTags(ctx context.Context, remove []domain.RoomTag, add []string) ([]domain.RoomTag, error) {
	var failure error
	var apiErr *APIError
	removed, added := 0, 0
	for _, tag := range remove {
		err := c.deleteRoomTag(ctx, tag.ID)
		if err != nil && !(errors.As(err, &apiErr) && apiErr.Code == codeRoomTagMissing) {
			failure = err
			break
		}
		removed++
	}
	var rejected []string
	if failure == nil {
	adding:
		for _, content := range add {
			err := c.addRoomTag(ctx, content)
			switch {
			case err == nil:
				added++
			case errors.As(err, &apiErr) && apiErr.Code == codeRoomTagExists:
				added++
			case errors.As(err, &apiErr) && apiErr.Code == codeRoomTagRejected:
				rejected = append(rejected, content)
			case errors.As(err, &apiErr) && apiErr.Code == codeRoomTagsTooMany:
				failure = fmt.Errorf(i18n.T(i18n.RoomTagsTooMany), MaxRoomTags)
				break adding
			default:
				failure = err
				break adding
			}
		}
	}
	var rejectedErr error
	if len(rejected) > 0 {
		rejectedErr = fmt.Errorf(i18n.T(i18n.RoomTagsRejected), strings.Join(rejected, "、"))
	}
	logger.Info("room tags updated", "removed", removed, "added", added, "rejected", len(rejected))
	tags, readErr := c.RoomTags(ctx)
	if readErr != nil {
		return nil, errors.Join(rejectedErr, failure, readErr)
	}
	return tags, errors.Join(rejectedErr, failure)
}
