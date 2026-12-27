// Package presentation 定义浮层与语音共享的事件目录及外部模板。
package presentation

import (
	"strconv"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"

	"github.com/charmbracelet/x/ansi"
	"github.com/rivo/uniseg"
)

type EventSpec struct {
	ID                           string
	Label                        i18n.Key
	OverlayTemplate, TTSTemplate string
}

// 仅收录聊天页默认显示的事件；详情事件以原始命令作为稳定标识。
var specs = []EventSpec{
	{"chat", i18n.OutputEventChat, `{{.User}}：{{.Text}}`, `{{.User}}说：{{.Text}}`},
	{"gift", i18n.OutputEventGift, `{{.User}}赠送{{.Gift}}{{if gt .Count 0}} × {{.Count}}{{end}}{{.Coins}}`, `感谢{{.User}}赠送{{if gt .Count 0}}{{.Count}}个{{end}}{{.Gift}}`},
	{"sc", i18n.OutputEventSC, `{{.User}}的醒目留言{{if gt .Amount 0}}（{{.Amount}}元）{{end}}：{{.Text}}`, `{{.User}}发送了{{if gt .Amount 0}}{{.Amount}}元的{{end}}醒目留言：{{.Text}}`},
	{"guard", i18n.OutputEventGuard, `{{.User}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Gift}}`, `感谢{{.User}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Gift}}`},
	{"enter", i18n.OutputEventEnter, `欢迎{{.User}}进入直播间`, `欢迎{{.User}}来到直播间`},
	{"follow", i18n.OutputEventFollow, `{{.User}}关注了主播`, `感谢{{.User}}的关注`},
	{"like", i18n.OutputEventLike, `{{.User}}点赞了直播间`, `感谢{{.User}}的点赞`},
	{"live", i18n.OutputEventLive, `直播已开始`, `主播开播了`},
	{"preparing", i18n.OutputEventPreparing, `直播已结束`, `本次直播已结束`},
	{"room_change", i18n.OutputEventRoomChange, `直播间标题已更新：{{.Text}}`, `直播间的新标题是：{{.Text}}`},
	{"room_block", i18n.OutputEventRoomBlock, `{{.User}}已被禁言`, `{{.User}}已被直播间禁言`},
	{"cut_off", i18n.OutputEventCutOff, `直播已被切断：{{.Text}}`, `直播已被切断。{{.Text}}`},
	{"delete", i18n.OutputEventDelete, `醒目留言已删除`, `有醒目留言被删除`},
	{"USER_TOAST_MSG", i18n.OutputEventGuardPurchase, `{{.F "data.username" "观众"}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Guard}}`, `感谢{{.F "data.username" "观众"}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Guard}}`},
	{"GUIARD_MSG", i18n.OutputEventGuardNotice, `大航海通知：{{.F "msg" "有人开通了大航海"}}`, `收到大航海通知。{{.F "msg" "有人开通了大航海"}}`},
	{"LIVE_OPEN_PLATFORM_SEND_GIFT", i18n.OutputEventInteractiveGift, `{{.F "data.uname" "观众"}}赠送{{.F "data.gift_name" "礼物"}}{{with .N "data.gift_num"}} × {{.}}{{end}}`, `感谢{{.F "data.uname" "观众"}}赠送{{with .N "data.gift_num"}}{{.}}个{{end}}{{.F "data.gift_name" "礼物"}}`},
	{"LIVE_OPEN_PLATFORM_GUARD", i18n.OutputEventInteractiveGuard, `{{.F "data.user_info.uname" "观众"}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Guard}}`, `感谢{{.F "data.user_info.uname" "观众"}}开通了{{with .GuardDuration}}{{.}}的{{end}}{{.Guard}}`},
	{"RECALL_DANMU_MSG", i18n.OutputEventRecall, `弹幕已撤回{{with .N "data.target_id"}}（编号{{.}}）{{end}}`, `有一条弹幕被撤回`},
	{"WARNING", i18n.OutputEventWarning, `直播警告：{{.F "msg" "请遵守直播规范"}}`, `收到直播警告。{{.F "msg" "请遵守直播规范"}}`},
	{"ROOM_SILENT_ON", i18n.OutputEventSilentOn, `直播间已开启{{.Silent}}{{with .N "data.level"}}，等级门槛{{.}}{{end}}{{with .N "data.second"}}，时长{{.}}秒{{end}}{{with .F "data.msg" ""}}：{{.}}{{end}}`, `直播间已开启{{.Silent}}{{with .F "data.msg" ""}}。{{.}}{{end}}`},
	{"ROOM_SILENT_OFF", i18n.OutputEventSilentOff, `直播间已关闭禁言规则`, `直播间禁言规则已解除`},
	{"room_admin_entrance", i18n.OutputEventAdminEntrance, `已任命房管{{with .N "uid"}}（用户{{.}}）{{end}}{{with .F "msg" ""}}：{{.}}{{end}}`, `直播间任命了新房管{{with .F "msg" ""}}。{{.}}{{end}}`},
	{"ROOM_ADMIN_REVOKE", i18n.OutputEventAdminRevoke, `已撤销房管{{with .N "uid"}}（用户{{.}}）{{end}}{{with .F "msg" ""}}：{{.}}{{end}}`, `直播间撤销了房管权限{{with .F "msg" ""}}。{{.}}{{end}}`},
}

