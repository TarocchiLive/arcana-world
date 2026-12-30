//go:build nativegui && cgo

package desktop

import (
	"errors"

	"arcana-world/internal/i18n"
	"arcana-world/internal/ipc/wire"
	"arcana-world/internal/overlay"
)

func encodeOverlay(s overlay.Settings) *wire.Overlay {
	a, c := s.Elegant, s.Colors
	return &wire.Overlay{
		Enabled: s.Enabled, Elegant: s.Backend == overlay.BackendGPUI, Content: s.Content,
		MessageExpiryEnabled: s.MessageExpiryEnabled, MessageLifetimeSeconds: int32(s.MessageLifetimeSeconds),
		Anchor: int32(s.Position.Anchor.Index()), Width: s.Width, Height: s.Height, X: s.Position.X, Y: s.Position.Y,
		Padding: []float64{s.Padding.Top, s.Padding.Right, s.Padding.Bottom, s.Padding.Left},
		Font:    s.Font.Family, Size: s.Font.Size, Weight: int32(s.Font.Weight), Italic: s.Font.Italic, Outline: s.Outline,
		Colors:    []string{c.Text, c.Background, c.Captain, c.Admiral, c.Governor, c.SuperChat, a.AccentStart, a.AccentEnd},
		TextAlpha: s.TextAlpha, BackgroundAlpha: s.BackgroundAlpha, Align: a.Alignment,
		HistoryScale: a.HistoryScale, LatestScale: a.LatestScale, LineGap: a.LineSpacing, MessageGap: a.MessageSpacing,
		MaxMessages: int32(a.MaxMessages), MaxLines: int32(a.MaxLines), HistoryAlpha: a.HistoryAlpha,
		Gradient: a.Gradient, Radius: a.CornerRadius, Border: a.BorderAlpha, Shadow: a.ShadowStrength,
		Animate: a.AnimationEnabled, Duration: int32(a.AnimationDurationMS), Distance: a.AnimationDistance,
		IdleHide: a.IdleHideEnabled, Timeout: int32(a.IdleHideSeconds), Taskbar: a.ShowInTaskbar,
		Displays: s.Displays, ExplicitDisplays: s.Displays != nil,
	}
}

func setDisplaySelection(s *overlay.Settings, draft *wire.Overlay) {
	s.Backend = overlay.BackendNative
	if draft.Elegant {
		s.Backend = overlay.BackendGPUI
	}
	// 旧版单屏模式与明确不显示在任何屏幕上是两个状态。
	s.Displays = nil
	if draft.ExplicitDisplays {
		s.Displays = draft.Displays
		if s.Displays == nil {
			s.Displays = []string{}
		}
	}
}

func decodeOverlay(d *wire.Overlay, s overlay.Settings) (overlay.Settings, error) {
	anchors := [...]overlay.Anchor{overlay.TopLeft, overlay.Top, overlay.TopRight, overlay.Left, overlay.Center, overlay.Right, overlay.BottomLeft, overlay.Bottom, overlay.BottomRight}
	if d.Anchor < 0 || int(d.Anchor) >= len(anchors) || len(d.Padding) != 4 || len(d.Colors) != 8 {
		return overlay.Settings{}, errors.New(i18n.T(i18n.NativeInvalidOverlay))
	}
	setDisplaySelection(&s, d)
	s.Enabled, s.Content = d.Enabled, d.Content
	s.MessageExpiryEnabled, s.MessageLifetimeSeconds = d.MessageExpiryEnabled, int(d.MessageLifetimeSeconds)
	s.Position = overlay.Position{Anchor: anchors[d.Anchor], X: d.X, Y: d.Y}
	s.Width, s.Height = d.Width, d.Height
	s.Padding = overlay.Insets{Top: d.Padding[0], Right: d.Padding[1], Bottom: d.Padding[2], Left: d.Padding[3]}
	s.Font = overlay.Font{Family: d.Font, Size: d.Size, Weight: int(d.Weight), Italic: d.Italic}
	s.Outline, s.TextAlpha, s.BackgroundAlpha = d.Outline, d.TextAlpha, d.BackgroundAlpha
	s.Colors = overlay.Colors{
		Text: d.Colors[0], Background: d.Colors[1], Captain: d.Colors[2],
		Admiral: d.Colors[3], Governor: d.Colors[4], SuperChat: d.Colors[5],
	}
	s.Elegant = overlay.ElegantAppearance{
		ShowInTaskbar: d.Taskbar, Alignment: d.Align, HistoryScale: d.HistoryScale, LatestScale: d.LatestScale,
		LineSpacing: d.LineGap, MessageSpacing: d.MessageGap, HistoryAlpha: d.HistoryAlpha,
		MaxMessages: int(d.MaxMessages), MaxLines: int(d.MaxLines), Gradient: d.Gradient,
		AccentStart: d.Colors[6], AccentEnd: d.Colors[7], CornerRadius: d.Radius, BorderAlpha: d.Border,
		ShadowStrength: d.Shadow, AnimationEnabled: d.Animate, AnimationDurationMS: int(d.Duration),
		AnimationDistance: d.Distance, IdleHideEnabled: d.IdleHide, IdleHideSeconds: int(d.Timeout),
	}
	return s, nil
}
