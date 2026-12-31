package overlay

import (
	"bytes"
	"encoding/json"
	"errors"
	"math"
	"strings"

	"arcana-world/internal/overlay/style"
)

// MaxTextBytes 限制单个状态的文本大小；协议另有限制整个快照的帧上限。
const MaxTextBytes = 1024 * 1024

// Config 是可比较的完整展示快照，不含共享可变内存。
// 显式显示器选择断开时保持隐藏，重连后恢复；空选择不创建窗口。
type Config struct {
	style.Appearance
	// 仅托管期间有效。相同请求号的后续弹幕不会延长解锁时间。
	UnlockID               uint64 `json:"unlock_id,omitempty"`
	Text                   string `json:"text"`
	MessageExpiryEnabled   bool   `json:"-"`
	MessageLifetimeSeconds int    `json:"-"`
	// 只读快照，复制配置或调整外观时不必重新编码弹幕资料。
	ChatMessages *chatMessages `json:"-"`
	// TextRoles 按逻辑行指定正文、金额色阶（0–7）或自定义配色（c/a/g/s）。
	TextRoles string `json:"text_roles,omitempty"`
	// Displays 保存 JSON 编码的稳定 ID 列表，保持 Config 可比较。
	// 空字符串保留 DisplayID/Output 的旧单屏行为；"[]" 禁用所有显示器。
	Displays string `json:"displays"`
	// 原生窗口按逻辑行计时。TextFade 每个字节表示一行的渐隐量，省略末尾的零。
	nativeExpiry *nativeExpiry
	TextFade     string `json:"-"`
}

func DefaultConfig() Config {
	return Config{Appearance: style.DefaultAppearance(), Text: "Arcana World", MessageLifetimeSeconds: style.DefaultMessageLifetime}
}

// NewConfig 把已保存的偏好转换为展示快照。
func NewConfig(s style.Settings, text string) Config {
	displays := ""
	if s.Displays != nil {
		encoded, _ := json.Marshal(s.Displays)
		displays = string(encoded)
	}
	return Config{
		Appearance: s.Appearance, Text: text, Displays: displays,
		MessageExpiryEnabled: s.MessageExpiryEnabled, MessageLifetimeSeconds: s.MessageLifetimeSeconds,
	}
}

// UnmarshalJSON 保留调用方给定的文本默认值，但行角色和资料只适用于当前快照。
func (cfg *Config) UnmarshalJSON(data []byte) error {
	type configJSON Config
	decoded := configJSON(*cfg)
	decoded.TextRoles = ""
	decoded.Elegant = style.DefaultElegantAppearance()
	// 显示器查询只接收静态配置；托管事件仅通过 Protobuf 传输。
	decoded.ChatMessages = nil
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&decoded); err != nil {
		return err
	}
	*cfg = Config(decoded)
	return nil
}

// SelectedDisplays 解码稳定 ID 列表，内容由 Normalize 校验；
// nil 表示旧单屏模式，空切片表示关闭全部输出。
func (cfg Config) SelectedDisplays() ([]string, error) {
	if cfg.Displays == "" {
		return nil, nil
	}
	if len(cfg.Displays) > 64*1024 {
		return nil, errors.New("overlay: display selection exceeds 64 KiB")
	}
	var displays []string
	if err := json.Unmarshal([]byte(cfg.Displays), &displays); err != nil || displays == nil {
		return nil, errors.New("overlay: displays must be a JSON array of stable display IDs")
	}
	return displays, nil
}

// Normalize 在进入协议或原生代码前校验外观和显示器，并统一修复用户可见文本。
func (cfg Config) Normalize() (Config, error) {
	var err error
	if cfg.Appearance, err = cfg.Appearance.Normalize(); err != nil {
		return Config{}, err
	}
	if err := style.ValidateMessageLifetime(cfg.MessageLifetimeSeconds); err != nil {
		return Config{}, err
	}
	displays, err := cfg.SelectedDisplays()
	if err != nil {
		return Config{}, err
	}
	if err := cfg.ValidateDisplays(displays); err != nil {
		return Config{}, err
	}
	// 先拒绝超限输入，避免清理过程中复制无界字符串；修复后的字节数也要检查。
	if len(cfg.Text) > MaxTextBytes {
		return Config{}, errors.New("overlay: text exceeds the 1 MiB rendering limit")
	}
	cfg.Text = strings.ToValidUTF8(strings.ReplaceAll(cfg.Text, "\x00", ""), "�")
	if len(cfg.Text) > MaxTextBytes {
		return Config{}, errors.New("overlay: repaired text exceeds the 1 MiB rendering limit")
	}
	if cfg.TextRoles != "" || cfg.ChatMessages != nil {
		if len(cfg.TextRoles) != strings.Count(cfg.Text, "\n")+1 {
			return Config{}, errors.New("overlay: text roles must match logical lines")
		}
		if m := cfg.ChatMessages; m != nil {
			if m.customRoles != "" && len(m.customRoles) != len(cfg.TextRoles) {
				return Config{}, errors.New("overlay: custom roles must match logical lines")
			}
			if int(m.rows[len(m.rows)-1].Line) >= len(cfg.TextRoles) {
				return Config{}, errors.New("overlay: missing text for chat message")
			}
		}
		for i := range cfg.TextRoles {
			if strings.IndexByte("ncags01234567", cfg.TextRoles[i]) < 0 {
				return Config{}, errors.New("overlay: invalid text role")
			}
		}
	}
	return cfg, nil
}

// Rect 使用从左上角向右、向下递增的逻辑坐标。
type Rect struct{ X, Y, Width, Height float64 }

// Frame 将有效配置解析到完整显示器边界，先限制浮点值，再交由后端转换为像素。
func (cfg Config) Frame(bounds Rect) Rect {
	width, height := math.Min(cfg.Width, bounds.Width), math.Min(cfg.Height, bounds.Height)
	index := cfg.Position.Anchor.Index()
	return Rect{X: bounds.X + anchorOffset(index%3, cfg.Position.X, bounds.Width-width), Y: bounds.Y + anchorOffset(index/3, cfg.Position.Y, bounds.Height-height), Width: width, Height: height}
}
func anchorOffset(axis int, offset, available float64) float64 {
	switch axis {
	case 1:
		offset = available/2 + offset
	case 2:
		offset = available - offset
	}
	return math.Max(0, math.Min(offset, available))
}

// ContentRect 对超大内边距做饱和处理，不产生负尺寸或整型溢出。
func (cfg Config) ContentRect(width, height float64) Rect {
	x, y := math.Min(cfg.Padding.Left, width), math.Min(cfg.Padding.Top, height)
	return Rect{X: x, Y: y, Width: math.Max(0, width-x-math.Min(cfg.Padding.Right, width)), Height: math.Max(0, height-y-math.Min(cfg.Padding.Bottom, height))}
}
