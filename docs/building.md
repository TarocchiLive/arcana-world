# 从源码构建

普通使用请按 [README](../README.md) 下载发行包。这里列出 Windows amd64/arm64、Linux amd64/arm64 和 macOS arm64（Apple 芯片）的构建方法。界面、业务层和辅助进程的关系见[架构概览](architecture.md)。

在**项目根目录**执行以下命令。Make 目标使用 Bash；Windows 可使用带 `cygpath` 的 Bash 环境。先安装 `go.mod` 指定的 Go 版本（1.26.8 或更高版本）。

## 选择构建目标

| 命令 | 产物 | 说明 |
| --- | --- | --- |
| `make build`（默认） | `bin/arcana-world`（Windows 为 `bin/arcana-world.exe`） | 最小版本：纯 Go 终端主程序，`CGO_ENABLED=0` |
| `make gui` | `bin/arcana-world`（Windows 加 `.exe`） | 只构建同时支持 `--tui` 和 `--gui` 的主程序 |
| `make overlay` | `bin/libexec/arcana-world-overlay-native` | 原生浮层 helper |
| `make overlay-qt` | Linux、Windows：`bin/libexec/arcana-world-overlay-qt`；macOS：`bin/libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-qt`；另含 Qt 运行库 | 精美浮层 helper，只能在目标系统本机构建 |
| `make tts` | `bin/libexec/arcana-world-tts` 及语音运行库 | 语音 helper |
| `make desktop` | 带原生 GUI 的主程序加上述三个 helper | 完整版本 |
| `make desktop-native` | 带原生 GUI 的主程序、原生浮层、语音 helper | 不含 Qt；会移除该输出目录中部署清单记录的 Qt 文件 |
| `make run` | 临时终端程序 | 执行 `go run ./cmd/arcana-world`，不使用 `bin/` 下的主程序或辅助程序 |
| `make check` | 无 | Go 竞态测试和 `go vet`，另检查 `ttssmoke` 标签下的语音代码；竞态检测需要 cgo |
| `make check-gui` | 无发行包 | 按 GUI 构建方式链接 Rust 库，测试带 `nativegui` 标签的 `internal/native`，不打开窗口 |
| `make check-rust` | 无发行包 | 检查工作区的 Rust 格式，运行 Clippy（所有目标，警告视为错误） |
| `make proto` | Go 和 Rust 协议源文件 | 仅修改原生协议时需要；需 `protoc`、`protoc-gen-go` 和 `protoc-gen-prost` |
| `make clean` | 无 | 见[清理](#清理) |

不带参数的 `make` 构建最小版本；不带参数的 `bash scripts/build.sh` 构建完整版本。下列变量适用于脚本中的构建目标：

| 变量 | 默认值 | 作用 |
| --- | --- | --- |
| `GOOS`、`GOARCH` | `go env` 的值 | 目标系统与架构 |
| `VERSION` | 空 | 非空时写入主程序版本号（去掉前导 `v`） |
| `OUT_DIR` | `bin` | 输出目录，相对路径以项目根目录为基准 |
| `BUILD_JOBS` | `2` | Qt 与语音原生库的编译并发数，必须是正整数 |

```sh
make desktop BUILD_JOBS=8
make build GOOS=windows GOARCH=amd64 OUT_DIR=bin/minimal
```

`gui`、`check-gui`、`overlay-qt`、`desktop`、`desktop-native` 和 `tts` 需要在与目标一致的系统和架构上构建。Windows 的 Qt 构建只支持 amd64，arm64 完整版本使用 `desktop-native`，不含精美浮层。`overlay` 在 Linux 上同样要求本机架构，并会收集运行库。

上述主程序目标默认写入同一个文件。`make build` 和 `make gui` 只替换主程序，不清理先前生成的 `libexec/`。要同时保留不同版本，或确认最小版本能独立使用，请分别指定 `OUT_DIR`。

完整参数和各平台工具链要求见 `bash scripts/build.sh --help`。该脚本还支持 `rtmpsrt`，见 [RTMPSRT 运行库](#rtmpsrt-运行库)。

## 依赖

### 最小版本

`make build` 不需要 Rust、C 编译器、Qt、Python 或 CMake。没有 Make 和 Bash 时，可直接用 Go 构建，例如在 PowerShell 中：

```powershell
$env:CGO_ENABLED = '0'
go build -o bin/arcana-world.exe ./cmd/arcana-world
```

### 原生图形界面

`make gui`、`make desktop`、`make desktop-native` 和 `make check-gui` 使用锁定依赖的 Rust Release 构建。安装 C/C++ 工具链和 rustup，使用 `rust-toolchain.toml` 指定的 Rust。脚本先构建 `arcana-ffi` 静态库，再用 cgo 将其链接进主程序。**原生窗口不依赖 Qt**，只有精美浮层需要 Qt。

- macOS：安装 Xcode 和 Metal 工具链。
- Windows：安装 Python 3、llvm-mingw（含 `llvm-ar`）、Windows SDK（含 `fxc.exe`）。`rustc --print host-tuple` 必须是 `x86_64-pc-windows-gnullvm` 或 `aarch64-pc-windows-gnullvm`，仅给 MSVC 工具链添加交叉编译目标不够。按 `scripts/ci-desktop.sh` 的方式安装对应宿主工具链并设置 `RUSTUP_TOOLCHAIN`。可用 `GUI_CC`、`GUI_CXX` 分别指定 llvm-mingw 的 `clang` 和 `clang++`，不要替换 Qt 使用的 UCRT64 GCC。
- Debian / Ubuntu：安装 `build-essential pkg-config libxcb1-dev libxkbcommon-x11-dev libfreetype-dev libfontconfig1-dev libwayland-dev`，运行时需要可用的图形桌面和显卡驱动。Linux 下 `make gui` 直接使用系统运行库，完整版本另将主程序依赖部署到 `libexec/`。

```sh
make gui
./bin/arcana-world --gui
```

`--gui` 打开原生窗口，`--tui` 进入终端界面。两个界面共用数据目录，切换前请先退出当前界面。普通构建使用仓库中的协议代码，无需额外安装 Protobuf 工具。修改 `internal/native/wire/native.proto` 后，在根目录运行 `make proto` 同步 Go 和 Rust 代码，再分别执行 `make check-gui` 和 `make check-rust`。

### 浮层

#### 原生浮层

| 平台 | 依赖 |
| --- | --- |
| macOS | Xcode Command Line Tools |
| Linux | C 编译器、Wayland、Pango/Cairo 开发库、`pkg-config`、Python 3、`patchelf`、xkeyboard-config 数据 |
| Windows | 只需 Go |

Debian/Ubuntu 安装 Linux 依赖：

```sh
sudo apt-get install build-essential libwayland-dev libpango1.0-dev libcairo2-dev pkg-config python3 patchelf xkb-data fontconfig-config
```

Windows 可直接用 Go 构建：

```powershell
go build -o bin/libexec/arcana-world-overlay-native.exe ./cmd/arcana-world-overlay
```

#### 精美浮层

精美浮层基于 Qt Widgets，需在目标系统和架构上构建。各平台都需要 CMake >= 3.24、Python >= 3.9、C++17 编译器和 Qt 开发库，Qt 可由 `scripts/setup-*-qt.sh` 准备：

| 平台 | 额外依赖 | Qt 准备 |
| --- | --- | --- |
| macOS | Xcode Command Line Tools、`brew install cmake ninja` | `source scripts/setup-macos-qt.sh`，准备 Qt 6.11.0 |
| Linux | Qt >= 6.5（Core/Gui/Widgets/WaylandClient/DBus）、LayerShellQt >= 6.3、Wayland 开发库、`patchelf` | `scripts/setup-linux-qt.sh`，准备 Qt 6.8.3 和 LayerShellQt 6.3.6 |
| Windows amd64 | MSYS2 UCRT64 的 GCC、CMake、Ninja、Python，以及 curl、tar、原生 Windows amd64 Go | 在 UCRT64 shell 中 `source scripts/setup-windows-qt.sh`，准备 Qt 6.8.3 |

- macOS 也可使用现成的 Qt >= 6.11（稳定的原生显示器 ID 需要这一版本）：`CMAKE_PREFIX_PATH` 指向安装前缀，`QTPATHS` 指向 `bin/qtpaths`。
- Linux 的 DBus 组件用于 [GNOME 精美浮层](gnome-overlay.md)。发行包以 Ubuntu 24.04 为构建基线。`setup-linux-qt.sh` 通过 sudo 和 apt 安装依赖，本地运行后需要在当前 shell 设置 Qt 路径。
- Windows 的 Qt（至少 6.7）与精美浮层的 cgo 必须使用同一套 UCRT64 编译器，不可混用 MSVC Qt。Windows arm64 只提供原生浮层。

例如，在 Ubuntu 24.04 上安装好 Go 和 Rust 后，构建完整版本：

```sh
export QT_BUILD_PREFIX="$HOME/.cache/arcana-world-qt"
bash scripts/setup-linux-qt.sh
sudo apt-get install -y libxcb1-dev libxkbcommon-x11-dev libvulkan1 xkb-data fontconfig-config
export CMAKE_PREFIX_PATH="$QT_BUILD_PREFIX" QTPATHS="$QT_BUILD_PREFIX/bin/qtpaths"
export PATH="$QT_BUILD_PREFIX/bin:$PATH" QT_LICENSE_DIR="$QT_BUILD_PREFIX/share/licenses"
make desktop
```

macOS 和 Windows 脚本会设置后续构建所需的环境变量。`QT_BUILD_PREFIX` 指定 SDK 安装目录，`BUILD_JOBS` 指定编译并发数，`--help` 列出全部选项。`scripts/native-deps.json` 列出匹配的预编译 SDK 时，脚本直接下载并校验，不在本地编译；选择方式同[语音原生库](#语音原生库)的 `NATIVE_DEPS`。SDK 安装目录和工作目录应为空或由当前脚本创建；工具链或配置变化后，脚本会清理并重建这两个目录，没有归属标记的旧目录会保留，请另选空目录。

#### 运行库部署

`make overlay-qt` 把 Qt 插件和间接依赖的动态库复制到 `libexec`，改写 macOS/Linux 的加载路径，并对修改过的 macOS 二进制重新临时签名。Windows 只部署 `qwindows.dll` 和实际依赖的 Qt、MinGW DLL，第三方许可合并在 `libexec/licenses/THIRD_PARTY_NOTICES.txt`，源码地址见同目录的 `SOURCE.txt`。

Linux 完整便携包包含原生窗口和两种浮层所需的链接库、XKB 数据和字体配置，无需设置库路径；glibc、内核、显示服务、字体和显卡驱动使用系统提供的版本。显式设置的 `XKB_CONFIG_ROOT`、`FONTCONFIG_FILE` 和 `FONTCONFIG_PATH` 会保留。浮层需要 Wayland 会话，不能用主窗口能否启动来判断浮层是否可用。

### 语音

`make tts`、`make desktop` 和 `make desktop-native` 会构建语音 helper：

- Python 3、C/C++ 编译器；
- 从源码构建语音运行库时另需 CMake >= 3.24，Linux 和 macOS 默认使用 Ninja；
- Linux 另需 ALSA 开发库、`pkg-config`、Vulkan loader、`patchelf` 和发行版软件包的许可数据（Debian/Ubuntu：`libasound2-dev pkg-config libvulkan1 patchelf`）；
- Windows 使用 MinGW-w64 编译 helper，通过 `TTS_CC`、`TTS_CXX`、`TTS_OBJDUMP` 指定。源码构建 Windows GPU 运行库还需 Visual Studio 2022 或 2026 的 C++ 工具和匹配的可再分发文件，目录取 `VCToolsRedistDir` 或 `TTS_MSVC_REDIST_DIR`；离线用 `TTS_MSVC_LICENSE_FILE` 指定许可文件。再分发须遵守 Visual Studio 许可条款。

语音 helper 的 GPU 运行库支持 macOS 14+ 的 Apple Silicon，以及 Linux、Windows 的 x64 和 ARM64。

Linux 部署脚本按 SONAME 打包 `libvulkan.so.1`；若构建环境无法自动定位，可通过 `TTS_VULKAN_LIBRARY=/path/to/libvulkan.so.1` 指定。显卡驱动由运行机器提供，不随包分发。NixOS 更新显卡驱动后，旧构建产物的 glibc 可能无法满足新 Mesa/LLVM 的要求；遇到 `GLIBC_x.y not found` 时，在当前 `nix develop` 环境重新构建语音 helper。

### RTMPSRT 运行库

只有 RTMPSRT 需要 libsrt；常规 RTMP 和 SRT 不需要。默认构建不包含 libsrt。RTMPSRT 要求应用连接本机 OBS（`localhost` 或回环 IP），推流期间不能退出应用或断开 OBS 控制连接。

主程序优先从自身旁的 `lib/` 加载。Windows 仅从 `lib/srt.dll` 加载；Linux 和 macOS 也会尝试系统库，macOS 还会查找 `/opt/homebrew/opt/srt/lib/libsrt.dylib`。如需打包，在目标系统和架构上构建主程序后，从项目根目录执行（使用与主程序相同的 `OUT_DIR`）：

```sh
SRT_LIBRARY=/path/to/libsrt.so SRT_LICENSE_DIR=/path/to/licenses bash scripts/build.sh rtmpsrt
```

- `SRT_LIBRARY`：libsrt 动态库文件（Windows 为 `srt.dll`，macOS 为 `libsrt.dylib`）。
- `SRT_LICENSE_DIR`：libsrt 及其依赖的许可目录，必须包含 `SOURCE.txt`。

`scripts/deploy-srt.py` 将库及其依赖复制到 `OUT_DIR/lib`，把许可写入 `OUT_DIR/licenses/srt`，并在 macOS 和 Linux 上改写为相对加载路径。

## 语音原生库

`make tts` 和各平台的 Qt SDK 准备脚本按 `NATIVE_DEPS` 选择来源。`auto` 仅在清单缺项或与本地脚本不匹配时改用源码构建；下载失败或校验不通过会终止构建，不会静默切换来源。

| 取值 | 行为 |
| --- | --- |
| `auto`（默认） | 预编译包存在且与本地构建脚本匹配时下载；否则从源码构建 |
| `prebuilt` | 必须使用预编译包，找不到或已过期则报错 |
| `source` | 始终从源码构建 |

预编译包列在 `scripts/native-deps.json`，该文件不存在时 `auto` 直接从源码构建。`python3 scripts/native-deps.py status` 列出清单中的包以及它们是否与本地脚本匹配。`scripts/build-tts-native.py`、`scripts/tts-native/sources.json` 或 `scripts/tts-native/arcana-webgpu.h` 改动后，对应预编译包即视为过期。

`scripts/setup-*-qt.sh` 准备 Qt SDK 时使用同一份清单和 `NATIVE_DEPS`；对应平台的 setup 脚本或 `scripts/qt-build-paths.py` 改动后，该平台的 Qt 包过期。预编译包由 `.github/workflows/native-deps.yml` 在推送 `native-deps-*` 标签时从源码构建并发布，取回附件中的 `native-deps.json` 提交为 `scripts/native-deps.json` 后生效；发版工作流要求所有包都是最新的，步骤见 [arcana-release](../.agents/skills/arcana-release/SKILL.md)。

### 下载来源与校验

- 预编译包：地址取自 `scripts/native-deps.json`，按其中记录的 SHA256 校验，缓存在 `$XDG_CACHE_HOME/arcana-native-deps`（默认 `~/.cache/arcana-native-deps`），再次构建直接复用。下载时每 25% 输出一次进度。
- 源码构建：sherpa-onnx 源码包与 WebGPU NuGet 包的地址和 SHA256 记录在 `scripts/tts-native/sources.json`，下载后逐一校验，不符即报错；CMake 拉取的依赖也要与该清单中的 SHA256 一致。

源码构建下载 sherpa-onnx 源码和 WebGPU 包时没有进度输出，网络慢时看起来像卡住，请耐心等待。网络受限时，这两处下载使用 Python 的 `urllib`，会读取 `https_proxy`、`http_proxy` 环境变量：

```sh
https_proxy=http://127.0.0.1:7890 http_proxy=http://127.0.0.1:7890 make tts
```

### 构建缓存

源码构建的工作目录是 `OUT_DIR/.tts-native-<goos>-<goarch>`（默认 `bin/.tts-native-linux-amd64` 这类路径），其中：

- `sherpa`、`webgpu`：已下载并校验过的源码包和 NuGet 包，再次构建直接复用；
- `source`、`stage`：每次构建重新生成；
- `build`：CMake 构建目录。

`make clean` 会删除整个工作目录；想保留已下载的包，请先复制 `sherpa` 和 `webgpu`。

### 环境变量

| 变量 | 作用 |
| --- | --- |
| `TTS_SHERPA_SOURCE` | 已解包的 sherpa-onnx 源码目录，跳过下载。内容会复制到私有目录再打补丁，原目录保持不变；需与 `sources.json` 锁定的版本一致，否则补丁校验失败 |
| `TTS_WEBGPU_PACKAGE` | 本地 WebGPU NuGet 包（`.nupkg`）路径，仍按 `sources.json` 校验 SHA256 |
| `TTS_NATIVE_DEPS_DIR` | 离线依赖目录。每个子目录是一个已解包的 CMake 依赖，目录名为 FetchContent 名称（`sources.json` 中的 `cmake_name`：`kaldifst`、`openfst`、`kissfft`、`eigen`、`kaldi_native_fbank`、`kaldi_decoder`、`simple-sentencepiece`、`json`、`espeak_ng`、`piper_phonemize`、`onnxruntime`）。设置后 CMake 不再联网，也不再核对 FetchContent 的 SHA256 |
| `TTS_NATIVE_CMAKE_ARGS` | 追加到原生库 CMake 配置命令的参数，按 shell 规则拆分 |
| `TTS_NATIVE_CMAKE_GENERATOR` | CMake 生成器；默认 `Ninja`，Windows 按已加载的 Visual Studio 环境选择 2022 或 2026 |
| `BUILD_JOBS` | 编译并发数，默认 2 |

`TTS_NATIVE_DEPS_DIR` 的目录布局与 `flake.nix` 中 `arcana-world-tts` 的做法相同，可作参考。

## Nix

`flake.nix` 支持 `x86_64-linux`、`aarch64-linux`、`aarch64-darwin`。

### 构建包

```sh
nix build
./result/bin/arcana-world
```

`packages` 提供：

| 包 | 内容 |
| --- | --- |
| `default`、`arcana-world-desktop` | 完整版本：带原生 GUI 的主程序、原生浮层、精美浮层和语音 helper |
| `arcana-world-desktop-native` | 带原生 GUI 的主程序、原生浮层和语音 helper，不含 Qt |
| `arcana-world` | 最小版本：只含纯 Go 终端主程序 |
| `arcana-world-gui` | 支持 `--tui` 和 `--gui` 的主程序，不含 helper |
| `arcana-world-overlay-native` | 原生浮层 helper |
| `arcana-world-overlay-qt` | 精美浮层 helper |
| `arcana-world-tts` | 语音 helper |

使用 `nix build .#<包名>` 构建指定的包。完整版本的 helper 位于 `result/bin/libexec`。macOS 上的 `arcana-world-overlay-qt` 与完整版本要求 nixpkgs 的 Qt >= 6.11，版本不足时报错，可改用 `arcana-world-desktop-native`。

`nix run` 和 `nix run .#arcana-world-desktop` 运行完整版本。用 `nix run . -- --gui` 打开原生窗口，或用 `nix run . -- --tui` 进入终端界面。`nix run .#arcana-world-gui` 则直接启动不含辅助程序的原生窗口。

本地语音模型安装在实际可执行文件旁的 `models/tts/`，不能写入只读的 Nix store。需要本地合成时，在 `nix develop` 中将程序构建到可写目录，或使用完整便携包。

### 开发环境

`nix develop` 进入 `default` 开发环境，包含 Go、Rust、CMake、Python 3、`pkg-config`、Qt 6（Linux 另含 `patchelf`、Wayland 与 LayerShellQt、xkeyboard-config、fontconfig），并设置 `CGO_ENABLED=1` 和 `NATIVE_DEPS=source`：Nix 环境不下载预编译包，Qt 使用 nixpkgs 提供的版本，语音运行库从源码构建。在其中使用 `make`：

```sh
nix develop .#arcana-world-gui -c make gui
nix develop -c make overlay-qt
nix develop -c make desktop
```

可用的开发环境：

| 名称 | 用途 |
| --- | --- |
| `default` | 完整版本构建，含原生 GUI、浮层和语音依赖 |
| `arcana-world-gui` | Go、`rust-toolchain.toml` 指定的 Rust、Clippy、rustfmt 和图形依赖，`CGO_ENABLED=1` |
| `arcana-world` | 仅 Go，`CGO_ENABLED=0`，用于终端主程序 |
| `arcana-world-overlay-native` | 原生浮层（Linux 含 Wayland、Pango、Cairo 开发库） |
| `arcana-world-tts` | 语音 helper（CMake、Ninja、Python 3，Linux 含 ALSA） |

使用 `nix develop .#<名称>` 进入指定环境。

## 清理

```sh
make clean
```

`make clean` 删除：

- `$(OUT_DIR)/arcana-world`、`arcana-world.exe`；
- `$(OUT_DIR)/libexec`，即全部 helper、Qt 与语音运行库；
- `$(OUT_DIR)/.overlay-qt-build`；
- `$(OUT_DIR)/.tts-native-*`，包括已下载的源码包。

`make clean` 不清理 Rust 的 `target/`、`$(OUT_DIR)/models/tts/`、RTMPSRT 运行库及许可。Rust 缓存可用 `cargo clean` 清理；要卸载脚本部署的 RTMPSRT 文件，用 `python3 scripts/deploy-srt.py --remove bin`（自定义输出目录时替换 `bin`）。

## 运行构建产物

```sh
./bin/arcana-world
```

Windows 为 `bin/arcana-world.exe`。主程序解析符号链接后，从实际安装目录的 `libexec/` 查找辅助程序（Windows 加 `.exe`），路径见上方构建目标表。运行库和 `.arcana-*-files.json` 清单由部署脚本维护，搬迁时整体移动。重复构建会清理不再使用的依赖，遇到无清单的旧文件应换用新的 `OUT_DIR`。

macOS 的精美浮层位于独立的 `.app` 内。使用下载的完整发行包时，按包内「看我.txt」处理下载隔离标记；只允许主程序运行，语音和浮层仍可能被系统拦截。

Linux 语音 helper 在初始化 GPU 时，通过 Vulkan Loader 的 [`VK_ADD_DRIVER_FILES`](https://github.com/KhronosGroup/Vulkan-Loader/blob/main/docs/LoaderDriverInterface.md#additional-driver-discovery) 追加存在的 `/run/opengl-driver/share/vulkan/icd.d`，使便携包也能发现 NixOS 系统驱动。标准驱动搜索和过滤规则保持不变；已有追加路径保留且优先，显式设置 `VK_DRIVER_FILES` 或 `VK_ICD_FILENAMES` 时完全沿用用户配置。设置仅作用于语音 helper，不改变主程序环境。显卡驱动仍由系统提供。

```sh
./bin/arcana-world --tui --overlay
./bin/arcana-world --gui --tts
./bin/arcana-world --doctor
```

`--overlay` 和 `--tts` 分别在本次启动启用[浮层](../cmd/arcana-world-overlay/README.md#开启浮层)和[语音](../cmd/arcana-world-tts/README.md)。`--doctor` 只读检查环境，不会实际运行辅助程序或测试设备。加上 `--overlay` 或 `--tts`，相应组件缺失才会被视为阻断问题。诊断时不要同时指定 `--gui` 或 `--tui`。

### 语音冒烟验证

`internal/tts/real_synthesis_test.go`（构建标签 `ttssmoke`）走真实链路：Edge 在线合成，或安装固定模型后由已构建的语音 helper 合成，并检查返回的音频时长与音量。测试程序须放在应用目录，与 `libexec/` 同级；模型安装在该目录的 `models/tts/`，已有的压缩包会直接校验安装。

```sh
OUT_DIR=.local/tts-smoke bash scripts/build.sh tts
go test -c -tags ttssmoke -o .local/tts-smoke/tts-smoke.test ./internal/tts
ARCANA_TTS_SMOKE=edge,melo,kokoro,piper ARCANA_TTS_SMOKE_BACKEND=cpu \
  ./.local/tts-smoke/tts-smoke.test -test.run '^TestRealSynthesis$' -test.v -test.timeout 45m
```

`ARCANA_TTS_SMOKE_BACKEND` 可选 `cpu` 或 `webgpu`。`.github/workflows/tts-smoke.yml` 在 Linux、macOS 和 Windows 验证 Edge，并在五种发行平台组合上验证本地 CPU 合成。WebGPU 需在具备相应硬件与驱动的机器上验证。

## 常见问题

### GUI 不可用或找不到辅助程序

- 提示需要完整版本：确认运行的是 `make gui`、`make desktop` 或 `make desktop-native` 生成的文件。`make run` 和 `make build` 都不包含原生窗口。
- 缺少辅助程序：`make gui` 不构建浮层或语音。使用同一个 `OUT_DIR` 构建所需组件，运行其中的主程序，不要用 `go run` 启动。
- Windows 提示需要 `gnullvm`：检查当前 shell 的 `RUSTUP_TOOLCHAIN` 和 `rustc --print host-tuple` 是否与 Go 的宿主架构匹配，确认 `PATH` 中有 llvm-mingw 和 Windows SDK 工具。
- Linux 原生窗口启动失败：确认处于可用的图形会话，显卡驱动可正常工作，并保留完整的 `libexec/`。仅需终端时可单独构建 `make build`。

### `‘-Wformat-security’ ignored without ‘-Wformat’`

在 Nix 环境构建语音原生库时，sherpa-onnx 编译 espeak-ng 带有 `-Wno-format`，与 Nix 默认的 `-Werror=format-security` 冲突。`flake.nix` 的 `default` 和 `arcana-world-tts` 开发环境已设置 `hardeningDisable = [ "format" ]`。如果 shell 是在此设置加入之前进入的，退出后重新执行 `nix develop`。

### 语音库下载很慢或像卡住

源码构建下载 sherpa-onnx 和 WebGPU 包时没有进度输出。可设置 `https_proxy`、`http_proxy` 走代理，或预先下载后通过 `TTS_SHERPA_SOURCE`、`TTS_WEBGPU_PACKAGE`、`TTS_NATIVE_DEPS_DIR` 离线构建，见[环境变量](#环境变量)。下载过的包保存在 `bin/.tts-native-<goos>-<goarch>`，重试时复用。

### `WARNING: Local Nix build: complete redistribution license notices are not installed`

Linux 上运行库全部来自 `/nix/store` 时，部署脚本无法收集发行版的许可声明，只写入一份说明 `SOURCE.txt` 并给出此警告。构建出的程序可以本地使用；需要再分发时，准备一个包含各依赖许可文件和 `SOURCE.txt` 的目录，通过 `LINUX_LICENSE_DIR` 提供后重新构建：

```sh
LINUX_LICENSE_DIR=/path/to/licenses make desktop
```

### 其他报错

| 提示 | 处理 |
| --- | --- |
| `BUILD_JOBS must be a positive integer.` | `BUILD_JOBS` 设为正整数 |
| `Elegant overlay requires a matching host architecture and C++ toolchain.` | 在目标系统和架构上构建；`desktop-native` 的 GUI 和语音也要求本机架构 |
| `Windows Qt builds require amd64; use desktop-native for other architectures.` | 改用 `make desktop-native` |
| `Existing unmanaged Qt runtime; use a clean or new OUT_DIR for desktop-native.` | 输出目录里的 Qt 文件不是这套脚本部署的，使用新的 `OUT_DIR` |
| `Existing unmanaged runtime file: ...; use a clean/new output directory` | 同上 |
| `Prebuilt ... predates the local build scripts`、`No prebuilt ... in scripts/native-deps.json` | `NATIVE_DEPS=auto` 会自动改为源码构建；`prebuilt` 模式下改用 `auto` 或 `source` |
| `NATIVE_DEPS must be auto, prebuilt, or source` | 修正 `NATIVE_DEPS` 的取值 |
| `SHA256 mismatch: ...` | 下载内容与清单不符；删除缓存文件后重试，离线提供的文件需使用清单锁定的版本 |
| `Pinned sherpa source no longer matches patch: ...` | `TTS_SHERPA_SOURCE` 与 `sources.json` 锁定的版本不一致 |
| `Linux portable runtime deployment requires <tool>` | 安装 `patchelf` 等提示的工具 |
| `Linux dependency licenses require dpkg-query or LINUX_LICENSE_DIR with SOURCE.txt` | 非 Debian 系统通过 `LINUX_LICENSE_DIR` 提供许可目录和 `SOURCE.txt` |
| `Set SRT_LIBRARY ...`、`Set SRT_LICENSE_DIR ...` | 按[RTMPSRT 运行库](#rtmpsrt-运行库)设置两个变量 |
| `Unsupported Visual Studio ...; set TTS_NATIVE_CMAKE_GENERATOR` | 在 Visual Studio 2022 或 2026 开发者环境中构建，或手动指定生成器 |
