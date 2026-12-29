{ pkgs, goPackage, source, linux, meta }:
let
  inherit (pkgs) lib stdenv;
  inherit (stdenv.hostPlatform) isDarwin isAarch64;
  goos = if isDarwin then "darwin" else "linux";
  goarch = if isAarch64 then "arm64" else "amd64";
  ort = if isDarwin then "onnxruntime-osx-arm64"
    else if isAarch64 then "onnxruntime-linux-aarch64" else "onnxruntime-linux-x86_64";
  sources = builtins.fromJSON (builtins.readFile ../scripts/tts-native/sources.json);
  dependencies = lib.filterAttrs (name: _: !(lib.hasPrefix "onnxruntime-" name) || name == ort) sources.dependencies;
  fetch = spec: pkgs.fetchurl { inherit (spec) url sha256; };
  # 上游清单锁定压缩包的哈希，解包后去掉单层顶级目录。
  unpack = spec: destination: ''
    mkdir unpack
    (cd unpack && ${if lib.hasSuffix ".zip" spec.url then "unzip -q" else "tar -xf"} ${fetch spec})
    mv unpack/* "${destination}"
    rmdir unpack
  '';
  # 单独缓存原生库，修改 Go 代码时只重建语音程序。
  native = pkgs.runCommandCC "arcana-tts-runtime" {
    src = source [ ../scripts/build-tts-native.py ../scripts/tts-native ];
    nativeBuildInputs = [ pkgs.cmake pkgs.ninja pkgs.python3 pkgs.pkg-config pkgs.unzip ];
    hardeningDisable = [ "format" ];
  } ''
    mkdir deps
    ${unpack sources.sherpa "sherpa"}
    ${lib.concatMapStrings (spec: unpack spec "deps/${spec.cmake_name}") (builtins.attrValues dependencies)}
    chmod -R u+w deps
    TTS_SHERPA_SOURCE="$PWD/sherpa" TTS_NATIVE_DEPS_DIR="$PWD/deps" \
      TTS_WEBGPU_PACKAGE=${fetch sources.webgpu} BUILD_JOBS="$NIX_BUILD_CORES" \
      python3 "$src/scripts/build-tts-native.py" "$PWD/tts-build" ${goos} ${goarch}
    mv tts-build/stage "$out"
  '';
  platform = if isDarwin then "macos" else "linux";
in goPackage {
  pname = "arcana-world-tts";
  subPackages = [ "cmd/arcana-world-tts" ];
  tags = [ "tts" ];
  nativeBuildInputs = linux [ pkgs.pkg-config pkgs.autoPatchelfHook ];
  buildInputs = linux [ pkgs.alsa-lib stdenv.cc.cc.lib ];
  # Vulkan 由插件动态加载，常规 ELF 依赖扫描无法发现。
  runtimeDependencies = linux [ (lib.getLib pkgs.vulkan-loader) ];
  checkPhase = ''
    runHook preCheck
    go test -tags tts ./internal/tts/... ./cmd/arcana-world-tts
    runHook postCheck
  '';
  postInstall = ''
    module="$(go env GOMODCACHE)/github.com/k2-fsa/sherpa-onnx-go-${platform}@v1.13.8"
    install -Dm644 "$module/LICENSE" "$out/share/licenses/tts/sherpa-onnx-LICENSE"
    cp -R ${native}/licenses/tts/. "$out/share/licenses/tts/"
    cp ${native}/*.${if isDarwin then "dylib" else "so*"} "$out/bin/"
    chmod u+w "$out/bin/"*
  '' + (if isDarwin then ''
    for binary in "$out/bin/"*; do
      install_name_tool -change @rpath/libsherpa-onnx-c-api.dylib @loader_path/libsherpa-onnx-c-api.dylib "$binary"
      install_name_tool -change @rpath/libonnxruntime.dylib @loader_path/libonnxruntime.dylib "$binary"
      codesign --force --sign - "$binary"
    done
  '' else ''
    # 移除构建目录的 RPATH，系统库由 autoPatchelfHook 补齐。
    for binary in "$out/bin/"*; do patchelf --set-rpath '$ORIGIN' "$binary"; done
  '');
  meta = meta // {
    description = "Speech helper for audio playback and local MeloTTS, Kokoro, and Piper voices on GPU or CPU";
    mainProgram = "arcana-world-tts";
  };
}
