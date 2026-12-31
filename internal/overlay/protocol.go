package overlay

import (
	"encoding/json"
	"errors"
	"io"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
)

const (
	snapshotCapability = "snapshot-v4"
	dropCapability     = "drop-v1"
)

func component(backend Backend) string { return "overlay-" + string(backend) }

// WriteDemo 生成随源码提交的内置示例。独立窗口没有宿主可提供图片，因此不写素材标识。
func WriteDemo(w io.Writer, text, roles string, rows []*wire.OverlayMessage, palette *[8]string) error {
	cfg := DefaultConfig()
	cfg.Text, cfg.TextRoles = text, roles
	for i, row := range rows {
		row.Line, row.Emotes = int32(i), nil
		if row.Sender != nil {
			row.Sender.Avatar = ""
		}
		switch event := row.Event.(type) {
		case *wire.OverlayMessage_Gift:
			event.Gift.Item.Icon = ""
		case *wire.OverlayMessage_MysteryBox:
			event.MysteryBox.Box.Icon, event.MysteryBox.Reward.Icon = "", ""
		case *wire.OverlayMessage_Membership:
			event.Membership.Icon = ""
		}
	}
	cfg.ChatMessages = &chatMessages{rows: rows, cardPalette: palette}
	return writeConfig(new(ipc.Encoder), w, cfg)
}

// 两个后端共用事件快照，只有精美浮层需要窗口动效与拖动设置。
func writeConfig(enc *ipc.Encoder, w io.Writer, cfg Config) error {
	displays, err := cfg.SelectedDisplays()
	if err != nil {
		return err
	}
	accents := [12]string{cfg.Colors.Captain, cfg.Colors.Admiral, cfg.Colors.Governor, cfg.Colors.SuperChat}
	s := &wire.OverlaySnapshot{
		Backend: string(cfg.Backend), Text: cfg.Text, TextRoles: cfg.displayRoles(),
		Width: cfg.Width, Height: cfg.Height, Anchor: string(cfg.Position.Anchor), X: cfg.Position.X, Y: cfg.Position.Y,
		Top: cfg.Padding.Top, Right: cfg.Padding.Right, Bottom: cfg.Padding.Bottom, Left: cfg.Padding.Left,
		Family: cfg.Font.Family, Size: cfg.Font.Size, Weight: int32(cfg.Font.Weight), Italic: cfg.Font.Italic,
		Outline: cfg.Outline, TextAlpha: cfg.TextAlpha, BackgroundAlpha: cfg.BackgroundAlpha,
		DisplayId: cfg.DisplayID, Output: cfg.Output, ExplicitDisplays: displays != nil, Displays: displays,
		Background: cfg.Colors.Background, Foreground: cfg.Colors.Text,
		Accents:      accents[:4],
		ChatMessages: cfg.ChatMessages.wireMessages(),
	}
	if cfg.MessageExpiryEnabled {
		s.MessageLifetimeSeconds = int32(cfg.MessageLifetimeSeconds)
	}
	if cfg.Backend == BackendGPUI {
		if m := cfg.ChatMessages; m != nil && m.cardPalette != nil {
			copy(accents[4:], m.cardPalette[:])
		} else {
			// 纯文字和状态页没有卡片，协议仍要求完整的色槽。
			for i := 4; i < len(accents); i++ {
				accents[i] = s.Foreground
			}
		}
		s.Accents = accents[:]
		s.UnlockId = cfg.UnlockID
		a := cfg.Elegant
		s.Elegant = &wire.Appearance{
			ShowInTaskbar: a.ShowInTaskbar, Alignment: a.Alignment, HistoryScale: a.HistoryScale, LatestScale: a.LatestScale,
			LineSpacing: a.LineSpacing, MessageSpacing: a.MessageSpacing, HistoryAlpha: a.HistoryAlpha,
			MaxMessages: int32(a.MaxMessages), MaxLines: int32(a.MaxLines), Gradient: a.Gradient,
			AccentStart: a.AccentStart, AccentEnd: a.AccentEnd, CornerRadius: a.CornerRadius,
			BorderAlpha: a.BorderAlpha, ShadowStrength: a.ShadowStrength, AnimationEnabled: a.AnimationEnabled,
			AnimationDurationMs: int32(a.AnimationDurationMS), AnimationDistance: a.AnimationDistance,
			IdleHideEnabled: a.IdleHideEnabled, IdleHideSeconds: int32(a.IdleHideSeconds),
		}
	}
	return enc.Write(w, ipc.OverlayLimit, &wire.OverlayFrame{Body: &wire.OverlayFrame_Config{Config: s}})
}

func readNativeConfig(r io.Reader) (Config, error) {
	var frame wire.OverlayFrame
	if err := ipc.Read(r, ipc.OverlayLimit, &frame); err != nil {
		return Config{}, err
	}
	s := frame.GetConfig()
	if s == nil || Backend(s.Backend) != BackendNative || len(s.Accents) != 4 {
		return Config{}, errors.New("overlay: expected native overlay configuration")
	}
	cfg := Config{
		Backend: BackendNative, Text: s.Text, TextRoles: s.TextRoles,
		Width: s.Width, Height: s.Height, Position: Position{Anchor: Anchor(s.Anchor), X: s.X, Y: s.Y},
		Padding: Insets{Top: s.Top, Right: s.Right, Bottom: s.Bottom, Left: s.Left},
		Font:    Font{Family: s.Family, Size: s.Size, Weight: int(s.Weight), Italic: s.Italic},
		Outline: s.Outline, TextAlpha: s.TextAlpha, BackgroundAlpha: s.BackgroundAlpha,
		DisplayID: s.DisplayId, Output: s.Output,
		Colors: Colors{Background: s.Background, Text: s.Foreground, Captain: s.Accents[0], Admiral: s.Accents[1], Governor: s.Accents[2], SuperChat: s.Accents[3]},
	}
	cfg.MessageExpiryEnabled = s.MessageLifetimeSeconds != 0
	cfg.MessageLifetimeSeconds = int(s.MessageLifetimeSeconds)
	if !cfg.MessageExpiryEnabled {
		cfg.MessageLifetimeSeconds = DefaultConfig().MessageLifetimeSeconds
	}
	// Protobuf 不区分空列表和未指定；显式空列表必须保持隐藏，而非回退到默认屏。
	if s.ExplicitDisplays {
		cfg.Displays = "[]"
		if len(s.Displays) != 0 {
			ids, err := json.Marshal(s.Displays)
			if err != nil {
				return Config{}, err
			}
			cfg.Displays = string(ids)
		}
	} else if len(s.Displays) != 0 {
		return Config{}, errors.New("overlay: display list without explicit selection")
	}
	if len(s.ChatMessages) > 0 {
		cfg.ChatMessages = &chatMessages{rows: s.ChatMessages}
		if err := cfg.PrepareNativeText(); err != nil {
			return Config{}, err
		}
	}
	return cfg.Normalize()
}
