package overlay

import (
	"errors"
	"strings"

	"arcana-world/internal/ipc/wire"
)

// NativeText 在独立运行时也按托管窗口的规则显示事件前缀。
func (cfg Config) NativeText() (string, error) {
	return nativeText(cfg.Text, cfg.ChatMessages.wireMessages())
}

// 原生窗口只绘制文字。独立前缀来自事件类型，用户正文始终位于发言者之后。
func nativeText(text string, rows []*wire.OverlayMessage) (string, error) {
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
		return "", errors.New("overlay: invalid event line")
	}
	return out.String(), nil
}
