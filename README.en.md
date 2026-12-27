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

Arcana World is a cross-platform bilibili live streaming and chat client for Windows, macOS, and Linux.

**[Documentation](https://tarocchilive.github.io/arcana-world/)** (Chinese only for now) · [Download](https://github.com/TarocchiLive/arcana-world/releases/latest) · [Troubleshooting](https://tarocchilive.github.io/arcana-world/reference/troubleshooting)

<p align="center">
  <img src="assets/arcana-world-01.webp" alt="Live page" width="48%">
  <img src="assets/arcana-world-03.webp" alt="Chat and moderation" width="48%">
  <img src="assets/arcana-world-04.webp" alt="Cover preview" width="48%">
  <img src="assets/arcana-world-05.webp" alt="Chat overlay" width="48%">
</p>

## Features

- Scan to sign in, connect OBS, and go live with one click
- [Real-time chat and local history](docs/danmaku-whitelist.md), moderation, [block words](docs/blocklist.md), and a click-through [desktop overlay](cmd/arcana-world-overlay/README.en.md)
- [Speech](cmd/arcana-world-tts/README.en.md) for chat, gifts, and Super Chats: Edge, Qwen, and Doubao cloud voices, or MeloTTS, Kokoro, and Piper local voices
- [WebSocket chat broadcast](docs/websocket-broadcast.md) for OBS browser sources or your own scripts

## Install

Download the archive for your platform from the [latest release](https://github.com/TarocchiLive/arcana-world/releases/latest):

- **Minimal** (`-minimal-` in the filename): a pure Go terminal app for streaming, chat moderation, and WebSocket broadcasts that runs without helpers.
- **Full**: one executable with both the terminal interface and a native GUI, plus speech and both overlay helpers, including on Windows ARM64. Extract the entire archive and keep `libexec/` alongside the executable.

Package managers are also available:

```powershell
# Windows (Scoop)
scoop bucket add tarocchilive https://github.com/TarocchiLive/scoop-bucket
scoop install tarocchilive/arcana-world
```

See [Install & update](https://tarocchilive.github.io/arcana-world/guide/install) for the Debian / Ubuntu APT repository, macOS quarantine removal, upgrading, and uninstalling.

## Launch and go live

Run `./arcana-world` from the extracted folder (`.\arcana-world.exe` in Windows PowerShell). The first launch opens the terminal interface. In the full version, use `--gui` or `--tui` to choose the interface for this run. Run the program with `--default-gui` or `--default-tui` instead to save a preference and exit. It takes effect on the next launch.

1. Open Accounts and scan the QR code with the Bilibili app. Edit your room in Studio (GUI) or Room (terminal).
2. In OBS Studio, enable the server under Tools → WebSocket Server Settings. Enter the address (default `ws://127.0.0.1:4455`) and server password in Studio (GUI) or OBS (terminal), then connect.
3. Start or stop streaming from the GUI's top bar or the terminal's Live page. Opening the room and starting OBS are separate steps. If OBS fails, check both before trying again.
4. Use Chat to send messages and manage viewers. In the GUI, click the viewer count to manage viewers. Configure Overlay and Speech separately in the GUI, or use Danmaku overlay and TTS in the terminal.

**Before quitting:** By default, both exit options in Settings are on: stop OBS streaming and close the live room. The terminal applies them even to streams started elsewhere. The GUI applies them only to streams started in that window. Switching or deleting the active account stops its stream regardless of these settings. [RTMPSRT](docs/building.md#rtmpsrt-运行库) needs a separate libsrt installation and stops forwarding when the app exits.

Both interfaces use `~/.arcana/world`. Only one instance can use a data directory at a time. Use `--config-dir` to choose another directory, `--help` for startup options, or `--doctor` for read-only diagnostics.

## Build from source

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
# Choose one target. Output goes to bin/.
make build           # Minimal version, Go 1.26.8+
make gui             # Both interfaces, no helpers built
make desktop         # Full version
make desktop-native  # Native GUI, native overlay, and speech; no Elegant overlay
```

On NixOS, use `nix build` for the full version or `nix build .#arcana-world` for the minimal version. See [Building from source](docs/building.md) and the [architecture overview](docs/architecture.md) for dependencies and project structure (in Chinese).

## Feedback

Report problems or suggestions through [Issues](https://github.com/TarocchiLive/arcana-world/issues).

## Statement

This project is an independently developed open-source tool. Follow applicable laws, regulations, and platform rules. Use it only to learn about and exchange knowledge on Go and related frameworks.

## License

Licensed under [GPL-3.0-only](LICENSE).

## Acknowledgments

- [Radekyspec/StartLive](https://github.com/Radekyspec/StartLive)
- [Bubble Tea](https://github.com/charmbracelet/bubbletea)
- [GPUI Kit](https://gpui-kit.com/docs/installation)
- [Kotonoha](https://github.com/locez/kotonoha)
- [Bubbles](https://github.com/charmbracelet/bubbles)
- [Lip Gloss](https://github.com/charmbracelet/lipgloss)
- [edge-tts](https://github.com/rany2/edge-tts)
- [Haivision SRT](https://github.com/Haivision/srt)
- [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), [ONNX Runtime](https://github.com/microsoft/onnxruntime), and [MeloTTS](https://github.com/myshell-ai/MeloTTS)
- [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh), [Piper](https://github.com/rhasspy/piper), [LJ Speech](https://keithito.com/LJ-Speech-Dataset/), and [eSpeak NG](https://github.com/espeak-ng/espeak-ng)
