package overlay

import (
	"strings"

	"arcana-world/internal/overlay/style"
)

// 明确设置的颜色优先于自动分档。只调整当前帧，避免改色或恢复默认时重建消息。
func (cfg Config) displayRoles() string {
	m := cfg.ChatMessages
	if m == nil || m.customRoles == "" {
		return cfg.TextRoles
	}
	c, defaults := cfg.Colors, style.DefaultColors()
	if c.Captain == defaults.Captain && c.Admiral == defaults.Admiral && c.Governor == defaults.Governor && c.SuperChat == defaults.SuperChat {
		return cfg.TextRoles
	}
	var roles []byte
	custom := [256]bool{
		's': c.SuperChat != defaults.SuperChat,
		'c': c.Captain != defaults.Captain,
		'a': c.Admiral != defaults.Admiral,
		'g': c.Governor != defaults.Governor,
	}
	for i := range m.customRoles {
		role := m.customRoles[i]
		if !custom[role] {
			continue
		}
		if roles == nil {
			roles = []byte(cfg.TextRoles)
		}
		roles[i] = role
	}
	if roles == nil {
		return cfg.TextRoles
	}
	return string(roles)
}

// 原生浮层用文字着色，按背景深浅调整明度。第零档用于免费或金额未知的事件。
func amountPalette(background string) [8]string {
	bg, _ := style.ParseColor(background)
	if (bg>>16)*299+(bg>>8&255)*587+(bg&255)*114 > 150000 {
		return [8]string{"#596579", "#2566AE", "#007589", "#087653", "#956400", "#B64A08", "#AD2870", "#BF2638"}
	}
	return [8]string{"#B2BDCB", "#82B5FF", "#55D6EC", "#62E2AE", "#FFCF61", "#FF995B", "#FF86C6", "#FF687A"}
}

// TextRun 使用 Config.Text 中的 UTF-8 字节偏移，End 为不包含在内的结束位置。
type TextRun struct {
	Start, End int
	RGB        uint32
	Opacity    byte
}

// TextRuns 将归一化的配置解析为相邻的着色区间。
func (cfg Config) TextRuns() []TextRun {
	if cfg.Text == "" {
		return nil
	}
	text, _ := style.ParseColor(cfg.Colors.Text)
	if cfg.TextRoles == "" && cfg.TextFade == "" {
		return []TextRun{{End: len(cfg.Text), RGB: text, Opacity: 255}}
	}
	palette := amountPalette(cfg.Colors.Background)
	var rgbByRole [128]uint32
	rgbByRole['n'] = text
	rgbByRole['c'], _ = style.ParseColor(cfg.Colors.Captain)
	rgbByRole['a'], _ = style.ParseColor(cfg.Colors.Admiral)
	rgbByRole['g'], _ = style.ParseColor(cfg.Colors.Governor)
	rgbByRole['s'], _ = style.ParseColor(cfg.Colors.SuperChat)
	for i, color := range palette {
		rgbByRole['0'+i], _ = style.ParseColor(color)
	}
	lines := len(cfg.TextRoles)
	if lines == 0 {
		lines = strings.Count(cfg.Text, "\n") + 1
	}
	runs := make([]TextRun, 0, lines)
	start := 0
	for line := range lines {
		if start == len(cfg.Text) {
			break
		}
		end := len(cfg.Text)
		if newline := strings.IndexByte(cfg.Text[start:], '\n'); newline >= 0 {
			end = start + newline + 1
		}
		rgb, opacity := text, byte(255)
		if cfg.TextRoles != "" {
			rgb = rgbByRole[cfg.TextRoles[line]]
		}
		if line < len(cfg.TextFade) {
			opacity -= cfg.TextFade[line]
		}
		if n := len(runs); n > 0 && runs[n-1].RGB == rgb && runs[n-1].Opacity == opacity {
			runs[n-1].End = end
		} else {
			runs = append(runs, TextRun{Start: start, End: end, RGB: rgb, Opacity: opacity})
		}
		start = end
	}
	return runs
}
