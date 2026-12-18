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

## AppKit-only build

On macOS this launches the same retained form directly, with no environment
switch and no winit dependency.

```sh
cargo run --locked -p native-window --no-default-features
```

`MIKUI_APPKIT=1` and `MIKUI_APPKIT=smoke` still work. Requests for the
compatibility path (including `HEADLESS`, `MIKUI_EMBEDDED_TITLEBAR` or an
unrecognized value) fail before AppKit launches. On other platforms the
example always uses winit.

Select this package alone. Cargo combines features across selected packages,
so building the workspace also enables `mikui-graphics/winit`. That feature
supplies the standalone `Mikui` and `WgpuApp` APIs and winit event adapters.
Bitmap-only callers that use them can disable defaults and request `winit`
explicitly. The separate `slug` feature controls vector rendering.

The shared Menubar uses `WgpuApp` for focus, trigger layout and popups.
It stays available in `native-showcase` on both text paths. The AppKit-only
form has no Menubar focus stop and keeps its native Quit menu.

## Ownership and redraw

- `mikui-native` owns the standalone application loop, regular activation,
  coalescing wake source and common-mode before-wait observer. The example
  installs the Quit menu. Hosts that borrow AppKit windows keep their own
  launch policy and event dispatch.
- The window captures an input snapshot before native dispatch.
  `AppKitInputRouter` checks the window and session against the last
  presented hits. The native text receiver supplies versioned edits.
  Marked text is a paint preview. Focus loss retires the receiver.
  A primary release needs a local press in the same session. Moving out
  and back keeps a press alive. A focus transfer cancels it. A click on
  the background clears focus, while a stray release leaves it alone.
- `AppKitTextWindow` supports single-line text forms with the bitmap text
  system. It uses the retained windowed walker and the same WGPU surface
  configuration, frame encoder and Metal transaction presentation as winit.
  It reads backing pixels and scale on each requested draw, skips occluded
  and zero-size views, and keeps the caret steady so idle needs no timer.
  The surface borrows the retained content view through teardown.
- WGPU HAL 30.0.1's Metal backend ignores the acquisition timeout argument
  and disables the layer timeout during configuration. The AppKit path
  restores [Metal's one-second timeout](https://developer.apple.com/documentation/quartzcore/cametallayer/allowsnextdrawabletimeout)
  after initial configuration, resize and recovery, including suboptimal
  presentation. Acquisition stays on main because the HAL queries the
  hosting window. A miss can still block that turn for up to one second.
- Each new invalidation allows one retry on a separate run-loop turn.
  A second miss leaves the loop idle until another request, including a
  reveal or resize. The previous hit list and viewport stay paired until
  the replacement frame presents.

## Foreground check

Use an unlocked macOS desktop with a visible Metal drawable. Leave the
window in front while the test runs. These commands exercise the same
entry as interactive use. The ignored test launches the binary with
`MIKUI_APPKIT=smoke` and clears the two legacy switches.

```sh
cargo test --locked -p native-window --no-default-features --test appkit -- --ignored --nocapture
cargo test --locked -p native-window --no-default-features --target x86_64-apple-darwin --test appkit -- --ignored --nocapture
```

The smoke posts process-local mouse and key events, including a drag out
and back, Tab during a press and a release after simulated key resignation
and refocus. It checks insertion and deletion in the tree and reads the
timeout flag from the live Metal layer. Three injected skips exercise retry
exhaustion and recovery on resize. The test checks that hits stay unchanged
while the surface has the new extent. Only presented frames count, and the
test waits for GPU completion. A worker observes the blocked main loop,
waits 200 ms without another frame and wakes it for a final redraw. The
test checks close, loop return and rejection of a late wake.

On 2026-12-14, Apple Silicon and x86_64 under Rosetta each presented 13
frames at 1×, including 640×360, 427×269 and 731×405. The smoke checks
the configured timeout without measuring a GPU stall. Physical Intel,
cross-display Retina transitions, manual edge drags and typed IME input
remain separate checks. The experiment implements text-field interaction
only. Other component actions continue to use the standard winit entry.

## Dependency check

```sh
for arch in aarch64 x86_64; do
  target="${arch}-apple-darwin"
  cargo tree --locked --target "$target" -p mikui-native -e normal,build
  cargo tree --locked --target "$target" -p native-window --no-default-features -e normal,build
  cargo tree --locked --target "$target" -p native-window --no-default-features -e normal,build -i objc2@0.6.4
done
```

On both targets `mikui-native` has no dependencies. The AppKit-only graph
excludes winit and its `objc2` 0.5.2 dependency. The remaining `objc2` 0.6.4
comes through WGPU 30.0.1's Metal renderer. The default binary includes
both backends, so its graph still contains both versions.
