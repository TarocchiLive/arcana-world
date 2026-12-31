---
description: "数据保存在哪里，如何恢复默认设置、清除数据、备份和迁移到新电脑。"
---

# 数据与重置

找到数据的位置，恢复默认设置、清除数据，或迁移到新电脑。

## 数据位置 {#location}

| 系统 | 位置 |
| --- | --- |
| Windows | `C:\Users\用户名\.arcana\world` |
| macOS | `/Users/用户名/.arcana/world` |
| Linux | `/home/用户名/.arcana/world` |

macOS 访达默认隐藏这个文件夹，按 `Cmd+Shift+.` 显示。想换位置，启动时加上 `--config-dir 目录`。

| 内容 | 文件 |
| --- | --- |
| 设置、账号列表和屏蔽词 | `config.json` |
| [浮层和语音的文字模板](/features/templates) | `templates/` |
| 最近 7 天的弹幕 | `danmaku/history.db` |
| 日志 | `logs/arcana-world.log` |

本地语音模型不在这里，而在程序旁的 `models/tts/`。

## 登录信息和密码 {#credentials}

B 站登录信息、OBS 密码、广播令牌和 API Key 保存在系统密码库中：Windows 凭据管理器、macOS 钥匙串或 Linux Secret Service。

Linux 上没有 Secret Service 时，会改为保存到数据目录的 `credentials/secrets.json`，程序会提示。

::: warning 这个文件是明文
不要把 `credentials/secrets.json` 发给别人，也不要上传。
:::

::: details 更改保存方式
启动时加上 `--credential-backend`：

- `auto`（默认）：优先使用系统密码库，没有时改用文件。
- `system`：只用系统密码库，不可用时报错。
- `file`：保存到 `credentials/secrets.json`。
- `memory`：只保存在内存中，退出后需要重新登录。

更改后，已有的登录信息不会迁移，需要重新扫码并填写密码。
:::

## 恢复默认设置或清除数据 {#reset}

图形界面在「设置 → 维护」中选择「重置设置…」或「清除数据…」。终端界面按 `8`，选择「恢复默认设置」或「清除应用数据」。两个界面共用数据，操作对两边都生效。

| | 恢复默认设置 | 清除应用数据 |
| --- | --- | --- |
| 登录信息、OBS 连接、API Key、广播令牌和屏蔽词 | 保留 | 删除 |
| 默认界面、弹幕接收开关 | 保留 | 删除 |
| 代理、推流协议、退出行为、广播、浮层和语音设置 | 恢复默认 | 删除 |
| 弹幕历史、日志和模板 | 保留 | 删除 |
| 本地语音模型 | 保留 | 保留 |
| 完成后 | 继续使用 | 程序退出，下次需重新登录 |

清除数据前需要输入 `arcanaworldclear` 确认。改过模板想保留时，先复制 `templates` 文件夹。

## 备份和迁移 {#backup}

1. 完全退出程序。
2. 复制整个数据目录，放到新电脑的相同位置。
3. 使用本地语音时，把程序旁的 `models/tts/` 一并复制到新电脑的程序目录。
4. 在新电脑上重新扫码登录，填写 OBS 密码、广播令牌和 API Key。系统密码库中的内容不会随文件夹迁移。
