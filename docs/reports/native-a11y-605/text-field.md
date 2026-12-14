# Owned AppKit TextField checks (#204)

This integrates the TextField work from #1094 with `1850f4db`, including
Checkbox #1082, the native Menubar #1058 and the DOM Combobox #1042.
TextField uses the existing `focus_tab_stop` helper for AX focus. The two
Swift runs per renderer use the same probe.
The first client checks both controls. The second runs the unchanged
Checkbox observer from the base commit against the combined tree.

## Foreground results

On 2026-12-14, all four launches on Apple silicon with macOS 15.7.3
presented a Metal surface. Both windows in each run were active, key,
visible and unoccluded.

| Check | Slug and bitmap results |
| --- | --- |
| Focus | The counter handed focus to **Name** and took it back. The disabled field rejected focus. The retired responder rejected a late commit. |
| Composition | The native responder held `Jo仮`. AX still read `Jo` through a repeated focus request and until presentation of the commit to `José`. |
| Scale and theme | From 1× light to 2× dark high contrast, the field retained identity and focus, its width doubled and marked text survived. |
| External AX client | At 2×, **Recipient** exposed `José` as a read-only value. The client set and read back AXFocused. Checkbox Press took focus without changing the text. |
| Checkbox observer | Both clients received exactly `[1, 0]` from **Email alerts** via AXValueChanged. |
| Retirement | Hiding the row cleared both values. Restoring it created fresh objects. A retained field from a replaced tree could no longer request focus. |

The native owner test interrupted a mixed notification batch after the
TextField value post. The retry delivered the outstanding Checkbox value
before focus, without repeating the TextField change. A separate WGPU
test excluded a custom password editor even with a TextField role hint.

The probe drives the native text responder directly. Physical keyboard,
input-source and VoiceOver testing across P0 screens remain open under #204.

## Host focus and blur

At `39f00976`, Slug and bitmap both reproduced two failures through
`WgpuApp::update_owner_frame`. Calling `AppTree::focus_text_field` left the
first walk unfocused. Calling `AppTree::blur_text_field` after
`WgpuApp::focus_node` left the walk focused on the blurred field. A separate
dispatch test reproduced AX Focus skipping the missing editor when the
keyboard target already matched.

The foreground probe checks that AX focus and native input follow host
focus and blur. AX Focus restores the input session after blur. A repeated
request must preserve the generation, marked text and insertion point.

## Windowed row retirement

At `a530c96b`, both Slug and bitmap reproduced stale focus when
`set_windowed_count(area, 0)` ran inside `WgpuApp::update_owner_frame`.
The field was still mounted when the callback returned. Layout removed it
and cleared the AppTree editor. The field had no frame, but the app and
the returned walk still held its ID.

The regression checks that both focus slots clear in that same frame and
that remounting the row gives it a fresh ID without restoring focus. The
scroll test keeps marked text while the clipped row remains mounted, then
checks eviction before the next owner capture. The old AX focus route and
a late IME commit both fail. Button tests cover cancellation of a held
Space press on retirement, including when a later row fails to build.

The foreground probe focuses **Row** through AppKit at 2×. It checks that
the field still owns the editor immediately after the count changes, then
checks the retired node and empty keyboard slot in the presentation callback.
The native receiver is released before presenting. The old object cannot
queue Focus, and a late commit from its responder produces no edit.

## Menubar and editor focus

The second window publishes a field, checkbox and Menubar in the same frame.
The probe moves focus from **Title** to **Edit** and its **Undo** command.
Focusing the field again must preserve `Draft`, close the menu and detach
the command. Reopening must allocate a fresh command. Inside the drawer
the probe checks `AXMenuBar`, `AXMenuBarItem`, `AXMenu` and `AXMenuItem`
roles and presses an enabled command extending beyond the drawer edge.
It checks that the handler runs once and focus returns to **Export**.

