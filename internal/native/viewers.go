//go:build nativegui && cgo

package native

import (
	"context"
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"arcana-world/internal/bili"
	"arcana-world/internal/i18n"
	"arcana-world/internal/native/wire"
)

// 名单和搜索候选只在命令协程中访问。搜索不能授权移除，名单不能授权新增。
type viewerSelection struct {
	group, searchGroup wire.ViewerGroup
	users              []bili.RoomUser
	match              bili.RoomUser
	speaker            bili.RoomUser
	sequence           uint64
}

func (b *backend) viewerCommand(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if r.Action == wire.Action_SEARCH_VIEWERS && r.Target > 0 && r.Text == "" {
		// 只按已知身份读取头像；切换发言人时先丢弃上一次的授权。
		if r.OperationId != 0 {
			b.viewers = viewerSelection{}
		}
		user, ok := b.viewerTarget(r)
		if !ok {
			return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
		}
		if r.OperationId != 0 {
			// 打开资料时绑定身份。确认期间弹幕滚出主框，不应丢失已经核对的用户。
			b.viewers = viewerSelection{sequence: r.OperationId, speaker: user}
		}
		out.Thumbnail = b.avatar(ctx, user)
		return ctx.Err()
	}
	switch r.Group {
	case wire.ViewerGroup_AUDIENCE, wire.ViewerGroup_FLEET:
		if r.Action == wire.Action_LIST_VIEWERS {
			return b.roomMembers(ctx, r, out)
		}
	case wire.ViewerGroup_ADMINS, wire.ViewerGroup_BLOCKS, wire.ViewerGroup_MUTES:
		switch r.Action {
		case wire.Action_LIST_VIEWERS:
			return b.listViewers(ctx, r.Group, out)
		case wire.Action_SEARCH_VIEWERS:
			return b.searchViewers(ctx, r, out)
		case wire.Action_MODERATE:
			return b.moderate(ctx, r, out)
		}
	}
	return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
}

func (b *backend) roomMembers(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	var list bili.RoomMemberList
	var err error
	if r.Group == wire.ViewerGroup_FLEET {
		list, err = b.client.RoomFleet(ctx, r.RoomId)
	} else {
		list, err = b.client.RoomMembers(ctx, r.RoomId)
	}
	if err != nil {
		return err
	}
	v := &wire.ViewerList{Group: r.Group, Total: list.Total, Entries: make([]*wire.Viewer, len(list.Members))}
	for i, m := range list.Members {
		var role, score string
		switch m.GuardLevel {
		case 1:
			role = i18n.T(i18n.MembersGovernor)
		case 2:
			role = i18n.T(i18n.MembersAdmiral)
		case 3:
			role = i18n.T(i18n.MembersCaptain)
		}
		if r.Group == wire.ViewerGroup_AUDIENCE {
			score = fmt.Sprintf(i18n.T(i18n.MembersScore), m.Score)
		}
		v.Entries[i] = &wire.Viewer{
			Uid: m.UID, Name: chatText(m.Name, 128), Rank: m.Rank, Mystery: m.Mystery,
			Role: role, Score: score, Medal: chatMedal(m.MedalName, m.MedalLevel),
		}
	}
	out.Viewers = v
	return nil
}

func viewerList(group wire.ViewerGroup, users []bili.RoomUser) *wire.ViewerList {
	v := &wire.ViewerList{Group: group, Total: int64(len(users)), Entries: make([]*wire.Viewer, len(users))}
	for i, user := range users {
		v.Entries[i] = &wire.Viewer{Uid: user.UID, Name: chatText(user.Name, 128)}
	}
	return v
}