func Specs() []EventSpec { return append([]EventSpec(nil), specs...) }

func ID(e danmaku.Event) string {
	if e.Kind == "detail" {
		return e.Text
	}
	return e.Kind
}

func Enabled(disabled []string, e danmaku.Event) bool {
	id := ID(e)
	if !knownEvent(id) {
		return false
	}
	for _, value := range disabled {
		if value == id {
			return false
		}
	}
	return true
}

// OverlayRole 无需检查渲染文本即可识别购买类别。
func OverlayRole(e danmaku.Event) byte {
	if e.Kind == "sc" {
		return 's'
	}
	var guard string
	if e.Kind == "guard" {
		guard = e.Gift
	} else if id := ID(e); id == "USER_TOAST_MSG" || id == "LIVE_OPEN_PLATFORM_GUARD" {
		guard = (eventData{Event: &e}).Guard()
	}
	switch guard {
	case "舰长":
		return 'c'
	case "提督":
		return 'a'
	case "总督":
		return 'g'
	}
	return 'n'
}

type eventData struct {
	*danmaku.Event
	english       bool
	overlayOutput *boundedOutput
}

func (d eventData) Time() time.Time { return d.Event.Time.Local() }

func (d eventData) GuardDuration() string {
	count, unit := d.Event.GuardPeriod()
	if count <= 0 {
		return clean(unit, 32)
	}
	if d.english {
		switch unit {
		case "月", "个月":
			unit = "month"
		case "年":
			unit = "year"
		case "天":
			unit = "day"
		default:
			return strconv.FormatInt(count, 10) + " " + clean(unit, 32)
		}
		if count != 1 {
			unit += "s"
		}
		return strconv.FormatInt(count, 10) + " " + unit
	}
	if unit == "月" {
		unit = "个月"
	}
	return strconv.FormatInt(count, 10) + unit
}

