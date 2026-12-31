package app

import (
	"context"
	"errors"
	"slices"
	"strconv"
	"strings"
	"time"
	"unicode/utf8"

	"arcana-world/internal/bili"
	"arcana-world/internal/config"
	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/presentation"
)

const (
	ChatInputLimit      = 40
	ChatRefreshInterval = 500 * time.Millisecond
	ChatLifetime        = 24 * time.Hour
	ChatInitialLimit    = 10
	AudienceInterval    = 30 * time.Second
	AudienceTimeout     = 15 * time.Second
)

func ValidChatLimit(n int) bool { return n >= 1 && n <= 1000 }

// 接收断线或禁用时仍可发送，但监听器已确认的账号和房间不能与发送目标冲突。
func SendChat(ctx context.Context, client *bili.Client, listener *danmaku.Listener, uid string, roomID int64, input string) error {
	text := strings.TrimSpace(input)
	if text == "" {
		return errors.New(i18n.T(i18n.BiliDanmakuEmpty))
	}
	if utf8.RuneCountInString(input) > ChatInputLimit {
		return errors.New(i18n.T(i18n.DanmakuInputTooLong))
	}
	if listener != nil {
		s := listener.Snapshot()
		if s.AccountUID != "" && s.AccountUID != uid {
			return errors.New(i18n.T(i18n.TUIErrorAccountMismatch))
		}
		if s.RoomID != 0 && s.RoomID != roomID {
			return errors.New(i18n.T(i18n.TUIStatusRoomRequired))
		}
	}
	return client.SendDanmaku(ctx, roomID, text)
}

// 仅能对公开身份的用户事件执行管理操作，不将统计值或任意文本解释为 UID。
func SpeakerUID(e danmaku.Event) int64 {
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

// 配置来自独立快照。只在显示规则变化时重建匹配器，播报专用词不影响弹幕页。
type ChatFilter struct {
	Limit   int
	other   bool
	words   []string
	blocked presentation.BlockMatcher
}

func NewChatFilter(cfg *config.Config) ChatFilter {
	return ChatFilter{Limit: cfg.DanmakuLimit, other: cfg.DanmakuShowOther, words: cfg.Blocklist.Global, blocked: presentation.DisplayMatcher(cfg.Blocklist)}
}

func (f ChatFilter) Matches(cfg *config.Config) bool {
	return f.Limit == cfg.DanmakuLimit && f.other == cfg.DanmakuShowOther && slices.Equal(f.words, cfg.Blocklist.Global)
}

func (f ChatFilter) Visible(e danmaku.Event) bool {
	return presentation.ChatEventVisible(e, f.other) && !f.blocked.Blocks(e)
}

// ChatCursor 属于一次房间订阅。入库序号包含隐藏事件；切换显示条件时保留进入房间的分界。
type ChatCursor struct {
	initial, latest uint64
	Loaded          bool
}

// 弹幕页尚不可见时只记录起点，不解码历史。
func (c *ChatCursor) Begin(h *danmaku.History, room int64) error {
	seq, err := h.LatestSequence(room)
	if err == nil {
		*c = ChatCursor{initial: seq, latest: seq, Loaded: true}
	}
	return err
}

// Read 仅在成功后推进游标。撤回会改写旧记录，因此即便撤回事件本身被过滤也要重置列表。
func (c *ChatCursor) Read(ctx context.Context, h *danmaku.History, room int64, limit int, visible func(danmaku.Event) bool, reset bool) ([]danmaku.Event, bool, error) {
	cutoff := time.Now().Add(-ChatLifetime)
	var events []danmaku.Event
	var before uint64
	latest, initial, after := c.latest, c.initial, c.latest
	if reset {
		after = 0
	}
	historical := 0
	historyOnly := !c.Loaded || reset && latest <= initial
pages:
	for {
		if err := ctx.Err(); err != nil {
			return nil, false, err
		}
		pageSize := min(64, limit-len(events))
		if historyOnly || before != 0 && before <= initial {
			pageSize = min(pageSize, ChatInitialLimit-historical)
		}
		lower := after
		page, err := h.PageAfter(room, before, after, pageSize)
		if err != nil {
			return nil, false, err
		}
		if len(page) == 0 {
			break
		}
		if before == 0 {
			latest = page[0].Sequence
			if !c.Loaded {
				initial = latest
			}
			historyOnly = latest <= initial
		}
		before = page[len(page)-1].Sequence
		// 常见的单页增量直接复用历史库返回的切片，按原顺序就地筛选。
		if len(events) == 0 {
			events = page[:0]
		}
		for _, e := range page {
			if e.Time.Before(cutoff) {
				break pages
			}
			if e.Kind == "delete" && after != 0 {
				reset, after = true, 0
			}
			if !visible(e) {
				continue
			}
			events = append(events, e)
			if e.Sequence <= initial {
				historical++
			}
			if len(events) == limit || historical == ChatInitialLimit {
				break pages
			}
		}
		if len(page) < pageSize && lower == after {
			break
		}
	}
	*c = ChatCursor{initial: initial, latest: latest, Loaded: true}
	slices.Reverse(events)
	return events, reset, nil
}
