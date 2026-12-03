#!/usr/bin/env bash
# Runs a nested compositor and plasmashell inside it, isolated from the real session
# (own DBus session, temporary XDG dirs, copies of the user's Plasma config).
# Usage: scripts/plasmashell-nested.sh <out-dir> <seconds> <compositor command...>
# Output: <out-dir>/plasmashell.log (WAYLAND_DEBUG), <out-dir>/compositor.log
set -euo pipefail

if [[ "${1:-}" != "--inner" ]]; then
  out=$(realpath -m "$1"); secs=$2; shift 2
  mkdir -p "$out"/{config,data,cache,state}
  for f in plasma-org.kde.plasma.desktop-appletsrc plasmashellrc kdeglobals; do
    [[ -f ~/.config/$f ]] && cp ~/.config/"$f" "$out/config/"
  done
  run=$(mktemp -d "${XDG_RUNTIME_DIR:?}/kwmt.XXXX")
  unit=kwm-nested-$$
  trap 'systemctl --user stop "$unit.scope" 2>/dev/null || true; rm -rf "$run"' EXIT
  hostwl="$XDG_RUNTIME_DIR/${WAYLAND_DISPLAY:?}"
  # The scope holds every process started here, including services the private bus
  # activates, so stopping it leaves nothing behind.
  systemd-run --user --scope --quiet --unit "$unit" -- \
    dbus-run-session -- "$0" --inner "$out" "$secs" "$run" "$hostwl" "$@" \
    >"$out/session.log" 2>&1 </dev/null || true
  echo "bound globals:"
  grep -oE 'wl_registry#[0-9]+\.bind\([0-9]+, "[a-z_0-9]+"' "$out/plasmashell.log" \
    | sed -E 's/.*"([a-z_0-9]+)"/  \1/' | sort -u
  exit 0
fi

shift
out=$1 secs=$2 run=$3 hostwl=$4; shift 4
export XDG_CONFIG_HOME=$out/config XDG_DATA_HOME=$out/data XDG_CACHE_HOME=$out/cache \
  XDG_STATE_HOME=$out/state XDG_RUNTIME_DIR=$run WAYLAND_DISPLAY=$hostwl
unset DISPLAY

"$@" >"$out/compositor.log" 2>&1 &
comp=$!
for _ in $(seq 50); do
  sock=$(ls "$run" | grep -E '^wayland-[0-9]+$' | head -1 || true)
  [[ -n "$sock" ]] && break
  sleep 0.2
done
[[ -n "${sock:-}" ]] || { echo "compositor did not open a socket" >&2; kill $comp; exit 1; }

WAYLAND_DISPLAY=$sock QT_QPA_PLATFORM=wayland WAYLAND_DEBUG=1 \
  timeout "$secs" plasmashell --no-respawn >"$out/plasmashell.out" 2>"$out/plasmashell.log" || true
kill $comp 2>/dev/null || true
