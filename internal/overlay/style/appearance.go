// Package style 定义浮层的外观与持久化偏好，不依赖进程、协议或图形库。
package style

import (
	"errors"
	"math"
	"strings"
	"unicode/utf8"
)

// MaxChatMessages 限制浮层快照携带的弹幕条数；面板实际显示条数由高度和精美浮层的可见消息数决定。
const MaxChatMessages = 100

// Backend 标识独立渲染进程，缺省使用精美浮层。
type Backend string

const (
	BackendNative Backend = "native"
	BackendGPUI   Backend = "gpui"
)

func (backend Backend) Normalize() (Backend, error) {
	switch backend {
	case BackendNative:
		return BackendNative, nil
	case "", BackendGPUI:
		return BackendGPUI, nil
	default:
		return "", errors.New("overlay: invalid backend")
	}
}

// Anchor 表示显示器完整边界上的九宫格锚点，不受工作区或前台窗口影响。
type Anchor string

const (
	TopLeft     Anchor = "top-left"
	Top         Anchor = "top"
	TopRight    Anchor = "top-right"
	Left        Anchor = "left"
	Center      Anchor = "center"
	Right       Anchor = "right"
	BottomLeft  Anchor = "bottom-left"
	Bottom      Anchor = "bottom"
	BottomRight Anchor = "bottom-right"
)

// Index 按从左到右、从上到下的顺序返回原生桥接使用的编号；无效值返回 -1。
func (a Anchor) Index() int {
	switch a {
	case TopLeft:
		return 0
	case Top:
		return 1
	case TopRight:
		return 2
	case Left:
		return 3
	case Center:
		return 4
	case Right:
		return 5
	case BottomLeft:
		return 6
	case Bottom:
		return 7
	case BottomRight:
		return 8
	default:
		return -1
	}
}

// Position 的偏移单位为逻辑点。靠左/上时正值向右/下，靠右/下时正值向内；
// 居中轴的正值向右/下。允许负偏移，但最终窗口始终限制在显示器内。
type Position struct {
	Anchor Anchor  `json:"anchor"`
	X      float64 `json:"x"`
	Y      float64 `json:"y"`
}

// Insets 是以逻辑点为单位的四边内边距；超过窗口尺寸时内容区域为空。
type Insets struct {
	Top    float64 `json:"top"`
	Right  float64 `json:"right"`
	Bottom float64 `json:"bottom"`
	Left   float64 `json:"left"`
}

// Font 的空 Family 使用平台默认字体；字形回退由系统字体配置决定。
// Weight 使用 100..900 的常见字重标度，Size 使用逻辑点。
type Font struct {
	Family string  `json:"family"`
	Size   float64 `json:"size"`
	Weight int     `json:"weight"`
	Italic bool    `json:"italic"`
}

// Appearance 是偏好与渲染快照共用的可比较外观。
// 内嵌它的类型自行处理 JSON，这里不得定义编解码方法。
type Appearance struct {
	Backend         Backend           `json:"backend"`
	Elegant         ElegantAppearance `json:"elegant"`
	Colors          Colors            `json:"colors"`
	Position        Position          `json:"position"`
	Width           float64           `json:"width"`
	Height          float64           `json:"height"`
	Padding         Insets            `json:"padding"`
	Font            Font              `json:"font"`
	Outline         bool              `json:"outline"`
	TextAlpha       float64           `json:"text_alpha"`
	BackgroundAlpha float64           `json:"background_alpha"`
	// DisplayID 是 macOS 原生 ID 或 Windows 从 1 开始的枚举序号；Wayland 使用 Output。
	DisplayID uint32 `json:"display_id"`
	// Output 是 Wayland 输出名称或 Windows 设备名称；不能与 DisplayID 同时指定。
	Output string `json:"output"`
}