The owner test also opens the menu during preedit, returns to the editor
and sends a late commit. Tab must then reach the same menu trigger with
the original committed value intact.

## Reproduction

Run from the repository root in an unlocked macOS session with Accessibility
permission for the invoking terminal. Use Bash, keep the probe in front and
let each build finish before starting the next one.

```bash
set -e
export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=1.97.1 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo test --locked -p mikui-native --test macos_window_owner
out=$(mktemp -d)
git show 1850f4db:examples/appkit-surface-probe/tools/checkbox_observer.swift > "$out/landed_checkbox_observer.swift"
for lane in slug bitmap; do
  flags=()
  if [[ $lane == bitmap ]]; then flags=(--no-default-features); fi
  cargo test --locked -p mikui-wgpu --features appkit-accessibility "${flags[@]}" --test walker_frames
  cargo test --locked -p mikui-wgpu --features appkit-accessibility "${flags[@]}" --lib
  cargo clippy --locked -p mikui-wgpu --features appkit-accessibility "${flags[@]}" --all-targets -- -D warnings
  cargo clippy --locked -p appkit-surface-probe --features accessibility "${flags[@]}" --all-targets -- -D warnings
  cargo test --locked -p appkit-surface-probe --features accessibility "${flags[@]}" --example accessibility
  cargo build --locked -p appkit-surface-probe --features accessibility "${flags[@]}" --example accessibility
  app="$out/$lane.app"
  mkdir -p "$app/Contents/MacOS"
  cp "${CARGO_TARGET_DIR:-target}/debug/examples/accessibility" "$app/Contents/MacOS/"
  cat > "$app/Contents/Info.plist" <<PLIST
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>accessibility</string>
<key>CFBundleIdentifier</key><string>dev.mikui.ax204.landed.$lane</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleName</key><string>AX204 $lane</string>
</dict></plist>
PLIST
  swift examples/appkit-surface-probe/tools/checkbox_observer.swift "$app"
  swift "$out/landed_checkbox_observer.swift" "$app"
done
```

## Workspace validation

With Rust 1.97.1, the locked workspace passed formatting, checking, strict Clippy,
documentation with warnings denied, and debug and release builds. The
all-target run passed 3,811 tests with 6 ignored, counting the preedit
test that launches a child process once. Doctests reported 14 passed and
8 ignored. AppKit logged its existing `NSWindow` subview warning in the
separate vibrancy test, which passed. The WGPU library passed 1,507 tests
with Slug and 1,428 with bitmap, including 18 AppKit accessibility tests
in each mode. Both modes passed 9 walker frame tests, 5 example tests and
strict Clippy for the WGPU crate and probe.

Console, web and native showcases each passed the separate build, strict
Clippy, all-target test, documentation and release commands. Console ran
one test and native ran two, including the shared Menubar fixture.
Web had no tests on this target and its
`cdylib` has no Cargo doctest target. The native bitmap build also passed.

Use the environment above and run serially. Each showcase selects its own
primary backend, so the aggregate commands exclude the three packages.

```bash
workspace=(--workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --locked)
cargo fmt --all -- --check
cargo check "${workspace[@]}"
cargo build "${workspace[@]}"
cargo clippy "${workspace[@]}" --all-targets -- -D warnings
cargo test "${workspace[@]}" --all-targets
cargo test "${workspace[@]}" --doc
RUSTDOCFLAGS="-D warnings" cargo doc "${workspace[@]}" --no-deps
cargo build "${workspace[@]}" --release
for package in console-showcase web-showcase native-showcase; do
  cargo build --locked -p "$package"
  cargo clippy --locked -p "$package" --all-targets -- -D warnings
  cargo test --locked -p "$package" --all-targets
  RUSTDOCFLAGS="-D warnings" cargo doc --locked -p "$package" --no-deps
  cargo build --locked -p "$package" --release
done
cargo build --locked -p native-showcase --no-default-features --features wgpu
```
