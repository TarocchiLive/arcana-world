package tui

import (
	"fmt"
	"math"
	"runtime"
	"strconv"
	"strings"

	"arcana-world/internal/i18n"
	"arcana-world/internal/overlay"
)

var overlayElegantGroups = []struct {
	key    string
	label  i18n.Key
	fields []overlaySettingField
}{
	{"elegant-text", i18n.TUIOverlayElegantText, []overlaySettingField{
		{key: "elegant-align", label: i18n.TUIOverlayElegantAlignment, read: func(s overlay.Settings) string { return overlayElegantAlignmentLabel(s.Elegant.Alignment) }},
		overlayElegantNumberField("elegant-history-scale", i18n.TUIOverlayElegantHistoryScale, 0.5, 1.5, false, func(s overlay.Settings) float64 { return s.Elegant.HistoryScale }, func(s *overlay.Settings, n float64) { s.Elegant.HistoryScale = n }),
		overlayElegantNumberField("elegant-latest-scale", i18n.TUIOverlayElegantLatestScale, 0.5, 2, false, func(s overlay.Settings) float64 { return s.Elegant.LatestScale }, func(s *overlay.Settings, n float64) { s.Elegant.LatestScale = n }),
		overlayElegantNumberField("elegant-line-spacing", i18n.TUIOverlayElegantLineSpacing, 0, 32, false, func(s overlay.Settings) float64 { return s.Elegant.LineSpacing }, func(s *overlay.Settings, n float64) { s.Elegant.LineSpacing = n }),
		overlayElegantNumberField("elegant-message-spacing", i18n.TUIOverlayElegantMessageSpacing, 0, 64, false, func(s overlay.Settings) float64 { return s.Elegant.MessageSpacing }, func(s *overlay.Settings, n float64) { s.Elegant.MessageSpacing = n }),
		overlayElegantNumberField("elegant-history-alpha", i18n.TUIOverlayElegantHistoryAlpha, 0, 1, false, func(s overlay.Settings) float64 { return s.Elegant.HistoryAlpha }, func(s *overlay.Settings, n float64) { s.Elegant.HistoryAlpha = n }),
		overlayElegantNumberField("elegant-max-messages", i18n.TUIOverlayElegantMaxMessages, 1, overlay.MaxChatMessages, true, func(s overlay.Settings) float64 { return float64(s.Elegant.MaxMessages) }, func(s *overlay.Settings, n float64) { s.Elegant.MaxMessages = int(n) }),
		overlayElegantNumberField("elegant-max-lines", i18n.TUIOverlayElegantMaxLines, 1, 12, true, func(s overlay.Settings) float64 { return float64(s.Elegant.MaxLines) }, func(s *overlay.Settings, n float64) { s.Elegant.MaxLines = int(n) }),
	}},
	{"elegant-panel", i18n.TUIOverlayElegantPanel, []overlaySettingField{
		{key: "elegant-gradient", label: i18n.TUIOverlayElegantGradient, read: func(s overlay.Settings) string { return toggleLabel("", s.Elegant.Gradient) }},
		overlayElegantColorField("elegant-accent-start", i18n.TUIOverlayElegantAccentStart, func(a *overlay.ElegantAppearance) *string { return &a.AccentStart }),
		overlayElegantColorField("elegant-accent-end", i18n.TUIOverlayElegantAccentEnd, func(a *overlay.ElegantAppearance) *string { return &a.AccentEnd }),
		overlayElegantNumberField("elegant-radius", i18n.TUIOverlayElegantCornerRadius, 0, 64, false, func(s overlay.Settings) float64 { return s.Elegant.CornerRadius }, func(s *overlay.Settings, n float64) { s.Elegant.CornerRadius = n }),
		overlayElegantNumberField("elegant-border-alpha", i18n.TUIOverlayElegantBorderAlpha, 0, 1, false, func(s overlay.Settings) float64 { return s.Elegant.BorderAlpha }, func(s *overlay.Settings, n float64) { s.Elegant.BorderAlpha = n }),
		overlayElegantNumberField("elegant-shadow", i18n.TUIOverlayElegantShadowStrength, 0, 1, false, func(s overlay.Settings) float64 { return s.Elegant.ShadowStrength }, func(s *overlay.Settings, n float64) { s.Elegant.ShadowStrength = n }),
	}},
	{"elegant-motion", i18n.TUIOverlayElegantMotion, []overlaySettingField{
		{key: "elegant-animation", label: i18n.TUIOverlayElegantAnimationEnabled, read: func(s overlay.Settings) string { return toggleLabel("", s.Elegant.AnimationEnabled) }},
		overlayElegantNumberField("elegant-animation-ms", i18n.TUIOverlayElegantAnimationDuration, 0, 2000, true, func(s overlay.Settings) float64 { return float64(s.Elegant.AnimationDurationMS) }, func(s *overlay.Settings, n float64) { s.Elegant.AnimationDurationMS = int(n) }),
		overlayElegantNumberField("elegant-animation-distance", i18n.TUIOverlayElegantAnimationDistance, 0, 128, false, func(s overlay.Settings) float64 { return s.Elegant.AnimationDistance }, func(s *overlay.Settings, n float64) { s.Elegant.AnimationDistance = n }),
		{key: "elegant-idle-hide", label: i18n.TUIOverlayElegantIdleHide, read: func(s overlay.Settings) string { return toggleLabel("", s.Elegant.IdleHideEnabled) }},
		overlayElegantNumberField("elegant-idle-seconds", i18n.TUIOverlayElegantIdleSeconds, 1, 600, true, func(s overlay.Settings) float64 { return float64(s.Elegant.IdleHideSeconds) }, func(s *overlay.Settings, n float64) { s.Elegant.IdleHideSeconds = int(n) }),
	}},
}

