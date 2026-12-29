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
      perSystem = nixpkgs.lib.genAttrs systems (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in
        import ./nix {
          inherit pkgs systems;
          version = "0.4.8";
          vendorHash = "sha256-pczP2+cgD4jM1R+HnSOEL9PqIaquqJ8yU9LT3PIhtlI=";
          rust = (rust-overlay.lib.mkRustBin { } pkgs).fromRustupToolchainFile ./rust-toolchain.toml;
        });
    in {
      packages = builtins.mapAttrs (_: outputs: outputs.packages) perSystem;
      apps = builtins.mapAttrs (_: outputs: outputs.apps) perSystem;
      checks = builtins.mapAttrs (_: outputs: removeAttrs outputs.packages [ "default" ]) perSystem;
      devShells = builtins.mapAttrs (_: outputs: outputs.devShells) perSystem;
    };
}