func (d eventData) User() string {
	return fallback(clean(d.Event.User, 80), localized(d.english, "观众", "Viewer"))
}
func (d eventData) Text() string {
	if d.Deleted {
		return localized(d.english, "内容已删除", "Content deleted")
	}
	text := clean(d.Event.Text, 1600)
	if text == "" && d.overlayOutput != nil {
		// 空正文的本地化占位文字不能被当作平台表情。
		d.overlayOutput.emptyBody = true
	}
	return fallback(text, localized(d.english, "未提供内容", "No content provided"))
}
func (d eventData) Gift() string {
	name := localized(d.english, "礼物", "gift")
	if d.Kind == "guard" {
		name = localized(d.english, "大航海", "Guard membership")
	}
	return fallback(clean(d.Event.Gift, 80), name)
}
func (d eventData) Coins() string {
	if d.Amount <= 0 {
		return ""
	}
	unit := ""
	switch d.CoinType {
	case "gold":
		unit = localized(d.english, "金瓜子", " gold seeds")
	case "silver":
		unit = localized(d.english, "银瓜子", " silver seeds")
	}
	if unit == "" {
		return ""
	}
	if d.english {
		return " (" + strconv.FormatInt(d.Amount, 10) + unit + ")"
	}
	return "（" + strconv.FormatInt(d.Amount, 10) + unit + "）"
}
func (d eventData) field(name string) string {
	name = strings.TrimPrefix(name, "data.")
	for _, field := range d.Fields {
		if field.Name == name {
			return field.Value
		}
	}
	return ""
}
func (d eventData) F(name, missing string) string {
	return fallback(clean(d.field(name), 240), missing)
}
func (d eventData) N(name string) string {
	value := d.field(name)
	n, err := strconv.ParseInt(value, 10, 64)
	if err != nil || n < 0 {
		return ""
	}
	return strconv.FormatInt(n, 10)
}
func (d eventData) Guard() string {
	if d.Kind == "guard" {
		return d.Gift()
	}
	if role := d.F("data.role_name", ""); role != "" {
		return role
	}
	switch d.N("data.guard_level") {
	case "1":
		return localized(d.english, "总督", "Governor")
	case "2":
		return localized(d.english, "提督", "Admiral")
	case "3":
		return localized(d.english, "舰长", "Captain")
	}
	return localized(d.english, "大航海", "Guard membership")
}
func (d eventData) Silent() string {
	switch d.field("data.type") {
	case "level":
		return localized(d.english, "等级禁言", "level-based chat restrictions")
	case "medal":
		return localized(d.english, "粉丝勋章禁言", "fan-medal chat restrictions")
	case "member":
		return localized(d.english, "会员禁言", "member-only chat restrictions")
	}
	return localized(d.english, "禁言规则", "chat restrictions")
}
func fallback(value, missing string) string {
	if value == "" {
		return missing
	}
	return value
}

// 限制源输入与输出，移除终端转义和控制符；保留组合表情及连字所需的 ZWJ/ZWNJ。
func clean(value string, limit int) string {
	clipped := len(value) > 16<<10
	if clipped {
		value = value[:16<<10]
	}
	value = ansi.Strip(value)
	var out strings.Builder
	count := 0
	for _, r := range value {
		// 多保留一个有效 rune，用于判断上限是否落在字素内部。
		if count > limit {
			break
		}
		if unicode.IsControl(r) || (unicode.In(r, unicode.Cf) && r != '\u200c' && r != '\u200d') || r == unicode.ReplacementChar {
			if unicode.IsSpace(r) {
				out.WriteByte(' ')
				count++
			}
			continue
		}
		out.WriteRune(r)
		count++
	}
	if clipped {
		// 原始输入的字节上限可能切开字素，丢弃无法确认完整的末尾。
		limit = min(limit, count-1)
	}
	return strings.TrimSpace(TruncateText(out.String(), limit))
}

// TruncateText 在 rune 上限内保留完整字素，不附加省略号。
func TruncateText(value string, limit int) string {
	if limit <= 0 {
		return ""
	}
	if utf8.RuneCountInString(value) <= limit {
		return value
	}
	count := 0
	for graphemes := uniseg.NewGraphemes(value); graphemes.Next(); {
		count += utf8.RuneCountInString(graphemes.Str())
		if count > limit {
			start, _ := graphemes.Positions()
			return value[:start]
		}
	}
	return value
}
