#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: bash scripts/build.sh [build|gui|gui-window|tray|check-gui|overlay|overlay-gpui|tts|rtmpsrt|desktop|desktop-native]

build           Minimal version: standalone pure Go TUI (CGO_ENABLED=0).
gui             Build the Go host with --tui and --gui, the tray, and the Rust GUI window.
gui-window      Build and deploy only the Rust GUI window.
tray            Build only the Rust tray static library in the Cargo release directory.
check-gui       Test the Go desktop package with the same tray linkage as gui.
desktop         Full version (default): TUI, GUI, speech helper and both overlay backends.
desktop-native  Desktop version without the Elegant overlay; remove its previously installed files.
overlay         Build the native overlay helper.
overlay-gpui    Build and deploy the GPUI Elegant overlay helper (native host only).
tts             Build the speech helper and its runtime libraries (playback and local models on GPU or CPU).
rtmpsrt         Deploy optional libsrt and its dependencies beside an existing TUI.

Environment: GOOS, GOARCH, VERSION, OUT_DIR (default: bin), BUILD_JOBS (default: 2).
Relative OUT_DIR paths are resolved from the project root.
Desktop components require native Go, C/C++ and Rust (rust-toolchain.toml) toolchains.
GPUI deployment requires Python 3. Set GPUI_DRIVER_BUILD=1 only for trusted GUI automation builds.
Linux GPUI builds need pkg-config, FreeType, fontconfig, Wayland, XCB and xkbcommon-x11 development files.
Windows GPUI builds need Python 3, the Windows SDK (fxc.exe), llvm-mingw (GUI_CC, GUI_CXX)
and a matching Rust *-pc-windows-gnullvm toolchain.
On Linux, gui and gui-window use system libraries; desktop and overlay-gpui bundle the Vulkan, EGL, GL,
Wayland and Xcursor loaders. GPUI_SYSTEM_RUNTIME=0 forces portable libraries, 1 skips them.
Portable Linux builds also require patchelf, pkg-config, and xkeyboard-config data.
LINUX_LICENSE_DIR optionally supplies redistribution licenses and SOURCE.txt for non-Debian builds.
RTMPSRT packaging requires SRT_LIBRARY and SRT_LICENSE_DIR (including SOURCE.txt).
The normal TUI build does not require or bundle libsrt.
Speech helper builds run on the target system and CPU.
Speech GPU runtimes come from verified prebuilt packs listed in
scripts/native-deps.json when they match the local build scripts. NATIVE_DEPS=auto (default)
builds missing or outdated packs from source, prebuilt requires the packs, and source always builds.
Source builds of the speech runtime require Python 3, CMake >= 3.24, Ninja, and a C/C++ compiler.
Windows builds use a MinGW-w64 compiler for the helper: set TTS_CC, TTS_CXX, and TTS_OBJDUMP
(CI uses llvm-mingw). Source builds of the Windows GPU runtime also need Visual Studio 2022 or 2026 C++ tools
for the target CPU; its runtime DLLs come from VCToolsRedistDir (override: TTS_MSVC_REDIST_DIR),
which must contain x64/ or arm64/Microsoft.VC*.CRT. Redistributing them requires a licensed
Visual Studio installation. TTS_MSVC_LICENSE_FILE supplies the Visual C++ runtime license offline;
otherwise it is downloaded from Microsoft.
GPU support: macOS 14+ on Apple Silicon, and Linux and Windows on x64 or ARM64.
Intel macOS and 32-bit Windows are not supported.
Linux also requires the Vulkan loader, patchelf and the distribution's package license data.
TTS_VULKAN_LIBRARY optionally supplies the full path to libvulkan.so.1 for Linux packaging.
Linux packages bundle non-glibc dependencies with relative runtime paths; LD_LIBRARY_PATH is not required to run them.
TTS_SHERPA_SOURCE supplies unpacked sherpa-onnx sources, and TTS_WEBGPU_PACKAGE supplies the WebGPU NuGet package.
TTS_NATIVE_DEPS_DIR supplies unpacked CMake dependencies for offline builds.
TTS_NATIVE_CMAKE_ARGS passes extra options to the native CMake build.
EOF
}

target="${1:-desktop}"
if (( $# > 1 )); then
  usage >&2
  exit 2
fi
case "$target" in
  -h|--help) usage; exit 0 ;;
  build|gui|gui-window|tray|check-gui|overlay|overlay-gpui|tts|rtmpsrt|desktop|desktop-native) ;;
  *) usage >&2; exit 2 ;;
esac
if [[ -n "${BUILD_JOBS:-}" && ! "$BUILD_JOBS" =~ ^[1-9][0-9]*$ ]]; then
  echo 'BUILD_JOBS must be a positive integer.' >&2
  exit 2
fi

