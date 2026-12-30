package presentation

import (
	"math"
	"strings"
	"time"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
)

// ChatPreview 保存本次预览的进度，不写入历史或触发播报。
type ChatPreview struct {
	frame       overlay.Config
	events      []danmaku.Event
	step, count int
	next        time.Time
	pictures    bool
}

func (p *ChatPreview) Next() time.Time { return p.next }

// Apply 用与真实事件相同的协议与排版，模拟普通发言和真实上舰相邻出现。
func (p *ChatPreview) Apply(cfg *overlay.Config, now time.Time) {
	english := i18n.Language() == "en"
	if p.events == nil {
		p.events = previewEvents(english)
	}
	pictures := cfg.Backend == overlay.BackendGPUI
	interval := 1500 * time.Millisecond
	count := len(p.events)
	if pictures {
		q := cfg.Elegant
		height := cfg.ContentRect(cfg.Width, cfg.Height).Height
		row := max(1, math.Round(cfg.Font.Size*q.HistoryScale)) + q.MessageSpacing
		count = min(count, q.MaxMessages, 1+int(height/row))
		if q.AnimationEnabled && q.AnimationDurationMS > 0 {
			interval = 1200 * time.Millisecond
		}
	}
	due := !now.Before(p.next)
	if due || p.pictures != pictures || p.count != count {
		if due {
			if !p.next.IsZero() {
				p.step = (p.step + 1) % len(p.events)
			}
			p.next = now.Add(interval)
		}
		p.count, p.pictures = count, pictures
		entries := make([]danmaku.Event, count)
		for i := range entries {
			entries[i] = p.events[(p.step+len(p.events)-i)%len(p.events)]
		}
		p.frame, _ = DefaultTemplates(english).OverlayLines(entries, nil, nil, count, pictures)
	}
	cfg.CopyChatContent(p.frame)
}

func previewEvents(english bool) []danmaku.Event {
	t := func(zh, en string) string { return localized(english, zh, en) }
	name, tier := t("老王", "Wang"), t("舰长", "Captain")
	events := []danmaku.Event{
		{Kind: "guard", User: name, Gift: tier, Count: 1, Purchase: &danmaku.Purchase{Action: "purchase", Tier: tier, Price: 138000}},
		{Kind: "gift", User: t("今晚吃啥", "whats4dinner"), Gift: t("小花花", "Flower"), Count: 3, Purchase: &danmaku.Purchase{GiftID: "33301", Price: 300}},
		{Kind: "gift", User: t("猫猫", "Mochi"), Gift: t("告白气球", "Love Balloon"), Count: 1, Purchase: &danmaku.Purchase{GiftID: "34980", Box: &danmaku.Box{ID: "32251", Name: t("心动盲盒", "Heart Box"), Count: 1}, Price: 15000, RewardValue: 200000}},
		{Kind: "sc", User: t("阿盐", "salty"), Amount: 30, Text: t("主播往左挪点呗，挡着我看猫了", "Could you scoot left a bit? You're blocking the cat.")},
		{Kind: "like", User: t("烤奶少冰", "icedchai")},
	}
	for line := range strings.SplitSeq(i18n.T(i18n.OverlayDemoText), "\n") {
		user, body, _ := strings.Cut(line, t("：", ": "))
		e := danmaku.Event{Kind: "chat", User: user, Text: body}
		for _, emote := range previewEmotes {
			label := t(emote.zh, emote.en)
			if strings.Contains(body, label) {
				e.Emotes = append(e.Emotes, danmaku.Emote{Label: label, URL: "https://i0.hdslb.com/bfs/live/" + emote.file + ".png"})
			}
		}
		if len(events)%2 != 0 {
			e.MedalName, e.MedalLevel = "Arcana", int64(len(events)+5)
		}
		events = append(events, e)
	}
	return append(events, danmaku.Event{Kind: "chat", User: name, Text: t("送出了舰长 ×1 ⚓", "Sent Captain ×1 ⚓")})
}

var previewEmotes = [...]struct{ zh, en, file string }{
	{"[来了来了]", "[I'm here]", "61e790813c51eab55ebe0699df1e9834c90b68ba"},
	{"[稳住能赢]", "[You've got this]", "b3495aaa935b045bfc2e1d52738ea7b124e0d552"},
	{"[打call]", "[Cheering]", "fa1eb4dce3ad198bb8650499830560886ce1116c"},
	{"[花]", "[Flower]", "7dd2ef03e13998575e4d8a803c6e12909f94e72b"},
	{"[笑哭]", "[LOL]", "c5436c6806c32b28d471bb23d42f0f8f164a187a"},
	{"[比心]", "[Heart]", "4e029593562283f00d39b99e0557878c4199c71d"},
	{"[哇]", "[Wow]", "650c3e22c06edcbca9756365754d38952fc019c3"},
	{"[鼓掌]", "[Clap]", "d581d0bc30c8f9712b46ec02303579840c72c42d"},
}
