# Arcana World

<p align="center">
  <img src="assets/arcana-world.webp" alt="Arcana World — The World tarot card" width="220">
</p>

[![CI](https://github.com/TarocchiLive/arcana-world/actions/workflows/ci.yml/badge.svg)](https://github.com/TarocchiLive/arcana-world/actions/workflows/ci.yml)
[![Go](https://img.shields.io/badge/Go-1.26%2B-00ADD8?logo=go)](https://go.dev/)
[![License](https://img.shields.io/badge/license-GPL--3.0--only-blue)](LICENSE)
[![Release](https://img.shields.io/github/v/release/TarocchiLive/arcana-world?sort=semver&cacheSeconds=300)](https://github.com/TarocchiLive/arcana-world/releases/latest)
[![Docs](https://img.shields.io/badge/docs-online-6c4ee0)](https://tarocchilive.github.io/arcana-world/)

[中文](README.md) · **English**

Arcana World is a high-performance Bilibili streaming and chat client built with Go and Rust. It runs on Windows, macOS, and Linux and offers both a desktop GUI and a terminal interface (TUI).

**[Documentation](https://tarocchilive.github.io/arcana-world/)** (Chinese only for now) · [Download](https://github.com/TarocchiLive/arcana-world/releases/latest) · [Troubleshooting](https://tarocchilive.github.io/arcana-world/reference/troubleshooting)

<p align="center">
  <img src="assets/arcana-world-01.webp" alt="Live page" width="48%">
  <img src="assets/arcana-world-03.webp" alt="Chat and moderation" width="48%">
  <img src="assets/arcana-world-04.webp" alt="Cover preview" width="48%">
  <img src="assets/arcana-world-05.webp" alt="Chat overlay" width="48%">
</p>

## Features

- Scan a QR code to sign in, edit your room, and go live with OBS
- Send and receive chat, browse [history](docs/danmaku-whitelist.md), moderate viewers, and [filter messages](docs/blocklist.md)
- Display a click-through [desktop overlay](cmd/arcana-world-overlay/README.en.md) and read messages aloud with [cloud or local voices](crates/tts/README.en.md)
- [Broadcast chat over WebSocket](docs/websocket-broadcast.md) to OBS browser sources or custom scripts
- Use just 20–30 MB of RAM in the TUI or the GUI’s Lite Mode. Opening the main window adds only 60 MB.

## Install and run

Download the archive for your platform from the [latest release](https://github.com/TarocchiLive/arcana-world/releases/latest). Extract the whole archive, then double-click `arcana-world-gui.exe` on Windows to open the graphical interface, or run `./arcana-world --gui` in a terminal on Linux and macOS. Without `--gui`, the first launch opens the terminal interface.

[Install and update](https://tarocchilive.github.io/arcana-world/guide/install) · [First stream](https://tarocchilive.github.io/arcana-world/guide/start) · [Command-line options](https://tarocchilive.github.io/arcana-world/reference/cli)

## Build from source

Install the [build dependencies](docs/building.md) and run `make` in the project root. Output goes to `bin/`. With Nix, run `nix build`.

## Feedback

Report problems or suggestions through [Issues](https://github.com/TarocchiLive/arcana-world/issues).

## License

Licensed under [GPL-3.0-only](LICENSE). This project is intended for learning and discussion. Follow applicable laws and platform rules.

## Acknowledgments

- [Radekyspec/StartLive](https://github.com/Radekyspec/StartLive)
- [Bubble Tea](https://github.com/charmbracelet/bubbletea)
- [GPUI Kit](https://gpui-kit.com/docs/installation)
- [Kotonoha](https://github.com/locez/kotonoha)
- [Bubbles](https://github.com/charmbracelet/bubbles)
- [Lip Gloss](https://github.com/charmbracelet/lipgloss)
- [edge-tts](https://github.com/rany2/edge-tts)
- [Haivision SRT](https://github.com/Haivision/srt)
- [Burn](https://github.com/tracel-ai/burn) and [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), [ONNX Runtime](https://github.com/microsoft/onnxruntime), and [MeloTTS](https://github.com/myshell-ai/MeloTTS)
- [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh), [Piper](https://github.com/rhasspy/piper), [LJ Speech](https://keithito.com/LJ-Speech-Dataset/), and [eSpeak NG](https://github.com/espeak-ng/espeak-ng)
