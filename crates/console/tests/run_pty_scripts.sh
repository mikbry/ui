#!/usr/bin/env bash
# Runs every crates/console/tests/*_pty.py against the binary it drives.
#
#   crates/console/tests/run_pty_scripts.sh
#
# Builds the console showcase and the console examples (`--locked`) unless
# PTY_SKIP_BUILD=1, then runs each script by name and prints `PASS <name>` or
# `FAIL <name>`, then a summary. Runs them all, then exits nonzero if any
# failed. Scripts are enumerated from this directory: a script with no mapping
# below counts as a failure, so a new script cannot be skipped silently.
# Transcripts and screens go to $PTY_ARTIFACTS (default target/pty-artifacts).
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
cd "$root" || exit 1
profile_dir="${CARGO_TARGET_DIR:-$root/target}/debug"
artifacts="${PTY_ARTIFACTS:-$root/target/pty-artifacts}"
# Start empty: the CI cache restores target/, and stale reports must not be uploaded.
[ -z "${PTY_ARTIFACTS:-}" ] && rm -rf "$artifacts"

if [ "${PTY_SKIP_BUILD:-0}" != 1 ]; then
  cargo build --locked -p mikui-console --examples || exit 1
  cargo build --locked -p console-showcase || exit 1
fi

showcase="$profile_dir/console-showcase"
example() { printf '%s/examples/%s' "$profile_dir" "$1"; }

passed=0
failed=()
count=0
for script in "$here"/*_pty.py; do
  name="$(basename "$script")"
  stem="${name%.py}"
  dir="$artifacts/$stem"
  mkdir -p "$dir"
  # Arguments after the script path: the binary, then an optional second
  # argument (an artifacts directory, or the second binary for menubar).
  case "$stem" in
    carousel_pty) args=("$(example carousel)") ;;
    date_picker_pty) args=("$(example date_picker)" "$dir") ;;
    drawer_console_pty) args=("$(example drawer_console)" "$dir") ;;
    dropdown_pty) args=("$(example dropdown)" "$dir") ;;
    generic_dialog_pty) args=("$(example generic_dialog)" "$dir") ;;
    toast_pty) args=("$(example toast)" "$dir") ;;
    panic_in_callback_pty) args=("$(example panic_in_callback)") ;;
    retained_checkbox_pty) args=("$(example retained-checkbox)" "$dir") ;;
    retained_insertion_pty) args=("$(example retained-insertion)" "$dir") ;;
    retained_keyed_pty) args=("$(example retained-keyed)" "$dir") ;;
    retained_rows_pty) args=("$(example retained-rows)" "$dir") ;;
    menubar_pty) args=("$showcase" "$(example retained-menubar)") ;;
    avatar_pty|button_group_pty|chart_pty|conversation_pty|data_table_pty| \
    direction_pty|empty_pty|field_pty|hover_card_pty|input_group_pty|item_pty| \
    kbd_pty|native_select_pty|navigation_menu_pty|popover_pty|resizable_pty| \
    retained_combobox_pty|retained_toast_pty|sidebar_pty|slider_pty|spinner_pty| \
    toggles_pty|typography_pty) args=("$showcase") ;;
    context_menu_pty) args=("$showcase" "$dir") ;;
    *) echo "FAIL $name (no binary mapping in run_pty_scripts.sh)"
       failed+=("$name"); count=$((count + 1)); continue ;;
  esac
  count=$((count + 1))
  echo "::group::$name"
  log="$dir/run.log"
  if python3 "$script" "${args[@]}" >"$log" 2>&1; then
    result=PASS
  else
    result=FAIL
  fi
  cat "$log"
  echo "::endgroup::"
  echo "$result $name"
  if [ "$result" = PASS ]; then passed=$((passed + 1)); else failed+=("$name"); fi
done

echo "pty scripts: $passed/$count passed"
if [ "${#failed[@]}" -gt 0 ]; then
  echo "failed: ${failed[*]}"
  exit 1
fi
