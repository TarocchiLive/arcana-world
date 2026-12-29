package overlay

import (
	"encoding/json"
	"errors"
	"io"

	"arcana-world/internal/ipc"
	"arcana-world/internal/ipc/wire"
)

const (
	snapshotCapability = "snapshot-v1"
	dropCapability     = "drop-v1"
)

func component(backend Backend) string { return "overlay-" + string(backend) }

// 只向精美浮层发送头像、表情与动画配置；原生后端只需正文、角色、颜色与布局。
func writeConfig(enc *ipc.Encoder, w io.Writer, cfg Config) error {
	displays, err := cfg.SelectedDisplays()
	if err != nil {
		return err
	}
	s := &wire.OverlaySnapshot{
		Backend: string(cfg.Backend), Text: cfg.Text, TextRoles: cfg.TextRoles,
		Width: cfg.Width, Height: cfg.Height, Anchor: string(cfg.Position.Anchor), X: cfg.Position.X, Y: cfg.Position.Y,
		Top: cfg.Padding.Top, Right: cfg.Padding.Right, Bottom: cfg.Padding.Bottom, Left: cfg.Padding.Left,
		Family: cfg.Font.Family, Size: cfg.Font.Size, Weight: int32(cfg.Font.Weight), Italic: cfg.Font.Italic,
		Outline: cfg.Outline, TextAlpha: cfg.TextAlpha, BackgroundAlpha: cfg.BackgroundAlpha,
		DisplayId: cfg.DisplayID, Output: cfg.Output, ExplicitDisplays: displays != nil, Displays: displays,
		Background: cfg.Colors.Background, Foreground: cfg.Colors.Text, Captain: cfg.Colors.Captain,
		Admiral: cfg.Colors.Admiral, Governor: cfg.Colors.Governor, SuperChat: cfg.Colors.SuperChat,
	}
	if cfg.Backend == BackendGPUI {
		s.UnlockId = cfg.UnlockID
		s.ChatMessages = cfg.ChatMessages.wireMessages()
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
	if s == nil || Backend(s.Backend) != BackendNative {
		return Config{}, errors.New("overlay: expected native overlay configuration")
	}
	cfg := Config{
		Backend: BackendNative, Text: s.Text, TextRoles: s.TextRoles,
		Width: s.Width, Height: s.Height, Position: Position{Anchor: Anchor(s.Anchor), X: s.X, Y: s.Y},
		Padding: Insets{Top: s.Top, Right: s.Right, Bottom: s.Bottom, Left: s.Left},
		Font:    Font{Family: s.Family, Size: s.Size, Weight: int(s.Weight), Italic: s.Italic},
		Outline: s.Outline, TextAlpha: s.TextAlpha, BackgroundAlpha: s.BackgroundAlpha,
		DisplayID: s.DisplayId, Output: s.Output,
		Colors: Colors{Background: s.Background, Text: s.Foreground, Captain: s.Captain, Admiral: s.Admiral, Governor: s.Governor, SuperChat: s.SuperChat},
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
	return cfg.Normalize()
}
