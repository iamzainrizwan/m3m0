#!/usr/bin/env bash
# Render preview frames without opening a window on any real monitor.
#   scripts/preview.sh OUTDIR [M3M0_OPEN] [M3M0_KEYS]
# m3m0 runs inside a headless gnome-shell (one 1706x1066 virtual monitor, the
# laptop's size in points) on a private D-Bus, with throwaway XDG dirs so the
# nested shell never reads or writes the real dconf, extensions or caches.
# Nothing shows on screen. Last frame: OUTDIR/09.png.
set -euo pipefail
out=$(realpath -m "${1:?outdir}"); mkdir -p "$out"; rm -f "$out"/*.png
cd "$(dirname "$0")/.."
app=$PWD/target/release/m3m0
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
sock="m3m0-preview-$$"
for attempt in 1 2; do
env -u DISPLAY -u WAYLAND_DISPLAY \
  XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" \
  timeout $(( ${M3M0_TIMEOUT:-30} + 15 )) dbus-run-session -- sh -c '
  gnome-shell --headless --no-x11 --virtual-monitor 1706x1066 --wayland-display "$1" >/dev/null 2>&1 &
  shell=$!
  for i in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/$1" ] && break; sleep 0.2; done
  WAYLAND_DISPLAY="$1" M3M0_SHOTS="$2" M3M0_OPEN="$3" M3M0_OPEN_ID="$4" M3M0_KEYS="$5" timeout "$6" "$7" >/dev/null 2>&1 || true
  kill $shell 2>/dev/null; wait $shell 2>/dev/null || true
' sh "$sock" "$out" "${2:-}" "${M3M0_OPEN_ID:-}" "${3:-}" "${M3M0_TIMEOUT:-30}" "$app" >/dev/null 2>&1 || true
ls "$out"/*.png >/dev/null 2>&1 && break
done
ls "$out"/*.png >/dev/null 2>&1 || echo "preview: no frame captured (headless gnome-shell or the app failed)" >&2
