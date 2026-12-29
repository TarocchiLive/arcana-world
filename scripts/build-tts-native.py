"""构建 Arcana 固定版本 sherpa 扩展；Python 仅在构建期使用。"""
import hashlib
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tarfile
import urllib.request
import zipfile

ASSETS = Path(__file__).resolve().parent / "tts-native"
MANIFEST = json.loads((ASSETS / "sources.json").read_text(encoding="utf-8"))
RID = {("darwin", "arm64"): "osx-arm64", ("linux", "amd64"): "linux-x64",
       ("linux", "arm64"): "linux-arm64", ("windows", "amd64"): "win-x64",
       ("windows", "arm64"): "win-arm64"}


def download(name, cache):
    spec = MANIFEST[name]
    path = cache / name
    if path.is_file() and sha256(path) == spec["sha256"]:
        return path
    print(f"Downloading {name}...", flush=True)
    with urllib.request.urlopen(spec["url"], timeout=120) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != spec["sha256"]:
        raise SystemExit(f"SHA256 mismatch: {name}")
    path.write_bytes(data)
    return path


def verify_pins(build):
    """核对在线配置实际锁定的依赖，Nix 离线构建按同一清单提供源码。"""
    pinned = {}
    for spec in MANIFEST["dependencies"].values():
        pinned.setdefault(spec["cmake_name"].lower(), set()).add(spec["sha256"].lower())
    records = sorted((build / "_deps").glob("*-subbuild/CMakeLists.txt"))
    if not records:
        raise SystemExit(f"No FetchContent records under {build / '_deps'}")
    for record in records:
        name = record.parent.name.removesuffix("-subbuild")
        hashes = {value.lower() for value in re.findall(r"SHA256=([0-9a-fA-F]{64})", record.read_text(encoding="utf-8"))}
        if not hashes:
            raise SystemExit(f"FetchContent record has no SHA256: {record}")
        if not hashes & pinned.get(name, set()):
            raise SystemExit(f"scripts/tts-native/sources.json does not pin {name} as sherpa does: "
                             f"expected SHA256 {', '.join(sorted(hashes))}")


def replace(path, before, after, count=1):
    text = path.read_text(encoding="utf-8")
    if text.count(before) != count:
        raise SystemExit(f"Pinned sherpa source no longer matches patch: {path}")
    path.write_text(text.replace(before, after), encoding="utf-8")


def patch_espeak(source):
    # MSVC 14.52 起，#if 中调用未定义的函数式宏会报错；MSVC 没有 include_next，兼容头应视为无下一同名头文件。
    guard = "#ifndef __has_include_next\n#define __has_include_next(header) 0\n#endif\n"
    for name in ("endian.h", "getopt.h", "unistd.h"):
        path = source / "src/include/compat" / name
        text = path.read_text(encoding="utf-8")
        if guard in text:
            continue
        replace(path, f"#if __has_include_next(<{name}>)", guard + f"#if __has_include_next(<{name}>)")


def patch(source):
    # 两种模型都先注册插件，再创建 options/session；逆序析构保证插件最后卸载。
    for name in ("vits", "kokoro"):
        model = source / f"sherpa-onnx/csrc/offline-tts-{name}-model.cc"
        replace(model, '#include "sherpa-onnx/csrc/session.h"',
                '#include "sherpa-onnx/csrc/session.h"\n#include "sherpa-onnx/csrc/arcana-webgpu.h"')
        replace(model, '        sess_opts_(GetSessionOptions(config)),',
                '        webgpu_(env_, config),\n        sess_opts_(ArcanaWebGpu::Options(config)),', 2)
        replace(model, '        allocator_{} {',
                '        allocator_{} {\n    webgpu_.Configure(sess_opts_);', 2)
        replace(model, '  Ort::Env env_;', '  Ort::Env env_;\n  ArcanaWebGpu webgpu_;')
    shutil.copy2(ASSETS / "arcana-webgpu.h", source / "sherpa-onnx/csrc/arcana-webgpu.h")
    replace(source / "sherpa-onnx/csrc/version.cc", '"1.13.8"', '"1.13.8-arcana-webgpu2"')
    api = source / "sherpa-onnx/c-api/c-api.cc"
    replace(api, '''  SherpaOnnxOfflineTts *tts = new SherpaOnnxOfflineTts;

  tts->impl = std::make_unique<sherpa_onnx::OfflineTts>(tts_config);

  return tts;''', '''  try {
    auto tts = std::make_unique<SherpaOnnxOfflineTts>();
    tts->impl = std::make_unique<sherpa_onnx::OfflineTts>(tts_config);
    return tts.release();
  } catch (const std::exception &e) {
    SHERPA_ONNX_LOGE("Local TTS native initialization failed: %s", e.what());
    return nullptr;
  }''')
    replace(api, '  sherpa_onnx::GeneratedAudio audio = tts->impl->Generate(text, cfg, callback);', '''  sherpa_onnx::GeneratedAudio audio;
  try {
    audio = tts->impl->Generate(text, cfg, callback);
  } catch (const std::exception &e) {
    SHERPA_ONNX_LOGE("Local TTS native synthesis failed: %s", e.what());
    return nullptr;
  }''')