func (b *backend) listViewers(ctx context.Context, group wire.ViewerGroup, out *wire.Reply) error {
	var users []bili.RoomUser
	var err error
	switch group {
	case wire.ViewerGroup_ADMINS:
		users, err = b.client.RoomAdmins(ctx, b.room.ID)
	case wire.ViewerGroup_BLOCKS:
		users, err = b.client.RoomBlocks(ctx, b.room.ID)
	case wire.ViewerGroup_MUTES:
		users, err = b.client.RoomMutes(ctx, b.room.ID)
	}
	if err != nil {
		return err
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	b.viewers = viewerSelection{group: group, users: users}
	out.Viewers = viewerList(group, users)
	return nil
}

func (b *backend) searchViewers(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	b.viewers = viewerSelection{}
	query := strings.TrimSpace(r.Text)
	if query == "" {
		return errors.New(i18n.T(i18n.ModerationSearchRequired))
	}
	if utf8.RuneCountInString(query) > 4096 || r.Target != 0 || r.OperationId != 0 {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	users, err := b.client.SearchRoomUsers(ctx, query)
	if err != nil {
		return err
	}
	if len(users) == 0 {
		return errors.New(i18n.T(i18n.ModerationEmpty))
	}
	// 只在唯一命中完整名字或 UID 时消除歧义，绝不默认选搜索结果的第一项。
	match := users[0]
	if len(users) > 1 {
		matches := 0
		for _, u := range users {
			if u.Name == query || strconv.FormatInt(u.UID, 10) == query {
				match = u
				matches++
			}
		}
		if matches != 1 {
			return errors.New(i18n.T(i18n.ModerationAmbiguous))
		}
	}
	out.Thumbnail = b.avatar(ctx, match)
	if err := ctx.Err(); err != nil {
		return err
	}
	b.viewers.searchGroup, b.viewers.match = r.Group, match
	out.Viewers = viewerList(r.Group, []bili.RoomUser{match})
	return nil
}

func (b *backend) avatar(ctx context.Context, user bili.RoomUser) []byte {
	// 头像只是辅助核对，短超时或下载失败不丢弃已经取得的名单和身份。
	ctx, cancel := context.WithTimeout(ctx, 5*time.Second)
	defer cancel()
	if user.Face == "" {
		users, err := b.client.SearchRoomUsers(ctx, strconv.FormatInt(user.UID, 10))
		if err != nil {
			return nil
		}
		for _, u := range users {
			if u.UID == user.UID {
				user.Face = u.Face
				break
			}
		}
	}
	if user.Face == "" {
		return nil
	}
	img, err := b.client.FetchCover(ctx, user.Face)
	if err != nil {
		return nil
	}
	data, _ := coverPreview(img, 192, 192)
	return data
}

func (b *backend) viewerTarget(r *wire.Request) (bili.RoomUser, bool) {
	if r.OperationId != 0 {
		c := b.chat
		if c != nil && c.generation == r.Generation && c.room == r.RoomId && c.client == b.client && !r.Remove {
			if r.Action == wire.Action_SEARCH_VIEWERS {
				return c.speaker(r.OperationId, r.Target)
			}
			if r.OperationId == b.viewers.sequence && r.Target == b.viewers.speaker.UID {
				return b.viewers.speaker, true
			}
		}
	} else if r.Remove || r.Action == wire.Action_SEARCH_VIEWERS {
		if b.viewers.group == r.Group {
			for _, user := range b.viewers.users {
				if user.UID == r.Target {
					return user, true
				}
			}
		}
	} else if b.viewers.searchGroup == r.Group && b.viewers.match.UID == r.Target {
		return b.viewers.match, true
	}
	return bili.RoomUser{}, false
}

func (b *backend) moderate(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if r.Target <= 0 || (r.Group != wire.ViewerGroup_MUTES || r.Remove) && r.Hours != 0 {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	if r.Group == wire.ViewerGroup_MUTES && !r.Remove && r.Hours <= 0 && r.Hours != -1 {
		return errors.New(i18n.T(i18n.MuteHoursInvalid))
	}
	if _, ok := b.viewerTarget(r); !ok {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	var label i18n.Key
	var err error
	switch r.Group {
	case wire.ViewerGroup_ADMINS:
		if r.Remove {
			label, err = i18n.ModerationRemoveAdmin, b.client.RemoveRoomAdmin(ctx, r.RoomId, r.Target)
		} else {
			label, err = i18n.ModerationAddAdmin, b.client.AddRoomAdmin(ctx, r.RoomId, r.Target)
		}
	case wire.ViewerGroup_BLOCKS:
		if r.Remove {
			label, err = i18n.ModerationRemoveBlock, b.client.RemoveRoomBlock(ctx, r.RoomId, r.Target)
		} else {
			label, err = i18n.ModerationAddBlock, b.client.AddRoomBlock(ctx, r.RoomId, r.Target)
		}
	case wire.ViewerGroup_MUTES:
		if r.Remove {
			label, err = i18n.ModerationRemoveMute, b.client.RemoveRoomMute(ctx, r.RoomId, r.Target)
		} else {
			label, err = i18n.ModerationAddMute, b.client.MuteRoomUser(ctx, r.RoomId, r.Target, r.Hours)
		}
	}
	logger.Info("moderation result", "room", r.RoomId, "target", r.Target, "action", label, "err", err)
	if err != nil {
		return err
	}
	out.Notice = fmt.Sprintf(i18n.T(i18n.ModerationLog), r.RoomId, r.Target, i18n.T(label), i18n.T(i18n.ModerationSuccess))
	if r.OperationId == 0 {
		b.viewers = viewerSelection{}
		// 已成功的远端操作不能因刷新失败被误报为失败，避免用户重试。
		if err := b.listViewers(ctx, r.Group, out); err != nil {
			out.Notice += " · " + fmt.Sprintf(i18n.T(i18n.TUILogOperationFailed), i18n.T(i18n.MembersRefresh), err)
		}
	}
	return nil
}
