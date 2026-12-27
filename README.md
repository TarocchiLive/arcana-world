# Arcana World

<p align="center">
  <img src="assets/arcana-world.webp" alt="Arcana World 世界塔罗牌插画" width="220">
</p>

[![CI](https://github.com/TarocchiLive/arcana-world/actions/workflows/ci.yml/badge.svg)](https://github.com/TarocchiLive/arcana-world/actions/workflows/ci.yml)
[![Go](https://img.shields.io/badge/Go-1.26%2B-00ADD8?logo=go)](https://go.dev/)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE)
[![Release](https://img.shields.io/github/v/release/TarocchiLive/arcana-world?sort=semver&cacheSeconds=300)](https://github.com/TarocchiLive/arcana-world/releases/latest)
[![Docs](https://img.shields.io/badge/docs-online-6c4ee0)](https://tarocchilive.github.io/arcana-world/)
[![QQ](https://img.shields.io/badge/Join-QQ_Group-ff69b4)](https://qm.qq.com/q/TkCteIVlOo)

**中文** · [English](README.en.md)

Arcana World 是跨平台的 bilibili 直播姬 + 弹幕姬，支持 Windows、macOS 和 Linux。

**[使用文档](https://tarocchilive.github.io/arcana-world/)** · [下载](https://github.com/TarocchiLive/arcana-world/releases/latest) · [常见问题](https://tarocchilive.github.io/arcana-world/reference/troubleshooting)

<p align="center">
  <img src="assets/arcana-world-01.webp" alt="直播页" width="48%">
  <img src="assets/arcana-world-03.webp" alt="弹幕与观众管理" width="48%">
  <img src="assets/arcana-world-04.webp" alt="封面图预览" width="48%">
  <img src="assets/arcana-world-05.webp" alt="弹幕浮层" width="48%">
</p>

## 功能

- 扫码登录，连接 OBS 后一键开播
- [实时弹幕与本地历史](docs/danmaku-whitelist.md)、观众管理、[屏蔽词](docs/blocklist.md)和鼠标可穿透的[桌面浮层](cmd/arcana-world-overlay/README.md)
- 弹幕、礼物和醒目留言[语音播报](cmd/arcana-world-tts/README.md)：Edge、千问、豆包云端语音，MeloTTS、Kokoro、Piper 本地语音
- [WebSocket 弹幕广播](docs/websocket-broadcast.md)，可接入 OBS 浏览器源或自定义脚本

## 安装

从 [最新版本](https://github.com/TarocchiLive/arcana-world/releases/latest) 下载对应平台的压缩包：

- **最小版本**（文件名含 `-minimal-`）：纯 Go 终端主程序，无需辅助程序即可直播、管理弹幕和使用 WebSocket 广播。
- **完整版本**：同一主程序支持终端和原生图形界面，另附原生浮层、精美浮层和语音播报组件，Windows ARM64 也包含两种浮层。请完整解压，保留 `libexec/` 目录。

也可通过包管理器安装：

```powershell
# Windows（Scoop）
scoop bucket add tarocchilive https://github.com/TarocchiLive/scoop-bucket
scoop install tarocchilive/arcana-world
```

Debian / Ubuntu 的 APT 源、macOS 隔离标记处理、升级与卸载见[安装与升级](https://tarocchilive.github.io/arcana-world/guide/install)。

## 启动与开播

在解压目录运行 `./arcana-world`（Windows PowerShell 用 `.\arcana-world.exe`）。首次启动进入终端界面。完整版本加 `--gui` 打开原生窗口，`--tui` 则只在本次使用终端。要更改默认界面，单独运行 `--default-gui` 或 `--default-tui`，保存后下次启动生效。

1. 在「账号」用哔哩哔哩 App 扫码登录。原生窗口在「直播台」编辑房间，终端界面在「直播间」编辑。
2. 在 OBS Studio 的「工具 → WebSocket 服务器设置」启用服务器。把连接地址（默认 `ws://127.0.0.1:4455`）和服务器密码填到原生窗口的「直播台」或终端的「OBS」页，连接 OBS。
3. 在原生窗口顶栏或终端「直播」页开播、停播。直播间开启与 OBS 推流是两个步骤；联动失败时先检查两边状态，再决定是否重试。
4. 两种界面都能在「弹幕」页收发消息和管理观众。原生窗口点击观众人数打开名单。「浮层」和「语音播报」分别对应终端的「弹幕浮层」和「TTS」。

**退出前请留意**：「设置」中默认开启退出时停止 OBS 推流和关闭直播间。终端界面也会处理从别处开启的直播；原生窗口只对本窗口发起的直播执行退出停播。切换或删除当前账号会先停止旧账号的直播，不受退出设置影响。[RTMPSRT](docs/building.md#rtmpsrt-运行库) 需要额外安装 libsrt，退出应用会中断转发。

两个界面共用 `~/.arcana/world`，同一数据目录只能运行一个实例。可用 `--config-dir` 指定其他目录，`--help` 查看启动参数，`--doctor` 只读检查运行环境。

## 从源码构建

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
# 按需选择一个目标，输出到 bin/
make build           # 最小版本，Go 1.26.8+
make gui             # 支持两种界面的主程序，不构建辅助组件
make desktop         # 完整版本
make desktop-native  # 不含精美浮层，仍有原生 GUI、原生浮层和语音
```

NixOS 使用 `nix build` 构建完整版本，`nix build .#arcana-world` 构建最小版本。依赖与平台说明见[从源码构建](docs/building.md)，代码结构见[架构概览](docs/architecture.md)。

## 交流与反馈

问题与建议请提交 [Issue](https://github.com/TarocchiLive/arcana-world/issues)，或加入 QQ 群：

<img src="assets/qq_group.webp" alt="QQ群" width="33%">

## 声明

本项目是独立开发的开源工具。使用者应自行遵守适用的法律法规和平台规则。本项目仅用于学习和交流 Go 及相关框架，请勿用于其他用途。

## 许可证

采用 [GPL-3.0-only](LICENSE)。

## 致谢

- [Radekyspec/StartLive](https://github.com/Radekyspec/StartLive)
- [Bubble Tea](https://github.com/charmbracelet/bubbletea)
- [GPUI Kit](https://gpui-kit.com/docs/installation)
- [Kotonoha](https://github.com/locez/kotonoha)
- [Bubbles](https://github.com/charmbracelet/bubbles)
- [Lip Gloss](https://github.com/charmbracelet/lipgloss)
- [edge-tts](https://github.com/rany2/edge-tts)
- [Haivision SRT](https://github.com/Haivision/srt)
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)、[ONNX Runtime](https://github.com/microsoft/onnxruntime)、[MeloTTS](https://github.com/myshell-ai/MeloTTS)
- [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh)、[Piper](https://github.com/rhasspy/piper)、[LJ Speech](https://keithito.com/LJ-Speech-Dataset/)、[eSpeak NG](https://github.com/espeak-ng/espeak-ng)
