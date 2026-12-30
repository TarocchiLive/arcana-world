# 从源码构建

支持 Windows 和 Linux 的 x64、ARM64，以及 Apple 芯片的 macOS。只想运行应用可直接[下载安装](https://tarocchilive.github.io/arcana-world/guide/install)。

## 构建与运行

在目标系统上安装下方依赖，使用 Bash 运行：

```sh
git clone https://github.com/TarocchiLive/arcana-world.git
cd arcana-world
make
./bin/arcana-world --gui
```

Windows 用 `./bin/arcana-world.exe`。`--gui` 打开图形界面，`--tui` 打开终端界面。移动程序时保留同级的 `libexec/`；主程序从实际安装目录查找窗口、浮层和语音程序。

`make`、`make all` 和 `bash scripts/build.sh` 等价。默认输出到 `bin/`，首次构建会下载依赖并编译语音运行库。可调整输出目录、版本号和编译并发数：

```sh
make all OUT_DIR=bin/dev VERSION=v0.4.8 BUILD_JOBS=4 CARGO_BUILD_JOBS=4
```

`OUT_DIR` 相对项目根目录。`VERSION` 覆盖主程序版本号，自动去除前导 `v`。`BUILD_JOBS` 控制语音原生库编译（默认 2），`CARGO_BUILD_JOBS` 控制 Rust 编译。

## 依赖

安装 Go 1.26.8+、rustup、Python 3.9+、C/C++ 工具链和 CMake 3.24+。Rust 版本由 `rust-toolchain.toml` 指定。macOS 和 Linux 默认使用 Ninja。

### macOS

安装 Xcode 和 Metal 工具链，再运行 `brew install cmake ninja`。语音 GPU 加速需要 macOS 14 或更高版本。

### Windows

- 使用带 `cygpath` 的 Bash，安装 Windows SDK（含 `fxc.exe`）、llvm-mingw 和 Visual Studio 2022 或 2026 的 C++ 工具。VS 2026 需要 CMake 4.2+。在目标架构的 VS 开发者环境中构建。
- 选择与机器架构匹配的 Rust 宿主工具链。`rustc --print host-tuple` 应为 `x86_64-pc-windows-gnullvm` 或 `aarch64-pc-windows-gnullvm`。安装示例见 [CI 工具链](../.github/actions/setup-desktop/action.yml)。
- 用 `GUI_CC`、`GUI_CXX` 和 `TTS_CC`、`TTS_CXX`、`TTS_OBJDUMP` 指定 llvm-mingw 工具。语音原生库使用 MSVC，从 `VCToolsRedistDir` 或 `TTS_MSVC_REDIST_DIR` 读取对应的 `x64/` 或 `arm64/` 运行库。再分发须遵守 Visual Studio 许可，离线可用 `TTS_MSVC_LICENSE_FILE` 指定许可文件。

### Linux

Debian / Ubuntu 可安装以下依赖，发行包以 Ubuntu 24.04 为基线：

```sh
sudo apt-get install build-essential cmake ninja-build python3 pkg-config patchelf \
  libasound2-dev libwayland-dev libpango1.0-dev libcairo2-dev libfreetype-dev \
  libfontconfig1-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1 libxcursor1 \
  libegl1 libgl1 libwayland-egl1 xkb-data fontconfig-config
```

`make all` 打包图形运行库、字体配置和键盘数据。glibc、字体、桌面会话及显卡驱动由系统提供。可用 `TTS_VULKAN_LIBRARY` 指定 `libvulkan.so.1` 路径。

Linux 桌面入口和图标生成在 `bin/share/`。把主程序加入 `PATH`，再将 `share/applications` 和 `share/icons` 安装到 `~/.local/share/`，即可从桌面启动图形界面。

打包时默认从 Debian 软件包收集许可。其他发行版可用 `LINUX_LICENSE_DIR` 提供许可和 `SOURCE.txt`。仅使用 Nix store 依赖时，脚本会提示本机构建缺少再分发许可；再分发前请补齐。

## 开发命令

| 命令 | 用途 |
| --- | --- |
| `make gui` | 重建主程序、托盘和窗口 |
| `make overlay` | 重建原生浮层 |
| `bash scripts/build.sh overlay-gpui` | 重建精美浮层 |
| `make tts` | 重建语音程序及运行库 |
| `make check` | Go 竞态测试和静态检查 |
| `bash scripts/build.sh check-gui` | 链接托盘库，检查主程序和桌面会话 |
| `make check-rust` | 检查 Rust 格式并运行 Clippy |
| `make proto` | 修改 `protocol/*.proto` 后重新生成 Go 和 Rust 协议代码，需 `protoc`、`protoc-gen-go` 和 `protoc-gen-prost` |
| `make clean` | 清理当前输出目录下的主程序、`libexec/`、桌面入口和语音编译缓存，保留模型和 Cargo 缓存 |

各组件可在同一 `OUT_DIR` 里分别重建。若提示已有未受管理的运行库，请换用新目录。清理 Rust 缓存用 `cargo clean`。进程和协议见[架构概览](architecture.md)。

### 原生图形界面

Go 主程序静态链接 Rust 托盘库；窗口是独立进程。`make gui` 在 Linux 默认使用系统运行库。`GPUI_SYSTEM_RUNTIME=0` 强制打包便携运行库，`1` 使用系统库。仅在可信的自动化环境中用 `GPUI_DRIVER_BUILD=1` 开启发行模式驱动。

### 浮层

原生浮层使用 AppKit、Win32 或 Wayland layer-shell。Windows 只需 Go 即可单独构建原生浮层。

#### 精美浮层

精美浮层与窗口共用 Rust/GPUI 工具链，Linux 还支持 X11 和安装[配套扩展](gnome-overlay.md)的 GNOME Wayland。用法与平台限制见[浮层说明](../cmd/arcana-world-overlay/README.md)。

### 语音

`make tts` 和 `make all` 共用 `OUT_DIR/.tts-native-<goos>-<goarch>` 缓存。构建脚本、[依赖清单](../scripts/tts-native/sources.json)或 WebGPU 头文件变化时重新编译。升级工具链后如需强制重建，删除该目录。下载文件按清单校验 SHA256；网络受限时可设置 `https_proxy` 和 `http_proxy`。

### 环境变量

| 变量 | 作用 |
| --- | --- |
| `TTS_SHERPA_SOURCE` | 使用已解包的指定版本 sherpa-onnx 源码，在副本上应用补丁 |
| `TTS_WEBGPU_PACKAGE` | 指定符合清单校验值的 WebGPU `.nupkg` 文件 |
| `TTS_NATIVE_DEPS_DIR` | 使用已解包的离线 CMake 依赖，子目录名取清单中的 `cmake_name`，示例见 [Nix 配置](../nix/tts.nix) |
| `TTS_NATIVE_CMAKE_ARGS` | 追加 CMake 配置参数 |
| `TTS_NATIVE_CMAKE_GENERATOR` | 指定 CMake 生成器 |

使用外部源码、离线依赖、WebGPU 包、MSVC 再分发文件、自定义 CMake 参数或 `CMAKE_TOOLCHAIN_FILE` 时会重新构建。离线依赖目录由提供者校验。

### 语音冒烟验证

在 `make tts` 后运行以下命令，实际合成并检查音频。首次使用本地模型会下载模型文件。

```sh
smoke="bin/tts-smoke.test$(go env GOEXE)"
go test -c -tags ttssmoke -o "$smoke" ./internal/tts
ARCANA_TTS_SMOKE=edge,melo,kokoro,piper ARCANA_TTS_SMOKE_BACKEND=cpu \
  "./$smoke" -test.run '^TestRealSynthesis$' -test.v -test.timeout 45m
```

`ARCANA_TTS_SMOKE` 可只选需要的服务。支持 GPU 的机器可将 `cpu` 换为 `webgpu`。模型安装和音频问题见[语音说明](../cmd/arcana-world-tts/README.md)。

## RTMPSRT 运行库

只有 RTMPSRT 转发需要额外安装 libsrt 1.5。主程序优先从同级 `lib/` 加载。Windows 使用 `lib/srt.dll`，Linux 和 macOS 也查找系统库，macOS 还会查找 Homebrew 路径。

如需随应用打包，在目标机器上指定动态库和含 `SOURCE.txt` 的许可目录，使用与主程序相同的 `OUT_DIR`：

```sh
SRT_LIBRARY=/path/to/libsrt.so SRT_LICENSE_DIR=/path/to/licenses bash scripts/build.sh rtmpsrt
```

运行库和许可分别安装到 `lib/` 与 `licenses/srt/`。卸载用 `python3 scripts/deploy-srt.py --remove bin`，自定义输出目录时替换 `bin`。

## Nix

支持 `x86_64-linux`、`aarch64-linux` 和 `aarch64-darwin`。

### 在其他 flake 中安装

在 `inputs` 中添加 `arcana-world.url = "github:TarocchiLive/arcana-world";`。在 `outputs` 中接收 `arcana-world`，可直接将 `arcana-world.packages.${system}.default` 放入软件包列表，也可以通过 overlay 安装。以 NixOS 为例：

```nix
outputs = { nixpkgs, arcana-world, ... }: {
  nixosConfigurations.myhost = nixpkgs.lib.nixosSystem {
    modules = [
      ./configuration.nix
      ({ pkgs, ... }: {
        nixpkgs.overlays = [ arcana-world.overlays.default ];
        environment.systemPackages = [ pkgs.arcana-world ];
      })
    ];
  };
};
```

Home Manager 可将 `arcana-world.packages.${pkgs.stdenv.hostPlatform.system}.default` 加入 `home.packages`。安装后运行 `arcana-world` 或 `arcana-world --gui`。

### 开发环境

在仓库根目录运行 `nix develop` 进入开发环境，包含 Go、Rust、原生构建依赖和 `make proto` 所需工具。也可在其他 flake 的 `outputs` 中复用 `devShells.${system}.default = arcana-world.devShells.${system}.default;`。

```sh
nix build                       # 产物位于 result/bin/
nix run . -- --gui              # 启动图形界面
nix develop -c make             # 在可写的 bin/ 中构建
```

`nix build` 和 `nix build .#arcana-world` 生成同一个应用。Nix store 只读，需要安装本地语音模型时使用 `nix develop -c make`。

单独构建组件用 `nix build .#<名称>`：`arcana-world-gui`、`arcana-world-overlay-native`、`arcana-world-overlay-gpui`、`arcana-world-tts`。用 `nix develop .#arcana-world-gui` 开发窗口和精美浮层，`nix develop .#arcana-world-overlay-native` 开发原生浮层，`nix develop .#arcana-world-tts` 开发语音程序。