func DefaultAppearance() Appearance {
	return Appearance{
		Backend: BackendGPUI, Elegant: DefaultElegantAppearance(), Colors: DefaultColors(),
		Position: Position{Anchor: Left}, Width: 420, Height: 236,
		Padding: Insets{Top: 12, Right: 16, Bottom: 12, Left: 16},
		Font:    Font{Size: 14, Weight: 500}, Outline: true, TextAlpha: 1, BackgroundAlpha: .35,
	}
}

// Normalize 在进入协议或原生代码前校验所有边界。
// 位置和尺寸在解析显示器后还会被限制；NaN/Inf 不得进入原生数值转换。
func (a Appearance) Normalize() (Appearance, error) {
	var err error
	if a.Backend, err = a.Backend.Normalize(); err != nil {
		return Appearance{}, err
	}
	if a.Elegant == (ElegantAppearance{}) {
		a.Elegant = DefaultElegantAppearance()
	}
	if a.Elegant, err = a.Elegant.Normalize(); err != nil {
		return Appearance{}, err
	}
	if a.Colors, err = a.Colors.Normalize(); err != nil {
		return Appearance{}, err
	}
	for _, value := range [...]float64{a.Position.X, a.Position.Y, a.Width, a.Height, a.Padding.Top, a.Padding.Right, a.Padding.Bottom, a.Padding.Left, a.Font.Size, a.TextAlpha, a.BackgroundAlpha} {
		if math.IsNaN(value) || math.IsInf(value, 0) {
			return Appearance{}, errors.New("overlay: geometry and opacity must be finite")
		}
	}
	if a.Position.Anchor.Index() < 0 {
		return Appearance{}, errors.New("overlay: invalid anchor")
	}
	if a.Width <= 0 || a.Height <= 0 || a.Font.Size <= 0 || a.Font.Size > 32768 {
		return Appearance{}, errors.New("overlay: require positive dimensions and font size in (0, 32768]")
	}
	if a.Padding.Top < 0 || a.Padding.Right < 0 || a.Padding.Bottom < 0 || a.Padding.Left < 0 {
		return Appearance{}, errors.New("overlay: padding must be nonnegative")
	}
	if a.Font.Weight < 100 || a.Font.Weight > 900 {
		return Appearance{}, errors.New("overlay: font weight must be in 100..900")
	}
	if a.TextAlpha < 0 || a.TextAlpha > 1 || a.BackgroundAlpha < 0 || a.BackgroundAlpha > 1 {
		return Appearance{}, errors.New("overlay: opacity must be in 0..1")
	}
	for _, name := range [...]string{a.Output, a.Font.Family} {
		if len(name) > 256 || strings.ContainsRune(name, '\x00') || !utf8.ValidString(name) {
			return Appearance{}, errors.New("overlay: output and font names must be valid UTF-8 without NUL, at most 256 bytes")
		}
	}
	return a, nil
}

// ValidateDisplays 校验稳定 ID 列表；nil 表示旧单屏模式，由 DisplayID 或 Output 指定。
func (a Appearance) ValidateDisplays(displays []string) error {
	if displays == nil && a.DisplayID != 0 && a.Output != "" {
		return errors.New("overlay: use either display ID or output name, not both")
	}
	if len(displays) > 128 {
		return errors.New("overlay: at most 128 displays may be selected")
	}
	seen := make(map[string]struct{}, len(displays))
	size := 0
	for _, id := range displays {
		if id == "" || len(id) > 512 || strings.ContainsRune(id, '\x00') || !utf8.ValidString(id) {
			return errors.New("overlay: display IDs must be nonempty UTF-8 without NUL, at most 512 bytes")
		}
		if _, duplicate := seen[id]; duplicate {
			return errors.New("overlay: duplicate display ID")
		}
		seen[id] = struct{}{}
		size += len(id)
	}
	if size > 60*1024 {
		return errors.New("overlay: display selection exceeds 60 KiB")
	}
	return nil
}

const DefaultMessageLifetime = 8

func ValidateMessageLifetime(seconds int) error {
	if seconds < 1 || seconds > 600 {
		return errors.New("overlay: message_lifetime_seconds must be in 1..600")
	}
	return nil
}
