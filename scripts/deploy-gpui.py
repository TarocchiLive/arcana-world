"""部署精美浮层，复用输出目录时只清理旧清单独占的文件。"""
import os
from pathlib import Path
import sys

from runtime_files import GPUI_OVERLAY, LEGACY_OVERLAY, owned_paths, publish, remove


def main():
    if len(sys.argv) != 3:
        raise SystemExit(f"Usage: {sys.argv[0]} STAGING_DIR|--remove DESTINATION_DIR")
    destination = Path(sys.argv[2]).absolute()
    if destination.is_symlink():
        raise SystemExit(f"Refusing runtime directory symlink: {destination}")
    destination = destination.resolve()
    owned = owned_paths(destination, LEGACY_OVERLAY) | owned_paths(destination, GPUI_OVERLAY)
    # 无清单的早期产物或自行放置的 helper 不能被覆盖，也不能混入完整版本。
    app = Path("Arcana World Elegant Overlay.app")
    helper = Path("arcana-world-overlay-gpui" + (".exe" if sys.platform == "win32" else ""))
    if sys.platform == "darwin":
        helper = app / "Contents/MacOS" / helper
    for relative in (Path("qt.conf"), Path("arcana-world-overlay-qt"), Path("arcana-world-overlay-qt.exe"),
                     Path("arcana-world-overlay-gpui"), Path("arcana-world-overlay-gpui.exe"), app):
        path = destination / relative
        if relative == app and any(app in entry.parents for entry in owned):
            continue
        if relative not in owned and (path.exists() or path.is_symlink()):
            raise SystemExit(f"Existing unmanaged overlay in {destination}; use a clean/new OUT_DIR")
    if sys.argv[1] == "--remove":
        remove(destination, GPUI_OVERLAY)
    else:
        root = Path(sys.argv[1]).resolve()
        if not root.is_dir() or root.is_relative_to(destination) or destination.is_relative_to(root):
            raise SystemExit("Overlay staging and destination must be separate directories")
        if not (root / helper).is_file():
            raise SystemExit(f"Missing overlay executable: {root / helper}")
        if sys.platform.startswith("linux") and os.environ.get("GPUI_SYSTEM_RUNTIME") != "1":
            from deploy_linux import collect
            collect(root, root / helper, gpui=True)
        publish(root, destination, GPUI_OVERLAY)
    # 新清单先认领共用的库、许可、字体和键盘数据，再删除旧清单。
    if (destination / LEGACY_OVERLAY).exists():
        remove(destination, LEGACY_OVERLAY)


if __name__ == "__main__":
    main()
