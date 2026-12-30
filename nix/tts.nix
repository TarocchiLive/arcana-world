{ pkgs, rust, source, linux, meta, version }:
let
  inherit (pkgs) lib stdenv;
  lock = builtins.fromJSON (builtins.readFile ../crates/tts/graphs.lock.json);
  graphs = lib.mapAttrsToList (name: sha256: pkgs.fetchurl {
    inherit name sha256;
    urls = map (base: "${base}/${name}") lock.sources;
  }) lock.sha256;
in stdenv.mkDerivation {
  pname = "arcana-world-tts";
  inherit version;
  src = source [
    ../Cargo.toml ../Cargo.lock ../rust-toolchain.toml ../crates ../LICENSE ../scripts/build.sh
    ../scripts/fetch-tts-graphs.py
  ];
  nativeBuildInputs = [ pkgs.go pkgs.python3 rust pkgs.rustPlatform.cargoSetupHook ]
    ++ linux [ pkgs.pkg-config pkgs.patchelf ];
  buildInputs = linux [ pkgs.alsa-lib ];
  cargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ../Cargo.lock; };
  env.CARGO_NET_OFFLINE = "true";
  buildPhase = ''
    runHook preBuild
    export HOME="$TMPDIR" CARGO_BUILD_JOBS="$NIX_BUILD_CORES"
    mkdir -p crates/tts/graphs
    ${lib.concatMapStringsSep "\n" (file: "cp ${file} crates/tts/graphs/${file.name}") graphs}
    bash scripts/build.sh tts
    runHook postBuild
  '';
  doCheck = true;
  checkPhase = ''
    runHook preCheck
    bin/libexec/arcana-world-tts --managed </dev/null >/dev/null
    runHook postCheck
  '';
  installPhase = ''
    runHook preInstall
    install -Dm755 bin/libexec/arcana-world-tts "$out/bin/arcana-world-tts"
    install -Dm644 LICENSE "$out/share/licenses/arcana-world-tts/LICENSE"
    runHook postInstall
  '';
  # WGPU 动态加载 Vulkan，链接器不会保留它的搜索路径。
  postFixup = lib.optionalString stdenv.isLinux ''
    patchelf --add-rpath '${lib.makeLibraryPath [ pkgs.vulkan-loader ]}' "$out/bin/arcana-world-tts"
  '';
  meta = meta // { description = "Arcana World speech synthesis and playback helper"; mainProgram = "arcana-world-tts"; };
}
