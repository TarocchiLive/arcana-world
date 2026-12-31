---
description: "用键盘操作终端界面：页面编号、按键、终端选择、封面预览、历史检索，以及 Windows 10 乱码的解决方法。"
---

# 终端界面

在终端窗口里用键盘完成全部操作，适合与 OBS 并排摆放，或在没有图形界面组件时使用。

## 启动 {#launch}

在解压目录中打开终端，运行：

::: code-group

```powershell [Windows]
.\arcana-world.exe --tui
```

```sh [macOS / Linux]
./arcana-world --tui
```

:::

用 APT 或 Scoop 安装时，直接运行 `arcana-world --tui`。

![终端界面「直播」页，左侧为带编号的页面列表](/screenshots/tui-live.webp)

开播步骤见[第一次开播](/guide/start)，选择「终端界面」标签页即可。

## 页面和按键 {#keys}

按数字键打开页面：

| 按键 | 页面 | 按键 | 页面 |
| --- | --- | --- | --- |
| `1` | 直播 | `6` | 直播间 |
| `2` | 弹幕 | `7` | OBS |
| `3` | 弹幕浮层 | `8` | 设置 |
| `4` | TTS | `9` | 日志 |
| `5` | 账号 | `0` | 帮助 |

| 按键 | 作用 |
| --- | --- |
| `Tab`、`←` `→` | 切换页面 |
| `↑` `↓` | 选择操作 |
| `Enter` | 打开或确认 |
| `Esc` | 返回或取消 |
| `z` | 隐藏页面列表和底栏，再按恢复 |
| `q` | 退出，需确认 |

底部一行始终显示当前可用的按键。也可以用鼠标点击页面和操作、用滚轮滚动；拖选文字后按 `y` 复制。

![按 0 打开的帮助页](/screenshots/tui-help.webp)

## 检索弹幕历史 {#history}

按时间查找弹幕仅终端界面提供：

1. 按 `2` 打开「弹幕」，再按 `h`。
2. 填写「开始时间」和「结束时间」，格式如 `2026-11-05 20:00:00`，用 `↑` `↓` 切换。
3. 按 `Enter` 查询，`Esc` 返回。

可查询最近 7 天收到的消息。结果同样受[屏蔽词](/features/chat#blocklist)和消息类型设置影响。

## 预览封面 {#cover}

在「直播间 → 封面（预览 / 上传）」中按 `p`。kitty、Ghostty 和 iTerm2 显示真实图片：

![在支持图片的终端中预览封面](/images/arcana-world-04.webp)

其他终端，以及在 tmux、screen 中，用字符拼出大致画面。Windows 上暂不支持预览封面。

## 选择终端 {#which}

- **Windows**：使用 Windows Terminal。Windows 11 自带，Windows 10 需要安装，见下一节。
- **macOS、Linux**：系统自带的终端即可。想直接看到封面图，用上面列出的终端。

## Windows 10 显示乱码 {#win10}

在 Windows 10 上双击 `arcana-world.exe`，窗口顶部和底部可能出现多行重复内容：

![Windows 10 旧版控制台中错乱的终端界面](/screenshots/win10-conhost-garbled.webp)

这是系统旧版控制台的问题，换用 Windows Terminal 即可：

1. 在 Microsoft Store 搜索「Windows Terminal」安装，或运行 `winget install --id Microsoft.WindowsTerminal -e`。
2. 打开 Arcana World 所在文件夹，在空白处右键，选择「在 Windows 终端中打开」。
3. 运行 `.\arcana-world.exe --tui`。

想让双击也用它打开：在 Windows Terminal 的「设置 → 启动」中，把「默认终端应用程序」设为 Windows Terminal。较旧的 Windows 10 没有这个选项。