func overlayElegantAlignmentLabel(value string) string {
	switch value {
	case "center":
		return i18n.T(i18n.TUIOverlayElegantAlignCenter)
	case "right":
		return i18n.T(i18n.TUIOverlayElegantAlignRight)
	default:
		return i18n.T(i18n.TUIOverlayElegantAlignLeft)
	}
}

func overlayElegantNumberField(key string, label i18n.Key, low, high float64, integer bool, get func(overlay.Settings) float64, set func(*overlay.Settings, float64)) overlaySettingField {
	field := overlayNumberField(key, label, get, set)
	field.assign = func(s *overlay.Settings, value string) error {
		n, err := strconv.ParseFloat(value, 64)
		if err != nil || math.IsNaN(n) || math.IsInf(n, 0) || n < low || n > high || (integer && math.Trunc(n) != n) {
			return fmt.Errorf("%s: %s", i18n.T(i18n.TUIOverlayInvalidNumber), i18n.T(label))
		}
		set(s, n)
		return nil
	}
	return field
}

func overlayElegantColorField(key string, label i18n.Key, color func(*overlay.ElegantAppearance) *string) overlaySettingField {
	return overlaySettingField{
		key: key, label: label, elegantColor: color,
		read: func(s overlay.Settings) string { return *color(&s.Elegant) },
		assign: func(s *overlay.Settings, value string) error {
			if _, err := overlay.ParseColor(value); err != nil {
				return fmt.Errorf("%s", i18n.T(i18n.TUIOverlayInvalidColor))
			}
			*color(&s.Elegant) = strings.ToUpper(value)
			return nil
		},
	}
}

// 与共享字段共用编辑、预览和步进流程，专用分组仅在精美浮层下显示。
func init() {
	for index, group := range overlayElegantGroups {
		for _, field := range group.fields {
			field.group = overlaySettingsElegantText + index
			if field.step != 0 && (strings.Contains(field.key, "scale") || strings.Contains(field.key, "alpha") || field.key == "elegant-shadow") {
				field.step = .01
			}
			overlayFields = append(overlayFields, field)
		}
	}
}

func overlayBackendLabel(backend overlay.Backend) string {
	if backend == overlay.BackendGPUI {
		return i18n.T(i18n.TUIOverlayElegant)
	}
	return i18n.T(i18n.TUIOverlayNative)
}

func overlayTaskbarSupported() bool {
	return runtime.GOOS == "darwin" || runtime.GOOS == "windows"
}

func overlayTaskbarLabel() string {
	if runtime.GOOS == "darwin" {
		return i18n.T(i18n.TUIOverlayShowInDock)
	}
	return i18n.T(i18n.TUIOverlayShowInTaskbar)
}
