package overlay

import (
	"errors"
	"strings"
	"time"

	"arcana-world/internal/ipc/wire"
)

// 只保留原生窗口需要的接收时间，不让图片和事件资料随动画帧传递。
type nativeExpiry struct {
	received    []int64
	statusLines int
}

// PrepareNativeText 为托管窗口和独立预览添加事件前缀，按原始逻辑行记录接收时间。
func (cfg *Config) PrepareNativeText() error {
	text, rows := cfg.Text, cfg.ChatMessages.wireMessages()
	var expiry *nativeExpiry
	statusLines := 0
	var out strings.Builder
	out.Grow(len(text))
	line := int32(0)
	for body := range strings.SplitSeq(text, "\n") {
		if line != 0 {
			out.WriteByte('\n')
		}
		if len(rows) != 0 && rows[0].Line == line {
			row := rows[0]
			rows = rows[1:]
			if row.GetStatus() != nil {
				statusLines = int(line) + 1
			} else if cfg.MessageExpiryEnabled && row.ReceivedAtMs > 0 {
				if expiry == nil {
					expiry = &nativeExpiry{received: make([]int64, strings.Count(text, "\n")+1), statusLines: statusLines}
				}
				expiry.received[line] = row.ReceivedAtMs
			}
			var label, amount string
			switch e := row.Event.(type) {
			case *wire.OverlayMessage_Gift:
				label, amount = e.Gift.Label, e.Gift.Price
			case *wire.OverlayMessage_MysteryBox:
				label, amount = e.MysteryBox.Label, e.MysteryBox.RewardValue
			case *wire.OverlayMessage_Membership:
				label, amount = e.Membership.Label, e.Membership.Price
			case *wire.OverlayMessage_PaidMessage:
				label, amount = e.PaidMessage.Label, e.PaidMessage.Price
			case *wire.OverlayMessage_Notice:
				label = e.Notice.Label
			case *wire.OverlayMessage_Interaction:
				out.WriteString("· ")
			}
			if label != "" {
				out.WriteString("【" + label)
				if amount != "" {
					out.WriteString(" " + amount)
				}
				out.WriteString("】")
				if row.NameEnd == 0 && row.Sender.GetName() != "" {
					out.WriteString(row.Sender.Name + " ")
				}
			}
		}
		out.WriteString(body)
		line++
	}
	if len(rows) != 0 {
		return errors.New("overlay: invalid event line")
	}
	// 事件前缀不能额外占用逻辑行，否则接收时间将与文字错位。
	if expiry != nil && strings.Count(out.String(), "\n")+1 != len(expiry.received) {
		return errors.New("overlay: invalid event line")
	}
	cfg.Text, cfg.ChatMessages = out.String(), nil
	cfg.nativeExpiry, cfg.TextFade = expiry, ""
	return nil
}

const nativeFadeDuration = 400 * time.Millisecond

// NativeFrame 仅在渐隐期间逐帧更新。返回的快照可直接用作下一帧的输入，
// 已过期的行不再参与排版，也不会因后续快照或窗口更新而重新计时。
func (cfg Config) NativeFrame(now time.Time) (Config, time.Time) {
	if !cfg.MessageExpiryEnabled || cfg.nativeExpiry == nil {
		cfg.TextFade = ""
		return cfg, time.Time{}
	}
	lifetime := time.Duration(cfg.MessageLifetimeSeconds) * time.Second
	cutoff := now.Add(-lifetime).UnixMilli()
	var next time.Time
	var fade strings.Builder
	for line, received := range cfg.nativeExpiry.received {
		if received == 0 {
			continue
		}
		if received <= cutoff {
			// 一次移除本帧所有到期行，再按新行号计算渐隐。
			return cfg.withoutExpired(cutoff).NativeFrame(now)
		}
		deadline := time.UnixMilli(received).Add(lifetime)
		wake := deadline.Add(-nativeFadeDuration)
		if cfg.TextAlpha == 0 {
			wake = deadline
		} else if !now.Before(wake) {
			t := float64(deadline.Sub(now)) / float64(nativeFadeDuration)
			opacity := max(byte(1), byte(255*t*t*(3-2*t)+.5))
			if opacity < 255 {
				if fade.Len() == 0 {
					fade.Grow(len(cfg.nativeExpiry.received))
				}
				for fade.Len() < line {
					fade.WriteByte(0)
				}
				fade.WriteByte(255 - opacity)
			}
			wake = now.Add(time.Second / 60)
			if deadline.Before(wake) {
				wake = deadline
			}
		}
		if next.IsZero() || wake.Before(next) {
			next = wake
		}
	}
	cfg.TextFade = fade.String()
	return cfg, next
}

func (cfg Config) withoutExpired(cutoff int64) Config {
	expiry := cfg.nativeExpiry
	cfg.nativeExpiry, cfg.TextFade = nil, ""
	// 事件不一定按接收时间排列，正文、配色和时间必须使用同一组保留行。
	var text, roles strings.Builder
	kept := 0
	for line, received := range expiry.received {
		var body string
		body, cfg.Text, _ = strings.Cut(cfg.Text, "\n")
		if received != 0 && received <= cutoff {
			continue
		}
		if kept != 0 {
			text.WriteByte('\n')
		}
		text.WriteString(body)
		if cfg.TextRoles != "" {
			roles.WriteByte(cfg.TextRoles[line])
		}
		if received != 0 {
			if cfg.nativeExpiry == nil {
				cfg.nativeExpiry = &nativeExpiry{received: make([]int64, len(expiry.received)), statusLines: expiry.statusLines}
			}
			cfg.nativeExpiry.received[kept] = received
		}
		kept++
	}
	if cfg.nativeExpiry != nil {
		cfg.nativeExpiry.received = cfg.nativeExpiry.received[:kept]
	}
	cfg.Text, cfg.TextRoles = text.String(), roles.String()
	// 合并模式的分隔空行仅在状态区之后仍有弹幕时保留。
	if expiry.statusLines > 0 && kept == expiry.statusLines+1 && strings.HasSuffix(cfg.Text, "\n") {
		cfg.Text = strings.TrimSuffix(cfg.Text, "\n")
		if cfg.TextRoles != "" {
			cfg.TextRoles = cfg.TextRoles[:kept-1]
		}
	}
	return cfg
}
