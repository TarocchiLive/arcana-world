#!/usr/bin/env bash
# CI 和发行共用同一套工具链与归档清单；先单独构建 bin/minimal，再由 setup-desktop 准备辅助程序依赖。
set -euo pipefail
export GOOS="${GOOS:-$(go env GOOS)}" GOARCH="${GOARCH:-$(go env GOARCH)}"
target=desktop
suffix=
tar_tool=tar
toolchain="$(awk -F '"' '/^channel =/ {print $2}' rust-toolchain.toml)"
case "$GOOS" in
  linux)
    sudo apt-get install -y libxcb1-dev libxkbcommon-x11-dev libvulkan1
    ;;
  darwin) tar_tool=gtar ;;
  windows)
    suffix=.exe
    arch=x86_64
    if [[ "$GOARCH" == arm64 ]]; then
      arch=aarch64
      target=desktop-native
    fi
    toolchain+="-$arch-pc-windows-gnullvm"
    # 只让 GUI 使用固定的 llvm-mingw，Qt 继续使用构建 SDK 的 UCRT64 GCC。
    export GUI_CC="$TTS_CC" GUI_CXX="$TTS_CXX"
    ;;
esac
rustup toolchain install "$toolchain" --profile minimal --no-self-update --force-non-host
export RUSTUP_TOOLCHAIN="$toolchain"
OUT_DIR=bin bash scripts/build.sh "$target"
if [[ "$GOOS/$GOARCH" == linux/amd64 ]]; then
  bash scripts/build.sh check-gui
fi

# 两档均验证实际入口，避免依赖开发机的搜索路径或串用另一档的文件。
for directory in bin/minimal bin; do
  executable="./$directory/arcana-world$suffix"
  if [[ "$GOOS" == windows ]]; then
    # 不允许构建机上的 MinGW、Qt 或 MSVC 工具目录掩盖缺失的 DLL。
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
"./bin/libexec/arcana-world-overlay-native$suffix" -help
"./bin/libexec/arcana-world-tts$suffix" -help
if [[ "$GOOS" == darwin ]]; then
  "./bin/libexec/Arcana World Elegant Overlay.app/Contents/MacOS/arcana-world-overlay-qt" -help
elif [[ "$target" == desktop ]]; then
  "./bin/libexec/arcana-world-overlay-qt$suffix" -help
fi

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
    archive bin '' libexec extensions/gnome
    ;;
  darwin|windows)
    note=docs/看我.txt
    if [[ "$GOOS" == darwin ]]; then note=docs/看我-macos.txt; fi
    cp "$note" bin/看我.txt
    archive bin '' libexec 看我.txt
    ;;
esac
