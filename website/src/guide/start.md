---
description: "从登录、设置标题和分区、连接 OBS 到开播，完成第一次直播。"
---

# 第一次开播

完成登录、房间设置和 OBS 连接，用一个按钮开播。

开始前请确认：

- 哔哩哔哩账号已开通直播间，手机装有哔哩哔哩 App。
- 已[安装 Arcana World](/guide/install)。
- OBS Studio 为 28 或更高版本，场景、画面和声音已配置好。

## 1. 登录 {#sign-in}

:::tabs key:ui
== 图形界面
1. 打开窗口：Windows 双击 `arcana-world-gui.exe`，其他系统运行 `arcana-world --gui`。
2. 点顶栏「登录账号」，在「账号」页点「扫码登录」。
3. 用哔哩哔哩手机 App 扫描二维码，在手机上确认。
4. 核对窗口中显示的账号，点「保存并登录」。

![图形界面的账号页，点「扫码登录」添加账号](/screenshots/gui-accounts.webp)

登录后程序会自动载入直播间。

== 终端界面
1. 运行 `arcana-world --tui`，按 `5` 打开「账号」。
2. 选择「扫码添加账号」，按 `Enter`。
3. 用哔哩哔哩手机 App 扫描二维码，在手机上确认。
4. 核对显示的账号，按提示确认。

![终端界面「账号」页的登录二维码](/screenshots/tui-login.webp)

二维码显示不全时，按 `o` 以图片方式打开。
:::

## 2. 设置标题和分区 {#room}

:::tabs key:ui
== 图形界面
打开「直播台」。右侧的「开播准备」列出还没完成的步骤，照着做即可。

![直播台右侧的「开播准备」清单和 OBS 连接设置](/screenshots/gui-studio.webp)

1. 填写「标题」，点「保存」。
2. 点「分区」，搜索并选择具体分区。没有分区不能开播。

清单里「直播间」显示「未载入」时，点「载入」。

== 终端界面
按 `6` 打开「直播间」：

1. 选择「标题（编辑 / 最近使用）」，输入标题后按 `Enter`。
2. 选择「分区（最近 / 分类 / 搜索）」，选定具体分区。没有分区不能开播。
:::

公告、标签、封面和延时见[直播间设置](/features/room)。

## 3. 连接 OBS {#obs}

先在 OBS 中开启控制端口：

1. 打开「工具」→「WebSocket 服务器设置」。

   ![OBS「工具」菜单中的「WebSocket 服务器设置」](/screenshots/obs-tools-menu.webp)

2. 勾选「开启 WebSocket 服务器」，点「显示连接信息」。

   ![勾选「开启 WebSocket 服务器」，点「显示连接信息」](/screenshots/obs-websocket-settings.webp)

3. 点「服务器密码」右侧的「复制」。

   ![OBS「WebSocket 连接信息」中的服务器密码](/screenshots/obs-websocket-info.webp)

再回到 Arcana World：

:::tabs key:ui
== 图形界面
1. 在「直播台」的「OBS Studio」中粘贴「OBS 密码」，点「保存」。
2. 点顶栏「连接 OBS」，等状态变为「OBS 已连接」。

== 终端界面
1. 按 `7` 打开「OBS」，选择「OBS 密码」，粘贴后按 `Enter`。
2. 选择「连接 OBS」，等状态变为「已连接」。
:::

OBS 在同一台电脑上时，地址保持默认的 `ws://127.0.0.1:4455`。这里填的是 OBS 的服务器密码，不是 B 站密码或推流码。连不上时见[常见问题](/reference/troubleshooting#obs)。

## 4. 开播 {#go-live}

:::tabs key:ui
== 图形界面
1. 点顶栏「开始直播」。
2. 核对账号、标题和分区，点「开播」。

== 终端界面
1. 按 `1` 打开「直播」，选择「开播」。
2. 核对内容，选中「确认执行」后按 `Enter`。
:::

程序会打开直播间，把推流地址写入 OBS，并让 OBS 开始推流。

- 要求验证身份时，用手机扫码完成验证，再开播一次。
- 失败提示中带有「60045」时，见[常见问题](/reference/troubleshooting#bilibili-60045)。

## 5. 确认画面 {#check}

**用手机打开自己的直播间，确认看得到画面、听得到声音。** 显示「直播中」只表示直播间已打开。没有画面时按[排查步骤](/reference/troubleshooting#no-video)检查。

## 接下来 {#next}

- 播完如何收尾、怎样收起窗口：[停播、退出与轻量模式](/guide/live)
- 游戏时看弹幕：[弹幕浮层](/features/overlay)
- 让电脑读弹幕：[语音播报](/features/tts)
