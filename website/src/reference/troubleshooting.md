---
description: "按症状排查 Arcana World 的常见问题，以及查看日志和反馈问题的方法。"
---

# 常见问题

找不到对应问题时，可[查看日志并反馈](#logs)。

## 扫码登录失败 {#login}

须使用哔哩哔哩**手机 App** 扫码，并在手机上确认。二维码过期时，返回「账号」页重新扫码；终端中二维码显示不全时，按 `o` 以图片方式打开。

提示「暂时无法验证登录状态」时，通常是网络或代理问题，请检查后重试。

## 已保存账号却无法登录、切换或移除 {#saved-account}

- **未找到登录信息**：确认使用原来的[数据目录和保存方式](/reference/data#credentials)。换机或使用 `memory` 后，先在「账号」用提示中的 UID 重新扫码。切换或移除当前账号前，需要用原账号确认直播已停止。
- **凭据存储不可用或拒绝访问**：检查访问权限，使用系统密码库时先解锁。回到「账号」，原生窗口点「重试验证」，终端选中原账号按 `Enter`。
- **凭据文件损坏**：退出应用，保留原文件，从可信备份恢复 `credentials/secrets.json`。该文件含登录信息，请勿上传。

若退出时提示未能自动关闭直播间，请到哔哩哔哩和 OBS 分别核对直播与推流状态。

## 开播失败（B 站代码 60045） {#bilibili-60045}

![终端界面的警告：开播失败（B 站代码 60045）](/screenshots/error-60045.webp)

代码 60045 表示账号或直播间受平台规则限制。请按 B 站提示处理或联系 B 站客服。

## OBS 无法连接 {#obs}

启动 OBS，在「工具」→「WebSocket 服务器设置」中启用服务器。点击「显示连接信息」，核对端口，重新复制服务器密码到 Arcana World 后[连接 OBS](/features/obs#connect)。

## 已开播但观众看不到画面 {#no-video}

B 站直播间开启不代表 OBS 正在推流。请在 OBS 中确认推流状态；未开启「开播时自动启动 OBS 推流」时，需要在 OBS 中手动开始推流。

OBS 正在推流但画面黑屏或无声音时，检查 OBS 中的场景、来源和混音器。

## 收不到弹幕 {#no-chat}

确认当前账号和直播间正确，且弹幕监听已开启。终端界面出现连接错误时，在「弹幕」页按 `r` 重试。

某条消息始终不出现时，检查是否被[屏蔽词](/features/blocklist)过滤。程序未运行期间发送的弹幕不会补录。

## 浮层不显示 {#overlay}

先启用浮层，打开「示例预览」。能看到示例时，检查弹幕监听、事件选择和屏蔽词；看不到时，检查[显示器和外观设置](/features/overlay#not-visible)。运行 `arcana-world --doctor --overlay` 检查辅助程序。提示组件缺失或协议不兼容时，完整解压同一版本的主程序和 `libexec` 文件夹。

## 弹幕显示几秒后就消失 {#expiry}

- 只消失旧消息：检查[弹幕逐条渐隐](/features/overlay#expiry)的「单条显示时长」，默认 8 秒。如果消息过多，也可能提前滚出画面。
- 背景和消息一起消失：检查精美浮层的「无新消息时自动隐藏」。只想让旧消息消失时，关闭这个开关。

## 没有声音 {#no-sound}

- 试听无声：检查输出设备和音量，运行 `arcana-world --doctor --tts` 检查语音组件。macOS 还需确认已[放行辅助程序](#macos-blocked)。
- 试听正常：检查播报开关、弹幕监听和[语音事件](/features/tts#events)。只有点赞不读时，勾选「点赞」。

## 无法打开原生窗口 {#gui}

在桌面环境中退出当前实例，再运行 `arcana-world --gui`。也可用 `arcana-world --tui` 启动终端界面，或用 `arcana-world --default-tui` 将其设为默认。

## Windows 10 终端界面乱码 {#win10-garbled}

窗口顶部和底部出现多行重复内容，原因是 Windows 10 自带的旧版控制台无法正确显示终端界面。安装 Windows Terminal 后重新打开即可，具体步骤见[终端入门](/guide/terminal)。

## macOS 提示无法打开 {#macos-blocked}

确认下载来源可信后，按[安装说明](/guide/install#macos-quarantine)在解压目录中放行程序。

## 提示数据目录被占用 {#directory-occupied}

同一数据目录一次只允许一个实例。看不到主窗口时先检查系统托盘，若已进入[轻量模式](/guide/start-gui#lite)，点「恢复主窗口」即可继续使用。切换界面前先退出原实例。

## 设置无法修改 {#locked-settings}

启动时添加了 `--tts`、`--proxy` 等参数时，对应设置在本次运行中为只读，不带参数重启后即可修改，见[命令行参数](/reference/cli#overrides)。正在连接 OBS 或开播时，相关设置也会暂时锁定，操作完成后解除。

## 看日志、反馈问题 {#logs}

原生窗口打开「操作记录」，终端按 `9` 打开「日志」，可查看最近的操作结果。更详细的原因记录在日志文件中：

| 系统 | 日志位置 |
| --- | --- |
| macOS / Linux | `~/.arcana/world/logs/arcana-world.log` |
| Windows | `C:\Users\用户名\.arcana\world\logs\arcana-world.log` |

如需记录更多细节，启动时添加 `--log-level debug`，然后重现问题。

### 提交 Issue {#report}

通过 [GitHub Issues](https://github.com/TarocchiLive/arcana-world/issues) 或 QQ 群（见[参与开发](/development/#feedback)）反馈时，请附上以下信息，以便定位问题：

- `arcana-world --version` 的输出、系统版本和使用的界面（终端或原生窗口）。
- 操作步骤、预期结果、实际结果，以及错误提示原文。
- `arcana-world --doctor` 的输出和问题发生时段的日志。

::: warning 发送前检查
日志会自动隐去密码和推流密钥，但可能仍包含用户名、直播间和弹幕内容，发送前请检查。请勿发送扫码登录链接、推流密钥、API Key 和 `credentials/secrets.json`。
:::