# 源码定位不依赖调用目录；相对输出路径保持以项目根目录为基准。
project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
cd "$project_dir"
# 部署脚本互相导入，禁止在源码目录写入字节码缓存。
export PYTHONDONTWRITEBYTECODE=1
out_dir="${OUT_DIR:-bin}"
version="${VERSION:-}"
export GOOS="${GOOS:-$(go env GOOS)}"
export GOARCH="${GOARCH:-$(go env GOARCH)}"
case "$GOOS/$GOARCH" in
  windows/386|darwin/amd64)
    echo "Unsupported target: $GOOS/$GOARCH." >&2
    exit 2
    ;;
esac
suffix=
overlay_cgo=1
overlay_tags=
case "$GOOS" in
  windows) suffix=.exe; overlay_cgo=0 ;;
  linux) overlay_tags=wayland ;;
esac
ldflags='-s -w -buildid='
tui_ldflags="$ldflags"
if [[ -n "$version" ]]; then
  tui_ldflags+=" -X main.version=${version#v}"
fi

build_go() {
  local command="$1" output="$2" cgo="$3" tags="$4" flags="$5"
  mkdir -p "$(dirname "$output")"
  CGO_ENABLED="$cgo" go build -tags "$tags" -trimpath -buildvcs=false \
    -ldflags="$flags" -o "$output" "./cmd/$command"
}

# Linux 原生后端独立收集运行库，不能借用其他组件部署的副本。
build_native_linux() (
  local stage_dir install_dir
  if [[ "$GOOS" != "$(go env GOHOSTOS)" || "$GOARCH" != "$(go env GOHOSTARCH)" ]]; then
    echo 'Linux portable overlay requires a matching Linux host and architecture.' >&2
    exit 2
  fi
  mkdir -p "$out_dir"
  install_dir="$(cd "$out_dir" && pwd -P)/libexec"
  stage_dir="$(mktemp -d "$out_dir/.overlay-native-stage.XXXXXX")"
  trap 'rm -rf -- "$stage_dir"' EXIT
  build_go arcana-world-overlay "$stage_dir/arcana-world-overlay" 1 "$overlay_tags" "$ldflags"
  python3 scripts/deploy_linux.py "$stage_dir" "$install_dir"
)

# 所有受支持目标均使用固定版本的 WebGPU 原生运行库。
build_tts() (
  if [[ "$GOOS" != "$(go env GOHOSTOS)" || "$GOARCH" != "$(go env GOHOSTARCH)" ]]; then
    echo 'TTS packaging requires a matching native host/toolchain.' >&2
    exit 2
  fi
  export CC="${TTS_CC:-${CC:-cc}}" CXX="${TTS_CXX:-${CXX:-c++}}"
  export OBJDUMP="${TTS_OBJDUMP:-${OBJDUMP:-objdump}}"
  if [[ "$GOOS" == windows ]]; then
    export CGO_LDFLAGS="${CGO_LDFLAGS:-} -static-libgcc"
  fi
  local stage_dir native_dir status=0
  mkdir -p "$out_dir"
  stage_dir="$(mktemp -d "$out_dir/.tts-stage.XXXXXX")"
  trap 'rm -rf -- "$stage_dir"' EXIT
  python3 scripts/native-deps.py fetch tts "$GOOS" "$GOARCH" "$stage_dir" || status=$?
  if (( status == 3 )); then
    # 源码构建结果保留在工作目录，依赖工作流从这里打包。
    native_dir="$out_dir/.tts-native-$GOOS-$GOARCH"
    rm -rf -- "$native_dir/stage"
    python3 scripts/build-tts-native.py "$native_dir" "$native_dir/stage" "$GOOS" "$GOARCH"
    cp -R "$native_dir/stage/." "$stage_dir/"
  elif (( status != 0 )); then
    exit "$status"
  fi
  export TTS_NATIVE_DIR="$stage_dir"
  build_go arcana-world-tts "$stage_dir/arcana-world-tts$suffix" 1 tts "$ldflags"
  python3 scripts/deploy-tts.py "$stage_dir" "$out_dir/libexec" "$GOOS" "$GOARCH"
)

build_overlay() {
  if [[ "$GOOS" == linux ]]; then
    build_native_linux
  else
    build_go arcana-world-overlay "$out_dir/libexec/arcana-world-overlay$suffix" \
      "$overlay_cgo" "$overlay_tags" "$ldflags"
  fi
}

