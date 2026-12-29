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
	list, err := app.RoomMembers(ctx, b.client, r.RoomId, r.Group == wire.ViewerGroup_FLEET)
	if err != nil {
		return err
	}
	v := &wire.ViewerList{Group: r.Group, Total: list.Total, Entries: make([]*wire.Viewer, len(list.Members))}
	for i, m := range list.Members {
		var role, score string
		if key := app.GuardRole(m.GuardLevel); key != "" {
			role = i18n.T(key)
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
	out.Viewers = viewerList(group, users)
	return nil
}

func (b *backend) searchViewers(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	b.viewers = viewerSelection{}
	if r.Target != 0 || r.OperationId != 0 {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	match, err := app.SearchViewer(ctx, b.client, r.Text)
	if err != nil {
		return err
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
	img, err := app.ViewerAvatar(ctx, b.client, user)
	if err != nil || ctx.Err() != nil {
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
	if _, ok := b.viewerTarget(r); !ok {
		return errors.New(i18n.T(i18n.BiliModerationInputInvalid))
	}
	group := moderationGroup(r.Group)
	label := group.Label(r.Remove)
	err := group.Apply(ctx, b.client, r.RoomId, r.Target, r.Remove, r.Hours)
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
