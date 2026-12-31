#!/usr/bin/env bash
# Checks that each set of features that `mikui` refuses fails with its message,
# and with no other error. Needs the wasm32-unknown-unknown target.
#
#   scripts/check-renderer-features.sh
set -uo pipefail
cd "$(dirname "$0")/.."

status=0
both='the features `web` and `console` cannot both be enabled'
wasm='on wasm32 the only renderer is `web`'

# refused <message> <cargo check arguments>
refused() {
    local message=$1 out
    shift
    echo "== cargo check -p mikui $*"
    if out=$(cargo check -p mikui --locked --color never "$@" 2>&1); then
        echo "FAIL: it compiled"
        status=1
        return
    fi
    echo "$out" | sed -n '/^error/,$p'
    if ! grep -qF "$message" <<<"$out"; then
        echo "FAIL: the message is missing: $message"
        status=1
    fi
    # The refusal and Cargo's "could not compile" line, and nothing else.
    if [ "$(grep -c '^error' <<<"$out")" -ne 2 ]; then
        echo "FAIL: other errors beside the refusal"
        status=1
    fi
}

refused "$both" --no-default-features --features web,console
refused "$both" --features web,console
target=(--target wasm32-unknown-unknown)
refused "$both" "${target[@]}" --no-default-features --features web,console
refused "$wasm" "${target[@]}"
refused "$wasm" "${target[@]}" --no-default-features --features wgpu
refused "$wasm" "${target[@]}" --no-default-features --features console
refused "$wasm" "${target[@]}" --features console

[ "$status" -eq 0 ] && echo "all refused sets fail with their message"
exit "$status"