# 托盘是 Go 唯一需要链接的 Rust 库；窗口和精美浮层由 Cargo 直接生成可执行文件。
build_host() {
  cargo build --release --locked -p arcana-tray
  if [[ "$target" == tray ]]; then return; fi

  local flags="'$CARGO_TARGET_DIR/release/libarcana_tray.a'"
  case "$GOOS" in
    darwin)
      flags+=" -Wl,-dead_strip -framework AppKit -framework Foundation -framework CoreFoundation -framework CoreGraphics -lobjc -liconv"
      ;;
    linux)
      # 常驻程序不依赖 libexec 中的图形库，移除窗口后仍能单独运行 TUI。
      flags+=" -Wl,--gc-sections -static-libgcc -ldl -lpthread -lm"
      ;;
    windows)
      flags+=" -Wl,--gc-sections --unwindlib=libunwind -static-libgcc -lntdll -luserenv -lws2_32 -lbcrypt"
      local res="$CARGO_TARGET_DIR/release/arcana-world.res"
      windres -O res -DARCANA_TRAY_HOST -I crates/icons -i crates/icons/arcana-world.rc -o "$res"
      flags+=" '$res'"
      ;;
  esac
  local link_flags="-linkmode=external \"-extldflags=$flags\""
  if [[ "$target" == check-gui ]]; then
    CGO_ENABLED=1 go test -count=1 -tags nativegui -ldflags="$link_flags" ./internal/desktop
  else
    build_go arcana-world "$out_dir/arcana-world$suffix" 1 nativegui "$tui_ldflags $link_flags"
  fi
}

build_gpui() (
  local component="$1" name=arcana-world-gui package=arcana-gui
  local args=(--release --locked)
  if [[ "$component" == overlay ]]; then
    package=arcana-overlay
    name=arcana-world-overlay-gpui
  else
    if [[ "${GPUI_DRIVER_BUILD:-0}" == 1 ]]; then
      # GPUI Kit 默认禁止发行模式驱动，只有显式的自动化构建才允许启动。
      args+=(--features driver,gpui-kit/driver-in-release)
    fi
    if [[ "$target" == gui || "$target" == gui-window ]]; then
      export GPUI_SYSTEM_RUNTIME="${GPUI_SYSTEM_RUNTIME:-1}"
    fi
  fi
  # 只裁剪最终程序，避免为托盘和窗口的共用依赖生成不同的编译缓存。
  cargo build "${args[@]}" -p "$package" --bin "$name" --config "profile.release.package.$package.strip=true"
  python3 scripts/deploy-gpui.py "$component" "$CARGO_TARGET_DIR/release/$name$suffix" "$out_dir/libexec"
  if [[ "$component" == gui && "$target" != gui-window && "$GOOS" == linux ]]; then
    local id=org.tarocchilive.arcana-world
    install -Dm644 "crates/icons/$id.desktop" "$out_dir/share/applications/$id.desktop"
    install -Dm644 crates/icons/arcana-world.png "$out_dir/share/icons/hicolor/256x256/apps/$id.png"
  fi
)

build_desktop() (
  if [[ "$GOOS" != "$(go env GOHOSTOS)" || "$GOARCH" != "$(go env GOHOSTARCH)" ]]; then
    echo 'Desktop builds require matching native Go, Rust and C toolchains.' >&2
    exit 2
  fi
  local target_dir="${CARGO_TARGET_DIR:-target}"
  mkdir -p "$target_dir"
  CARGO_TARGET_DIR="$(cd "$target_dir" && pwd -P)"
  export CARGO_TARGET_DIR
  if [[ "$GOOS" == windows ]]; then
    local arch=x86_64 compiler
    if [[ "$GOARCH" == arm64 ]]; then arch=aarch64; fi
    if [[ "$(rustc --print host-tuple)" != "$arch-pc-windows-gnullvm" ]]; then
      echo "Use the $arch-pc-windows-gnullvm Rust toolchain with llvm-mingw for desktop builds." >&2
      exit 2
    fi
    export CC="${GUI_CC:-$arch-w64-mingw32-clang}" CXX="${GUI_CXX:-$arch-w64-mingw32-clang++}"
    compiler="$(command -v "$(cygpath -u "$CC")")"
    export PATH="$(dirname "$compiler"):$PATH"
    CARGO_TARGET_DIR="$(cygpath -m "$CARGO_TARGET_DIR")"
  fi
  case "$target" in
    tray|check-gui) build_host ;;
    gui-window) build_gpui gui ;;
    overlay-gpui) build_gpui overlay ;;
    gui|desktop|desktop-native)
      build_host
      build_gpui gui
      if [[ "$target" == desktop ]]; then
        build_gpui overlay
      elif [[ "$target" == desktop-native ]]; then
        python3 scripts/deploy-gpui.py --remove "$out_dir/libexec"
      fi
      ;;
  esac
)

case "$target" in
  build) build_go arcana-world "$out_dir/arcana-world$suffix" 0 '' "$tui_ldflags" ;;
  overlay) build_overlay ;;
  tts) build_tts ;;
  rtmpsrt)
    if [[ "$GOOS" != "$(go env GOHOSTOS)" || "$GOARCH" != "$(go env GOHOSTARCH)" ]]; then
      echo 'RTMPSRT runtime deployment requires the matching native host.' >&2
      exit 2
    fi
    python3 scripts/deploy-srt.py "$out_dir"
    ;;
  desktop|desktop-native)
    build_desktop
    build_overlay
    build_tts
    ;;
  *) build_desktop ;;
esac
