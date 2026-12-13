# Validation

The generic Dialog suite covers live focus and exact generations, initially
ineligible programmatic capture, empty panel fallback, Tab wrapping, ordinary
activation, typed dismiss reasons, stale and cross-owner requests, nested and
foreign overlays, covered removal, reentry key tails, consumed and modified
keys, shutdown focus validation, and bounded grapheme-cell painting.

## Locked workspace checks

Workspace tests, builds and strict Clippy ran across all targets. The Console,
web and native showcases each ran in a separate invocation to isolate their
backend features. Use the Cargo commands in the [fixture README](README.md#verification)
to reproduce the Console regressions.

## Actual terminal

The compiled example passed two macOS PTY runs, each covering all seven
scenario groups:

- Typed dismissal reasons and opener focus restoration.
- Nested topmost and foreign overlay routing, including covered unmount.
- Live opener changes, empty panels and terminal blur.
- Reentry, key metadata and resize recovery.
- Active nested shutdown.
- Deliberate I/O error cleanup.
- Panic cleanup.

Both runs checked terminal-mode, cursor and focus-reporting restoration.
The [fixture README](README.md#verification) gives the build and PTY commands.
The tested executable SHA-256 was
`0556944fe83b5f9f8ad6ef1022b6f31f4c18cfef9650a929daf9c923f3bbfda3`.
