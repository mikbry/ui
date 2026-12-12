# DOM retained Text update slice (#296)

This local slice advances the DOM part of
[#296](https://github.com/mikbry/ui/issues/296); it does not close the issue.
It adds an explicit post-mount update through the ordinary `mikui_web::Mikui`
entrypoint, with no Console or WebGPU implementation changes.

## Mount seam and update contract

The checkout's ordinary `Mikui::run` renders once and returns `()`. Public
main's `crates/web/src/high_level.rs` had the same surface when checked for
this work. A minimal `Mikui::mount() -> Result<DomMount, JsValue>` seam shares
the existing mount pipeline; `run()` uses that pipeline and preserves its
page-lifetime behavior. The retained owner exposes its wrapper and a read
guard for its tree. Dropping it uses the existing ordinary render-scope
disposal and removes only its own wrapper.

`live_update.rs` contains the update logic. A synchronous render capture
records plain leaf Text elements by their full generational `NodeId` and
owning `Rc<RefCell<AppTree>>`. The existing Text renderer needs one hook;
raw `render_tree` callers keep their existing behavior. Action dispatch
never reads the capture, and nested captures restore the previous scope.
No active mount is used to resolve clicks or updates.

`DomMount::set_text(id, content)` validates the target, updates it through
`AppTree::set_text`, and writes only the target element's text content.
The element itself and unrelated DOM nodes remain intact. Equal content
does not write the DOM or advance runtime revisions. Rich Text, Text with
children, other node kinds, stale IDs, and detached elements/wrappers are
rejected before runtime mutation. Borrowing `tree()` follows the usual
`RefCell` rule: release the read guard before calling a mutating operation.

The path intentionally does not clear the tree's dirty bit: a targeted Text
patch cannot acknowledge pending action effects or other component updates.
It does not scan/diff/rebuild the tree on each update. This is not a general
dirty subscription, arbitrary prop/class update, keyed structural diff,
zero-allocation claim for changed strings, or full completion of #296.
The later [keyed reorder slice](2026-12-12-dom-live-keyed-reorder.md) adds
explicit mounted sibling permutations without widening the Text contract.

## Coordination boundaries

| Work | Boundary for this slice |
| --- | --- |
| [#272 worker ingress](https://github.com/mikbry/ui/issues/272) | The retained owner remains on the UI thread. This adds no message queue, reducer, wake primitive, `Send` tree, or worker completion claim. Delivery/projection and dirty acknowledgement belong to that work. A future ordinary owner can hold the Text targets rather than introduce another dispatch owner. The [state-contract audit](2026-12-12-application-state-contract-audit.md) remains the wider contract reference. |
| [#204 themes/accessibility](https://github.com/mikbry/ui/issues/204) | Existing mount-time theme behavior is unchanged. Text patching leaves theme classes, CSS, typography policy, and sibling focus intact. It does not certify screen-reader announcements or selectable high-contrast/plain-font support. |
| [#597 custom projections](https://github.com/mikbry/ui/issues/597) | No custom prop schemas, overlay lifecycles, or dialog/toast/tooltip/menu projections change. Rich Text and Text with children are outside the patch contract. |
| [#296 Console](https://github.com/mikbry/ui/issues/296) | Existing retained Console work is independent; no terminal layout/output code changes. WebGPU canvas is also untouched. |

No issue, public comment, commit, push, or private ref is needed for this
local implementation or its verification.

## Browser proof

`crates/web/tests/live_text_update.rs` uses ordinary `Mikui::new().child(...)
.mount()` calls, not raw `render_tree` or a replacement renderer. Two mounts
deliberately allocate equal raw Text and Action IDs. It checks:

- Post-mount tree and DOM text agree, including Unicode and literal markup.
- The updated element, parent, sibling Text element and its text node,
  sibling button, and second mount retain their DOM identities.
- Sibling button focus survives; clicks before and after the patch update
  only their owning mount's state.
- Equal updates preserve the target text node and runtime revision.
- Unsupported/stale/detached targets leave the tree and DOM unchanged.
- Empty content works, retained owner disposal releases action payloads,
  and `run()` still keeps its page-lifetime listeners alive.

Run the browser suite with `wasm-pack test --headless --chrome crates/web --locked`.
The crate also has windowless Wasm library tests: keep those on Node, and
select browser-configured test binaries with `WASM_BINDGEN_TEST_ONLY_WEB=1`
when using a runner directly.

## Completed local verification

All checks passed on macOS with Rust 1.100.1. The workspace commands use the
repository's separated-backend policy:

```sh
cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings
```

`mikui-py` is excluded from macOS aggregate commands as in CI; its
interpreter-linked `--no-default-features --features parity-test,console`
tests, build and strict Clippy passed separately with Python 3.14.3.

The additional package-aware matrix completed **75 legs, zero failures**:

| Check | Result |
| --- | --- |
| Compatible per-crate all-feature tests and strict Clippy: core, runtime, text, web, console, vector2d, vector2d-wgpu | Passed |
| WGPU default and bitmap tests/strict Clippy; all-feature GPU-test compilation | Passed; GPU tests compiled, not executed |
| Bridge web/console/wgpu/wgpu+slug/no-backend; C console/web, each separately | Tests and strict Clippy passed |
| Console, web, native showcases, each separately; native bitmap variant | Tests, build and strict Clippy passed |
| Bitmap atoms/text/vector/host examples; gamepad-scroll game, host game, Bevy feature | Tests, build and strict Clippy passed |
| Wasm DOM, opt-in WebGPU, web-showcase builds | Passed |
| Wasm DOM all-target Clippy and opt-in WebGPU library Clippy | Passed with `-D warnings` |
| Web rustdoc | Passed with `RUSTDOCFLAGS="-D warnings"` |

Actual Chrome for Testing **159.0.8154.59** and matching ChromeDriver ran
**145 DOM browser tests with zero failures**, including the three new tests
and existing theme/overlay/windowed lifecycle suites. The final strengthened
live-update proof was rerun: **3 passed**. The windowless Wasm library suite
ran separately on Node: **7 passed**. Formatting and `git diff --check` passed.

This environment needed a dedicated Chrome profile, `--single-process`,
`--disable-gpu`, and Chromium's macOS temporary-directory override
[`MAC_CHROMIUM_TMPDIR`](https://chromium.googlesource.com/chromium/src/+/refs/tags/146.0.7680.180/base/files/file_util_apple.mm).
A local launcher supplied `about:blank` for the headless shell's initial
page. These settings affect only the test browser; no browser flags or
test accommodations enter the library implementation. This proves actual
Chrome DOM behavior, not WebGPU, a screen-reader session, or worker wake.

Local logs and the exact matrix command ledger are under the ignored
`target/issue-296-validation/` directory (`workspace-*.log`,
`matrix-results.json`, `chrome-web-suite.log`, `chrome-live-text.log`, and
`wasm-node-lib.log`). No publication or Git mutation was performed.
