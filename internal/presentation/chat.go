package presentation

import (
	"fmt"
	"strings"
	"unicode"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
)

// ChatEventVisible 只过滤显示内容。即使开启其他消息，未知事件也保持隐藏。
func ChatEventVisible(e danmaku.Event, showOther bool) bool {
	if Enabled(nil, e) {
		return true
	}
	switch e.Kind {
	case "gap", "watched", "likes", "share", "special_follow":
		return showOther
	case "detail":
		switch e.Text {
		// 本地互动特效与礼物连击汇总。
		case "WELCOME", "WELCOME_GUARD", "ENTRY_EFFECT", "USER_VIRTUAL_MVP",
			"EFFECT_DANMAKU_MSG", "DM_INTERACTION", "COMBO_SEND", "COMBO_END",
			// 房间成员与统计数据，不包含任何榜单推送。
			"ROOM_ADMINS", "ROOM_REAL_TIME_MESSAGE_UPDATE", "ROOM_REAL_TIME_MESSAGE_UPDATE_V2",
			// 当前监听房间的抽奖与红包。
			"ANCHOR_LOT_CHECKSTATUS", "ANCHOR_LOT_START", "ANCHOR_LOT_END", "ANCHOR_LOT_AWARD",
			"POPULARITY_RED_POCKET_START", "POPULARITY_RED_POCKET_V2_START",
			"POPULARITY_RED_POCKET_NEW", "POPULARITY_RED_POCKET_WINNER_LIST",
			"POPULARITY_RED_POCKET_V2_WINNER_LIST",
			"DANMU_GIFT_LOTTERY_START", "DANMU_GIFT_LOTTERY_END", "DANMU_GIFT_LOTTERY_AWARD",
			// 当前房间的 PK 进度、结果与音视频连线。
			"PK_BATTLE_PRE", "PK_BATTLE_START", "PK_BATTLE_PROCESS", "PK_BATTLE_END",
			"PK_BATTLE_SETTLE", "PK_BATTLE_SETTLE_USER", "PK_BATTLE_GIFT",
			"PK_BATTLE_CRIT", "PK_BATTLE_SPECIAL_GIFT", "PK_BATTLE_MATCH_TIMEOUT",
			"PK_AGAIN", "PK_BATTLE_ENTRANCE", "PK_BATTLE_PRO_TYPE", "PK_BATTLE_RANK_CHANGE",
			"PK_BATTLE_VOTES_ADD", "PK_CLICK_AGAIN", "PK_END", "PK_INVITE_CANCEL",
			"PK_INVITE_FAIL", "PK_INVITE_INIT", "PK_INVITE_REFUSE",
			"PK_INVITE_SWITCH_CLOSE", "PK_INVITE_SWITCH_OPEN", "PK_LOTTERY_START",
			"PK_MATCH", "PK_MIC_END", "PK_PRE", "PK_PROCESS", "PK_SETTLE", "PK_START",
			"VOICE_JOIN_STATUS", "VOICE_JOIN_LIST", "VOICE_JOIN_ROOM_COUNT_INFO", "VOICE_JOIN_SWITCH",
			"VIDEO_CONNECTION_JOIN_START", "VIDEO_CONNECTION_MSG", "VIDEO_CONNECTION_JOIN_END":
			return showOther
		}
	}
	return false
}

