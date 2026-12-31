{
  description = "Arcana World: a terminal and native desktop client for Bilibili Live";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      mkOutputs = pkgs: import ./nix {
        inherit pkgs systems;
        version = "0.5.0-alpha.1";
        vendorHash = "sha256-wxfdDIvDxeuwCoFb2Wpa1UNfx3u/KwxCRsdxry/O9vU=";
        rust = (rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchainFile ./rust-toolchain.toml;
      };
      perSystem = nixpkgs.lib.genAttrs systems (system: mkOutputs nixpkgs.legacyPackages.${system});
    in {
      overlays.default = final: _: {
        inherit ((mkOutputs final).packages) arcana-world;
      };
      packages = builtins.mapAttrs (_: outputs: outputs.packages) perSystem;
      apps = builtins.mapAttrs (_: outputs: outputs.apps) perSystem;
      checks = builtins.mapAttrs (_: outputs: removeAttrs outputs.packages [ "default" ]) perSystem;
      devShells = builtins.mapAttrs (_: outputs: outputs.devShells) perSystem;
    };
}
