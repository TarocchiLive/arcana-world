---
description: "了解 Arcana World 的直播和弹幕功能，选择终端界面或原生窗口。"
---

# 了解 Arcana World

Arcana World 是哔哩哔哩直播辅助工具。通过手机扫码登录，连接 OBS 后可一键开播；直播期间接收弹幕、在桌面显示弹幕浮层，并语音播报弹幕和礼物。

![终端界面「直播」页](/images/arcana-world-01.webp)

## 功能 {#features}

- 在[直播间设置](/features/room)中修改标题、分区和封面，连接 [OBS](/features/obs) 同步开播和停播。画面和声音由 OBS 采集和推流。
- [收发弹幕、管理观众](/features/chat)，用[屏蔽词](/features/blocklist)过滤消息。
- 游戏时用[桌面浮层](/features/overlay)看弹幕，或用[语音播报](/features/tts)听弹幕和礼物。
- 用 [WebSocket 广播](/features/websocket)将直播间事件接入 OBS 浏览器源或脚本。

![桌面弹幕浮层的效果](/images/arcana-world-05.webp)

## 选择界面 {#interfaces}

- **[原生窗口](/guide/start-gui)**（`--gui`）：在直播台编辑房间、裁剪封面、连接 OBS，任意页面都能开播或停播。直播时可切到[轻量模式](/guide/start-gui#lite)，从托盘恢复主窗口。
- **[终端界面](/guide/start-tui)**（`--tui`，首次启动默认）：可用[键盘或鼠标](/guide/terminal#keys)操作，支持按时间[检索弹幕历史](/features/chat#history)。

两个界面共用账号和设置。切换前先检查退出时的停播设置，再退出当前界面。[切换或保存默认界面](/reference/cli#launch)

## 后续步骤 {#next}

1. [安装](/guide/install)程序。
2. 按[原生窗口指南](/guide/start-gui)或[终端指南](/guide/start-tui)完成第一次开播。

遇到问题请参见[常见问题](/reference/troubleshooting)。
