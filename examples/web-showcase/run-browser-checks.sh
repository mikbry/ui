#!/usr/bin/env bash
# Runs the Chrome checks of the web recipe smoke and the web showcase.
#
#   examples/web-showcase/run-browser-checks.sh
#
# Builds target/contrast-pkg and the web showcase (`--locked`, locked Tailwind
# CLI) unless BROWSER_SKIP_BUILD=1, then runs `check-dom-a11y.mjs` and every
# `examples/web-showcase/check-*.mjs` by name and prints `PASS <name>` or
# `FAIL <name>`, then a summary. Runs them all, then exits nonzero if any
# failed. The showcase checks are enumerated from this directory: one with no
# mapping below counts as a failure, so a new check cannot be skipped silently.
# Needs Node 22+, Chrome (CHROME_BIN overrides the default path) and wasm-pack.
# Per-check logs go to $BROWSER_LOGS (default target/browser-check-logs).
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
cd "$root" || exit 1
logs="${BROWSER_LOGS:-$root/target/browser-check-logs}"
# Start empty: the CI cache restores target/, and stale logs must not be uploaded.
[ -z "${BROWSER_LOGS:-}" ] && rm -rf "$logs"
mkdir -p "$logs"

if [ "${BROWSER_SKIP_BUILD:-0}" != 1 ]; then
  set -e
  npm ci --prefix examples/web-showcase
  mkdir -p examples/web-showcase/dist
  (cd examples/web-showcase && node node_modules/@tailwindcss/cli/dist/index.mjs \
    -i ./styles.css -o ./dist/styles.css --minify)
  wasm-pack build examples/web-showcase --target web --dev --no-opt --out-dir pkg -- --locked
  wasm-pack build examples/web-recipe-smoke --target web --out-dir ../../target/contrast-pkg \
    --dev --no-opt -- --locked
  set +e
fi

passed=0
count=0
failed=()

# run_check NAME COMMAND...  (CHROME_EXTRA_ARGS_FOR_CHECK adds Chrome flags)
run_check() {
  local name="$1"
  shift
  count=$((count + 1))
  local log="$logs/$name.log" result
  echo "::group::$name"
  if CHROME_EXTRA_ARGS="${CHROME_EXTRA_ARGS:-} ${CHROME_EXTRA_ARGS_FOR_CHECK:-}" \
    "$@" >"$log" 2>&1; then result=PASS; else result=FAIL; fi
  cat "$log"
  echo "::endgroup::"
  echo "$result $name"
  if [ "$result" = PASS ]; then passed=$((passed + 1)); else failed+=("$name"); fi
}

run_check check-dom-a11y.mjs node examples/web-recipe-smoke/check-dom-a11y.mjs

for script in "$here"/check-*.mjs; do
  name="$(basename "$script")"
  case "$name" in
    # Run through the shared harness in this directory.
    check-resizable.mjs) flag=""; harness=web-showcase/check-resizable.mjs ;;
    check-button-group.mjs|check-conversation.mjs|check-progress.mjs| \
    check-spinner.mjs|check-toast.mjs)
      flag="--${name#check-}"; flag="${flag%.mjs}"; harness=web-showcase/check-resizable.mjs ;;
    # Run through the shared showcase harness in examples/dialog-dom.
    check-avatar.mjs|check-chart.mjs|check-combobox.mjs|check-context-menu.mjs| \
    check-data-table.mjs|check-direction.mjs|check-empty.mjs|check-field.mjs| \
    check-hover-card.mjs|check-input-group.mjs|check-item.mjs|check-kbd.mjs| \
    check-menubar.mjs|check-native-select.mjs|check-navigation-menu.mjs| \
    check-popover.mjs|check-sidebar.mjs|check-slider.mjs|check-toggles.mjs| \
    check-typography.mjs)
      flag="--${name#check-}"; flag="${flag%.mjs}"; harness=dialog-dom/check.mjs ;;
    *)
      count=$((count + 1))
      echo "FAIL $name (no harness mapping in run-browser-checks.sh)"
      failed+=("$name")
      continue ;;
  esac
  # The Popover check needs a classic (non-overlay) scrollbar; macOS Chrome
  # uses overlay scrollbars unless the feature is turned off.
  extra=""
  [ "$name" = check-popover.mjs ] && extra="--disable-features=OverlayScrollbar"
  CHROME_EXTRA_ARGS_FOR_CHECK="$extra" run_check "$name" node "examples/$harness" ${flag:+"$flag"}
done

echo "browser scripts: $passed/$count passed"
if [ "${#failed[@]}" -gt 0 ]; then
  echo "failed: ${failed[*]}"
  exit 1
fi
