{
  description = "papyros – Markdown + components + CSS -> print-ready PDF (PDF/A, PDF/UA, ZUGFeRD/XRechnung)";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      lib = nixpkgs.lib;
      systems = [ "aarch64-darwin" "x86_64-darwin" "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      version = (lib.importTOML ./Cargo.toml).workspace.package.version;

      # Nur was der Rust-Build braucht: Änderungen an Beispielen, Editor-Plugin,
      # Skripten oder Doku lösen keinen Neubau aus.
      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./Cargo.toml
          ./Cargo.lock
          ./crates
        ];
      };

      mkPapyros = pkgs: pkgs.rustPlatform.buildRustPackage {
        pname = "papyros";
        inherit version src;
        cargoLock.lockFile = ./Cargo.lock;
        # Nur die CLI (enthält den Language Server als `papyros lsp`); die WASM-Crate bleibt außen vor.
        cargoBuildFlags = [ "-p" "papyros-cli" ];
        # Die Testsuite (≈500 Tests, viele komplette PDF-Builds) läuft in CI und per `cargo test`;
        # bei der Installation würde sie den Build nur vervielfachen.
        doCheck = false;
        meta = {
          description = "Build print-ready PDFs from Markdown, components and CSS";
          homepage = "https://github.com/LukasLow/papyros";
          license = with lib.licenses; [ mit asl20 ];
          mainProgram = "papyros";
          platforms = systems;
        };
      };
    in
    {
      packages = forAllSystems (pkgs: rec {
        papyros = mkPapyros pkgs;
        default = papyros;
      });

      apps = forAllSystems (pkgs: rec {
        papyros = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.papyros;
        };
        default = papyros;
      });

      overlays.default = final: _prev: { papyros = mkPapyros final; };

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.papyros ];
          packages = with pkgs; [ rust-analyzer clippy rustfmt ];
        };
      });
    };
}
