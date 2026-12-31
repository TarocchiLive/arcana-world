//go:build nativegui && cgo

package desktop

import (
	"context"
	"errors"
	"fmt"
	"sync"
	"time"

	"arcana-world/internal/app"
	"arcana-world/internal/bili"
	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/journal"
	"arcana-world/internal/presentation"
)

// 发布协程只持有当前房间的只读配置，不读取 backend 上可被命令替换的字段。
// 监听器的代次还会随代理、凭据和监听开关变化，与窗口的账号代次分开校验。
type chatStream struct {
	generation, source uint64
	room               int64
	uid                string
	client             *bili.Client
	listener           *danmaku.Listener
	history            *danmaku.History
	view               *chatSubscription
	filter             app.ChatFilter
	stop               context.CancelFunc
	done               chan struct{}

	audience     string
	nextAudience time.Time
	cursor       app.ChatCursor
	expires      time.Time
	mu           sync.Mutex
	visibleVisit uint64
	visible      []chatSpeaker
	oldest       int
}

type chatSpeaker struct {
	sequence uint64
	uid      int64
	face     string
	expires  time.Time
}

func (c *chatStream) halt() {
	if c == nil || c.stop == nil {
		return
	}
	c.stop()
	<-c.done
	c.stop, c.done = nil, nil
}

func (b *backend) syncChat(cfg config.Config) {
	var room int64
	if b.room != nil && b.verified != nil && b.verified.UID == cfg.ActiveUID && cfg.ActiveUID != "" {
		room = b.room.ID
	}
	var source uint64
	if b.listener != nil {
		source = b.listener.Snapshot().Generation
	}
	old := b.chat
	same := old != nil && old.generation == b.generation && old.uid == cfg.ActiveUID && old.room == room && old.client == b.client
	if same && old.source == source && old.filter.Matches(&cfg) {
		return
	}
	// 旧推送全部退出后再发配置回执，防止同代同房间的旧屏蔽规则覆盖新列表。
	old.halt()
	c := &chatStream{
		generation: b.generation, source: source, room: room, uid: cfg.ActiveUID,
		client: b.client, listener: b.listener, history: b.history, view: &b.chatView,
		filter:   app.NewChatFilter(&cfg),
		audience: i18n.T(i18n.TUIAudienceUnknown),
	}
	if same {
		c.audience, c.nextAudience = old.audience, old.nextAudience
		c.cursor = old.cursor
	} else {
		b.viewers = viewerSelection{}
	}
	b.chat = c
}

func (c *chatStream) snapshot() danmaku.Snapshot {
	if c.listener != nil && c.room > 0 {
		s := c.listener.Snapshot()
		if s.Generation == c.source && s.AccountUID == c.uid && (s.RoomID == 0 || s.RoomID == c.room) {
			return s
		}
	}
	return danmaku.Snapshot{}
}

func (c *chatStream) connected() bool {
	s := c.snapshot()
	return s.Phase == danmaku.PhaseConnected && s.RoomID == c.room
}

func (c *chatStream) status() *wire.ChatFeed {
	return &wire.ChatFeed{RoomId: c.room, Connected: c.connected(), Audience: c.audience, Limit: uint32(c.filter.Limit)}
}

func (c *chatStream) start(ctx context.Context, tasks *sync.WaitGroup, push func(*wire.Push) bool) {
	ctx, c.stop = context.WithCancel(ctx)
	c.done = make(chan struct{})
	// 在串行命令协程内复制凭据；仅弹幕页可见时才请求人数。
	request := c.client.AudienceRequest(c.room)
	tasks.Go(func() {
		defer close(c.done)
		defer c.stop()
		c.watch(ctx, request, tasks, push)
	})
}

