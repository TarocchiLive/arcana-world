{ pkgs, systems, version, vendorHash, rust }:
let
  inherit (pkgs) lib stdenv;
  linux = lib.optionals stdenv.isLinux;
  source = paths: lib.fileset.toSource { root = ../.; fileset = lib.fileset.unions paths; };
  goFiles = [ ../go.mod ../go.sum ../cmd ../internal ../LICENSE ];
  meta = {
    homepage = "https://github.com/TarocchiLive/arcana-world";
    license = lib.licenses.gpl3Only;
    platforms = systems;
    mainProgram = "arcana-world";
  };
  # 原生依赖的 lib/ 目录不能用 go mod vendor 收集，宿主和辅助程序共用模块代理。
  goPackage = args: pkgs.buildGoModule ({
    inherit version vendorHash;
    src = source goFiles;
    proxyVendor = true;
    overrideModAttrs = _: {
      name = "arcana-world-go-modules";
      src = source [ ../go.mod ../go.sum ];
    };
    env.CGO_ENABLED = "1";
    ldflags = [ "-s" "-w" ];
  } // args);
  overlay = goPackage {
    pname = "arcana-world-overlay-native";
    subPackages = [ "cmd/arcana-world-overlay" ];
    tags = linux [ "wayland" ];
    nativeBuildInputs = linux [ pkgs.pkg-config ];
    buildInputs = linux [ pkgs.wayland pkgs.pango pkgs.cairo ];
    postInstall = ''
      mv "$out/bin" "$out/libexec"
      install -Dm644 LICENSE "$out/share/licenses/arcana-world-overlay/LICENSE"
    '';
    meta = meta // { description = "Native click-through desktop text overlay"; };
  };
  gui = import ./gui.nix {
    inherit pkgs rust source goFiles linux meta version;
    inherit (overlay) goModules;
  };
  tts = import ./tts.nix { inherit pkgs goPackage source linux meta; };
  srt = "libsrt.${if stdenv.isDarwin then "dylib" else "so"}";
  all = pkgs.runCommand "arcana-world-${version}" {
    inherit version;
    meta = meta // { description = "Arcana World TUI and GUI with both overlays and speech helper"; };
  } ''
    # 入口解析真实路径后查找 libexec，主程序必须与辅助程序放在同一目录树。
    mkdir -p "$out/bin" "$out/share/licenses"
    cp -a ${gui}/bin/. "$out/bin/"
    chmod u+w "$out/bin" "$out/bin/libexec"
    cp -R ${overlay}/libexec/. ${tts}/bin/. "$out/bin/libexec/"
    cp -a ${gui.overlay}/libexec/. "$out/bin/libexec/"
    cp -R ${gui}/share/. "$out/share/"
    cp -R ${tts}/share/licenses/. "$out/share/licenses/"
    mkdir -p "$out/bin/lib"
    ln -s ${lib.getLib pkgs.srt}/lib/${srt} "$out/bin/lib/${srt}"
    ${lib.optionalString stdenv.isLinux ''
      cp -R ${gui.overlay}/share/gnome-shell "$out/share/"
    ''}
    "$out/bin/libexec/arcana-world-gui" --help
  '';
  app = package: program: { type = "app"; inherit program; meta.description = package.meta.description; };
  shell = args: pkgs.mkShell ({ CGO_ENABLED = "1"; GOFLAGS = "-mod=readonly"; } // args);
  # espeak-ng 的 -Wno-format 与 Nix 默认的 -Werror=format-security 冲突。
  speechEnv = { hardeningDisable = [ "format" ]; } // lib.optionalAttrs stdenv.isLinux {
    TTS_VULKAN_LIBRARY = "${lib.getLib pkgs.vulkan-loader}/lib/libvulkan.so.1";
  };
in {
  packages = {
    default = all;
    arcana-world = all;
    arcana-world-gui = gui;
    arcana-world-overlay-gpui = gui.overlay;
    arcana-world-overlay-native = overlay;
    arcana-world-tts = tts;
  };
  apps = rec {
    default = arcana-world;
    arcana-world = app all "${all}/bin/arcana-world";
    arcana-world-gui = app gui (toString (pkgs.writeShellScript "arcana-world-gui" ''
      exec ${gui}/bin/arcana-world --gui "$@"
    ''));
  };
  devShells = rec {
    default = arcana-world;
    arcana-world = shell (speechEnv // {
      inputsFrom = [ arcana-world-gui arcana-world-overlay-native arcana-world-tts ];
      packages = [ pkgs.git pkgs.protobuf pkgs.protoc-gen-go pkgs.protoc-gen-prost ];
    });
    arcana-world-gui = shell {
      inherit (gui) buildInputs;
      packages = [ pkgs.go rust pkgs.pkg-config pkgs.python3 ] ++ linux [
        pkgs.patchelf pkgs.xkeyboard-config pkgs.libxcursor pkgs.vulkan-loader pkgs.libglvnd
      ];
      shellHook = if stdenv.isDarwin then ''
        export DYLD_FALLBACK_LIBRARY_PATH="${lib.getLib pkgs.srt}/lib:''${DYLD_FALLBACK_LIBRARY_PATH:-$HOME/lib:/usr/local/lib:/usr/lib}"
      '' else ''
        export LD_LIBRARY_PATH="${gui.runtimePath}:${lib.getLib pkgs.srt}/lib''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
      '';
    };
    arcana-world-overlay-native = shell {
      inputsFrom = [ overlay ];
      packages = linux [ pkgs.python3 pkgs.patchelf pkgs.xkeyboard-config pkgs.fontconfig ];
      GOFLAGS = "-mod=readonly" + lib.optionalString stdenv.isLinux " -tags=wayland";
    };
    arcana-world-tts = shell (speechEnv // {
      packages = [ pkgs.go pkgs.cmake pkgs.ninja pkgs.python3 ] ++ linux [ pkgs.pkg-config pkgs.patchelf ];
      buildInputs = linux [ pkgs.alsa-lib pkgs.vulkan-loader ];
    });
  };
}
