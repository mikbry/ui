# #180 virtual-keyboard readiness

This bounded follow-up to public [#711](https://github.com/mikbry/ui/pull/711)
and [#742](https://github.com/mikbry/ui/pull/742) reuses the real
`phone-flow.html` fixture and Rust state. **Hardware acceptance is pending.**
Both default DOM and opt-in WebGPU use the shipped DOM TextField for pilot
entry; WebGPU renders the slider. This does not test canvas text editing.
No renderer, global focus policy, Sheet, MenuList, parity fixture or CI changes.

## Executable desktop prerequisite

From the repository root, use Node 22+, rustup's WASM target, a wasm-bindgen
CLI matching Cargo.lock, and Chrome with a working WebGPU adapter:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --locked -p web-recipe-smoke --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir target/phone-flow-dom target/wasm32-unknown-unknown/debug/web_recipe_smoke.wasm
cargo build --locked -p web-recipe-smoke --target wasm32-unknown-unknown --features phone-webgpu
wasm-bindgen --target web --out-dir target/phone-flow-webgpu target/wasm32-unknown-unknown/debug/web_recipe_smoke.wasm
node examples/web-recipe-smoke/check-phone-flow.mjs --keyboard
# Existing full touch/drag/navigation regression:
node examples/web-recipe-smoke/check-phone-flow.mjs
```

`CHROME_BIN` selects the executable. `CHROME_EXTRA_ARGS` accepts space-separated
desktop GPU flags if needed. The runner fails on missing WebGPU, mount errors,
focus loss, text mismatch or unmet viewport assertions. It runs both backends
at 320×568/DPR 2 and 390×844/DPR 3, plus the feature-enabled package's DOM default
and a missing-viewport negative control. A deliberate blur must fail the same
focus assertion before trusted touch restores focus.

After touch focus, Chrome inserts Unicode, deletes the last emoji via a browser
key event and reinserts it. Live metrics changes shorten portrait height to
320px, restore it, change portrait width/height and DPR, then restore the
original metrics without navigation or remounting. Assertions compare DOM and
Rust text, focus, collapsed UTF-16 insertion offsets, ≥44px field rectangles,
horizontal overflow, real visualViewport resize events, document scroll events, and focused-field
reachability after explicit scrolling. WebGPU backing width must follow the
changed DPR. visualViewport scroll events are recorded if emitted, with an explicit
observed/not-observed report flag; document scrolling need not emit that event.
Save/result and re-entry must retain the text. Screenshots, events,
samples, exact metrics and browser version go to `target/phone-keyboard/`;
failures exit nonzero and retain partial report evidence.

**A reduced CDP viewport is a layout stress test, not a keyboard simulation.**
It changes the layout viewport too. Physical keyboard/browser chrome can affect
only the visual viewport, its offsets and scale, or overlay content differently.
`Input.insertText`, trusted events and selection offsets do not establish a
platform keyboard, IME composition, a painted caret, or mobile browser support.
No keyboard visibility is inferred from viewport height. See the
[local evidence](phone-keyboard-evidence.md) for what actually ran.

## Physical device protocol — all gates pending

Run the following separately on one physical iPhone in Safari and one physical
mid-range Android phone in Chrome, both in default DOM and opt-in WebGPU mode.
Record model, OS/browser versions, build revision and local diff, date/operator,
URL, secure-context status, browser zoom/text-size settings, keyboard language
and software keyboard settings, initial viewport/DPR and adapter availability.
Save failures and unsupported GPU initialization explicitly; do not pass a mode
by silently substituting DOM. Do not copy desktop unsafe-WebGPU flags to devices.

1. Build both packages with the commands above. Run
   `node examples/web-recipe-smoke/check-phone-flow.mjs --serve` and expose its
   loopback port (default 8000) through an operator-managed trusted HTTPS reverse
   proxy reachable from the phones. Preserve routes and JS/WASM MIME types.
   A phone's localhost is the phone itself. Verify `isSecureContext === true`.
   Use these explicit URLs on the phone (replace `device-test.example`):

   ```text
   https://device-test.example/dom/phone-flow.html?keyboard-probe
   https://device-test.example/webgpu/phone-flow.html?backend=webgpu&keyboard-probe
   ```

2. Record screen video that includes the keyboard tray and finger actions.
   Connect Safari Web Inspector or Android Chrome remote inspection for telemetry.
   With the tray closed, start a flight and record a baseline with:

   ```js
   window.deviceKeyboardSamples = [];
   window.markDeviceKeyboard = label => deviceKeyboardSamples.push(phoneKeyboard.sample(label));
   markDeviceKeyboard('tray-closed-baseline');
   ```

   These console helpers only sample; perform focus, entry and scrolling by
   finger. Diagnostics are enabled only by `keyboard-probe`; they never move
   focus, scroll, resize or infer keyboard state. The event ring retains the last
   500 events. Save each cycle before it rolls over. Text values are in the trace;
   use fixture test names.

3. Tap Pilot name and **visually require the platform software keyboard tray to
   open**. Mark `tray-open` after the animation settles. Require a visible caret
   and readable field above the tray; if occluded, finger-scroll to it and record
   whether it becomes usable without lost focus or zoom jumps. Record visual
   width/height, offsetTop/Left, pageTop/Left, scale, layout viewport, scroll and
   active field. Zero viewport delta is an observation, not proof of failure or
   keyboard absence. Geometry cannot detect a keyboard that overlays content.

4. Type `Ari é 🚀` using the software keyboard. Move the caret near the middle
   with a finger, select/replace characters, delete and reinsert an emoji, and
   enter a long name that scrolls horizontally within the input. Require the
   painted caret and current edit to remain visible and the Rust name to agree
   (`flowState().name`). Exercise an installed composing keyboard/IME and record
   its language, composition events, committed text and cancellation behavior;
   mark untested IME as pending. Do not synthesize composition events or count
   CDP text insertion as IME evidence. Mark `tray-open-edited`.

5. While the tray remains open, finger-scroll to Save and Back. Require both to
   remain reachable and ≥44 CSS px without a keyboard dead end or unwanted
   submission. Scroll back, tap to relocate the caret, and type another character.
   Mark `tray-open-after-scroll`. Save actual field/control rectangles and canvas
   `data-hit` bounds via the inspector, and test centers and edges with a finger.
   The probe's `field.inVisualViewport`/`centerHit` are geometry observations;
   video supplies actual keyboard occlusion and caret evidence.

6. Dismiss the tray using the platform's control; mark `tray-closed`. Record
   viewport recovery and actual focus (dismissal may keep input focus). Tap the
   field, require the tray to reopen, and edit again. Repeat open/close at least
   twice, including after scrolling so the field starts lower on screen. Check
   there is no stale scroll gap or stranded field. Mark each settled state.

7. With the tray open, rotate portrait → landscape → portrait by hand. Record
   every settled viewport/DPR and whether the tray remains open or must be
   reopened. Check field/caret visibility and editability, scroll reachability,
   safe areas, ≥44px targets, overflow and canvas backing size at each stage.
   Change browser chrome visibility by scrolling; background/resume and reopen
   the tray. Record unsupported transitions or failures. Desktop metrics changes
   do not satisfy any of these hardware steps.

8. Dismiss the tray, adjust power by finger, save, and compare the result with
   `flowState()` and the last edited name/power. Return to menu and re-enter:
   require retained state, heading focus at navigation, a fresh field tap opening
   the tray, and usable caret/editing. Test Back from the interaction with the
   tray open and re-enter. Repeat this entire protocol with the other explicit
   backend URL; feature compilation alone must still leave the default DOM.

9. Save each mode's trace and video with observed outcomes, e.g. log this JSON
   from the inspector and save its output alongside the video:

   ```js
   console.log(JSON.stringify({samples:deviceKeyboardSamples, events:phoneKeyboard.events,
     state:flowState(), url:location.href, secure:isSecureContext}, null, 2));
   ```

   Include per-step pass/fail/pending, viewport delta after tray animations,
   focused-field/caret visibility **before and after scrolling**, actual IME
   coverage, target measurements, failures and reproduction steps. A lost focus,
   hidden/unreachable caret or action, state loss, unsupported GPU mode or missing
   evidence leaves that cell unaccepted. Keep #180's hardware go/no-go open until
   both physical devices meet its acceptance; this slice does not certify
   canvas text entry, stick/buttons or all other mobile parity requirements.

| Physical device / mode | Tray opens/closes/reopens | Caret/edit/scroll/actions | Rotation/resume/state | Evidence / result |
| --- | --- | --- | --- | --- |
| iPhone Safari / DOM | pending | pending | pending | not run |
| iPhone Safari / WebGPU | pending | pending | pending | not run |
| Mid-range Android Chrome / DOM | pending | pending | pending | not run |
| Mid-range Android Chrome / WebGPU | pending | pending | pending | not run |
