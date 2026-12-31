package app

import (
	"context"
	"errors"
	"image"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"arcana-world/internal/bili"
	"arcana-world/internal/i18n"
)

func RoomMembers(ctx context.Context, client *bili.Client, roomID int64, fleet bool) (bili.RoomMemberList, error) {
	if fleet {
		return client.RoomFleet(ctx, roomID)
	}
	return client.RoomMembers(ctx, roomID)
}

func GuardRole(level int) i18n.Key {
	switch level {
	case 1:
		return i18n.MembersGovernor
	case 2:
		return i18n.MembersAdmiral
	case 3:
		return i18n.MembersCaptain
	}
	return ""
}

// ViewerSearchError 表示需要用户修改输入，而非请求失败。
type ViewerSearchError i18n.Key

func (e ViewerSearchError) Error() string { return i18n.T(i18n.Key(e)) }

func SearchViewer(ctx context.Context, client *bili.Client, query string) (bili.RoomUser, error) {
	query = strings.TrimSpace(query)
	if query == "" {
		return bili.RoomUser{}, ViewerSearchError(i18n.ModerationSearchRequired)
	}
	if utf8.RuneCountInString(query) > 4096 {
		return bili.RoomUser{}, ViewerSearchError(i18n.BiliModerationInputInvalid)
	}
	users, err := client.SearchRoomUsers(ctx, query)
	if err != nil {
		return bili.RoomUser{}, err
	}
	return matchViewer(users, query)
}

// 多个候选中只接受唯一的完整名字或 UID；两种命中指向不同用户时仍需消歧。
func matchViewer(users []bili.RoomUser, query string) (bili.RoomUser, error) {
	switch len(users) {
	case 0:
		return bili.RoomUser{}, ViewerSearchError(i18n.ModerationEmpty)
	case 1:
		return users[0], nil
	}
	var match bili.RoomUser
	for _, user := range users {
		if user.Name != query && strconv.FormatInt(user.UID, 10) != query {
			continue
		}
		if match.UID != 0 {
			return bili.RoomUser{}, ViewerSearchError(i18n.ModerationAmbiguous)
		}
		match = user
	}
	if match.UID == 0 {
		return bili.RoomUser{}, ViewerSearchError(i18n.ModerationAmbiguous)
	}
	return match, nil
}

// 头像只辅助核对已确定的身份。按 UID 补查时不能使用同名候选的头像。
func ViewerAvatar(ctx context.Context, client *bili.Client, user bili.RoomUser) (image.Image, error) {
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	if user.Face == "" {
		users, err := client.SearchRoomUsers(ctx, strconv.FormatInt(user.UID, 10))
		if err != nil {
			return nil, err
		}
		for _, candidate := range users {
			if candidate.UID == user.UID {
				user.Face = candidate.Face
				break
			}
		}
		if user.Face == "" {
			return nil, errors.New(i18n.T(i18n.ModerationAvatarMissing))
		}
	}
	return client.FetchCover(ctx, user.Face)
}

type ModerationGroup uint8

const (
	Admins ModerationGroup = iota + 1
	Blocks
	Mutes
)

func (g ModerationGroup) List(ctx context.Context, client *bili.Client, roomID int64) ([]bili.RoomUser, error) {
	switch g {
	case Admins:
		return client.RoomAdmins(ctx, roomID)
	case Blocks:
		return client.RoomBlocks(ctx, roomID)
	case Mutes:
		return client.RoomMutes(ctx, roomID)
	default:
		return nil, errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
}

func (g ModerationGroup) Label(remove bool) i18n.Key {
	switch g {
	case Admins:
		if remove {
			return i18n.ModerationRemoveAdmin
		}
		return i18n.ModerationAddAdmin
	case Blocks:
		if remove {
			return i18n.ModerationRemoveBlock
		}
		return i18n.ModerationAddBlock
	case Mutes:
		if remove {
			return i18n.ModerationRemoveMute
		}
		return i18n.ModerationAddMute
	}
	return ""
}

func ValidMuteHours(hours int64) bool { return hours == -1 || hours > 0 }

// 调用方先核对当前房间和用户的确认目标。永久禁言和直播黑名单是独立操作。
func (g ModerationGroup) Apply(ctx context.Context, client *bili.Client, roomID, target int64, remove bool, hours int64) error {
	if roomID <= 0 || target <= 0 || (g != Mutes || remove) && hours != 0 {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	switch g {
	case Admins:
		if remove {
			return client.RemoveRoomAdmin(ctx, roomID, target)
		}
		return client.AddRoomAdmin(ctx, roomID, target)
	case Blocks:
		if remove {
			return client.RemoveRoomBlock(ctx, roomID, target)
		}
		return client.AddRoomBlock(ctx, roomID, target)
	case Mutes:
		if remove {
			return client.RemoveRoomMute(ctx, roomID, target)
		}
		if !ValidMuteHours(hours) {
			return errors.New(i18n.T(i18n.MuteHoursInvalid))
		}
		return client.MuteRoomUser(ctx, roomID, target, hours)
	default:
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
}
