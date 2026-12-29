{
  description = "Arcana World: a terminal and native desktop client for Bilibili Live";

  # 具体修订和内容哈希由 flake.lock 固定。
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs =
    { self, nixpkgs, rust-overlay }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      guiEnv = pkgs: let
        rust = (rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchainFile ./rust-toolchain.toml;
        linux = pkgs.stdenv.isLinux;
      in {
        nativeBuildInputs = [ pkgs.go rust pkgs.pkg-config ];
        buildInputs = pkgs.lib.optionals linux [
          pkgs.fontconfig pkgs.freetype pkgs.libx11 pkgs.libxcb pkgs.libxkbcommon pkgs.wayland
        ];
        # WGPU 和窗口后端按需加载这些库，链接器无法自动保留其搜索路径。
        runtimePath = pkgs.lib.makeLibraryPath (pkgs.lib.optionals linux [
          pkgs.vulkan-loader pkgs.libglvnd pkgs.wayland pkgs.libxcursor pkgs.libxkbcommon
        ]);
      };
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          vendorHash = "sha256-pczP2+cgD4jM1R+HnSOEL9PqIaquqJ8yU9LT3PIhtlI=";
          goSources = pkgs.lib.fileset.unions [
            ./go.mod ./go.sum ./cmd ./internal ./LICENSE
          ];
          gui = guiEnv pkgs;
        in
        rec {
          default = arcana-world-desktop;
          arcana-world = pkgs.buildGoModule rec {
            pname = "arcana-world";
            version = "0.4.8";

            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                goSources
                ./scripts/build-tts-native.py
                ./scripts/tts-native
              ];
            };

            inherit vendorHash;
            proxyVendor = true;
            subPackages = [ "cmd/arcana-world" ];
            env.CGO_ENABLED = "0";
            ldflags = [
              "-s"
              "-w"
              "-X main.version=${version}"
            ];

            checkPhase = ''
              runHook preCheck
              go test ./...
              runHook postCheck
            '';

            postInstall = ''
              install -Dm644 LICENSE "$out/share/licenses/arcana-world/LICENSE"
            '';

            meta = {
              description = "A lightweight TUI alternative to bilibili LiveHime";
              homepage = "https://github.com/TarocchiLive/arcana-world";
              license = pkgs.lib.licenses.gpl3Only;
              mainProgram = "arcana-world";
              platforms = systems;
            };
          };
          arcana-world-gui = pkgs.stdenv.mkDerivation {
            pname = "arcana-world-gui";
            inherit (arcana-world) version;
            # 托盘、窗口和精美浮层共用 Cargo 缓存，浮层独立输出，不进入仅原生版的运行时闭包。
            outputs = [ "out" "overlay" ];
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                # 两端生成的协议代码随源码构建，不需要 protoc。
                goSources ./scripts/build.sh ./scripts/deploy-gpui.py ./scripts/runtime_files.py
                ./Cargo.toml ./Cargo.lock ./rust-toolchain.toml ./crates ./extensions/gnome
              ];
            };
            nativeBuildInputs = gui.nativeBuildInputs ++ [ pkgs.rustPlatform.cargoSetupHook pkgs.python3 ]
              ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.patchelf ];
            inherit (gui) buildInputs;
            cargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ./Cargo.lock; };
            # 让 Apple 着色器构建脚本直接找到相邻的 gpui 源码，避免离线解析另一份 Cargo.lock。
            postPatch = pkgs.lib.optionalString pkgs.stdenv.isDarwin ''
              mv "$cargoDepsCopy"/gpui-[0-9]* "$cargoDepsCopy/gpui"
            '';
            env = {
              CGO_ENABLED = "1";
              GOTOOLCHAIN = "local";
              GOPROXY = "file://${arcana-world.goModules}";
              GOSUMDB = "off";
              CARGO_NET_OFFLINE = "true";
            };
            buildPhase = ''
              runHook preBuild
              export HOME="$TMPDIR" CARGO_BUILD_JOBS="$NIX_BUILD_CORES"
              # Nix 通过 store 引用提供运行库，不复制便携包的动态库和系统数据。
              export GPUI_SYSTEM_RUNTIME=1
              VERSION="$version" bash scripts/build.sh gui
              OUT_DIR=overlay-build bash scripts/build.sh overlay-gpui
              runHook postBuild
            '';
            doCheck = true;
            checkPhase = ''
              runHook preCheck
              bash scripts/build.sh check-gui
              bin/arcana-world --help 2>&1 | grep -E -- '^[[:space:]]+--?gui([[:space:]]|$)'
              bin/libexec/arcana-world-gui --help
              overlay-build/libexec/"${pkgs.lib.optionalString pkgs.stdenv.isDarwin "Arcana World Elegant Overlay.app/Contents/MacOS/"}arcana-world-overlay-gpui" -help
              runHook postCheck
            '';
            installPhase = ''
              runHook preInstall
              install -Dm755 bin/arcana-world "$out/bin/arcana-world"
              cp -a bin/libexec "$out/bin/"
              ${pkgs.lib.optionalString pkgs.stdenv.isLinux ''
                cp -R bin/share "$out/"
              ''}
              install -Dm644 LICENSE "$out/share/licenses/arcana-world/LICENSE"
              mkdir -p "$overlay"
              cp -a overlay-build/libexec "$overlay/"
              ${pkgs.lib.optionalString pkgs.stdenv.isLinux ''
                mkdir -p "$overlay/share/gnome-shell/extensions"
                cp -R extensions/gnome/. "$overlay/share/gnome-shell/extensions/"
              ''}
              install -Dm644 LICENSE "$overlay/share/licenses/arcana-world-overlay/LICENSE"
              runHook postInstall
            '';
            postFixup = if pkgs.stdenv.isLinux then ''
              patchelf --add-rpath '${gui.runtimePath}' "$out/bin/libexec/arcana-world-gui"
              patchelf --add-rpath '${gui.runtimePath}' "$overlay/libexec/arcana-world-overlay-gpui"
            '' else ''
              codesign --force --sign - "$out/bin/libexec/Arcana World.app"
              codesign --force --sign - "$overlay/libexec/Arcana World Elegant Overlay.app"
            '';
            meta = arcana-world.meta // {
              description = "Arcana World with terminal and native graphical interfaces";
              outputsToInstall = [ "out" ];
            };
          };
          arcana-world-overlay-gpui = arcana-world-gui.overlay;
          arcana-world-overlay-native = pkgs.buildGoModule {
            pname = "arcana-world-overlay-native";
            inherit (arcana-world) version src;
            inherit vendorHash;
            proxyVendor = true;
            subPackages = [ "cmd/arcana-world-overlay" ];
            env.CGO_ENABLED = "1";
            tags = pkgs.lib.optionals pkgs.stdenv.isLinux [ "wayland" ];
            nativeBuildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.pkg-config ];
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.wayland
              pkgs.pango
              pkgs.cairo
            ];
            ldflags = [ "-s" "-w" ];
            postInstall = ''
              mkdir -p "$out/libexec"
              mv "$out/bin/arcana-world-overlay" "$out/libexec/arcana-world-overlay"
              rmdir "$out/bin"
              install -Dm644 LICENSE "$out/share/licenses/arcana-world-overlay/LICENSE"
            '';
            meta = {
              description = "Native click-through desktop text overlay";
              homepage = "https://github.com/TarocchiLive/arcana-world";
              license = pkgs.lib.licenses.gpl3Only;
              mainProgram = "arcana-world";
              platforms = systems;
            };
          };
          arcana-world-tts = let
            sources = builtins.fromJSON (builtins.readFile ./scripts/tts-native/sources.json);
            goos = if pkgs.stdenv.isDarwin then "darwin" else "linux";
            goarch = if pkgs.stdenv.hostPlatform.isAarch64 then "arm64" else "amd64";
            ortName = if pkgs.stdenv.isDarwin then "onnxruntime-osx-arm64"
              else if pkgs.stdenv.hostPlatform.isAarch64 then "onnxruntime-linux-aarch64"
              else "onnxruntime-linux-x86_64";
            fetch = spec: pkgs.fetchurl { inherit (spec) url sha256; };
            unpack = name: spec: pkgs.runCommand "tts-source-${name}" {
              nativeBuildInputs = [ pkgs.unzip ];
            } ''
              mkdir unpack
              cd unpack
              ${if pkgs.lib.hasSuffix ".zip" spec.url then
                "unzip -q ${fetch spec}" else "tar -xf ${fetch spec}"}
              roots=(*)
              test "''${#roots[@]}" -eq 1
              cp -R "''${roots[0]}" "$out"
            '';
            dependencies = pkgs.lib.filterAttrs (name: _: 
              !(pkgs.lib.hasPrefix "onnxruntime-" name) || name == ortName
            ) sources.dependencies;
          in pkgs.buildGoModule {
            pname = "arcana-world-tts";
            inherit (arcana-world) version src;
            inherit vendorHash;
            # 原生模块的 lib/ 目录不是 Go package，不能使用 go mod vendor。
            proxyVendor = true;
            subPackages = [ "cmd/arcana-world-tts" ];
            env.CGO_ENABLED = "1";
            tags = [ "tts" ];
            nativeBuildInputs = [ pkgs.cmake pkgs.ninja pkgs.python3 ] ++ pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.pkg-config pkgs.autoPatchelfHook
            ];
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.alsa-lib pkgs.stdenv.cc.cc.lib
            ];
            # Vulkan 由插件动态加载，常规 ELF 依赖扫描无法发现。
            runtimeDependencies = pkgs.lib.optionals pkgs.stdenv.isLinux [ (pkgs.lib.getLib pkgs.vulkan-loader) ];
            dontUseCmakeConfigure = true;
            # espeak-ng 以 -Wno-format 编译，与 Nix 默认的 -Werror=format-security 冲突。
            hardeningDisable = [ "format" ];
            # 依赖下载只需 Go 模块；默认会继承 preBuild，在依赖派生中重复构建原生库。
            overrideModAttrs = _: { preBuild = ""; };
            preBuild = ''
              mkdir -p "$TMPDIR/tts-deps" "$TMPDIR/tts-stage"
              ${pkgs.lib.concatStringsSep "\n" (pkgs.lib.mapAttrsToList (name: spec: ''
                cp -R ${unpack name spec} "$TMPDIR/tts-deps/${spec.cmake_name}"
              '') dependencies)}
              chmod -R u+w "$TMPDIR/tts-deps"
              TTS_SHERPA_SOURCE=${unpack "sherpa" sources.sherpa} \
              TTS_NATIVE_DEPS_DIR="$TMPDIR/tts-deps" \
              TTS_WEBGPU_PACKAGE=${fetch sources.webgpu} \
              BUILD_JOBS="$NIX_BUILD_CORES" \
                python3 scripts/build-tts-native.py "$TMPDIR/tts-build" "$TMPDIR/tts-stage" ${goos} ${goarch}
            '';
            ldflags = [ "-s" "-w" ];
            checkPhase = ''
              runHook preCheck
              go test -tags tts ./internal/tts/... ./cmd/arcana-world-tts
              runHook postCheck
            '';
            postInstall = let
              platform = if pkgs.stdenv.isDarwin then "macos" else "linux";
            in ''
              module="$(go env GOMODCACHE)/github.com/k2-fsa/sherpa-onnx-go-${platform}@v1.13.8"
              install -Dm644 "$module/LICENSE" "$out/share/licenses/tts/sherpa-onnx-LICENSE"
              cp -R "$TMPDIR/tts-stage/." "$out/bin/"
              cp -R "$out/bin/licenses/tts/." "$out/share/licenses/tts/"
              rm -rf "$out/bin/licenses"
              ${pkgs.lib.optionalString pkgs.stdenv.isLinux ''
                chmod u+w "$out/bin/"*.so
                # 去掉构建目录和模块缓存的 RPATH；系统库由 autoPatchelfHook 随后补齐。
                for binary in "$out/bin/arcana-world-tts" "$out/bin/"*.so; do
                  patchelf --set-rpath '$ORIGIN' "$binary"
                done
              ''}
              ${pkgs.lib.optionalString pkgs.stdenv.isDarwin ''
                chmod u+w "$out/bin/"*.dylib
                for binary in "$out/bin/arcana-world-tts" "$out/bin/"*.dylib; do
                  install_name_tool -change @rpath/libsherpa-onnx-c-api.dylib @loader_path/libsherpa-onnx-c-api.dylib "$binary"
                  install_name_tool -change @rpath/libonnxruntime.dylib @loader_path/libonnxruntime.dylib "$binary"
                  codesign --force --sign - "$binary"
                done
              ''}
            '';
            meta = arcana-world.meta // {
              description = "Speech helper for audio playback and local MeloTTS, Kokoro, and Piper voices on GPU or CPU";
              mainProgram = "arcana-world-tts";
            };
          };
          arcana-world-desktop-native = pkgs.runCommand "arcana-world-desktop-native-${arcana-world.version}" {
            meta = arcana-world.meta // {
              description = "Arcana World TUI and GUI with native overlay and speech helper";
            };
          } ''
            # 与 scripts/build.sh 使用的便携发行包布局保持一致。
            mkdir -p "$out/bin" "$out/share/licenses"
            cp -a ${arcana-world-gui}/bin/. "$out/bin/"
            chmod u+w "$out/bin" "$out/bin/libexec"
            install -Dm755 ${arcana-world-overlay-native}/libexec/arcana-world-overlay "$out/bin/libexec/arcana-world-overlay"
            cp -R ${arcana-world-tts}/bin/. "$out/bin/libexec/"
            cp -R ${arcana-world-tts}/share/licenses/. "$out/share/licenses/"
            mkdir -p "$out/bin/lib"
            ln -s ${pkgs.lib.getLib pkgs.srt}/lib/libsrt.${if pkgs.stdenv.isDarwin then "dylib" else "so"} \
              "$out/bin/lib/libsrt.${if pkgs.stdenv.isDarwin then "dylib" else "so"}"
            cp -R ${arcana-world-gui}/share/. "$out/share/"
          '';
          arcana-world-desktop = pkgs.runCommand "arcana-world-desktop-${arcana-world.version}" {
            meta = arcana-world.meta // { description = "Arcana World TUI and GUI with both overlays and speech helper"; };
          } ''
            mkdir -p "$out/bin/libexec"
            cp -a ${arcana-world-desktop-native}/bin/. "$out/bin/"
            chmod u+w "$out/bin/libexec"
            cp -a ${arcana-world-overlay-gpui}/libexec/. "$out/bin/libexec/"
            mkdir -p "$out/share"
            cp -R ${arcana-world-desktop-native}/share/. "$out/share/"
            ${pkgs.lib.optionalString pkgs.stdenv.isLinux ''
              cp -R ${arcana-world-overlay-gpui}/share/gnome-shell "$out/share/"
            ''}
            "$out/bin/libexec/arcana-world-gui" --help
          '';
        }
      );

      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          gui = guiEnv pkgs;
          guiShell = pkgs.lib.optionalAttrs pkgs.stdenv.isLinux {
            shellHook = ''
              export LD_LIBRARY_PATH="${gui.runtimePath}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
            '';
          };
          # 构建语音原生库的 shell 共用：espeak-ng 以 -Wno-format 编译，与 Nix 默认的
          # -Werror=format-security 冲突；预编译依赖包面向 Ubuntu/macOS/Windows 工具链，Nix 环境始终从源码构建。
          ttsShellEnv = {
            hardeningDisable = [ "format" ];
            NATIVE_DEPS = "source";
          } // pkgs.lib.optionalAttrs pkgs.stdenv.isLinux {
            # 便携部署显式收集 dlopen 依赖。
            TTS_VULKAN_LIBRARY = "${pkgs.lib.getLib pkgs.vulkan-loader}/lib/libvulkan.so.1";
          };
        in
        rec {
          default = pkgs.mkShell (ttsShellEnv // {
            inputsFrom = [
              arcana-world-overlay-gpui
              arcana-world-overlay-native
              arcana-world-tts
            ];
            packages = [ pkgs.go pkgs.cmake pkgs.python3 pkgs.pkg-config ];
            CGO_ENABLED = "1";
            GOFLAGS = "-mod=readonly";
          });
          arcana-world-gui = pkgs.mkShell (guiShell // {
            inherit (gui) nativeBuildInputs buildInputs;
            packages = [ pkgs.python3 ];
            CGO_ENABLED = "1";
            GOFLAGS = "-mod=readonly";
          });
          arcana-world-overlay-gpui = pkgs.mkShell {
            inputsFrom = [ arcana-world-gui ];
            packages = pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.patchelf pkgs.xkeyboard_config
            ];
            CGO_ENABLED = "1";
            GOFLAGS = "-mod=readonly";
          };
          arcana-world = pkgs.mkShell {
            packages = [ pkgs.go ];
            CGO_ENABLED = "0";
            GOFLAGS = "-mod=readonly";
          };
          arcana-world-overlay-native = pkgs.mkShell {
            packages = [ pkgs.go ] ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.pkg-config pkgs.python3 pkgs.patchelf ];
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [
              pkgs.wayland
              pkgs.pango
              pkgs.cairo
              pkgs.xkeyboard_config
              pkgs.fontconfig
            ];
            CGO_ENABLED = "1";
            GOFLAGS = "-mod=readonly" + pkgs.lib.optionalString pkgs.stdenv.isLinux " -tags=wayland";
          };
          arcana-world-tts = pkgs.mkShell (ttsShellEnv // {
            packages = [ pkgs.go pkgs.cmake pkgs.ninja pkgs.python3 ]
              ++ pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.pkg-config pkgs.patchelf ];
            buildInputs = pkgs.lib.optionals pkgs.stdenv.isLinux [ pkgs.alsa-lib pkgs.vulkan-loader ];
            CGO_ENABLED = "1";
            GOFLAGS = "-mod=readonly";
          });
        }
      );

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/arcana-world";
          meta.description = self.packages.${system}.default.meta.description;
        };
        arcana-world-gui = let
          gui = self.packages.${system}.arcana-world-gui;
          launcher = nixpkgs.legacyPackages.${system}.writeShellScript "arcana-world-gui" ''
            exec ${gui}/bin/arcana-world --gui "$@"
          '';
        in {
          type = "app";
          program = "${launcher}";
          meta.description = gui.meta.description;
        };
        arcana-world-desktop = {
          type = "app";
          program = "${self.packages.${system}.arcana-world-desktop}/bin/arcana-world";
          meta.description = self.packages.${system}.arcana-world-desktop.meta.description;
        };
      });

      checks = forAllSystems (system: {
        inherit (self.packages.${system}) arcana-world arcana-world-gui arcana-world-overlay-native
          arcana-world-overlay-gpui arcana-world-tts arcana-world-desktop-native arcana-world-desktop;
      });
    };
}
