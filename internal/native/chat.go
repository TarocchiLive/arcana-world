//go:build nativegui && cgo

package native

import (
	"context"
	"errors"
	"fmt"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"

	"arcana-world/internal/bili"
	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/journal"
	"arcana-world/internal/native/wire"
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
	limit              int
	other              bool
	words              []string
	blocked            presentation.BlockMatcher
	stop               context.CancelFunc
	done               chan struct{}

	audience     string
	nextAudience time.Time
	initial      uint64 // 第一次加载时已有记录的最大序号
	loaded       bool
	latest       uint64 // 包含未显示的事件，不能以最后一条可见弹幕作游标
	expires      time.Time
	mu           sync.Mutex
	visible      []chatSpeaker
}

type chatSpeaker struct {
	sequence uint64
	uid      int64
	face     string
	expires  time.Time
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
	if same && old.source == source && old.limit == cfg.DanmakuLimit && old.other == cfg.DanmakuShowOther && slices.Equal(old.words, cfg.Blocklist.Global) {
		return
	}
	// 旧推送全部退出后再发配置回执，防止同代同房间的旧屏蔽规则覆盖新列表。
	if old != nil && old.stop != nil {
		old.stop()
		<-old.done
	}
	c := &chatStream{
		generation: b.generation, source: source, room: room, uid: cfg.ActiveUID,
		client: b.client, listener: b.listener, history: b.history, view: &b.chatView,
		limit: cfg.DanmakuLimit, other: cfg.DanmakuShowOther,
		words: cfg.Blocklist.Global, blocked: cfg.Blocklist.DisplayMatcher(),
		audience: i18n.T(i18n.TUIAudienceUnknown),
	}
	if same {
		c.audience, c.nextAudience = old.audience, old.nextAudience
		c.initial, c.loaded = old.initial, old.loaded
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
	return &wire.ChatFeed{RoomId: c.room, Connected: c.connected(), Audience: c.audience, Limit: uint32(c.limit)}
}

func (c *chatStream) start(ctx context.Context, tasks *sync.WaitGroup, emit func(*wire.Reply) bool) {
	ctx, c.stop = context.WithCancel(ctx)
	c.done = make(chan struct{})
	// 在串行命令协程内复制凭据；仅弹幕页可见时才请求人数。
	request := c.client.AudienceRequest(c.room)
	tasks.Go(func() {
		defer close(c.done)
		defer c.stop()
		c.watch(ctx, request, tasks, emit)
	})
}

func (c *chatStream) watch(ctx context.Context, request func(context.Context) (int64, error), tasks *sync.WaitGroup, emit func(*wire.Reply) bool) {
	ticker := time.NewTicker(500 * time.Millisecond)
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
			c.remember(nil, true)
			visit = 0
		}
		if id != 0 && counts == nil && !time.Now().Before(c.nextAudience) {
			counts = make(chan string, 1)
			result := counts
			tasks.Go(func() {
				call, cancel := context.WithTimeout(ctx, 15*time.Second)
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
		if c.history != nil && (!c.loaded || reset || id != 0 && revision != s.Revision) {
			var err error
			if id == 0 {
				// 即使稍后才打开弹幕页，也按进入房间时的序号区分历史与新消息。
				c.initial, err = c.history.LatestSequence(c.room)
				c.loaded = err == nil
				c.latest = c.initial
			} else {
				events, reset, err = c.read(ctx, reset)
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
			c.remember(events, reset)
			if !c.publish(ctx, id, events, online, reset, notice, emit) {
				return
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-c.view.wake:
		case c.audience = <-counts:
			counts = nil
			c.nextAudience = time.Now().Add(30 * time.Second)
		case <-ticker.C:
		}
	}
}

// 仅第一帧重置；离开页面后不再编码剩余分片，已排队的旧帧由窗口按访问编号丢弃。
func (c *chatStream) publish(ctx context.Context, id uint64, events []danmaku.Event, online, reset bool, notice string, emit func(*wire.Reply) bool) bool {
	for {
		if ctx.Err() != nil {
			return false
		}
		batch := events[:min(len(events), 64)]
		feed := &wire.ChatFeed{RoomId: c.room, Limit: uint32(c.limit), Audience: c.audience, Connected: online, Reset_: reset}
		if len(batch) != 0 {
			feed.Messages = make([]*wire.ChatMessage, len(batch))
			for i, event := range batch {
				feed.Messages[i] = chatMessage(event)
			}
		}
		if !emit(&wire.Reply{Generation: c.generation, OperationId: id, Chat: feed, Notice: notice}) {
			return false
		}
		events = events[len(batch):]
		if len(events) == 0 || c.view.id.Load() != id {
			return true
		}
		reset, notice = false, ""
	}
}

// 修订号仅用于唤醒。游标按入库序号推进，包含被过滤的事件；撤回时需重读被改写的旧记录。
func (c *chatStream) read(ctx context.Context, reset bool) ([]danmaku.Event, bool, error) {
	cutoff := time.Now().Add(-24 * time.Hour)
	var events []danmaku.Event
	var before uint64
	latest, initial, after := c.latest, c.initial, c.latest
	if reset {
		after = 0
	}
	historical := 0
	// 第一次进入及重新打开时，若没有新事件，最多只需读取十条历史。
	historyOnly := !c.loaded || reset && c.latest <= initial
pages:
	for {
		if err := ctx.Err(); err != nil {
			return nil, false, err
		}
		pageSize := min(64, c.limit-len(events))
		if historyOnly || before != 0 && before <= initial {
			pageSize = min(pageSize, 10-historical)
		}
		lower := after
		page, err := c.history.PageAfter(c.room, before, after, pageSize)
		if err != nil {
			return nil, false, err
		}
		if len(page) == 0 {
			break
		}
		if before == 0 {
			latest = page[0].Sequence
			historyOnly = latest <= initial
			if !c.loaded {
				initial = latest
			}
		}
		for _, e := range page {
			if e.Time.Before(cutoff) {
				break pages
			}
			if e.Kind == "delete" && after != 0 {
				reset, after = true, 0
			}
			if !presentation.ChatEventVisible(e, c.other) || c.blocked.Blocks(e) {
				continue
			}
			events = append(events, e)
			if e.Sequence <= initial {
				historical++
			}
			if len(events) == c.limit || historical == 10 {
				break pages
			}
		}
		before = page[len(page)-1].Sequence
		if len(page) < pageSize && lower == after {
			break
		}
	}
	c.latest, c.initial, c.loaded = latest, initial, true
	slices.Reverse(events)
	return events, reset, nil
}

func (c *chatStream) remember(events []danmaku.Event, reset bool) {
	if !reset && len(events) == 0 {
		return
	}
	c.mu.Lock()
	defer c.mu.Unlock()
	if reset {
		c.visible, c.expires = nil, time.Time{}
	}
	if n := len(c.visible) + len(events) - c.limit; n > 0 {
		clear(c.visible[:n])
		c.visible = c.visible[n:]
	}
	for _, e := range events {
		c.visible = append(c.visible, chatSpeaker{sequence: e.Sequence, uid: speakerUID(e), face: e.Face, expires: e.Time.Add(24 * time.Hour)})
	}
	if len(c.visible) > 0 {
		c.expires = c.visible[0].expires
	}
}

func (c *chatStream) speaker(sequence uint64, uid int64) (bili.RoomUser, bool) {
	c.mu.Lock()
	defer c.mu.Unlock()
	for _, s := range c.visible {
		if s.sequence == sequence && s.uid == uid && uid > 0 {
			return bili.RoomUser{UID: uid, Face: s.face}, true
		}
	}
	return bili.RoomUser{}, false
}

func speakerUID(e danmaku.Event) int64 {
	if e.Mystery || e.UID == "" || e.UID[0] < '1' || e.UID[0] > '9' {
		return 0
	}
	switch e.Kind {
	case "chat", "gift", "sc", "guard", "enter", "follow", "mutual_follow", "special_follow", "share", "like", "room_block", "detail":
		if uid, err := strconv.ParseInt(e.UID, 10, 64); err == nil {
			return uid
		}
	}
	return 0
}

func (b *backend) chatCommand(ctx context.Context, r *wire.Request, out *wire.Reply) error {
	if b.room == nil || r.RoomId <= 0 || b.room.ID != r.RoomId || b.verified == nil || b.client == nil {
		return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
	}
	cfg := b.store.Config()
	if cfg.ActiveUID == "" || b.verified.UID != cfg.ActiveUID || r.Uid != "" && r.Uid != cfg.ActiveUID {
		return errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
	}
	if r.Action == wire.Action_SEND_CHAT {
		text := strings.TrimSpace(r.Text)
		if text == "" {
			return errors.New(i18n.T(i18n.BiliDanmakuEmpty))
		}
		if utf8.RuneCountInString(r.Text) > 40 {
			return errors.New(i18n.T(i18n.DanmakuInputTooLong))
		}
		// 发送走已验证账号的 HTTP 接口。接收断线不影响发送，但已知目标冲突时须先刷新。
		if b.listener != nil {
			s := b.listener.Snapshot()
			if s.AccountUID != "" && s.AccountUID != cfg.ActiveUID {
				return errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
			}
			if s.RoomID != 0 && s.RoomID != r.RoomId {
				return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
			}
		}
		if err := b.client.SendDanmaku(ctx, r.RoomId, text); err != nil {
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

func chatMessage(e danmaku.Event) *wire.ChatMessage {
	m := &wire.ChatMessage{
		Sequence: e.Sequence, Uid: speakerUID(e), Name: chatText(e.User, 128),
		Medal: chatMedal(e.MedalName, e.MedalLevel), Time: e.Time.Local().Format(time.TimeOnly), Kind: e.Kind,
	}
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
	return m
}
