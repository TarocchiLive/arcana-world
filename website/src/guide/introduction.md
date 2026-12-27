---
description: "Arcana World 的功能、最小版本与完整版本的区别，以及如何选择终端界面和原生窗口。"
---

# 了解 Arcana World

Arcana World 是哔哩哔哩直播辅助工具。通过手机扫码登录，连接 OBS 后可一键开播；直播期间接收弹幕、在桌面显示弹幕浮层，并语音播报弹幕和礼物。

![终端界面「直播」页](/images/arcana-world-01.webp)

## 功能 {#features}

- **开播和停播**：修改标题、选择分区、更换封面；开播时自动将推流地址写入 OBS 并开始推流，停播时同步停止。详见[直播间设置](/features/room)、[OBS 与推流](/features/obs)。
- **弹幕与观众管理**：查看弹幕、礼物和醒目留言，在电脑上直接回复，管理房管、禁言和[屏蔽词](/features/blocklist)。详见[弹幕与观众管理](/features/chat)。
- **桌面弹幕浮层**：半透明显示在屏幕上，鼠标可穿透，不影响游戏操作。详见[弹幕浮层](/features/overlay)。
- **语音播报**：朗读弹幕和礼物，支持云端语音，也可下载模型在本地合成。详见[语音播报](/features/tts)。

画面和声音的采集与推流仍由 OBS Studio 负责，Arcana World 负责直播间和弹幕管理。Arcana World 是独立开发的开源软件（GPL-3.0-only），并非 B 站官方产品。

![桌面弹幕浮层的效果](/images/arcana-world-05.webp)

## 选择版本与界面 {#interfaces}

- **最小版本**：只有终端主程序，支持登录、直播、OBS 联动、弹幕管理和 [WebSocket 弹幕广播](/features/websocket)。
- **完整版本**：在同一个主程序中提供终端界面与原生图形界面，另附桌面浮层和语音播报组件。

本指南的操作步骤以终端界面（`--tui`）为准。终端支持键盘和鼠标，详见[终端入门](/guide/terminal)。完整版本还可用 `--gui` 打开原生窗口，在「账号」扫码登录，在「直播台」编辑房间、连接 OBS，在「弹幕」收发消息和管理观众。各页顶栏均可开播和停播。两个界面共用数据目录，切换前请核对退出时的停播设置，再退出当前界面。

Arcana World 支持 Windows（x64、ARM64）、Apple 芯片的 Mac，以及 Linux（x64、ARM64）。

## 后续步骤 {#next}

1. [安装](/guide/install)程序。
2. 按[快速上手：终端界面](/guide/start-tui)完成第一次开播。

遇到问题请参见[常见问题](/reference/troubleshooting)。
