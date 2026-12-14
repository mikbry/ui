# Native window

```sh
cargo run --locked -p native-window --release
MIKUI_APPKIT=1 cargo run --locked -p native-window --release
```

The first command opens the original winit single-quad example. On macOS
the second opens a standalone AppKit window with two retained text fields.
Click to position the caret. Tab and Shift-Tab cycle focus. Use the arrow
keys, Shift-selection, Backspace and Delete to edit. Escape cancels marked
text or clears focus. Close the window or use Command-Q to quit.

The choice is made before application launch. Unset `MIKUI_APPKIT` to
return to winit. Other platforms, unrecognized values, `HEADLESS` and
`MIKUI_EMBEDDED_TITLEBAR` keep the existing winit path. Once AppKit owns
the loop, errors propagate to the caller. See [ADR 0017](../../docs/architecture/0017-macos-native-windowing-and-input.md).

## Ownership and redraw

- `mikui-native` owns the standalone application loop, regular activation,
  coalescing wake source and common-mode before-wait observer. The example
  installs the Quit menu. Hosts that borrow AppKit windows keep their own
  launch policy and event dispatch.
- The window captures an input snapshot before native dispatch.
  `AppKitInputRouter` checks the window and session against the last
  presented hits. The native text receiver supplies versioned edits.
  Marked text is a paint preview. Focus loss retires the receiver.
- `AppKitTextWindow` supports single-line text forms with the bitmap text
  system. It uses the retained windowed walker and the same WGPU surface
  configuration, frame encoder and Metal transaction presentation as winit.
  It reads backing pixels and scale on each requested draw, skips occluded
  and zero-size views, and keeps the caret steady so idle needs no timer.
  The surface borrows the retained content view through teardown.

## Foreground check

Use an unlocked macOS desktop with a visible Metal drawable. Leave the
window in front while the test runs. These commands exercise the same
entry as interactive use. The ignored test launches the binary with
`MIKUI_APPKIT=smoke` and clears the two legacy switches.

```sh
cargo test --locked -p native-window --test appkit -- --ignored --nocapture
cargo test --locked -p native-window --target x86_64-apple-darwin --test appkit -- --ignored --nocapture
```

The smoke posts process-local mouse and key events, checks insertion and
deletion in the tree, moves focus, shrinks and grows the window, and checks
the configured extent and updated hits. Only presented frames count, and
the test waits for GPU completion. A worker observes the blocked main loop,
waits 200 ms without another frame and wakes it for a final redraw. The
test checks close, loop return and rejection of a late wake.

On 2026-12-14, Apple Silicon and x86_64 under Rosetta each presented nine
frames at 1×, including 640×360, 427×269 and 731×405. Physical Intel,
cross-display Retina transitions, manual edge drags and typed IME input
remain separate checks. The experiment implements text-field interaction
only. Other component actions continue to use the standard winit entry.

## Dependency check

```sh
for arch in aarch64 x86_64; do
  target="${arch}-apple-darwin"
  cargo tree --locked --target "$target" -p mikui-native -e normal,build
  cargo tree --locked --target "$target" -p native-window -e normal,build -i objc2@0.5.2
  cargo tree --locked --target "$target" -p native-window -e normal,build -i objc2@0.6.4
done
```

On both targets the window and input crate has no dependencies. The example
builds both entry paths into one binary. Its graph still includes `objc2`
0.5.2 via winit 0.30.13 and 0.6.4 via WGPU 30.0.1's Metal renderer.
