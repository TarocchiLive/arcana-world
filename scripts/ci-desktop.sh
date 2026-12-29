#!/usr/bin/env bash
# CI 和发行共用同一套工具链与归档清单；先单独构建 bin/minimal，再由 setup-desktop 准备辅助程序依赖。
set -euo pipefail
export GOOS="${GOOS:-$(go env GOOS)}" GOARCH="${GOARCH:-$(go env GOARCH)}"
# 归档只接受本轮生成的 libexec，不能混入旧发行文件或用户数据。
if [[ -e bin/libexec || -L bin/libexec ]]; then
  echo 'Packaging requires a fresh bin/libexec directory.' >&2
  exit 2
fi
suffix=
tar_tool=tar
toolchain="$(awk -F '"' '/^channel =/ {print $2}' rust-toolchain.toml)"
case "$GOOS" in
  darwin) tar_tool=gtar ;;
  windows)
    suffix=.exe
    arch=x86_64
    if [[ "$GOARCH" == arm64 ]]; then
      arch=aarch64
    fi
    toolchain+="-$arch-pc-windows-gnullvm"
    # Go 宿主、Rust 窗口与浮层、语音辅助程序共用固定版本的 llvm-mingw。
    export GUI_CC="$TTS_CC" GUI_CXX="$TTS_CXX"
    ;;
esac
rustup toolchain install "$toolchain" --profile minimal --no-self-update --force-non-host
export RUSTUP_TOOLCHAIN="$toolchain"
OUT_DIR=bin bash scripts/build.sh desktop
bash scripts/build.sh check-gui

# 两档均验证实际入口，避免依赖开发机的搜索路径或串用另一档的文件。
for directory in bin/minimal bin; do
  executable="./$directory/arcana-world$suffix"
  if [[ "$GOOS" == windows ]]; then
    # 不允许构建机上的 MinGW 或 MSVC 工具目录掩盖缺失的 DLL。
    version="$(PATH="$(cygpath -S)" "$executable" --version)"
  else
    version="$("$executable" --version)"
  fi
  if [[ -n "${VERSION:-}" && "${version%%$'\n'*}" != "arcana-world ${VERSION#v}" ]]; then
    echo "Unexpected $executable version: $version" >&2
    exit 1
  fi
  cp LICENSE "$directory/"
done
"./bin/arcana-world$suffix" --help 2>&1 | grep -E -- '^[[:space:]]+--?gui([[:space:]]|$)'
"./bin/libexec/arcana-world-overlay$suffix" -help
"./bin/libexec/arcana-world-tts$suffix" -help
(
  overlay="./bin/libexec/arcana-world-overlay-gpui$suffix"
  case "$GOOS" in
    darwin)
      gui_app="./bin/libexec/Arcana World.app"
      overlay_app="./bin/libexec/Arcana World Elegant Overlay.app"
      codesign --verify --strict "$gui_app"
      codesign --verify --strict "$overlay_app"
      overlay="$overlay_app/Contents/MacOS/arcana-world-overlay-gpui"
      ;;
    windows)
      # 图标和清单分别由项目和 GPUI 提供，检查最终 PE 的合并资源表。
      for binary in ./bin/arcana-world.exe ./bin/libexec/arcana-world-gui.exe "$overlay"; do
        resources="$("${TTS_OBJDUMP%/*}/llvm-readobj.exe" --coff-resources "$binary" | grep 'Type:')"
        grep -F 'GROUP_ICON (ID 14)' <<< "$resources"
        grep -F 'MANIFEST (ID 24)' <<< "$resources"
      done
      export PATH="$(cygpath -S)"
      ;;
    linux)
      unset LD_LIBRARY_PATH
      for loader in libvulkan.so.1 libEGL.so.1 libGL.so.1 libwayland-egl.so.1; do
        test -f "bin/libexec/$loader"
      done
      ;;
  esac
  "./bin/libexec/arcana-world-gui$suffix" --help
  "$overlay" -help
)

mkdir -p dist
# 白名单打包，不带构建缓存或同目录的其他版本。完整版本沿用包管理器已有的文件名。
archive() {
  local directory="$1" name="arcana-world-$2$GOOS-$GOARCH"
  shift 2
  if [[ "$GOOS" == windows ]]; then
    # 7z 的 a 会更新已有归档；始终从空归档开始。
    local zip="$PWD/dist/$name.zip"
    rm -f -- "$zip"
    (cd "$directory" && 7z a -tzip -mx=9 "$zip" arcana-world.exe LICENSE "$@")
  else
    "$tar_tool" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
      -C "$directory" -cf - arcana-world LICENSE "$@" | xz -T2 -6 > "dist/$name.tar.xz"
  fi
}
archive bin/minimal minimal-
case "$GOOS" in
  linux)
    mkdir -p bin/extensions
    cp -R extensions/gnome bin/extensions/
    id=org.tarocchilive.arcana-world
    archive bin '' libexec extensions/gnome "share/applications/$id.desktop" "share/icons/hicolor/256x256/apps/$id.png"
    ;;
  darwin|windows)
    note=docs/看我.txt
    if [[ "$GOOS" == darwin ]]; then note=docs/看我-macos.txt; fi
    cp "$note" bin/看我.txt
    archive bin '' libexec 看我.txt
    ;;
esac
