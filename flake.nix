{
  description = "kwm: a tiling Wayland compositor that replaces KWin in KDE Plasma";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    {
      self,
      nixpkgs,
      crane,
    }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      runtimeLibs =
        pkgs: with pkgs; [
          wayland
          libxkbcommon
          libinput
          libgbm
          libdrm
          libglvnd
          mesa
          seatd
          systemdLibs
          pixman
          pipewire
          dbus
        ];

      kwmFor =
        pkgs:
        let
          craneLib = crane.mkLib pkgs;
          libPath = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          common = {
            pname = "kwm";
            version = "0.0.1";
            # Only what the Rust build reads, so edits to docs or scripts do not rebuild.
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./crates
              ];
            };
            strictDeps = true;
            nativeBuildInputs = with pkgs; [
              pkg-config
              rustPlatform.bindgenHook
            ];
            buildInputs = runtimeLibs pkgs;
          };
          # Dependencies are built once and reused until Cargo.lock changes.
          cargoArtifacts = craneLib.buildDepsOnly common;
        in
        craneLib.buildPackage (
          common
          // {
            inherit cargoArtifacts;
            # Tests run in CI and with `cargo test`; the package only builds.
            doCheck = false;
            cargoExtraArgs = "--locked --bin kwm";
            # X11 programs: kwm starts this xwayland-satellite when the first one opens.
            KWM_XWAYLAND_SATELLITE = "${pkgs.xwayland-satellite}/bin/xwayland-satellite";
            # The login screen's "Plasma (kwm)" session.
            postInstall = ''
              install -Dm755 ${./scripts/startplasma-kwm} $out/bin/startplasma-kwm
              sed -i "1s|.*|#!${pkgs.runtimeShell}|" $out/bin/startplasma-kwm
              install -Dm644 ${./data/plasma-kwm.desktop} $out/share/wayland-sessions/plasma-kwm.desktop
              substituteInPlace $out/share/wayland-sessions/plasma-kwm.desktop --subst-var out
            '';
            postFixup = ''
              patchelf --add-rpath ${libPath} $out/bin/kwm
            '';
            passthru.providedSessions = [ "plasma-kwm" ];
            meta = {
              description = "Tiling Wayland compositor for KDE Plasma";
              license = pkgs.lib.licenses.gpl3Plus;
              mainProgram = "kwm";
            };
          }
        );
    in
    {
      packages = forAll (pkgs: {
        default = kwmFor pkgs;
      });

      # programs.kwm.enable = true adds "Plasma (kwm)" to the login screen; Plasma 6 must be on.
      nixosModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        {
          options.programs.kwm = {
            enable = lib.mkEnableOption "the kwm compositor and its Plasma session";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
              description = "The kwm package.";
            };
          };
          config = lib.mkIf config.programs.kwm.enable {
            environment.systemPackages = [ config.programs.kwm.package ];
            services.displayManager.sessionPackages = [ config.programs.kwm.package ];
          };
        };

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = with pkgs; [
            pkg-config
            rustPlatform.bindgenHook
          ];
          buildInputs = runtimeLibs pkgs;
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            cargo-nextest
            wayland-utils
            foot
            xwayland-satellite
          ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          RUST_SRC_PATH = "${pkgs.rustPlatform.rustLibSrc}";
        };
      });

      formatter = forAll (pkgs: pkgs.nixfmt);
    };
}