// ChatEventText 将事件转换为单行弹幕，保留撤回提示和本地化详情。
func ChatEventText(e danmaku.Event) string {
	user, text := ChatText(e.User, 128), ChatText(e.Text, 2048)
	if e.Deleted {
		text = i18n.T(i18n.DanmakuDeleted)
	}
	switch e.Kind {
	case "chat":
		return user + "：" + text
	case "gift":
		return fmt.Sprintf(i18n.T(i18n.DanmakuGift), user, ChatText(e.Gift, 128), e.Count, e.Amount, ChatText(e.CoinType, 32))
	case "sc":
		return fmt.Sprintf(i18n.T(i18n.DanmakuSC), e.Amount, user, text)
	case "guard":
		count, unit := e.GuardPeriod()
		duration := ChatText(unit, 32)
		if count > 0 {
			key := i18n.DanmakuGuardMonths
			switch unit {
			case "年":
				key = i18n.DanmakuGuardYears
			case "天":
				key = i18n.DanmakuGuardDays
			}
			duration = fmt.Sprintf(i18n.T(key), count)
		}
		if duration != "" {
			duration = fmt.Sprintf(i18n.T(i18n.DanmakuGuardDuration), duration)
		}
		return fmt.Sprintf(i18n.T(i18n.DanmakuGuard), user, duration, ChatText(e.Gift, 128))
	case "enter":
		return fmt.Sprintf(i18n.T(i18n.DanmakuEnter), user)
	case "follow":
		return fmt.Sprintf(i18n.T(i18n.DanmakuFollow), user)
	case "share":
		return fmt.Sprintf(i18n.T(i18n.DanmakuShare), user)
	case "special_follow":
		return fmt.Sprintf(i18n.T(i18n.DanmakuSpecialFollow), user)
	case "mutual_follow":
		return fmt.Sprintf(i18n.T(i18n.DanmakuMutualFollow), user)
	case "like":
		return fmt.Sprintf(i18n.T(i18n.DanmakuLike), user)
	case "likes":
		return fmt.Sprintf(i18n.T(i18n.DanmakuLikes), e.Count)
	case "watched":
		return fmt.Sprintf(i18n.T(i18n.DanmakuWatched), e.Count)
	case "rank_count":
		return fmt.Sprintf(i18n.T(i18n.DanmakuRankCount), e.Count)
	case "notice":
		return fmt.Sprintf(i18n.T(i18n.DanmakuNotice), text)
	case "recommendation":
		return fmt.Sprintf(i18n.T(i18n.DanmakuRecommendation), user, e.Count, text)
	case "stop_rooms":
		if e.Amount == 1 {
			return i18n.T(i18n.DanmakuPreparing)
		}
		return fmt.Sprintf(i18n.T(i18n.DanmakuStopRooms), e.Count)
	case "live":
		return i18n.T(i18n.DanmakuLive)
	case "preparing":
		return i18n.T(i18n.DanmakuPreparing)
	case "room_change":
		return fmt.Sprintf(i18n.T(i18n.DanmakuRoomChange), text)
	case "room_block":
		return fmt.Sprintf(i18n.T(i18n.DanmakuRoomBlock), user)
	case "cut_off":
		return fmt.Sprintf(i18n.T(i18n.DanmakuCutOff), text)
	case "delete":
		return i18n.T(i18n.DanmakuDelete)
	case "detail":
		var b strings.Builder
		b.WriteByte('[')
		b.WriteString(ChatText(i18n.T(i18n.Key(e.Title)), 128))
		b.WriteByte(']')
		for _, field := range e.Fields {
			if b.Len() >= 4096 {
				b.WriteString(i18n.T(i18n.DanmakuTruncated))
				break
			}
			b.WriteByte(' ')
			b.WriteString(ChatText(field.Name, 64))
			b.WriteByte('=')
			b.WriteString(chatEnumText(e.Text, field))
		}
		return b.String()
	case "gap":
		switch e.Text {
		case "session_start":
			return i18n.T(i18n.DanmakuSessionStart)
		case "session_end":
			return i18n.T(i18n.DanmakuSessionEnd)
		case "connection_lost":
			return i18n.T(i18n.DanmakuConnectionLost)
		}
		return text
	default:
		return fmt.Sprintf(i18n.T(i18n.DanmakuUnknown), text)
	}
}

// 限制渲染开销，不改动持久化事件。控制字符不能注入终端命令，
// 也不能伪造带独立时间戳的第二条记录。
func ChatText(value string, limit int) string {
	var b strings.Builder
	b.Grow(min(len(value), limit*3))
	count := 0
	for index, r := range value {
		if count == limit || index >= limit*4 {
			b.WriteString(i18n.T(i18n.DanmakuTruncated))
			break
		}
		if unicode.IsControl(r) {
			if r != '\n' && r != '\r' && r != '\t' {
				continue
			}
			r = ' '
		}
		b.WriteRune(r)
		count++
	}
	return b.String()
}
