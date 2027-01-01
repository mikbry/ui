#!/usr/bin/env bash
# Runs view_focus.mjs for the DOM and for the canvas. Needs Node, Chrome, the
# wasm-bindgen of Cargo.lock (on PATH or fetched by wasm-pack) and a driver:
# the one at CHROMEDRIVER_REMOTE, or else $CHROMEWEBDRIVER/chromedriver.
set -euo pipefail
cd "$(dirname "$0")/../../.."

version="$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')"
bindgen=
for candidate in "$(command -v wasm-bindgen || true)" \
  "$HOME"/.cache/.wasm-pack/wasm-bindgen-*/wasm-bindgen \
  "$HOME"/Library/Caches/.wasm-pack/wasm-bindgen-*/wasm-bindgen; do
  if [ -x "$candidate" ] && [ "$("$candidate" --version)" = "wasm-bindgen $version" ]; then
    bindgen="$candidate"
    break
  fi
done
[ -n "$bindgen" ] || { echo "no wasm-bindgen $version" >&2; exit 1; }

work="$(mktemp -d)"
driver=
trap '[ -z "$driver" ] || kill "$driver"; rm -rf "$work"' EXIT

cargo test --locked --target wasm32-unknown-unknown -p mikui-web --features webgpu \
  --test view_focus_dom --test view_focus_canvas --no-run --message-format=json >"$work/build.json"

if [ -z "${CHROMEDRIVER_REMOTE:-}" ]; then
  "${CHROMEWEBDRIVER:?set CHROMEDRIVER_REMOTE or CHROMEWEBDRIVER}/chromedriver" --port=9515 >"$work/driver.log" 2>&1 &
  driver=$!
  export CHROMEDRIVER_REMOTE=http://127.0.0.1:9515
  curl --silent --fail --retry 20 --retry-delay 1 --retry-connrefused "$CHROMEDRIVER_REMOTE/status" >/dev/null
fi

failed=0
for host in dom canvas; do
  wasm="$(node -e '
    const [file, name] = process.argv.slice(1);
    for (const line of require("fs").readFileSync(file, "utf8").split("\n").filter(Boolean)) {
      const { target, executable } = JSON.parse(line);
      if (target?.name === name && executable) console.log(executable);
    }' "$work/build.json" "view_focus_$host")"
  "$bindgen" --target web --out-name fixture --out-dir "$work/$host" "$wasm"
  echo "view_focus.mjs $host"
  node crates/web/tests/view_focus.mjs "$work/$host" "$host" || failed=1
done
exit "$failed"
