# Console Calendar (#583)

The public `ConsoleCalendar` owns the shared headless Calendar and projects
one Monday-first month through crossterm cursor output. Selected days use
`[dd]` (retained while globally disabled), disabled days `(dd)` and focus uses
the real terminal cursor. Refresh
after host structural changes or resize. Below 42×12 it clears focus and
suppresses input; showing it again requires refresh and explicit focus/Tab.
Suspend when unmounted. There is no terminal mouse capture or accessibility
integration.

From the repository root:

```sh
export CARGO_TARGET_DIR="$PWD/target/calendar-583"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo run -p mikui-console --example calendar --locked
```

The example owns raw mode, alternate screen, resize and event input. Its RAII
guard restores terminal mode and cursor on normal exit/error/unwinding. Use
arrows for days/weeks, Home/End for Monday/Sunday, PageUp/PageDown for months,
and Enter/Space to select. Activation repeats are ignored. Tab/BackTab traverse
previous/day/next and return focus to the containing host at the edges; this
standalone example has no surrounding controls. Modified keys and release
events do not trigger Calendar actions. Press q to exit.

The standard-library PTY fixture drives the actual example binary, checks
cursor movement/selection, resizes small and back, and compares terminal
attributes after exit:

```sh
cargo build -p mikui-console --example calendar --locked
python3 crates/console/examples/calendar.py
```

`CALENDAR_CONSOLE_BIN` overrides the executable path. Evidence is local under
`target/calendar-console-acceptance/`. The fixture passed with a real macOS
PTY and checks raw mode, cursor and alternate-screen restoration. See
[validation](../../../docs/reports/calendar-583/README.md).