func (c *chatStream) watch(ctx context.Context, request func(context.Context) (int64, error), tasks *sync.WaitGroup, push func(*wire.Push) bool) {
	ticker := time.NewTicker(app.ChatRefreshInterval)
	defer ticker.Stop()
	var revision, visit uint64
	var connected, failed bool
	var audience string
	var counts chan string
	for ctx.Err() == nil {
		s := c.snapshot()
		online := s.Phase == danmaku.PhaseConnected && s.RoomID == c.room
		id := c.view.id.Load()
		if id != visit && visit != 0 {
			c.remember(0, nil, nil, true)
			visit = 0
		}
		if id != 0 && counts == nil && !time.Now().Before(c.nextAudience) {
			counts = make(chan string, 1)
			result := counts
			tasks.Go(func() {
				call, cancel := context.WithTimeout(ctx, app.AudienceTimeout)
				defer cancel()
				count, err := request(call)
				text := i18n.T(i18n.TUIAudienceUnknown)
				if err == nil {
					text = fmt.Sprintf(i18n.T(i18n.TUIAudienceCount), count)
				}
				result <- text
			})
		}
		reset := c.history != nil && id != 0 && (visit != id || !c.expires.IsZero() && !time.Now().Before(c.expires))
		var events []danmaku.Event
		var notice string
		if c.history != nil && (!c.cursor.Loaded || reset || id != 0 && revision != s.Revision) {
			var err error
			if id == 0 {
				err = c.cursor.Begin(c.history, c.room)
			} else {
				events, reset, err = c.cursor.Read(ctx, c.history, c.room, c.filter.Limit, c.filter.Visible, reset)
			}
			if err == nil {
				visit, revision, failed = id, s.Revision, false
			} else if !failed && ctx.Err() == nil {
				failed = true
				logger.Warn("chat history read failed", "room", c.room, "err", err)
				notice = fmt.Sprintf(i18n.T(i18n.TUILogOperationFailed), i18n.T(i18n.DanmakuHistory), chatText(err.Error(), 256))
			}
		}
		if len(events) > 0 || reset || connected != online || (id != 0 && audience != c.audience) || notice != "" {
			connected, audience = online, c.audience
			if !c.publish(ctx, id, events, online, reset, notice, push) {
				return
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-c.view.wake:
		case c.audience = <-counts:
			counts = nil
			c.nextAudience = time.Now().Add(app.AudienceInterval)
		case <-ticker.C:
		}
	}
}

// 仅第一帧重置；离开页面后不再编码剩余分片，已排队的旧帧由窗口按访问编号丢弃。
func (c *chatStream) publish(ctx context.Context, id uint64, events []danmaku.Event, online, reset bool, notice string, push func(*wire.Push) bool) bool {
	send := func(visit uint64, feed *wire.ChatFeed) bool {
		return push(&wire.Push{Generation: c.generation, Notice: notice, Body: &wire.Push_Chat{Chat: &wire.ChatPush{Visit: visit, Feed: feed}}})
	}
	for {
		if ctx.Err() != nil {
			return false
		}
		batch := events[:min(len(events), 64)]
		feed := &wire.ChatFeed{RoomId: c.room, Limit: uint32(c.filter.Limit), Audience: c.audience, Connected: online, Reset_: reset}
		if len(batch) != 0 && c.view.id.Load() != id {
			// 离开弹幕页只丢弃正文；其他页面仍需要最新连接状态。
			return send(0, &wire.ChatFeed{RoomId: c.room, Connected: online})
		}
		if len(batch) != 0 {
			// 每帧独立持有连续的消息存储，避免按弹幕分配对象或回收仍在发往窗口的帧。
			messages := make([]wire.ChatMessage, len(batch))
			feed.Messages = make([]*wire.ChatMessage, len(batch))
			for i, event := range batch {
				chatMessage(&messages[i], event)
				feed.Messages[i] = &messages[i]
			}
		}
		c.remember(id, batch, feed.Messages, reset)
		if !send(id, feed) {
			return false
		}
		events = events[len(batch):]
		if len(events) == 0 || c.view.id.Load() != id {
			return true
		}
		reset, notice = false, ""
	}
}

// 环形保留当前主框中可核对的发言人。仅记录本帧，不能提前授权后续尚未发送的分片。
func (c *chatStream) remember(visit uint64, events []danmaku.Event, messages []*wire.ChatMessage, reset bool) {
	if !reset && len(events) == 0 {
		return
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if reset || c.visibleVisit != visit {
		c.visibleVisit = visit
		c.visible, c.oldest, c.expires = nil, 0, time.Time{}
	}
	for i, e := range events {
		s := chatSpeaker{sequence: e.Sequence, uid: messages[i].Uid, face: e.Face, expires: e.Time.Add(app.ChatLifetime)}
		if len(c.visible) < c.filter.Limit {
			c.visible = append(c.visible, s)
		} else {
			c.visible[c.oldest] = s
			c.oldest = (c.oldest + 1) % len(c.visible)
		}
	}
	if len(c.visible) > 0 {
		c.expires = c.visible[c.oldest].expires
	}
}

func (c *chatStream) speaker(sequence uint64, uid int64) (bili.RoomUser, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	if c.visibleVisit == 0 || c.visibleVisit != c.view.id.Load() {
		return bili.RoomUser{}, false
	}
	for _, s := range c.visible {
		if s.sequence == sequence && s.uid == uid && uid > 0 && time.Now().Before(s.expires) {
			return bili.RoomUser{UID: uid, Face: s.face}, true
		}
	}
	return bili.RoomUser{}, false
}

func (b *backend) chatCommand(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if b.room == nil || r.RoomId <= 0 || b.room.ID != r.RoomId || b.verified == nil || b.client == nil {
		return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
	}
	cfg := b.store.Config()
	if cfg.ActiveUID == "" || b.verified.UID != cfg.ActiveUID {
		return errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	if c, ok := r.Command.(*wire.Request_SendChat); ok {
		if err := app.SendChat(ctx, b.client, b.listener, cfg.ActiveUID, r.RoomId, c.SendChat); err != nil {
			return err
		}
		out.Notice = fmt.Sprintf(i18n.T(i18n.TUILogOperationSucceeded), i18n.T(i18n.DanmakuSend))
		return nil
	}
	return b.viewerCommand(ctx, r, out)
}

func chatText(s string, limit int) string {
	return presentation.PlainText(journal.Redact(s), limit)
}

func chatMedal(name string, level int64) string {
	if name == "" || level <= 0 {
		return ""
	}
	return fmt.Sprintf("%s · Lv.%d", chatText(name, 128), level)
}

func chatMessage(m *wire.ChatMessage, e danmaku.Event) {
	m.Sequence, m.Uid, m.Name = e.Sequence, app.SpeakerUID(e), chatText(e.User, 128)
	m.Medal, m.Time, m.Kind = chatMedal(e.MedalName, e.MedalLevel), e.Time.Local().Format(time.TimeOnly), e.Kind
	m.Mystery, m.Deleted = e.Mystery, e.Deleted
	if e.Kind == "chat" {
		if e.Deleted {
			m.Text = i18n.T(i18n.DanmakuDeleted)
		} else {
			m.Text = chatText(e.Text, 2048)
		}
	} else {
		m.Text = chatText(presentation.ChatEventText(e), 4096)
	}
}
