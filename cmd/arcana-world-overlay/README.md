# Arcana World Overlay

**中文** · [English](README.en.md)

桌面浮层在屏幕固定区域显示直播间状态和实时弹幕。浮层半透明、不抢焦点，鼠标可以穿透。它也能单独运行，显示提示、时钟或其他程序输出的文字。

[返回 Arcana World](../../README.md)

## 两种浮层

| 浮层 | 特点 |
| --- | --- |
| 原生浮层 | 简洁的文字展示，可调整字体、颜色、描边和透明度 |
| 精美浮层 | 增加消息入场动画、渐变、圆角和阴影，排版和动效可细调，可在无新消息时自动隐藏 |

两种浮层共用显示内容、位置、尺寸、字体、颜色和显示器选择。切换到原生浮层不会删除精美浮层专用的排版和动效设置。

## 支持的平台

| 平台 | 原生浮层 | 精美浮层 |
| --- | --- | --- |
| macOS（Apple 芯片） | 支持 | 支持 |
| Windows x64、ARM64（10 1803 及以上） | 支持 | 支持 |
| Linux Wayland（KDE Plasma、niri 等提供 layer-shell 的桌面） | 支持 | 支持 |
| GNOME Wayland | 不支持 | 需安装扩展，见 [GNOME 精美浮层](../../docs/gnome-overlay.md) |
| Linux X11 | 不支持 | 支持；透明显示需要桌面合成器 |

在 Wayland 会话中，如果没有所需的协议或可用的 GNOME 扩展，精美浮层不会自动退回 XWayland。

macOS 上浮层跨桌面空间显示，不需要辅助功能或屏幕录制权限。Windows 上的精美浮层需要支持 Direct3D 11 的显卡驱动。各平台均不保证显示在锁屏、系统安全界面或独占全屏的游戏之上。

## 开启浮层

请完整解压发行包，保留主程序旁的 `libexec/`。使用 `--overlay-executable` 指定路径时，请选择与主程序同版本、与所选浮层样式相符的辅助程序。浮层显示在运行 Arcana World 的电脑上，随主程序退出而关闭。

- **原生窗口（`--gui`）**：在「浮层 → 位置与尺寸」选择浮层样式和内容模式，点「选择显示器」，勾选目标后点「应用选择」。在「弹幕姬事件」中选择要显示的事件，打开「桌面浮层」。
- **终端界面（`--tui`）**：按 `3` 打开「弹幕浮层」页，选择「浮层样式」，打开「浮层」。在「选择浮层显示器」中勾选显示器，按 `r` 刷新列表；在「选择事件」中勾选要显示的事件。

两种界面都可勾选多个显示器。全部取消会隐藏浮层。已选的显示器断开后，浮层不会转移到其他屏幕，重新连接后恢复显示。

启动参数 `--overlay` 或 `--overlay=false` 只覆盖本次启动，不改写已保存的开关。原生窗口在指定该参数时锁定开关；要在窗口中切换，请去掉参数重新启动。

### 显示内容

内容模式可选「实时弹幕」「房间状态」「状态与弹幕」。终端在「浮层内容与外观」中切换。关闭弹幕监听会移除弹幕内容，房间状态仍可显示。

终端浮层取自主弹幕列表；原生窗口的浮层独立读取当前房间的近期事件，暂停窗口中的列表不会暂停浮层。两者都受弹幕条数设置限制，最多取 100 条。面板优先显示放得下的最新消息，精美浮层还受「可见消息数」限制。

精美浮层为弹幕显示圆形头像，并在 `@昵称` 右侧显示该观众的粉丝牌简称和等级。没有头像或头像加载失败时，用带有昵称首字的圆形色块代替。B 站表情与文字一起显示，图片获取失败时保留原文；刷屏时会合并更新，便于阅读，但可能跳过中间弹幕。可用「示例预览」查看表情和动效。

浮层和语音各自选择事件，[全局屏蔽词](../../docs/blocklist.md)对两者都生效。修改文字格式可编辑数据目录的 `templates/overlay.zh-CN.yaml` 或 `templates/overlay.en.yaml`，保存后重启。示例见终端帮助「自定义浮层与 TTS 播报格式」。

### 调整外观

- 打开浮层后，用「示例预览」在没有实时消息时查看效果，无需登录。加高精美浮层时，预览会循环取样，直到面板放满或达到可见消息数上限。示例不会写入历史或触发播报；关闭预览或离开该页后恢复实际内容。
- 原生窗口在「浮层」调整位置、尺寸、内边距、文字和配色。终端在「浮层内容与外观」调整，输入有效值可实时预览，`Enter` 保存，`Esc` 撤销，数值框可用 `↑` / `↓` 步进。
- 如需复现项目截图中的精美浮层样式，将「背景颜色」设为 `#FFFFFF`、「背景不透明度」设为 `1`、「文字颜色」设为 `#1F2430`，并关闭「文字描边」。这些是可选设置，不会自动更改现有配色。
- 在「浮层 → 位置与尺寸」点击「解锁浮层」，10 秒内开始拖动精美浮层，松手即固定并保存位置。未拖动时，10 秒后自动恢复鼠标穿透。
- 精美浮层默认按高度显示能放下的历史消息，最多 100 条。可在「文字」中调低「可见消息数」。
- 精美浮层可调整排版和动效。启用「无新消息时自动隐藏」后，文字在设定时间内不变则面板渐隐，更新后渐显。
- 精美浮层在 macOS 可开启「在 Dock 中显示」，在 Windows 可开启「在任务栏中显示」，便于 OBS 找到窗口。能否捕获仍取决于系统权限和捕获方式。