def source_tree(work):
    source = work / "source"
    # 每轮使用干净私有源码；绝不改动 Go module cache 或调用者提供的源码。
    if source.exists():
        shutil.rmtree(source)
    supplied = os.environ.get("TTS_SHERPA_SOURCE")
    if supplied:
        shutil.copytree(supplied, source, ignore=lambda directory, names: [
            name for name in names if (Path(directory) / name).is_symlink()])
        source.chmod(source.stat().st_mode | 0o700)
        for path in source.rglob("*"):
            path.chmod(path.stat().st_mode | (0o700 if path.is_dir() else 0o600))
    else:
        with tarfile.open(download("sherpa", work)) as archive:
            for member in archive.getmembers():
                # 上游含指向开发机的链接，原生构建不需要任何链接或设备文件。
                if not (member.isfile() or member.isdir()):
                    continue
                parts = Path(member.name).parts[1:]
                if not parts or ".." in parts:
                    continue
                target = source.joinpath(*parts)
                if member.isdir():
                    target.mkdir(parents=True, exist_ok=True)
                else:
                    target.parent.mkdir(parents=True, exist_ok=True)
                    with archive.extractfile(member) as stream, target.open("wb") as output:
                        shutil.copyfileobj(stream, output)
                    target.chmod(member.mode & 0o777)
                    os.utime(target, (member.mtime, member.mtime))
    patch(source)
    return source


def collect_notices(work, source, staging):
    target = staging / "licenses/tts/native-dependencies"
    roots = [source] + list((work / "build/_deps").glob("*-src"))
    dependencies = os.environ.get("TTS_NATIVE_DEPS_DIR")
    if dependencies:
        roots += list(Path(dependencies).iterdir())
    for root in roots:
        for path in root.rglob("*"):
            name = path.name.lower()
            if path.is_file() and (name.startswith(("license", "copying", "copyright", "notice")) or name == "thirdpartynotices.txt"):
                dest = target / root.name / path.relative_to(root)
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(path, dest)
    target.mkdir(parents=True, exist_ok=True)
    shutil.copy2(ASSETS / "sources.json", target / "sources.json")
    shutil.copy2(ASSETS / "arcana-webgpu.h", target / "arcana-webgpu.h")
    shutil.copy2(Path(__file__), target / "build-tts-native.py")


