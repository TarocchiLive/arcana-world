---
description: "将 Arcana World 连接到 OBS：开播时自动写入推流地址并开始推流；推流协议、手动配置及无画面排查。"
---

# OBS 与推流

连接 OBS 后可一键开播：Arcana World 先在 B 站开启直播间，再将推流地址写入 OBS 并开始推流，无需手动复制推流码。

以下步骤使用 OBS Studio 28 或更高版本。场景、画面和声音在 OBS 中配置。

## 连接 OBS {#connect}

1. 在 OBS 中打开「工具」→「WebSocket 服务器设置」，勾选「开启 WebSocket 服务器」。

   ![OBS「工具」菜单中的「WebSocket 服务器设置」](/screenshots/obs-tools-menu.webp)

   ![OBS「WebSocket 服务器设置」：勾选「开启 WebSocket 服务器」，点击「显示连接信息」](/screenshots/obs-websocket-settings.webp)

2. 点击「显示连接信息」，点击「服务器密码」右侧的「复制」。

   ![OBS「WebSocket 连接信息」：复制服务器密码](/screenshots/obs-websocket-info.webp)

3. 回到 Arcana World。在原生窗口的「直播台 → OBS Studio」或「设置 → 连接」中填写并保存密码；终端按 `7` 打开「OBS」，选择「OBS 密码」并粘贴，按 `Enter` 保存。
4. 点「连接 OBS」，确认状态为「已连接」。更改地址或密码后需重新连接。

地址通常无需修改，默认的 `ws://127.0.0.1:4455` 指向本机 OBS。仅当 OBS 中显示的端口不同，或 OBS 运行在另一台电脑上（如 `ws://192.168.1.20:4455`）时需要修改「OBS WebSocket 地址」。

![终端界面「OBS」页，显示服务地址、连接状态和 OBS 操作](/screenshots/tui-obs.webp)

此处填写 OBS 的 WebSocket 密码，而非 B 站密码或推流码。无法连接时，确认 OBS 已运行、WebSocket 服务器已开启、密码为刚复制的密码。

## 开播流程 {#go-live}

在原生窗口「设置 → 连接」或终端「OBS」页确认两个开关：

- **自动连接 OBS**：启动时连接 OBS；开播时若尚未连接，先尝试连接一次。
- **开播时自动推流**：推流地址写入 OBS 后，让 OBS 开始推流。

核对标题和分区，在原生窗口顶栏点「开始直播」，或在终端按 `1` 返回「直播」页，选择「开播」并确认。已连接 OBS 但关闭自动推流时，地址仍会写入 OBS，需在 OBS 中手动点击「开始直播」。

开播时若 OBS 已在推流，Arcana World 不会覆盖其推流目标，请先在 OBS 中停止推流再开播。提示「B 站已开播，但 OBS 联动失败」时，直播间已开启，按下文[没有画面](#no-video)排查。开播失败且提示中带有「B 站代码」时，见[常见问题](/reference/troubleshooting#bilibili-60045)。

## 没有画面 {#no-video}

直播间显示「直播中」仅表示 B 站已开启房间，OBS 是否在发送画面需单独检查：

1. 查看 OBS 右下角是否在推流。未推流时，在 OBS 中点击「开始直播」。
2. 检查 OBS 预览中是否有画面和声音。预览为黑屏时，先在 OBS 中修复场景和来源。
3. 预览正常但观众看不到：检查 OBS 是否报告推流错误，然后刷新 B 站直播间页面。

在原生窗口打开「操作记录」，或在终端按 `9` 打开「日志」，查看最近的操作结果。

## 停播与退出 {#stop}

- 停播：在原生窗口顶栏点「结束直播」，或在终端「直播」页选择「停止 B 站直播」并确认。程序先停止 OBS 推流，再关闭直播间，OBS 本身保持运行。
- 断开 OBS：仅停止控制 OBS，不等于停播。使用 RTMPSRT 时，断开会中断转发。
- 退出程序：「设置 → 直播与退出」中的两个退出开关默认开启。终端会处理当前账号的直播，包括从其他工具发起的直播；原生窗口只处理本次在窗口发起的直播。想保留直播并收起主窗口，请用[轻量模式](/guide/start-gui#lite)。

## 推流协议 {#protocol}

默认使用 RTMP，通常无需修改。如需更换，按 `8` 打开「设置」，在「直播与退出」中选择「协议」，下次开播生效。

![终端界面「设置」页中的协议和退出开关](/screenshots/tui-settings.webp)

::: details 其他协议说明
- 「SRT 优先，无 SRT 时退回 RTMP」：B 站提供 SRT 地址时使用 SRT，否则自动使用 RTMP。
- 「仅 SRT（不支持时报告错误）」：仅使用 SRT。B 站未提供 SRT 地址时直播间实际已开启，需先停播、更换协议后重新开播。
- RTMPSRT：OBS 推流到本机，由 Arcana World 转发给 B 站。OBS 必须与 Arcana World 在同一台电脑上，推流期间需保持程序运行、OBS 保持连接，断开或退出均会中断推流。还需先安装 libsrt 1.5 运行库：macOS 使用 `brew install srt`；Debian / Ubuntu 使用 `sudo apt install libsrt1.5-openssl`；其他 Linux 安装发行版的 libsrt 1.5 包；Windows 将与主程序架构一致的 `srt.dll` 及其依赖放入主程序同级的 `lib` 文件夹（可用 vcpkg 的 srt 包构建）。
:::

## 在 OBS 中手动填写推流码 {#manual}

也可以不让 Arcana World 控制 OBS（RTMPSRT 除外）：

1. 在「OBS」页关闭自动连接和自动推流两个开关，确保未连接 OBS。
2. 在「直播」页选择「开播」并确认。
3. 选择「显示 / 隐藏推流密钥」，获取服务器地址和推流码。
4. 在 OBS 的「设置」→「直播」中，服务选择「自定义…」，填写服务器和推流码，保存后点击「开始直播」。

::: warning 推流码要保密
获得推流码的人可以向你的直播间推流。请勿让推流码出现在截图、录屏或对外分享的日志中。
:::

::: details 命令行临时修改开关
启动时添加 `--obs-auto-connect=false` 或 `--obs-auto-stream=false`，仅在本次运行中关闭对应开关，已保存的设置不变。详见[命令行参数](/reference/cli)。
:::