恢复浮层默认外观会重置位置、尺寸、显示器选择和字体等，保留浮层样式、内容模式和开关。

### 看不到浮层

- 查看原生窗口「操作记录」或终端「日志」。用 `arcana-world --doctor --overlay` 检查当前样式的辅助程序路径与桌面环境；它不会实际打开浮层。修复后关闭再打开浮层重试。
- 确认已选显示器、弹幕监听已开启、对应事件已勾选，且消息没有被屏蔽词隐藏。
- 开启自动隐藏时，没有新消息的面板会隐藏。

## 单独运行

浮层程序位于发行包的 `libexec` 目录，本地构建位于 `bin/libexec`。Windows 程序名加 `.exe`。

| 浮层 | 程序 |
| --- | --- |
| 原生浮层 | `libexec/arcana-world-overlay-native` |
| 精美浮层（Linux、Windows） | `libexec/arcana-world-overlay-gpui` |
| 精美浮层（macOS） | `libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-gpui` |

在终端按 `Ctrl+C` 关闭，或加 `-duration 30s` 在 30 秒后自动关闭。`-help` 列出全部参数和取值范围。由主程序管理浮层时，本节参数不生效。

### 位置和外观

```sh
./libexec/arcana-world-overlay-native -text '欢迎来到直播间' -anchor bottom-left -x 24 -y 24 -width 480 -height 200 -padding 20 -font-size 28 -background-alpha 0.25
```

| 参数 | 用途 |
| --- | --- |
| `-text` | 显示的文字 |
| `-anchor` | 屏幕锚点，见下表 |
| `-x`、`-y` | 偏移；贴边时正数向屏幕内侧，居中时正数向右、向下 |
| `-width`、`-height` | 宽度和高度 |
| `-padding` | 留白；一个数用于四边，或按上、右、下、左写四个数 |
| `-font` | 字体名称，不设置时使用系统默认字体 |
| `-font-size`、`-font-weight` | 字号；字重 100–900 |
| `-italic` | 斜体 |
| `-outline=false` | 关闭文字描边 |
| `-text-alpha`、`-background-alpha` | 文字和背景的不透明度，0–1；背景设为 0 时只显示文字 |

| 左 | 中 | 右 |
| --- | --- | --- |
| `top-left` | `top` | `top-right` |
| `left` | `center` | `right` |
| `bottom-left` | `bottom` | `bottom-right` |

默认位于屏幕左侧、垂直居中，大小 420 × 180，字号 16。位置、尺寸、留白和字号使用逻辑单位，随系统缩放调整。

文字自动换行，消息以换行分隔。原生浮层的文字顶部对齐；精美浮层的最新消息靠底部。空间不足时，两种浮层都优先保留放得下的最新完整消息。文字更新不会改变浮层的位置和尺寸。

### 动态文字

```sh
# 每秒更新时钟
./libexec/arcana-world-overlay-native -text '当前时间' -clock
# 每读到一行就替换全部文字，输入结束后保留最后一行
printf '%s\n' '新的提示' | ./libexec/arcana-world-overlay-native -stdin
# 循环显示示例弹幕
./libexec/arcana-world-overlay-native -demo
```

`-clock`、`-stdin`、`-demo` 只能选一个。`-stdin` 每行最多 1 MiB。

### 显示器

- `-list-displays`：以 JSON 列出显示器的 ID 和名称。
- `-displays '["ID1","ID2"]'`：在多个显示器上显示同样的内容。
- `-display` 或 `-output`：指定一个显示器。macOS 用 `-display <ID>`；Windows 用 `-display 2`（第二个显示器）或 `-output <设备名>`；Linux 用 `-output <输出名>`，例如 `DP-1`。

`-displays '[]'` 隐藏所有显示器上的浮层。`-displays` 不能与 `-display`、`-output` 同时使用。

### 精美浮层参数

以下参数只能用于精美浮层：

| 参数 | 用途 |
| --- | --- |
| `-unlocked` | 允许拖动浮层 |
| `-reduced-motion` | 关闭动效 |
| `-idle-hide`、`-idle-seconds` | 无新消息时自动隐藏，以及等待秒数 |
| `-show-in-taskbar` | 在 macOS Dock 或 Windows 任务栏中显示 |
| `-align`、`-history-scale`、`-latest-scale`、`-line-spacing`、`-message-spacing`、`-history-alpha`、`-max-messages`、`-max-lines` | 排版 |
| `-gradient`、`-accent-start`、`-accent-end`、`-radius`、`-border-alpha`、`-shadow` | 渐变与面板 |
| `-animation`、`-animation-ms`、`-animation-distance` | 新消息动画 |

## 从源码构建

在项目根目录执行：

```sh
make overlay       # 原生浮层
make overlay-gpui  # 精美浮层
make desktop       # 完整版本：带原生 GUI 的主程序、两种浮层和语音程序
```

精美浮层使用与原生 GUI 相同的 Rust/GPUI 工具链。`make desktop-native` 构建带原生 GUI 的主程序、原生浮层和语音程序，不含精美浮层。各平台依赖见[从源码构建](../../docs/building.md#浮层)。