def windows_crt(staging, goarch):
    import re
    import struct

    # 只从 VS 可再分发目录取目标架构文件，不能借用 System32 或构建机 PATH。
    redist = os.environ.get("TTS_MSVC_REDIST_DIR") or os.environ.get("VCToolsRedistDir")
    if not redist:
        raise SystemExit("Windows WebGPU requires VCToolsRedistDir or TTS_MSVC_REDIST_DIR")
    arch = "arm64" if goarch == "arm64" else "x64"
    directories = list((Path(redist) / arch).glob("Microsoft.VC*.CRT"))
    if len(directories) != 1:
        raise SystemExit(f"Expected one {arch}/Microsoft.VC*.CRT directory under {redist}; "
                         "set TTS_MSVC_REDIST_DIR to the matching VS redistributable version")
    directory = directories[0]
    available = {path.name.lower(): path for path in directory.glob("*.dll")}
    queue = list(staging.glob("*.dll"))
    seen = set()
    copied = set()
    while queue:
        binary = queue.pop()
        if binary.name.lower() in seen:
            continue
        seen.add(binary.name.lower())
        imports = subprocess.check_output(
            [os.environ.get("OBJDUMP", "objdump"), "-p", str(binary)], text=True)
        for name in re.findall(r"DLL Name:\s*(\S+)", imports):
            if not name.lower().startswith(("msvcp", "vcruntime", "concrt")):
                continue
            target = staging / name
            if name.lower() in copied:
                continue
            original = available.get(name.lower())
            if original is None:
                raise SystemExit(f"Missing redistributable {name} required by {binary.name}: {directory}")
            with original.open("rb") as stream:
                header = stream.read(64)
                if len(header) != 64 or header[:2] != b"MZ":
                    raise SystemExit(f"Invalid CRT DLL: {original}")
                stream.seek(struct.unpack_from("<I", header, 0x3c)[0])
                signature = stream.read(6)
            machine = 0xaa64 if goarch == "arm64" else 0x8664
            if len(signature) != 6 or signature[:4] != b"PE\0\0" or struct.unpack_from("<H", signature, 4)[0] != machine:
                raise SystemExit(f"CRT DLL architecture does not match {arch}: {original}")
            shutil.copy2(original, target)
            copied.add(name.lower())
            queue.append(target)
    if not copied:
        raise SystemExit("Expected Windows WebGPU VC runtime imports were not found")
    target = staging / "licenses/tts/msvc"
    target.mkdir(parents=True, exist_ok=True)
    vs2026 = os.environ.get("VisualStudioVersion", "17").split(".", 1)[0] == "18"
    license_name = "msvc-2026-runtime-LICENSE.docx" if vs2026 else "msvc-runtime-LICENSE.docx"
    spec = MANIFEST["licenses"][license_name]
    license_url = spec["url"]
    supplied = os.environ.get("TTS_MSVC_LICENSE_FILE")
    if supplied:
        document = Path(supplied)
        if not document.is_file() or not document.stat().st_size:
            raise SystemExit(f"Missing Visual C++ runtime license: {document}")
        shutil.copy2(document, target / ("LICENSE" + document.suffix))
    else:
        with urllib.request.urlopen(license_url, timeout=60) as response:
            data = response.read(8 << 20)
        if hashlib.sha256(data).hexdigest() != spec["sha256"]:
            raise SystemExit("Visual C++ runtime license changed upstream; "
                             "set TTS_MSVC_LICENSE_FILE to the official copy")
        (target / "LICENSE.docx").write_bytes(data)
    (target / "SOURCE.txt").write_text(
        f"Microsoft Visual C++ redistributable, app-local deployment ({arch})\n"
        f"Source directory: {directory}\nFiles: {', '.join(sorted(copied))}\n"
        "Redistribution requires a licensed Visual Studio installation and compliance with its terms.\n"
        "https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files\n"
        + ("https://visualstudio.microsoft.com/license-terms/vs2026-ga-visualcpp-v14-redist-runtime/\n"
           if vs2026 else "https://visualstudio.microsoft.com/license-terms/vs2022-cruntime/\n") +
        f"Runtime license document: {license_url}\n", encoding="utf-8")


def windows_generator():
    """按当前 VS 开发者环境选择生成器；未加载环境时沿用 VS 2022。"""
    generators = {"17": "Visual Studio 17 2022", "18": "Visual Studio 18 2026"}
    major = os.environ.get("VisualStudioVersion", "17").split(".", 1)[0]
    if major not in generators:
        raise SystemExit(f"Unsupported Visual Studio {major}; set TTS_NATIVE_CMAKE_GENERATOR")
    return generators[major]


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def cache_key(goos, goarch):
    # 外部源码、离线目录和自定义 CMake 参数可在原路径变化，交给调用方（如 Nix）缓存。
    if any(os.environ.get(name) for name in ("TTS_SHERPA_SOURCE", "TTS_NATIVE_DEPS_DIR", "TTS_WEBGPU_PACKAGE",
                                            "TTS_MSVC_LICENSE_FILE", "TTS_MSVC_REDIST_DIR", "TTS_NATIVE_CMAKE_ARGS",
                                            "CMAKE_TOOLCHAIN_FILE")):
        return None
    files = (Path(__file__), ASSETS / "sources.json", ASSETS / "arcana-webgpu.h")
    env = ("CC", "CXX", "CFLAGS", "CXXFLAGS", "LDFLAGS", "TTS_NATIVE_CMAKE_GENERATOR", "VisualStudioVersion",
           "VCToolsRedistDir", "SDKROOT", "MACOSX_DEPLOYMENT_TARGET", "NIX_CFLAGS_COMPILE")
    return [goos, goarch, *(sha256(path) for path in files), *(os.environ.get(name) for name in env)]


def cache_record(key, staging):
    files = {path.relative_to(staging).as_posix(): sha256(path) for path in staging.rglob("*") if path.is_file()}
    return json.dumps({"key": key, "files": files}, sort_keys=True).encode()


