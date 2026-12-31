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

Arcana World 是基于 Golang 和 Rust 的高性能跨平台 bilibili 直播姬 + 弹幕姬，支持 Windows、macOS 和 Linux，提供桌面图形和终端两种界面。

**[使用文档](https://tarocchilive.github.io/arcana-world/)** · [下载](https://github.com/TarocchiLive/arcana-world/releases/latest) · [常见问题](https://tarocchilive.github.io/arcana-world/reference/troubleshooting)

<p align="center">
  <img src="assets/arcana-world-01.webp" alt="直播页" width="48%">
  <img src="assets/arcana-world-03.webp" alt="弹幕与观众管理" width="48%">
  <img src="assets/arcana-world-04.webp" alt="封面图预览" width="48%">
  <img src="assets/arcana-world-05.webp" alt="弹幕浮层" width="48%">
</p>

## 功能

- 扫码登录，编辑直播间，连接 OBS 一键开播
- 收发弹幕、查看[历史记录](docs/danmaku-whitelist.md)、管理观众和[屏蔽词](docs/blocklist.md)
- 鼠标可穿透的[桌面浮层](cmd/arcana-world-overlay/README.md)，支持云端和本地[语音播报](crates/tts/README.md)
- [WebSocket 弹幕广播](docs/websocket-broadcast.md)，可接入 OBS 浏览器源或自定义脚本
- 在 TUI 模式或 GUI 轻量模式下，常驻内存仅 20-30MB ，GUI 有头模式下，内存占用仅增长 60MB。

## 安装与启动

从[最新版本](https://github.com/TarocchiLive/arcana-world/releases/latest)下载对应平台的压缩包，完整解压后启动：Windows 双击 `arcana-world-gui.exe` 打开图形界面；Linux 和 macOS 在终端运行 `./arcana-world --gui`。不加 `--gui` 时，首次启动进入终端界面。

[安装与升级](https://tarocchilive.github.io/arcana-world/guide/install) · [首次开播](https://tarocchilive.github.io/arcana-world/guide/start) · [命令行参数](https://tarocchilive.github.io/arcana-world/reference/cli)

## 从源码构建

安装[构建依赖](docs/building.md)后，在项目根目录运行 `make`，产物位于 `bin/`。使用 Nix 时运行 `nix build`。

## 交流与反馈

问题与建议请提交 [Issue](https://github.com/TarocchiLive/arcana-world/issues)，或加入 QQ 群：

<img src="assets/qq_group.webp" alt="QQ群" width="33%">

## 许可证

本项目采用 [GPL-3.0-only](LICENSE)，用于学习交流。使用时请遵守相关法律法规和平台规则。

## 致谢

- [Radekyspec/StartLive](https://github.com/Radekyspec/StartLive)
- [Bubble Tea](https://github.com/charmbracelet/bubbletea)
- [GPUI Kit](https://gpui-kit.com/docs/installation)
- [Kotonoha](https://github.com/locez/kotonoha)
- [Bubbles](https://github.com/charmbracelet/bubbles)
- [Lip Gloss](https://github.com/charmbracelet/lipgloss)
- [edge-tts](https://github.com/rany2/edge-tts)
- [Haivision SRT](https://github.com/Haivision/srt)
- [Burn](https://github.com/tracel-ai/burn)、[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx)、[ONNX Runtime](https://github.com/microsoft/onnxruntime)、[MeloTTS](https://github.com/myshell-ai/MeloTTS)
- [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh)、[Piper](https://github.com/rhasspy/piper)、[LJ Speech](https://keithito.com/LJ-Speech-Dataset/)、[eSpeak NG](https://github.com/espeak-ng/espeak-ng)
