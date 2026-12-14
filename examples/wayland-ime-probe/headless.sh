#!/bin/sh
# Run as an unprivileged user with a prebuilt probe and Sway on PATH.
set -eu
probe=${1:-target/debug/wayland-ime-probe}
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK
runtime=$(mktemp -d)
export XDG_RUNTIME_DIR="$runtime"
printf 'output * mode 640x480\n' > "$runtime/config"
WLR_BACKENDS=headless WLR_RENDERER=pixman sway -c "$runtime/config" >"$runtime/log" 2>&1 &
pid=$!
cleanup() {
    kill "$pid" 2>/dev/null || true
    wait "$pid" || true
    rm -f "$runtime/config" "$runtime/log"
    rmdir "$runtime"
}
trap cleanup EXIT
for i in $(seq 1 100); do
    for socket in "$runtime"/wayland-*; do
        if [ -S "$socket" ] && [ -S "$runtime"/sway-ipc.*.sock ]; then
            timeout 5 swaymsg -s "$runtime"/sway-ipc.*.sock seat seat1 fallback true >/dev/null
            WAYLAND_DISPLAY=${socket##*/} WAYLAND_DEBUG=client timeout 15 "$probe" --headless
            exit 0
        fi
    done
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.05
done
cat "$runtime/log" >&2
exit 1