def build(work, staging, goos, goarch, rid):
    source = source_tree(work)
    generator = os.environ.get("TTS_NATIVE_CMAKE_GENERATOR") or (windows_generator() if goos == "windows" else "Ninja")
    args = ["cmake", "-S", str(source), "-B", str(work / "build"), "-G", generator,
            "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=ON",
            "-DSHERPA_ONNX_ENABLE_BINARY=OFF", "-DSHERPA_ONNX_BUILD_C_API_EXAMPLES=OFF",
            "-DSHERPA_ONNX_ENABLE_PORTAUDIO=OFF", "-DSHERPA_ONNX_ENABLE_WEBSOCKET=OFF",
            "-DSHERPA_ONNX_ENABLE_TESTS=OFF", "-DSHERPA_ONNX_ENABLE_SPEAKER_DIARIZATION=OFF",
            "-DSHERPA_ONNX_USE_PRE_INSTALLED_ONNXRUNTIME_IF_AVAILABLE=OFF"]
    if goos == "darwin":
        # 保留 CPU 运行库的系统下限；要求 macOS 14 的插件只在选择 GPU 时加载。
        args += ["-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0", "-DCMAKE_OSX_ARCHITECTURES=arm64"]
    native_env = os.environ.copy()
    if goos == "windows":
        # Go 使用 MinGW；上游 C++ 库使用 MSVC，二者只通过稳定 C ABI 交互。
        native_env.pop("CC", None)
        native_env.pop("CXX", None)
        args += ["-A", "ARM64" if goarch == "arm64" else "x64"]
    # Nix/离线构建可提供每个 FetchContent 名称对应的已解包目录。
    dependencies = os.environ.get("TTS_NATIVE_DEPS_DIR")
    if dependencies:
        for path in Path(dependencies).resolve().iterdir():
            if not path.is_dir():
                continue
            if goos == "windows" and path.name == "espeak_ng":
                # 离线依赖可能只读，仅修改构建目录中的私有副本。
                path = shutil.copytree(path, work / "build/espeak_ng", copy_function=shutil.copyfile)
                patch_espeak(path)
            args += [f"-DFETCHCONTENT_SOURCE_DIR_{path.name.upper()}={path}"]
        args += ["-DFETCHCONTENT_FULLY_DISCONNECTED=ON"]
    args += shlex.split(os.environ.get("TTS_NATIVE_CMAKE_ARGS", ""))
    subprocess.check_call(args, env=native_env)
    if not dependencies:
        verify_pins(work / "build")
        if goos == "windows":
            patch_espeak(work / "build/_deps/espeak_ng-src")
    subprocess.check_call(["cmake", "--build", str(work / "build"), "--config", "Release",
                           "--target", "sherpa-onnx-c-api", "--parallel", os.environ.get("BUILD_JOBS", "2")],
                          env=native_env)
    patterns = {"darwin": ("*.dylib",), "linux": ("*.so", "*.so.*"), "windows": ("*.dll",)}
    roots = [work / "build/lib", work / "build/bin", work / "build/_deps/onnxruntime-src/lib"]
    if dependencies:
        roots += [Path(dependencies) / "onnxruntime/lib"]
    copied = set()
    for root in roots:
        for pattern in patterns[goos]:
            for path in root.rglob(pattern):
                if path.name not in copied:
                    shutil.copy2(path, staging / path.name)
                    copied.add(path.name)
    required = "sherpa-onnx-c-api.dll" if goos == "windows" else "libsherpa-onnx-c-api." + ("dylib" if goos == "darwin" else "so")
    if required not in copied:
        raise SystemExit(f"Native build did not produce {required}")
    package = os.environ.get("TTS_WEBGPU_PACKAGE")
    if not package:
        package = download("webgpu", work)
    elif sha256(Path(package)) != MANIFEST["webgpu"]["sha256"]:
        raise SystemExit("WebGPU package SHA256 mismatch")
    with zipfile.ZipFile(package) as archive:
        prefix = f"runtimes/{rid}/native/"
        for member in archive.namelist():
            if member.startswith(prefix) and not member.endswith("/"):
                (staging / Path(member).name).write_bytes(archive.read(member))
        for name in ("LICENSE", "ThirdPartyNotices.txt"):
            target = staging / "licenses/tts" / ("webgpu-" + name)
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(archive.read(name))
    if goos == "windows":
        windows_crt(staging, goarch)
    collect_notices(work, source, staging)


def main():
    if len(sys.argv) != 4:
        raise SystemExit("Usage: build-tts-native.py BUILD_DIR GOOS GOARCH")
    work = Path(sys.argv[1]).resolve()
    goos, goarch = sys.argv[2:]
    rid = RID.get((goos, goarch))
    if not rid:
        raise SystemExit(f"WebGPU native build unsupported: {goos}/{goarch}")
    staging = work / "stage"
    marker = work / "cache.json"
    key = cache_key(goos, goarch)
    if key and marker.is_file() and marker.read_bytes() == cache_record(key, staging):
        print(f"Using cached TTS runtime for {goos}/{goarch}")
        return

    # 输入变化时清掉旧 CMake 配置和依赖；只有成功收集运行库和许可后才发布缓存标记。
    marker.unlink(missing_ok=True)
    for directory in (staging, work / "build"):
        if directory.exists():
            shutil.rmtree(directory)
    staging.mkdir(parents=True)
    build(work, staging, goos, goarch, rid)
    if key:
        temporary = work / "cache.tmp"
        temporary.write_bytes(cache_record(key, staging))
        temporary.replace(marker)


if __name__ == "__main__":
    main()
