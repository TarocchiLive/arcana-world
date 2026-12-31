"""只预取构建语音组件所需的 Rust 计算图，编译时由 Cargo 再校验。"""
import hashlib
from http.client import HTTPException
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from urllib.request import urlopen

TTS = Path(__file__).resolve().parents[1] / "crates" / "tts"
CACHE = TTS / "graphs"
MAX_BYTES = 4 << 20


def fetch(name, digest, sources):
    path = CACHE / name
    if path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == digest:
        return
    if os.environ.get("CARGO_NET_OFFLINE", "").lower() == "true":
        raise SystemExit(f"Missing or corrupt {path}; run 'make tts-graphs' online first")

    for source in sources:
        url = f"{source}/{name}"
        print(f"Fetching {url}", file=sys.stderr)
        try:
            with urlopen(url, timeout=30) as response:
                data = response.read(MAX_BYTES + 1)
        except (OSError, HTTPException) as error:
            print(f"{name}: {error}", file=sys.stderr)
            continue
        if len(data) > MAX_BYTES or hashlib.sha256(data).hexdigest() != digest:
            print(f"{name}: SHA256 mismatch or oversized file", file=sys.stderr)
            continue
        # 多个构建并行时，其他进程也只能看到完整文件。
        with TemporaryDirectory(dir=CACHE) as directory:
            temp = Path(directory) / name
            temp.write_bytes(data)
            temp.replace(path)
        return
    raise SystemExit(f"No verified source available for {name}")


def main():
    lock = json.loads((TTS / "graphs.lock.json").read_bytes())
    CACHE.mkdir(exist_ok=True)
    for name, digest in lock["sha256"].items():
        fetch(name, digest, lock["sources"])


if __name__ == "__main__":
    main()
