package overlay

import (
	"encoding/json"
	"errors"
)

// Settings 保存展示偏好，不包含动态渲染文本。
type Settings struct {
	Backend                Backend           `json:"backend"`
	Elegant                ElegantAppearance `json:"elegant"`
	Enabled                bool              `json:"enabled"`
	Content                string            `json:"content"`
	MessageExpiryEnabled   bool              `json:"message_expiry_enabled"`
	MessageLifetimeSeconds int               `json:"message_lifetime_seconds"`
	Position               Position          `json:"position"`
	Width                  float64           `json:"width"`
	Height                 float64           `json:"height"`
	Padding                Insets            `json:"padding"`
	Font                   Font              `json:"font"`
	Outline                bool              `json:"outline"`
	TextAlpha              float64           `json:"text_alpha"`
	BackgroundAlpha        float64           `json:"background_alpha"`
	Colors                 Colors            `json:"colors"`
	DisplayID              uint32            `json:"display_id"`
	Output                 string            `json:"output"`
	Displays               []string          `json:"displays"`
}

func DefaultSettings() Settings {
	cfg := DefaultConfig()
	return Settings{
		Backend: cfg.Backend, Elegant: cfg.Elegant,
		Content: "danmaku", Position: cfg.Position,
		MessageLifetimeSeconds: cfg.MessageLifetimeSeconds,
		Width:                  cfg.Width, Height: cfg.Height, Padding: cfg.Padding, Font: cfg.Font,
		Outline:   cfg.Outline,
		TextAlpha: cfg.TextAlpha, BackgroundAlpha: cfg.BackgroundAlpha,
		Colors:    cfg.Colors,
		DisplayID: cfg.DisplayID, Output: cfg.Output,
	}
}

// UnmarshalJSON 在完整默认值上解码，保留显式零值及缺省的嵌套字段。
func (s *Settings) UnmarshalJSON(data []byte) error {
	type settingsJSON Settings
	decoded := settingsJSON(DefaultSettings())
	// 旧键只在读取持久化配置时生效；同时出现时以新外观为准。
	fields := struct {
		*settingsJSON
		Elegant *ElegantAppearance `json:"elegant"`
		Legacy  *ElegantAppearance `json:"qt"`
	}{settingsJSON: &decoded}
	if err := json.Unmarshal(data, &fields); err != nil {
		return err
	}
	if decoded.Backend == "qt" {
		decoded.Backend = BackendGPUI
	}
	if fields.Elegant != nil {
		decoded.Elegant = *fields.Elegant
	} else if old := fields.Legacy; old != nil {
		// 仅迁移完整的旧默认文字样式，不覆盖用户调整过的值。
		if old.HistoryScale == .9 && old.LatestScale == 1.05 && old.HistoryAlpha == .55 && old.Gradient {
			old.HistoryScale, old.LatestScale = decoded.Elegant.HistoryScale, decoded.Elegant.LatestScale
			old.HistoryAlpha, old.Gradient = decoded.Elegant.HistoryAlpha, decoded.Elegant.Gradient
		}
		decoded.Elegant = *old
	}
	normalized, err := Settings(decoded).Normalize()
	if err != nil {
		return err
	}
	*s = normalized
	return nil
}

// MigrateJSON 在仅更新启动界面时迁移已校验的旧键，其他原始字段（包括未知设置）不变。
func (s Settings) MigrateJSON(raw json.RawMessage) (json.RawMessage, error) {
	var fields map[string]json.RawMessage
	if err := json.Unmarshal(raw, &fields); err != nil {
		return nil, err
	}
	legacy := fields["qt"] != nil
	var backend Backend
	if value := fields["backend"]; value != nil {
		if err := json.Unmarshal(value, &backend); err != nil {
			return nil, err
		}
	}
	if !legacy && backend != "qt" {
		return raw, nil
	}
	var err error
	if backend == "qt" {
		fields["backend"], err = json.Marshal(s.Backend)
		if err != nil {
			return nil, err
		}
	}
	// 与 UnmarshalJSON 的指针语义一致：显式 null 不提供外观，空对象则是新设置。
	if current := fields["elegant"]; legacy && (current == nil || string(current) == "null") {
		fields["elegant"], err = json.Marshal(s.Elegant)
		if err != nil {
			return nil, err
		}
	}
	delete(fields, "qt")
	return json.Marshal(fields)
}

func (s Settings) Normalize() (Settings, error) {
	switch s.Content {
	case "status", "danmaku", "combined":
	default:
		return Settings{}, errors.New("overlay: invalid content mode")
	}
	cfg, err := s.Config("").Normalize()
	if err != nil {
		return Settings{}, err
	}
	s.Colors = cfg.Colors
	s.Backend, s.Elegant = cfg.Backend, cfg.Elegant
	return s, nil
}

func (s Settings) Config(text string) Config {
	displays := ""
	if s.Displays != nil {
		encoded, _ := json.Marshal(s.Displays)
		displays = string(encoded)
	}
	return Config{
		Backend: s.Backend, Elegant: s.Elegant,
		Text: text, Position: s.Position,
		MessageExpiryEnabled: s.MessageExpiryEnabled, MessageLifetimeSeconds: s.MessageLifetimeSeconds,
		Width: s.Width, Height: s.Height, Padding: s.Padding, Font: s.Font,
		Outline:   s.Outline,
		TextAlpha: s.TextAlpha, BackgroundAlpha: s.BackgroundAlpha,
		Colors:    s.Colors,
		DisplayID: s.DisplayID, Output: s.Output,
		Displays: displays,
	}
}
