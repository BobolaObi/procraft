{
  description = "ProCraft: paint, draw and sketch";

  # `nix flake update` before a release, where there is a Nix: the system's GPU driver is loaded
  # into the app, and may need a C library as new as the one it was built with
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      # the systems the releases have an archive for
      eachSystem = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = eachSystem (system: {
        default = nixpkgs.legacyPackages.${system}.callPackage ./packaging/nix/package.nix { };
      });

      apps = eachSystem (system: {
        default = {
          type = "app";
          program = nixpkgs.lib.getExe self.packages.${system}.default;
          meta.description = "Start ProCraft";
        };
      });

      # pkgs.procraft, built with the packages of the system it is added to
      overlays.default = final: _: {
        procraft = final.callPackage ./packaging/nix/package.nix { };
      };
    };
}
