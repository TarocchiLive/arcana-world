package presentation

import (
	"slices"
	"strings"

	"arcana-world/internal/danmaku"
	"arcana-world/internal/domain"
)

// BlockMatcher 保存折叠后的屏蔽词，匹配不区分大小写和全角／半角。
type BlockMatcher []string

func newBlockMatcher(lists ...[]string) BlockMatcher {
	var matcher BlockMatcher
	for _, list := range lists {
		for _, word := range list {
			if word = domain.FoldBlockText(word); word != "" && !slices.Contains(matcher, word) {
				matcher = append(matcher, word)
			}
		}
	}
	return matcher
}

// DisplayMatcher 只含全局词，作用于弹幕列表、历史、浮层和实时广播。
func DisplayMatcher(b domain.Blocklist) BlockMatcher { return newBlockMatcher(b.Global) }

// TTSMatcher 合并全局词和播报词：被隐藏的弹幕同样不播报。
func TTSMatcher(b domain.Blocklist) BlockMatcher { return newBlockMatcher(b.Global, b.TTS) }

// Blocks 检查事件中用户可见的文本：昵称、弹幕内容、礼物名、标题和详情字段。
// 详情事件的 Text 是协议命令名，不参与匹配。
func (m BlockMatcher) Blocks(e danmaku.Event) bool {
	if len(m) == 0 {
		return false
	}
	if m.contains(e.User) || m.contains(e.Gift) || m.contains(e.Title) || e.Kind != "detail" && m.contains(e.Text) {
		return true
	}
	if p := e.Purchase; p != nil && (m.contains(p.Name) || m.contains(p.Tier) || p.Box != nil && m.contains(p.Box.Name)) {
		return true
	}
	for _, field := range e.Fields {
		if m.contains(field.Value) {
			return true
		}
	}
	return false
}

func (m BlockMatcher) contains(value string) bool {
	if value == "" {
		return false
	}
	// strings.Map 在没有字符变化时直接返回原字符串，常见中文弹幕无需额外分配。
	value = domain.FoldBlockText(value)
	for _, word := range m {
		if strings.Contains(value, word) {
			return true
		}
	}
	return false
}
