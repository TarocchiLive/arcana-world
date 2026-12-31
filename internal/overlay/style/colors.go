package style

import (
	"errors"
	"strings"
)

// Colors 使事件颜色独立于共享的文字和背景不透明度。
type Colors struct {
	Text       string `json:"text"`
	Background string `json:"background"`
	Captain    string `json:"captain"`
	Admiral    string `json:"admiral"`
	Governor   string `json:"governor"`
	SuperChat  string `json:"super_chat"`
}

func DefaultColors() Colors {
	return Colors{Text: "#FFFFFF", Background: "#181C24", Captain: "#E88C8C", Admiral: "#E88C8C", Governor: "#E88C8C", SuperChat: "#E6C77A"}
}

// ParseColor 仅接受 #RRGGBB 格式，并返回打包后的 0xRRGGBB。
func ParseColor(value string) (uint32, error) {
	if len(value) != 7 || value[0] != '#' {
		return 0, errors.New("overlay: color must be #RRGGBB")
	}
	var rgb uint32
	for i := 1; i < len(value); i++ {
		var digit byte
		switch c := value[i]; {
		case c >= '0' && c <= '9':
			digit = c - '0'
		case c >= 'a' && c <= 'f':
			digit = c - 'a' + 10
		case c >= 'A' && c <= 'F':
			digit = c - 'A' + 10
		default:
			return 0, errors.New("overlay: color must be #RRGGBB")
		}
		rgb = rgb<<4 | uint32(digit)
	}
	return rgb, nil
}

func (colors Colors) Normalize() (Colors, error) {
	defaults := DefaultColors()
	for _, pair := range [...]struct {
		value    *string
		fallback string
	}{
		{&colors.Text, defaults.Text}, {&colors.Background, defaults.Background},
		{&colors.Captain, defaults.Captain}, {&colors.Admiral, defaults.Admiral},
		{&colors.Governor, defaults.Governor}, {&colors.SuperChat, defaults.SuperChat},
	} {
		if *pair.value == "" {
			*pair.value = pair.fallback
		}
		if _, err := ParseColor(*pair.value); err != nil {
			return Colors{}, err
		}
		*pair.value = strings.ToUpper(*pair.value)
	}
	return colors, nil
}
