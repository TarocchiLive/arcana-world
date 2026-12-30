---
description: "参与 Arcana World 开发：本地构建、提交规范、翻译与反馈渠道。"
---

# 参与开发

## 本地构建 {#make}

按[从源码构建](https://github.com/TarocchiLive/arcana-world/blob/main/docs/building.md)安装对应平台的工具和依赖，然后运行：

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
make
./bin/arcana-world
```

使用 Nix 时运行 `nix build` 或 `nix build .#arcana-world`，再运行 `./result/bin/arcana-world --gui` 或 `./result/bin/arcana-world --tui`。需要在安装目录写入本地语音模型时，改用 `nix develop -c make` 构建到 `bin/`。

在项目根目录可单独运行以下开发命令：

| 命令 | 作用 |
| --- | --- |
| `make` 或 `make all` | 构建主程序、托盘、原生窗口、两种浮层和语音组件 |
| `make gui` | 重建主程序、托盘和原生窗口，用 `./bin/arcana-world --gui` 启动 |
| `make overlay` | 单独构建原生浮层 |
| `make tts` | 单独构建 Rust 语音程序 |
| `bash scripts/build.sh overlay-gpui` | 单独构建精美浮层 |
| `bash scripts/build.sh check-gui` | 链接托盘库，检查主程序和桌面会话 |
| `make check` | Go 测试和静态检查 |
| `make check-rust` | Rust 格式检查和 Clippy |
| `make proto` | 修改 `protocol/*.proto` 后，用 `protoc`、`protoc-gen-go` 和 `protoc-gen-prost` 重新生成 Go 和 Rust 协议代码 |
| `make clean` | 清理构建产物，保留模型和 Cargo 缓存 |

代码组织见[架构概览](https://github.com/TarocchiLive/arcana-world/blob/main/docs/architecture.md)。

## 提交规范 {#commits}

提交信息使用英文，格式为 `type(scope): subject`，例如：

```text
fix(overlay): let taller panels show more chat messages
```

`type` 取值为 `feat`、`fix`、`docs`、`refactor`、`perf`、`style`、`test`、`build`、`ci`、`chore`、`revert`、`release`、`merge` 之一。代码注释使用中文。其他约定见仓库根目录的 [AGENTS.md](https://github.com/TarocchiLive/arcana-world/blob/main/AGENTS.md)。

## 翻译 {#translations}

终端界面和命令行文字位于 [`internal/i18n/locales`](https://github.com/TarocchiLive/arcana-world/tree/main/internal/i18n/locales)，按 `zh-CN` 和 `en` 分别存放。修改文字时须同时更新中英文。

## 反馈与交流 {#feedback}

- 问题与建议：提交到 [GitHub Issues](https://github.com/TarocchiLive/arcana-world/issues)，需附带的信息见[常见问题](/reference/troubleshooting#report)。
- 代码修改：直接提交 Pull Request。
- 交流讨论：扫码或[点击此处](https://qm.qq.com/q/TkCteIVlOo)加入 QQ 群。

![Arcana World QQ 交流群二维码](/images/qq_group.webp)

## 许可证与致谢 {#license}

Arcana World 采用 [GPL-3.0-only](https://github.com/TarocchiLive/arcana-world/blob/main/LICENSE) 许可证。

感谢以下项目：

- [Radekyspec/StartLive](https://github.com/Radekyspec/StartLive)
- [Bubble Tea](https://github.com/charmbracelet/bubbletea)
- [GPUI Kit](https://gpui-kit.com/docs/installation)
- [Kotonoha](https://github.com/locez/kotonoha)
- [Bubbles](https://github.com/charmbracelet/bubbles)
- [Lip Gloss](https://github.com/charmbracelet/lipgloss)
- [edge-tts](https://github.com/rany2/edge-tts)
- [Haivision SRT](https://github.com/Haivision/srt)
- [Burn](https://github.com/tracel-ai/burn)、[MeloTTS](https://github.com/myshell-ai/MeloTTS)
- [Kokoro](https://huggingface.co/hexgrad/Kokoro-82M-v1.1-zh)、[Piper](https://github.com/rhasspy/piper)、[LJ Speech](https://keithito.com/LJ-Speech-Dataset/)、[eSpeak NG](https://github.com/espeak-ng/espeak-ng)
