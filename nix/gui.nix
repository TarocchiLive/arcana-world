{ pkgs, rust, goModules, source, goFiles, linux, meta, version }:
let
  inherit (pkgs) lib stdenv;
  # WGPU 和窗口后端会动态加载这些库，链接器无法自动保留搜索路径。
  runtimePath = lib.makeLibraryPath (linux [
    pkgs.vulkan-loader pkgs.libglvnd pkgs.wayland pkgs.libxcursor pkgs.libxkbcommon
  ]);
  overlayApp = "Arcana World Elegant Overlay.app";
in stdenv.mkDerivation {
  pname = "arcana-world-gui";
  inherit version;
  # 托盘、窗口和精美浮层共用 Cargo 编译产物，浮层单独输出。
  outputs = [ "out" "overlay" ];
  src = source (goFiles ++ [
    ../scripts/build.sh ../scripts/deploy-gpui.py ../scripts/runtime_files.py
    ../Cargo.toml ../Cargo.lock ../rust-toolchain.toml ../crates ../extensions/gnome
  ]);
  nativeBuildInputs = [ pkgs.go rust pkgs.pkg-config pkgs.python3 pkgs.rustPlatform.cargoSetupHook ]
    ++ linux [ pkgs.patchelf ];
  buildInputs = linux [ pkgs.fontconfig pkgs.freetype pkgs.libx11 pkgs.libxcb pkgs.libxkbcommon pkgs.wayland ];
  passthru.runtimePath = runtimePath;
  cargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ../Cargo.lock; };
  # Apple 着色器构建脚本需要相邻的 gpui 源码。
  postPatch = lib.optionalString stdenv.isDarwin ''
    mv "$cargoDepsCopy"/gpui-[0-9]* "$cargoDepsCopy/gpui"
  '';
  env = {
    CGO_ENABLED = "1";
    GOTOOLCHAIN = "local";
    GOPROXY = "file://${goModules}";
    GOSUMDB = "off";
    CARGO_NET_OFFLINE = "true";
    GPUI_SYSTEM_RUNTIME = "1";
  };
  buildPhase = ''
    runHook preBuild
    export HOME="$TMPDIR" CARGO_BUILD_JOBS="$NIX_BUILD_CORES"
    VERSION="$version" bash scripts/build.sh gui
    OUT_DIR=overlay-build bash scripts/build.sh overlay-gpui
    runHook postBuild
  '';
  doCheck = true;
  checkPhase = ''
    runHook preCheck
    CGO_ENABLED=0 go test ./...
    bash scripts/build.sh check-gui
    bin/arcana-world --help 2>&1 | grep -E -- '^[[:space:]]+--?gui([[:space:]]|$)'
    bin/libexec/arcana-world-gui --help
    overlay-build/libexec/"${lib.optionalString stdenv.isDarwin "${overlayApp}/Contents/MacOS/"}arcana-world-overlay-gpui" -help
    runHook postCheck
  '';
  installPhase = ''
    runHook preInstall
    mkdir -p "$out/bin" "$overlay"
    mv bin/arcana-world bin/libexec "$out/bin/"
    mv overlay-build/libexec "$overlay/"
    ${lib.optionalString stdenv.isLinux ''
      mv bin/share "$out/"
      mkdir -p "$overlay/share/gnome-shell/extensions"
      cp -R extensions/gnome/. "$overlay/share/gnome-shell/extensions/"
    ''}
    install -Dm644 LICENSE "$out/share/licenses/arcana-world/LICENSE"
    install -Dm644 LICENSE "$overlay/share/licenses/arcana-world-overlay/LICENSE"
    runHook postInstall
  '';
  postFixup = if stdenv.isLinux then ''
    patchelf --add-rpath '${runtimePath}' "$out/bin/libexec/arcana-world-gui"
    patchelf --add-rpath '${runtimePath}' "$overlay/libexec/arcana-world-overlay-gpui"
  '' else ''
    codesign --force --sign - "$out/bin/libexec/Arcana World.app"
    codesign --force --sign - "$overlay/libexec/${overlayApp}"
  '';
  meta = meta // { description = "Arcana World with terminal and native graphical interfaces"; outputsToInstall = [ "out" ]; };
}
