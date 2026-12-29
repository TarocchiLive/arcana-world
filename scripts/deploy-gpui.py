"""部署窗口和精美浮层，复用输出目录时只清理各自清单独占的文件。"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from runtime_files import GPUI_OVERLAY, GPUI_WINDOW, LEGACY_OVERLAY, owned_paths, publish, remove

CRATES = Path(__file__).resolve().parent.parent / "crates"
OVERLAY_APP = Path("Arcana World Elegant Overlay.app")


def check_overlay(destination):
    owned = owned_paths(destination, LEGACY_OVERLAY) | owned_paths(destination, GPUI_OVERLAY)
    # 无清单的早期产物或自行放置的 helper 不能被覆盖，也不能混入完整版本。
    for relative in (Path("qt.conf"), Path("arcana-world-overlay-qt"), Path("arcana-world-overlay-qt.exe"),
                     Path("arcana-world-overlay-gpui"), Path("arcana-world-overlay-gpui.exe"), OVERLAY_APP):
        path = destination / relative
        if relative == OVERLAY_APP and any(OVERLAY_APP in entry.parents for entry in owned):
            continue
        if relative not in owned and (path.exists() or path.is_symlink()):
            raise SystemExit(f"Existing unmanaged overlay in {destination}; use a clean/new OUT_DIR")


def bundle(root, component, binary):
    app = root / ("Arcana World.app" if component == "gui" else OVERLAY_APP)
    contents = app / "Contents"
    executable = contents / "MacOS" / binary.name
    executable.parent.mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copyfile(CRATES / component / "Info.plist", contents / "Info.plist")
    shutil.copyfile(CRATES / "icons/W-Dark.icns", contents / "Resources/W-Dark.icns")
    shutil.copy2(binary, executable)
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)
    if component == "gui":
        # 整体移动发行包时仍从 libexec 的统一入口进入同一个已签名的应用。
        (root / binary.name).symlink_to(executable.relative_to(root))


def deploy(component, binary, destination):
    manifest = GPUI_WINDOW if component == "gui" else GPUI_OVERLAY
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=f".{component}-stage-", dir=destination.parent) as temporary:
        root = Path(temporary)
        if sys.platform == "darwin":
            bundle(root, component, binary)
        else:
            helper = root / binary.name
            shutil.copy2(binary, helper)
            if sys.platform.startswith("linux") and os.environ.get("GPUI_SYSTEM_RUNTIME") != "1":
                from deploy_linux import collect
                collect(root, helper, gpui=True)
        publish(root, destination, manifest)


def main():
    if not ((len(sys.argv) == 3 and sys.argv[1] == "--remove") or
            (len(sys.argv) == 4 and sys.argv[1] in ("gui", "overlay"))):
        raise SystemExit(f"Usage: {sys.argv[0]} (gui BINARY|overlay BINARY|--remove) DESTINATION_DIR")
    component = sys.argv[1]
    destination = Path(sys.argv[-1]).absolute()
    if destination.is_symlink():
        raise SystemExit(f"Refusing runtime directory symlink: {destination}")
    destination = destination.resolve()
    if component != "gui":
        check_overlay(destination)
    if component == "--remove":
        remove(destination, GPUI_OVERLAY)
    else:
        deploy(component, Path(sys.argv[2]), destination)
    # 新清单先认领共用的库、许可、字体和键盘数据，再删除旧清单。
    if component != "gui" and (destination / LEGACY_OVERLAY).exists():
        remove(destination, LEGACY_OVERLAY)


if __name__ == "__main__":
    main()
