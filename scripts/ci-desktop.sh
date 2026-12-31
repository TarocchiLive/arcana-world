#!/usr/bin/env bash
# CI 和发行共用工具链与归档清单。
set -euo pipefail
export GOOS="${GOOS:-$(go env GOOS)}" GOARCH="${GOARCH:-$(go env GOARCH)}"
# 归档只接受本轮生成的 libexec，不能混入旧发行文件或用户数据。
if [[ -e bin/libexec || -L bin/libexec ]]; then
  echo 'Packaging requires a fresh bin/libexec directory.' >&2
  exit 2
fi
suffix=
tar_tool=tar
case "$GOOS" in
  darwin) tar_tool=gtar ;;
  windows) suffix=.exe ;;
esac
OUT_DIR=bin bash scripts/build.sh all
bash scripts/build.sh check-gui

executable="./bin/arcana-world$suffix"
if [[ "$GOOS" == windows ]]; then
  # 避免构建机上的工具目录掩盖缺失的 DLL。
  version="$(PATH="$(cygpath -S)" "$executable" --version)"
else
  version="$("$executable" --version)"
fi
if [[ -n "${VERSION:-}" && "${version%%$'\n'*}" != "arcana-world ${VERSION#v}" ]]; then
  echo "Unexpected $executable version: $version" >&2
  exit 1
fi
"$executable" --help 2>&1 | grep -E -- '^[[:space:]]+--?gui([[:space:]]|$)'
"./bin/libexec/arcana-world-overlay$suffix" -help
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
      for binary in ./bin/arcana-world.exe ./bin/arcana-world-gui.exe ./bin/libexec/arcana-world-gui.exe "$overlay"; do
        resources="$("${GUI_CC%/*}/llvm-readobj.exe" --coff-resources "$binary" | grep 'Type:')"
        grep -F 'GROUP_ICON (ID 14)' <<< "$resources"
        grep -F 'MANIFEST (ID 24)' <<< "$resources"
      done
      "${GUI_CC%/*}/llvm-readobj.exe" --file-headers ./bin/arcana-world-gui.exe | grep -F IMAGE_SUBSYSTEM_WINDOWS_GUI
      # 启动失败会弹窗等待确认，限时避免任务挂起。
      PATH="$(cygpath -S)" "$(command -v timeout)" 60 ./bin/arcana-world-gui.exe --version
      export PATH="$(cygpath -S)"
      ;;
    linux)
      unset LD_LIBRARY_PATH
      for loader in libvulkan.so.1 libEGL.so.1 libGL.so.1 libwayland-egl.so.1; do
        test -f "bin/libexec/$loader"
      done
      ;;
  esac
  "./bin/libexec/arcana-world-tts$suffix" --managed </dev/null >/dev/null
  "./bin/libexec/arcana-world-gui$suffix" --help
  "$overlay" -help
)

mkdir -p dist
# 只收录发行文件，排除编译缓存和本地模型。
cp LICENSE bin/
files=("arcana-world$suffix" LICENSE libexec)
if [[ "$GOOS" == linux ]]; then
  mkdir -p bin/extensions
  cp -R extensions/gnome bin/extensions/
  id=org.tarocchilive.arcana-world
  files+=(extensions/gnome "share/applications/$id.desktop" "share/icons/hicolor/256x256/apps/$id.png")
else
  if [[ "$GOOS" == windows ]]; then files+=(arcana-world-gui.exe); fi
  note=docs/看我.txt
  if [[ "$GOOS" == darwin ]]; then note=docs/看我-macos.txt; fi
  cp "$note" bin/看我.txt
  files+=(看我.txt)
fi
archive="$PWD/dist/arcana-world-$GOOS-$GOARCH"
cd bin
if [[ "$GOOS" == windows ]]; then
  # 7z 的 a 会更新已有归档；始终从空归档开始。
  rm -f -- "$archive.zip"
  7z a -tzip -mx=9 "$archive.zip" "${files[@]}"
else
  "$tar_tool" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
    -cf - "${files[@]}" | xz -T2 -6 > "$archive.tar.xz"
fi
