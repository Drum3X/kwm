# kwm: agent rules

kwm is a Rust + Smithay Wayland compositor that replaces KWin in KDE Plasma. All code is written by AI agents; the owner does not write or review code. They decide, test the result by hand at the end of each stage and approve. Read `docs/ROADMAP.md` (the plan) and `docs/research/` before starting work.

## Working rules

- Work inside the dev shell: `nix develop -c <command>`.
- Before calling anything done, run all of these and make them pass: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Run `nix build .#default` when dependencies or the flake change.
- Every change needs evidence. Layout logic gets unit and property tests. Compositor behaviour gets an integration test or a nested run, with a screenshot when it is visual. "It compiles" is not evidence.
- `kwm-layout` stays free of Wayland and Smithay types. It works with plain rectangles and is the most heavily tested crate.
- KDE protocol bindings are generated from the `plasma-wayland-protocols` XML in nixpkgs, not taken from the `wayland-protocols-plasma` crate (its protocols are outdated; see `docs/research/01-plasmashell-protokolleri.md`).
- For KWin behaviour, read KWin's source at the Plasma version in `flake.lock` and copy the behaviour; do not guess.
- Never touch the user's running session: nested tests use their own DBus session and temporary XDG dirs (`scripts/plasmashell-nested.sh`). Never write to the real `~/.config`.
- Keep comments to what the code cannot say itself.
- Docs in `docs/` are written in Turkish, in plain language. Code, identifiers, commit messages and this file are in English.
- Commit and push on your own, without asking, once the checks above pass: one commit per finished, tested piece of work, pushed to `origin main` (owner's standing rule, 2026-12-03). Never force-push or rewrite pushed history.
- GitHub CI runs only for finished stages, not on every push (owner's rule, 2026-12-04). When a whole stage of `docs/ROADMAP.md` is done and approved, tag that commit `stage-N` and push the tag; that runs CI. Until then the local checks above are the gate.
- After each finished piece, also write the manual test steps in the chat reply, not only in `docs/DENEME.md` (owner's rule, 2026-12-04).

## Layout

- `crates/kwm-layout`: layout engine (scrolling, strip, master, dwindle, monocle; workspaces and the floating layer)
- `crates/kwm-anim`: spring animations (pure, clock passed in); `kwm-compositor/src/anim.rs` draws windows at their animated places while input uses the targets
- `crates/kwm-config`: config file and hot reload
- `crates/kwm-compositor`: the `kwm` binary (Smithay)
- `crates/kwm-kde`: KDE Wayland protocols and KWin-compatible DBus services
- `crates/kwm-ipc`: `kwm msg` IPC
- `scripts/`: test and development helpers
