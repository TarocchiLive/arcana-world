# Arcana World Overlay

**中文** · [English](README.en.md) · [返回 Arcana World](../../README.md)

桌面浮层显示房间状态和实时弹幕，默认不抢焦点、鼠标可穿透。也可[单独运行](#单独运行)，显示提示、时钟或其他程序输出的文字。

## 开启浮层

解压发行包，保留主程序旁的 `libexec/`。浮层在本机显示，随主程序退出而关闭。

- **终端（`--tui`）**：按 `3` 打开「弹幕浮层」，选择「浮层样式」，打开「浮层」。在「选择浮层显示器」中勾选屏幕（`r` 刷新），在「选择事件」中勾选要显示的事件。
- **原生窗口（`--gui`）**：在「浮层 → 位置与尺寸」选择样式和内容，点「选择显示器」，勾选屏幕后点「应用选择」。在「弹幕姬事件」中选择事件，打开「桌面浮层」。

可同时选择多个屏幕，全部取消即隐藏。已选屏幕断开后，浮层会等它重新连接再显示。

`--overlay` 和 `--overlay=false` 只覆盖本次启动的开关，原生窗口中此时无法切换。用 `--overlay-executable` 自定路径时，选择与主程序版本和浮层样式匹配的程序。

### 显示内容

可选「实时弹幕」「房间状态」「状态与弹幕」，终端在「浮层内容与外观」中切换。关闭弹幕监听后仍可显示房间状态。

终端使用主弹幕列表；原生窗口独立读取当前房间的近期事件，暂停列表不影响浮层。两者按弹幕条数设置最多取 100 条，优先显示放得下的最新完整消息。精美浮层可在「文字 → 可见消息数」进一步限制条数，刷屏时可能跳过部分消息。

浮层默认不显示点赞，可在事件列表中开启。浮层和语音分别选择事件，共用[全局屏蔽词](../../docs/blocklist.md)。要修改措辞，编辑数据目录中的 `templates/overlay.zh-CN.yaml` 或 `templates/overlay.en.yaml` 后重启。示例见终端帮助「自定义浮层与 TTS 播报格式」。

### 调整外观

打开「示例预览」即可在未登录时查看效果。示例不写入历史或触发播报，离开页面后恢复实际内容。

- 在终端「浮层内容与外观」或原生窗口「浮层」调整位置、尺寸、内边距、字体和配色。终端可实时预览，`↑` / `↓` 调整数值，`Enter` 保存，`Esc` 撤销。
- 移动精美浮层：在「浮层 → 位置与尺寸」点「解锁浮层」，10 秒内开始拖动，松手保存。未拖动时，10 秒后恢复鼠标穿透。
- 精美浮层滚动时，弹幕和卡片一起上移，越过上沿的部分直接裁掉，不渐隐。
- 弹幕逐条渐隐：开启后，每条消息从收到时单独计时，默认 8 秒后消失，可设为 1–600 秒。最后 0.4 秒渐隐，房间状态和面板背景保持显示。
- 自动隐藏：在精美浮层开启「无新消息时自动隐藏」，文字在设定时间内不变时面板渐隐，更新后渐显。
- OBS 捕获：在精美浮层开启「在 Dock 中显示」（macOS）或「在任务栏中显示」（Windows），方便选择窗口。

恢复默认外观会重置位置、尺寸、显示器选择和字体等，保留样式、内容模式和开关。

### 看不到浮层

先检查显示器选择和自动隐藏设置，再用「示例预览」区分问题：

- 能看到示例：检查弹幕监听、事件选择和屏蔽词。
- 看不到示例：查看终端「日志」或原生窗口「操作记录」。运行 `arcana-world --doctor --overlay` 检查所选程序路径和桌面环境。修复后关闭再打开浮层。

## 两种浮层

- **原生浮层**：文字显示，礼物、大航海、醒目留言和通知带类型前缀，可调整描边和透明度。
- **精美浮层（默认）**：礼物、盲盒、大航海和醒目留言使用彩色卡片。礼物金额和名称在昵称下方，数量和图标靠右。支持头像、粉丝牌和行内表情，可调整排版、渐变、圆角、阴影和入场动画。图片不可用时保留文字。

两种浮层默认按金额分档配色，自定义大航海或醒目留言颜色优先。盲盒显示来源和开出的礼物，按奖品总价显示金额和配色。未知金额留空。盲盒使用独立文案，不套用普通礼物模板。

两种样式共用内容、位置、尺寸、字体、颜色和显示器选择。切换样式会保留精美浮层的排版和动效设置。

## 支持的平台

| 平台 | 原生浮层 | 精美浮层 |
| --- | --- | --- |
| macOS（Apple 芯片） | 支持 | 支持 |
| Windows 10 1803 及以上（x64、ARM64） | 支持 | 需支持 Direct3D 11 的驱动 |
| Linux Wayland（支持 layer-shell 的 KDE Plasma、niri 等） | 支持 | 支持 |
| GNOME Wayland | 不支持 | 需安装 [GNOME 扩展](../../docs/gnome-overlay.md) |
| Linux X11 | 不支持 | 支持；透明显示需要桌面合成器 |

Wayland 下不会自动切换到 XWayland。macOS 浮层跨桌面空间显示，无需辅助功能或屏幕录制权限。锁屏、系统安全界面或独占全屏游戏可能遮挡浮层。

## 单独运行

在发行包解压目录或本地构建的 `bin/` 目录运行以下程序。Windows 文件名加 `.exe`。

| 浮层 | 程序 |
| --- | --- |
| 原生浮层 | `libexec/arcana-world-overlay` |
| 精美浮层（Linux、Windows） | `libexec/arcana-world-overlay-gpui` |
| 精美浮层（macOS） | `libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-gpui` |

用 `-help` 查看全部参数和范围，`Ctrl+C` 退出，或用 `-duration 30s` 在 30 秒后退出。以下参数传给浮层程序。

### 位置和外观

```sh
./libexec/arcana-world-overlay -text '欢迎来到直播间' -anchor bottom-left -x 24 -y 24 -width 480 -height 200 -padding 20 -font-size 28 -background-alpha 0.25
```

默认靠左居中，大小 420 × 236，字号 14，窗口背景不透明度为 35%。位置、尺寸、留白和字号随系统缩放。文字自动换行，换行符分隔消息。原生浮层文字顶部对齐，精美浮层最新消息靠底部。

| 参数 | 用途 |
| --- | --- |
| `-anchor` | 顶部 `top-left`、`top`、`top-right`；中间 `left`、`center`、`right`；底部 `bottom-left`、`bottom`、`bottom-right` |
| `-x`、`-y` | 正值从贴边处向内偏移，居中时向右、向下 |
| `-width`、`-height`、`-padding` | 宽、高和留白。留白用一个值或按上、右、下、左写四个值 |
| `-font`、`-font-size`、`-font-weight` | 字体（默认系统字体）、字号、字重（100–900） |
| `-italic`、`-outline=false` | 启用斜体、关闭描边 |
| `-text-alpha`、`-background-alpha` | 文字和背景的不透明度（0–1） |

### 动态文字

三种模式任选一种：

```sh
# 每秒更新时钟
./libexec/arcana-world-overlay -text '当前时间' -clock
# 每行替换全部文字（每行最多 1 MiB），输入结束后保留最后一行
printf '%s\n' '新的提示' | ./libexec/arcana-world-overlay -stdin
# 循环显示示例弹幕
./libexec/arcana-world-overlay -demo
```

### 显示器

用 `-list-displays` 以 JSON 列出显示器 ID 和名称，再任选一种方式：

- 多屏：`-displays '["ID1","ID2"]'` 同步显示，`-displays '[]'` 全部隐藏。
- 单屏：macOS 用 `-display <ID>`；Windows 用 `-display 2`（第二屏）或 `-output <设备名>`；Linux 用 `-output DP-1` 等输出名。

### 精美浮层参数

| 用途 | 参数 |
| --- | --- |
| 拖动、关闭动效、显示在 Dock 或任务栏 | `-unlocked`、`-reduced-motion`、`-show-in-taskbar` |
| 自动隐藏和等待秒数 | `-idle-hide`、`-idle-seconds` |
| 排版 | `-align`、`-history-scale`、`-latest-scale`、`-line-spacing`、`-message-spacing`、`-history-alpha`、`-max-messages`、`-max-lines` |
| 渐变与面板 | `-gradient`、`-accent-start`、`-accent-end`、`-radius`、`-border-alpha`、`-shadow` |
| 新消息动画 | `-animation`、`-animation-ms`、`-animation-distance` |

## 从源码构建

在项目根目录运行 `make` 构建整套程序。单独构建原生浮层用 `make overlay`，精美浮层用 `bash scripts/build.sh overlay-gpui`。依赖见[从源码构建](../../docs/building.md#浮层)。
