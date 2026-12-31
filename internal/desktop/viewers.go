//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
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
	switch c := r.Command.(type) {
	case *wire.Request_ListViewers:
		if c.ListViewers == wire.ViewerGroup_AUDIENCE || c.ListViewers == wire.ViewerGroup_FLEET {
			return b.roomMembers(ctx, r.RoomId, c.ListViewers, out)
		}
		return b.listViewers(ctx, c.ListViewers, out)
	case *wire.Request_FindViewer:
		return b.findViewer(ctx, c.FindViewer, out)
	case *wire.Request_ViewSpeaker:
		// 切换发言人时先丢弃上一次的授权。
		b.viewers = viewerSelection{}
		user, ok := bili.RoomUser{}, false
		if b.chatCurrent(r) {
			user, ok = b.chat.speaker(c.ViewSpeaker.Sequence, c.ViewSpeaker.Uid)
		}
		if !ok {
			return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
		}
		// 打开资料时绑定身份。确认期间弹幕滚出主框，不应丢失已经核对的用户。
		b.viewers = viewerSelection{sequence: c.ViewSpeaker.Sequence, speaker: user}
		return b.sendAvatar(ctx, user, out)
	case *wire.Request_ViewListed:
		user, ok := b.viewers.listed(c.ViewListed.Group, c.ViewListed.Uid)
		if !ok {
			return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
		}
		return b.sendAvatar(ctx, user, out)
	case *wire.Request_Moderate:
		return b.moderate(ctx, r, c.Moderate, out)
	}
	return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
}

func (b *backend) chatCurrent(r *wire.Request) bool {
	c := b.chat
	return c != nil && c.generation == r.Generation && c.room == r.RoomId && c.client == b.client
}

func (v *viewerSelection) listed(group wire.ViewerGroup, uid int64) (bili.RoomUser, bool) {
	if v.group == group {
		for _, user := range v.users {
			if user.UID == uid {
				return user, true
			}
		}
	}
	return bili.RoomUser{}, false
}

func (b *backend) roomMembers(ctx context.Context, roomID int64, group wire.ViewerGroup, out *wire.Reply) error {
	list, err := app.RoomMembers(ctx, b.client, roomID, group == wire.ViewerGroup_FLEET)
	if err != nil {
		return err
	}
	v := &wire.ViewerList{Group: group, Total: list.Total, Entries: make([]*wire.Viewer, len(list.Members))}
	for i, m := range list.Members {
		var role, score string
		if key := app.GuardRole(m.GuardLevel); key != "" {
			role = i18n.T(key)
		}
		if group == wire.ViewerGroup_AUDIENCE {
			score = fmt.Sprintf(i18n.T(i18n.MembersScore), m.Score)
		}
		v.Entries[i] = &wire.Viewer{
			Uid: m.UID, Name: chatText(m.Name, 128), Rank: m.Rank, Mystery: m.Mystery,
			Role: role, Score: score, Medal: chatMedal(m.MedalName, m.MedalLevel),
		}
	}
	out.Result = &wire.Reply_Viewers{Viewers: v}
	return nil
}

func moderationGroup(group wire.ViewerGroup) app.ModerationGroup {
	switch group {
	case wire.ViewerGroup_ADMINS:
		return app.Admins
	case wire.ViewerGroup_BLOCKS:
		return app.Blocks
	case wire.ViewerGroup_MUTES:
		return app.Mutes
	}
	return 0
}

func (b *backend) listViewers(ctx context.Context, group wire.ViewerGroup, out *wire.Reply) error {
	users, err := moderationGroup(group).List(ctx, b.client, b.room.ID)
	if err != nil {
		return err
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	b.viewers = viewerSelection{group: group, users: users}
	v := &wire.ViewerList{Group: group, Total: int64(len(users)), Entries: make([]*wire.Viewer, len(users))}
	for i, user := range users {
		v.Entries[i] = &wire.Viewer{Uid: user.UID, Name: chatText(user.Name, 128)}
	}
	out.Result = &wire.Reply_Viewers{Viewers: v}
	return nil
}

func (b *backend) findViewer(ctx context.Context, c *wire.FindViewer, out *wire.Reply) error {
	b.viewers = viewerSelection{}
	if moderationGroup(c.Group) == 0 {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	match, err := app.SearchViewer(ctx, b.client, c.Query)
	if err != nil {
		return err
	}
	avatar := b.avatar(ctx, match)
	if err := ctx.Err(); err != nil {
		return err
	}
	b.viewers.searchGroup, b.viewers.match = c.Group, match
	out.Result = &wire.Reply_Match{Match: &wire.ViewerMatch{
		Viewer: &wire.Viewer{Uid: match.UID, Name: chatText(match.Name, 128)}, Avatar: avatar,
	}}
	return nil
}

func (b *backend) sendAvatar(ctx context.Context, user bili.RoomUser, out *wire.Reply) error {
	if data := b.avatar(ctx, user); len(data) != 0 {
		out.Result = &wire.Reply_Image{Image: data}
	}
	return ctx.Err()
}

func (b *backend) avatar(ctx context.Context, user bili.RoomUser) []byte {
	img, err := app.ViewerAvatar(ctx, b.client, user)
	if err != nil || ctx.Err() != nil {
		return nil
	}
	data, _ := coverPreview(img, 192, 192)
	return data
}

// 已核对的发言人和搜索结果只能新增，名单成员只能移除。
func (b *backend) viewerTarget(r *wire.Request, m *wire.Moderate) bool {
	v := &b.viewers
	switch {
	case m.Uid <= 0:
		return false
	case m.Sequence != 0:
		return !m.Remove && b.chatCurrent(r) && m.Sequence == v.sequence && m.Uid == v.speaker.UID
	case m.Remove:
		_, ok := v.listed(m.Group, m.Uid)
		return ok
	default:
		return v.searchGroup == m.Group && v.match.UID == m.Uid
	}
}

func (b *backend) moderate(ctx context.Context, r *wire.Request, m *wire.Moderate, out *wire.Reply) error {
	group := moderationGroup(m.Group)
	if group == 0 || !b.viewerTarget(r, m) {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	label := group.Label(m.Remove)
	err := group.Apply(ctx, b.client, r.RoomId, m.Uid, m.Remove, m.Hours)
	logger.Info("moderation result", "room", r.RoomId, "target", m.Uid, "action", label, "err", err)
	if err != nil {
		return err
	}
	out.Notice = fmt.Sprintf(i18n.T(i18n.ModerationLog), r.RoomId, m.Uid, i18n.T(label), i18n.T(i18n.ModerationSuccess))
	if m.Sequence == 0 {
		b.viewers = viewerSelection{}
		// 已成功的远端操作不能因刷新失败被误报为失败，避免用户重试。
		if err := b.listViewers(ctx, m.Group, out); err != nil {
			out.Notice += " · " + fmt.Sprintf(i18n.T(i18n.TUILogOperationFailed), i18n.T(i18n.MembersRefresh), err)
		}
	}
	return nil
}
