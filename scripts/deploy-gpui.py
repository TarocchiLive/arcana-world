"""部署窗口和精美浮层，复用输出目录时只清理各自清单独占的文件。"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from runtime_files import GPUI_OVERLAY, GPUI_WINDOW, owned_paths, publish

CRATES = Path(__file__).resolve().parent.parent / "crates"
OVERLAY_APP = Path("Arcana World Elegant Overlay.app")


def check_overlay(destination):
    owned = owned_paths(destination, GPUI_OVERLAY)
    # 保留用户自行放置的浮层。
    for relative in (Path("arcana-world-overlay-gpui"), Path("arcana-world-overlay-gpui.exe"), OVERLAY_APP):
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
    if len(sys.argv) != 4 or sys.argv[1] not in ("gui", "overlay"):
        raise SystemExit(f"Usage: {sys.argv[0]} (gui|overlay) BINARY DESTINATION_DIR")
    component = sys.argv[1]
    destination = Path(sys.argv[-1]).absolute()
    if destination.is_symlink():
        raise SystemExit(f"Refusing runtime directory symlink: {destination}")
    destination = destination.resolve()
    if component == "overlay":
        check_overlay(destination)
    deploy(component, Path(sys.argv[2]), destination)


if __name__ == "__main__":
    main()
