# DOM Carousel under #583

After #714's headless Carousel/line-command console recipe and #727's trusted
browser input groundwork, this isolated example mounts the public
`mikui_web::carousel::WebCarousel`. It uses the existing headless `Carousel`
for all selection, boundary, looping, disabled and keyboard decisions.

From the repository root, with the Rust WASM target, wasm-pack, Node 22+ and
Chrome installed:

```sh
wasm-pack build examples/carousel-dom --target web --dev --out-dir ../../target/carousel-dom-pkg -- --locked
node examples/carousel-dom/check.mjs
```

The second command serves only this fixture on loopback, launches actual
headless Chrome with a temporary profile, and drives trusted CDP keyboard and
pointer input. `CHROME_BIN` overrides the executable. It writes the Chrome
version, input evidence and a screenshot under `target/carousel-dom-browser/`.
For the manual recipe, run `node examples/carousel-dom/check.mjs --serve` and
open the printed loopback URL. Stop the server with Ctrl+C. Keep each `WebCarousel` owner alive while its
`element()` is mounted. Dropping it detaches the region and unregisters its
listeners; no forgotten closures or document-level listeners are installed.

The region has a name and carousel role description. The mounted slide has a
slide role description and position label. Previous/next are native buttons
with explicit names and `aria-disabled`; they stay focusable at boundaries so
activation retains focus. The model blocks unavailable actions. The named
navigation group describes its orientation-specific arrow keys, Home and End.
No invalid `aria-orientation` is added to a group. Tab/Shift+Tab leave naturally;
descendant editing keys, activation and modified keys remain browser-owned.
Only the selected slide is attached, excluding inactive descendants from tab
order and the accessibility tree. Host selection recovers focus to navigation
before removing a focused slide. There is a polite, atomic slide live region;
actual screen-reader speech remains a manual assistive-technology check.

The example covers horizontal clamping, vertical looping, empty/single/disabled
models, native Enter/Space activation, pointer activation, focus recovery,
retained control focus, accessibility-tree names/states and listener teardown.
It checks that no browser exception or Rust console error occurs. Retained
DOM is deliberately reattached after dropping owners to detect stale listeners.
This adds no timer, swipe/drag, automatic rotation or animation; no rotation
control is needed. Controls/instructions currently use English. The projection
accepts a fixed list of distinct slide elements; the host can remount for
structural or orientation changes. Hosts must not externally mutate the owned
slide mounts or controls.

## Coverage still open in #583

| Surface | Shipped evidence | Remaining work |
| --- | --- | --- |
| Shared headless | Selection, normalization, keys, orientation, focus gate, callbacks, disabled, looping and boundaries | No rendering or host focus ownership implied |
| DOM | This owned projection and dedicated actual Chrome fixture | Shared component schema/walker integration, gesture/motion policy, manual screen-reader verification |
| Console | #714's interactive line-command `headless-showcase --bin carousel` and projection tests | General terminal renderer/input adapter and full terminal accessibility coverage |
| Native/WGPU | [Contained scene projection and isolated native recipe](../carousel-native/README.md) | Shared component schema, native accessibility-tree integration and gesture/motion policy |

This advances #583; it does not establish a three-backend Carousel component.
Existing parity smoke paths, the shared walker, canvas and DOM Toast files are
untouched. Workspace validation is separate from browser acceptance.

## Local validation

The local macOS run passed the full locked workspace tests (3,250 passed,
9 ignored), build and strict all-target Clippy. Aggregate commands excluded
`console-showcase`, `web-showcase`, `native-showcase` and `mikui-py`; each
excluded package independently passed tests, build and strict all-target
Clippy. Python's default test configuration does not run its embedded
interpreter parity/smoke suites. WGPU's no-default-features strict all-target
Clippy, the recipe's WASM build and WASM strict all-target Clippy, strict
`mikui-web`/recipe rustdoc, formatting and whitespace checks also passed.
These checks validate compilation and existing contracts; the dedicated Chrome
fixture separately validates browser behavior.

The dedicated browser check passed in official Chrome headless shell
`159.0.8154.59`, with `CHROME_EXTRA_ARGS='--no-sandbox --single-process
--in-process-gpu'` and `CHROME_BIN` pointing to that executable. System Chrome
was inaccessible in this session, and ordinary Chrome process startup was
blocked by the macOS host sandbox; this is actual browser input/DOM/AX evidence
in single-process mode, not acceptance evidence for a normal multiprocess
Chrome session or a screen reader. No browser exception or Rust console error
occurred. Generated evidence is local and ignored by Git.
