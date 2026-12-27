package danmaku

import (
	"iter"
	"net/url"
	"strings"
	"unicode"
	"unicode/utf8"
)

const maxEmoteLabelBytes = 128
const maxEmoteURLBytes = 512
const maxEmoteCatalog = 32
const maxProjectedEmotes = 8

// Emote 保留本条弹幕的公开表情资源。Label 为空表示整个正文是单独的表情。
type Emote struct {
	Label string `json:",omitempty"`
	URL   string
}

// MatchEmotes 匹配平台描述词，可有或没有方括号，重叠时优先长词。
// 方括号内的未知标签整体回退，不从中替换一段碰巧相同的文字。
func MatchEmotes(text string, emotes []Emote) iter.Seq2[[2]int, Emote] {
	return func(yield func([2]int, Emote) bool) {
		plain := false
		for _, emote := range emotes {
			if emote.Label != "" && emote.Label[0] != '[' {
				plain = true
				break
			}
		}
		for start := 0; start < len(text); {
			if !plain {
				next := strings.IndexByte(text[start:], '[')
				if next < 0 {
					return
				}
				start += next
			}
			_, width := utf8.DecodeRuneInString(text[start:])
			end := start + width
			bracketed := text[start] == '['
			if bracketed {
				length := bracketedEmoteLength(text[start:])
				if length == 0 {
					// 本次左括号没有配对，不影响后面的合法表情。
					start = end
					continue
				}
				end = start + length
			}
			var best Emote
			for _, emote := range emotes {
				if emote.Label == "" {
					continue
				}
				if bracketed {
					if emote.Label != text[start:end] {
						continue
					}
				} else if !strings.HasPrefix(text[start:], emote.Label) || !bareEmoteBoundaries(text, start, emote.Label) {
					continue
				}
				if len(emote.Label) > len(best.Label) || emote.Label == best.Label && emote.URL < best.URL {
					best = emote
				}
			}
			if best.Label != "" {
				end = start + len(best.Label)
				if !yield([2]int{start, end}, best) {
					return
				}
			}
			start = end
		}
	}
}

func bracketedEmoteLength(text string) int {
	depth := 1
	for i := 1; i < min(len(text), maxEmoteLabelBytes); i++ {
		switch text[i] {
		case '[':
			depth++
		case ']':
			depth--
			if depth == 0 {
				return i + 1
			}
		}
	}
	return 0
}

// 不把短拉丁描述词匹配成单词的一部分；中文描述可以紧邻其他中文。
func bareEmoteBoundaries(text string, start int, label string) bool {
	word := func(r rune) bool { return r == '_' || unicode.IsLetter(r) || unicode.IsNumber(r) || unicode.IsMark(r) }
	if label[0] < utf8.RuneSelf && word(rune(label[0])) && start > 0 {
		if before, _ := utf8.DecodeLastRuneInString(text[:start]); word(before) {
			return false
		}
	}
	end := start + len(label)
	if tail := label[len(label)-1]; tail < utf8.RuneSelf && word(rune(tail)) && end < len(text) {
		if after, _ := utf8.DecodeRuneInString(text[end:]); word(after) {
			return false
		}
	}
	return true
}

func webEmoteLabel(text, key, desc string) string {
	bracketed := func(label string) bool { return len(label) > 2 && label[0] == '[' && label[len(label)-1] == ']' }
	if bracketed(key) && len(key) <= maxEmoteLabelBytes && strings.Contains(text, key) {
		return key
	}
	// dm_v2 可能只给裸键。正文中有明确的方括号标签时，不替换句子里的同名普通文字。
	for _, label := range [...]string{desc, key} {
		if label == "" || len(label) > maxEmoteLabelBytes {
			continue
		}
		if bracketed(label) {
			if label == desc && strings.Contains(text, label) {
				return label
			}
		} else if len(label)+2 <= maxEmoteLabelBytes {
			if i := strings.Index(text, "["+label+"]"); i >= 0 {
				return text[i : i+len(label)+2]
			}
		}
	}
	if bracketed(key) || bracketed(desc) {
		return ""
	}
	if desc != "" && len(desc) <= maxEmoteLabelBytes && strings.Contains(text, desc) {
		return desc
	}
	if key != "" && len(key) <= maxEmoteLabelBytes && strings.Contains(text, key) {
		return key
	}
	return ""
}

func applyWebEmotes(event *Event, header any, extra map[string]any) {
	kind := at(header, 12)
	if kind == nil {
		kind = extra["dm_type"]
	}
	if number(kind) == 1 {
		options := object(at(header, 13))
		if value, ok := at(header, 13).(string); ok && !decodeEventJSON(strings.NewReader(value), &options) {
			return
		}
		applyFullEmote(event, stringValue(options["url"]))
		return
	}

	// extra.emots 的 descript 是正文中的词，键也可直接是 [dog] 等显示标签。
	emotes := object(extra["emots"])
	if len(emotes) == 0 || len(emotes) > maxEmoteCatalog {
		return
	}
	text := emoteText(event)
	var catalog [maxEmoteCatalog]Emote
	count := 0
	for key, value := range emotes {
		fields := object(value)
		label := webEmoteLabel(text, key, stringValue(fields["descript"]))
		if label == "" {
			continue
		}
		if url := publicEmoteURL(stringValue(fields["url"])); url != "" {
			catalog[count] = Emote{Label: label, URL: url}
			count++
		}
	}
	appendInlineEmotes(event, text, catalog[:count])
}

func emoteText(event *Event) string { return event.Text[:min(len(event.Text), 16<<10)] }

func appendInlineEmotes(event *Event, text string, catalog []Emote) {
	if len(catalog) == 0 {
		return
	}
	original := len(event.Emotes)
	for _, candidate := range MatchEmotes(text, catalog) {
		var exists bool
		for _, emote := range event.Emotes {
			if emote.Label == candidate.Label {
				exists = true
				break
			}
		}
		if !exists {
			event.Emotes = append(event.Emotes, candidate)
			if len(event.Emotes) == maxProjectedEmotes || len(event.Emotes)-original == len(catalog) {
				break
			}
		}
	}
}

func applyFullEmote(event *Event, source string) {
	if url := publicEmoteURL(source); url != "" {
		event.Emotes = append(event.Emotes, Emote{URL: url})
	}
}

// 仅接受 B 站公开静态 CDN 资源，不转发查询、凭据或用户地址。
func publicEmoteURL(raw string) string {
	if raw == "" || len(raw) > maxEmoteURLBytes {
		return ""
	}
	u, err := url.Parse(raw)
	if err != nil || u.User != nil || u.Host != u.Hostname() || u.RawQuery != "" || u.ForceQuery || u.Fragment != "" || !strings.HasPrefix(u.Path, "/bfs/") {
		return ""
	}
	if !(u.Scheme == "http" || u.Scheme == "https" || u.Scheme == "" && strings.HasPrefix(raw, "//")) {
		return ""
	}
	host := strings.ToLower(u.Host)
	if host != "hdslb.com" && !strings.HasSuffix(host, ".hdslb.com") && host != "biliimg.com" && !strings.HasSuffix(host, ".biliimg.com") {
		return ""
	}
	u.Scheme, u.Host = "https", host
	if normalized := u.String(); len(normalized) <= maxEmoteURLBytes {
		return normalized
	}
	return ""
}
