---
description: "在电脑屏幕上显示半透明的实时弹幕：开启浮层、选择显示器和事件、调整外观，以及浮层不可见时的排查方法。"
---

# 弹幕浮层

半透明浮层在桌面上显示实时弹幕，鼠标点击可穿透到下层窗口，不影响游戏操作。

![桌面弹幕浮层的实际效果](/images/arcana-world-05.webp)

原生窗口打开「浮层」，终端按 `3` 打开「弹幕浮层」。浮层在[轻量模式](/guide/start-gui#lite)下继续显示，退出程序时关闭。

## 浮层类型

- **精美浮层（默认）**：显示头像、粉丝牌和 B 站表情。礼物、盲盒、大航海和醒目留言使用彩色卡片，支持入场动画、圆角和阴影。
- **原生浮层**：纯文字样式，礼物、大航海、醒目留言和通知带类型前缀。

两种样式共用显示器、位置、尺寸、字体、颜色和[逐条渐隐](#expiry)设置。消息按金额分档配色，盲盒按开出的奖品总价显示。手动指定的大航海或醒目留言颜色优先。

| 平台 | 原生浮层 | 精美浮层 |
| --- | --- | --- |
| macOS（Apple 芯片） | 支持 | 支持 |
| Windows x64、ARM64（10 1803 及以上） | 支持 | 支持 |
| Linux Wayland（KDE Plasma、niri 等） | 支持 | 支持 |
| GNOME Wayland | 不支持 | 安装扩展后支持，见[下文](#gnome) |
| Linux X11 | 不支持 | 支持；透明显示需要桌面合成器 |

Wayland 会话缺少精美浮层所需的协议或 GNOME 扩展时，不会自动退回 XWayland。Windows 上的精美浮层需要支持 Direct3D 11 的显卡驱动。

## 开启浮层 {#enable}

- **原生窗口**：在「浮层 → 位置与尺寸」选择样式和内容。点「选择显示器」，勾选屏幕后点「应用选择」。在「弹幕姬事件」中勾选要显示的内容，打开「桌面浮层」。
- **终端**：按 `3`，选择「浮层样式」，打开「浮层」。在「选择浮层显示器」和「选择事件」中用 `↑` `↓` 移动，按 `Enter` 或 `Space` 勾选并保存。

可同时选择多个屏幕，各屏幕显示相同内容。取消所有勾选会隐藏浮层。已选屏幕断开后，重新连接即可恢复显示。

浮层默认不显示点赞。[语音播报](/features/tts#events)单独选择事件，例如可以在浮层显示普通弹幕，只朗读礼物和醒目留言。

## 弹幕逐条渐隐 {#expiry}

在原生窗口「浮层 → 位置与尺寸」或终端「弹幕浮层 → 浮层内容与外观」，打开「弹幕逐条渐隐」，设置「单条显示时长」。开关默认关闭，时长默认 **8 秒**，可设为 1–600 秒。

![原生窗口「位置与尺寸」中已开启弹幕逐条渐隐，单条显示时长为 8 秒](/screenshots/gui-overlay.webp)

每条消息从收到时单独计时，最后 0.4 秒渐隐。比如第 0 秒收到第一条、第 3 秒收到第二条，按默认时长，它们分别在第 8 秒和第 11 秒消失。文字、头像和卡片一起淡出，房间状态和背景保留。[弹幕历史](/features/chat#history)仍可查询。

想让整个面板也消失？精美浮层另有「无新消息时自动隐藏」，在原生窗口「位置与尺寸」或终端「精美浮层动效」中开启。默认等待 6 秒，超时后整窗淡出，新消息到达时淡入。若希望先看完每条消息再隐藏背景，请把等待时间设得比单条显示时长更长。

## 外观设置 {#appearance}

原生窗口在「浮层」中调整位置、内边距、文字和配色。终端进入「浮层内容与外观」后可实时预览，用 `↑` `↓` 微调数值，按 `Enter` 保存或 `Esc` 撤销。

截图中的精美浮层使用白色背景（`#FFFFFF`，不透明度 `1`）和深色文字（`#1F2430`），关闭了文字描边。

- **示例预览**：浮层运行后即可查看示例，无需登录。示例不写入历史，也不会触发播报。离开浮层页后恢复实际内容。
- **拖动定位**：原生窗口中使用精美浮层时，点「位置与尺寸 → 解锁浮层」，在 10 秒内开始拖动，松手保存。未拖动时，10 秒后恢复鼠标穿透。
- **屏幕锚点**：选择浮层贴靠的屏幕角落或边缘，再通过水平、垂直偏移微调。
- **内容模式**：默认显示实时弹幕，可切换为「房间状态」或「状态与弹幕」。
- **可见消息数**：精美浮层可在「文字」中限制条数，终端对应「精美浮层文字」。空间不足时优先展示新消息，旧消息可能在计时结束前滚出画面。

恢复默认外观会重置位置、尺寸、显示器选择、逐条渐隐和字体等设置，保留浮层样式、内容模式、浮层总开关和事件选择。

如需修改每条消息显示的文字，参见[自定义浮层与播报文字](/features/templates)。

## 在 OBS 中捕获浮层 {#obs-capture}

如需将浮层作为独立来源加入直播画面，请使用精美浮层：

1. 在原生窗口「位置与尺寸」或终端「浮层内容与外观」中打开「在 Dock 中显示」（macOS）或「在任务栏中显示」（Windows）。
2. 在 OBS 中添加窗口捕获来源，选择标题为 `Arcana World · 精美浮层 / Elegant overlay` 的窗口。

该选项在 Linux 上不生效。

## 浮层不可见 {#not-visible}

在原生窗口查看「操作记录」，或在终端「弹幕浮层」页查看「浮层最近错误」。状态为「失败」时，排除错误后关闭再开启浮层。状态正常但浮层不可见时，依次检查：

1. 至少勾选了一块已连接的屏幕。终端可在显示器列表中按 `r` 刷新。
2. [弹幕监听](/features/chat#listening)已开启，内容模式包含实时弹幕，且已勾选对应的浮层事件。
3. 消息未被[屏蔽词](/features/blocklist)过滤。
4. 文字不透明度不为 0，且位置未移出屏幕。可打开「示例预览」确认。
5. 只剩背景时检查[单条显示时长](#expiry)；整个面板消失时检查「无新消息时自动隐藏」。可临时关闭两个开关，再看新弹幕。

浮层不保证能显示在锁屏界面或独占全屏的游戏之上。

## 在 GNOME 上使用精美浮层 {#gnome}

在 GNOME Wayland 上，精美浮层需要配套的 GNOME Shell 扩展才能固定位置并保持置顶。支持 GNOME 45 至 51。

1. 在 Linux 发行包的解压目录中执行：

   ```sh
   dest="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/arcana-overlay@arcana-world"
   mkdir -p "$dest"
   cp extensions/gnome/arcana-overlay@arcana-world/{metadata.json,extension.js} "$dest/"
   ```

2. 注销并重新登录。
3. 启用扩展：

   ```sh
   gnome-extensions enable arcana-overlay@arcana-world
   ```

4. 返回「弹幕浮层」页，选择「精美浮层」并打开开关。

升级 Arcana World 后，重新执行第 1 步并重新登录。锁屏会关闭浮层，解锁后需关闭并重新打开开关。

::: details GNOME 上的错误信息
| 错误信息包含 | 处理 |
| --- | --- |
| `enable the Arcana Elegant GNOME Shell extension` | 扩展未运行。确认已安装并重新登录后，再执行启用命令 |
| `An overlay owner is already active` | 已有一个精美浮层在运行，请先将其关闭 |
| `extension disabled or service owner changed`、`extension disconnected` | 已锁屏或扩展已被禁用。恢复后关闭并重新打开开关 |
| `initial placement timed out`、`Window placement timed out` | 浮层窗口未能及时显示，关闭并重新打开开关以重试 |

卸载扩展：`gnome-extensions uninstall arcana-overlay@arcana-world`。
:::

::: details 单独运行浮层程序
浮层程序可脱离主程序单独运行，用于显示提示文字或时钟。程序位于发行包的 `libexec` 文件夹中：

| 浮层 | 程序 |
| --- | --- |
| 原生浮层 | `arcana-world-overlay` |
| 精美浮层（Linux、Windows） | `arcana-world-overlay-gpui` |
| 精美浮层（macOS） | `Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-gpui` |

Windows 程序名加 `.exe`。以下以原生浮层为例：

```sh
# 在左下角显示一段欢迎语
./libexec/arcana-world-overlay -text '欢迎来到直播间' -anchor bottom-left -x 24 -y 24
# 显示时钟
./libexec/arcana-world-overlay -text '当前时间' -clock
```

按 `Ctrl+C` 关闭，使用 `-help` 查看全部参数。
:::
