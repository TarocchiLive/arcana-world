"""为 cgo 的最终 MinGW 链接保留 GPUI 注册项、清单和 Windows 导入库。"""
import json
from pathlib import Path
import subprocess
import sys


# rustc 的 native-static-libs 只列出 -l 参数，库目录由依赖的构建脚本单独提供。
paths = set()
for line in sys.stdin.buffer:
    if not line.startswith(b"{"):
        continue
    message = json.loads(line)
    if message.get("reason") == "build-script-executed":
        for path in message["linked_paths"]:
            kind, separator, directory = path.partition("=")
            if not separator or kind in ("native", "all"):
                paths.add(Path(directory if separator else path).as_posix())

# 多个 crate 会为同一系统接口附带同名 DLL 导入成员。只强制装入代码，
# 使 inventory 的构造器不被丢弃，再从原归档按需解析导入符号。
archive = Path(sys.argv[1])
code = archive.with_name("libarcana_code.a")
members = subprocess.check_output(["llvm-ar", "t", archive], text=True).splitlines()
imports = sorted({name for name in members if name.lower().endswith(".dll")})
if imports:
    script = [f"CREATE {code.name}", f"ADDLIB {archive.name}"]
    script.extend(f"DELETE {name}" for name in imports)
    subprocess.run(["llvm-ar", "-M"], cwd=archive.parent, text=True,
                   input="\n".join([*script, "SAVE", "END", ""]), check=True)
else:
    code = archive

flags = [f"'-L{path}'" for path in sorted(paths)]
flags.extend(["-static-libgcc -Wl,--gc-sections", f"-Wl,--whole-archive '{code.as_posix()}' -Wl,--no-whole-archive"])
if imports:
    flags.append(f"'{archive.as_posix()}'")
sys.stdout.buffer.write(" ".join(flags).encode("utf-8"))
