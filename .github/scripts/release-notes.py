"""校验发行包，按当前标签提取双语更新日志并生成下载表。"""
import os
from pathlib import Path
import re


tag = os.environ["RELEASE_TAG"]
base = f"https://github.com/{os.environ['GITHUB_REPOSITORY']}"
platforms = {"windows": "Windows", "linux": "Linux", "darwin": "macOS"}
architectures = {"amd64": "x64", "arm64": "ARM64"}


def download_rows():
    remaining = set(Path("dist").iterdir())
    for platform, label in platforms.items():
        extension = "zip" if platform == "windows" else "tar.xz"
        for architecture, cpu in architectures.items():
            if platform == "darwin" and architecture != "arm64":
                continue
            name = f"arcana-world-{platform}-{architecture}.{extension}"
            asset = Path("dist") / name
            if not asset.is_file() or not asset.stat().st_size:
                raise SystemExit(f"Missing or empty archive: {name}")
            yield f"| {label} | {cpu} | [{name}]({base}/releases/download/{tag}/{name}) |"
            remaining.remove(asset)
    if remaining:
        raise SystemExit("Unexpected release files: " + ", ".join(sorted(path.name for path in remaining)))


def changelog(filename):
    text = Path(filename).read_text(encoding="utf-8")
    heading = re.search(rf"^## \[{re.escape(tag)}\][^\n]*\n", text, re.MULTILINE)
    if not heading:
        raise SystemExit(f"{filename}: missing release section for {tag}")
    tail = text[heading.end():]
    previous = re.search(r"^## \[(v[^\]]+)\]", tail, re.MULTILINE)
    body = re.split(r"^## |^\[v[^\]]+\]:", tail, maxsplit=1, flags=re.MULTILINE)[0].strip()
    if not body:
        raise SystemExit(f"{filename}: empty release section for {tag}")
    body = re.sub(r"\]\((?![a-zA-Z][a-zA-Z0-9+.-]*:|#|/)([^)]+)\)",
                  lambda match: f"]({base}/blob/{tag}/{match[1]})", body)
    summary, separator, changes = body.partition("\n### ")
    if body.startswith("### ") or not separator:
        summary, changes = "", body
    else:
        changes = "### " + changes
    changes = re.sub(r"^### (本次更新|What's changed|新增|改进|修复|Added|Changed|Improved|Fixed|Improvements|Fixes)\s*\n",
                     "", changes, flags=re.MULTILINE)
    return summary.strip(), re.sub(r"\n{3,}", "\n\n", changes).strip(), previous[1] if previous else None


rows = "\n".join(download_rows())
sections = []
for language, filename in (("zh", "CHANGELOG.md"), ("en", "CHANGELOG.en.md")):
    summary, changes, previous = changelog(filename)
    if language == "zh":
        download = (
            "## 选择下载\n\n"
            "macOS 仅支持 Apple 芯片，本地语音 GPU 加速需要 macOS 14 或更高版本。\n\n"
            "| 平台 | 架构 | 下载 |\n| --- | --- | --- |"
        )
        start = (
            "## 快速开始\n\n"
            "1. 解压到新目录，保留 `libexec` 文件夹。\n"
            "2. Windows 双击 `arcana-world-gui.exe` 打开图形界面，双击 `arcana-world.exe` 使用终端界面。\n"
            "3. Linux 和 macOS 在解压目录打开终端，运行 `./arcana-world --gui`。macOS 用户确认来源可信后，先运行 `xattr -dr com.apple.quarantine .`。"
        )
        updates = "## 本次更新"
        compare = f"查看 {previous} → {tag} 的完整差异"
    else:
        download = (
            "## Downloads\n\n"
            "macOS requires Apple Silicon. GPU acceleration for local voices requires macOS 14 or later.\n\n"
            "| Platform | Architecture | Download |\n| --- | --- | --- |"
        )
        start = (
            "## Quick start\n\n"
            "1. Extract the archive into a new folder and keep `libexec` in place.\n"
            "2. On Windows, double-click `arcana-world-gui.exe` for the GUI or `arcana-world.exe` for the terminal interface.\n"
            "3. On Linux and macOS, open a terminal there and run `./arcana-world --gui`. On macOS, verify the source and run `xattr -dr com.apple.quarantine .` first."
        )
        updates = "## What's changed"
        compare = f"Compare {previous} → {tag}"
    link = f"[{compare}]({base}/compare/{previous}...{tag})" if previous else ""
    sections.append("\n\n".join(filter(None, (summary, download + "\n" + rows, start, updates, changes, link))))

notes = sections[0] + "\n\n<details>\n<summary>English</summary>\n\n" + sections[1] + "\n\n</details>\n"
Path("release-notes.txt").write_text(notes, encoding="utf-8")
