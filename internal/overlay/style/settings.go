package style

import (
	"encoding/json"
	"errors"
)

// Settings 保存展示偏好，不包含动态渲染文本。
type Settings struct {
	Appearance
	Enabled                bool     `json:"enabled"`
	Content                string   `json:"content"`
	MessageExpiryEnabled   bool     `json:"message_expiry_enabled"`
	MessageLifetimeSeconds int      `json:"message_lifetime_seconds"`
	Displays               []string `json:"displays"`
}

func DefaultSettings() Settings {
	return Settings{Appearance: DefaultAppearance(), Content: "danmaku", MessageLifetimeSeconds: DefaultMessageLifetime}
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
	if err := ValidateMessageLifetime(s.MessageLifetimeSeconds); err != nil {
		return Settings{}, err
	}
	if err := s.ValidateDisplays(s.Displays); err != nil {
		return Settings{}, err
	}
	var err error
	if s.Appearance, err = s.Appearance.Normalize(); err != nil {
		return Settings{}, err
	}
	return s, nil
}
