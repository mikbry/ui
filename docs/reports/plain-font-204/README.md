# Selectable DOM plain font — #204

## Result and ownership

This advances the plain-font row of [#204](https://github.com/mikbry/ui/issues/204)
with one reversible, opt-in **flowing DOM** case after the high-contrast palette
[#750](https://github.com/mikbry/ui/pull/750). Base:
`aabd550bc3d680dba3843e96f6180862d21a3271`; measured on 2026-12-12.
It does not close #204's native font or screen-reader acceptance.

The ordinary `Mikui` entry point now exposes its existing `WebApp` settings
owner through `app()`. A real toolkit Button calls
`WebApp::set_font_mode(FontMode::Plain)` / `Authored`; `aria-pressed` tracks
the selection. The optional [`PLAIN_FONT_CSS`](../../../crates/web/plain-font.css)
recipe only switches explicitly marked decorative Text, Button and TextField
leaves inside an opted-in `mikui-font-scope` container. Unmarked body text,
font-specific HUD boundary samples and marked content outside that container
keep their original families. Applications install the recipe themselves;
there is no new default stylesheet, global reset or implicit font registration.

The selection belongs to the live document, following #750's multi-mount
ownership model. `mikui-font-mode` stores `authored` / `plain`; missing or
malformed values start in Authored. Existing and later peers observe the same
in-memory value, including after denied reads/writes. A peer's mount or theme
change cannot restore a stale font selection. A fresh document reads storage
again. Successful writes survive actual reload in both directions. Denied
writes cannot promise reload persistence; live switching/remounts still work.
Other tabs are not synchronized by storage events.

## Font and entry-point inspection

- DOM uses browser CSS fonts, not the SFNT `FontId` registry. `Mikui::new` /
  `run` / `mount` construct and retain the same `WebApp` application path used
  by the web showcase. Exposing its settings handle avoids creating a second
  settings owner merely to wire a visible control.
- The registered Slug examples use Lato Regular/Medium/Bold; host embedding
  registers its own HUD face. The text test inventory also includes Abel and
  renamed CFF serif fixtures. Those registrations do not constitute a shared
  decorative/body role policy, and this DOM change does not alter them.
- The isolated fixture registers the existing licensed
  [`MikuiSerifFixture-BoldItalic.otf`](../../../crates/text/tests/fixtures/cff/PROVENANCE.md)
  via `@font-face` as **Decorative Fixture**. It contains only space, A, V, O,
  Q, g and é, so the decorative sample and action labels intentionally use
  those scalars. No remote font is fetched and no test font becomes a default.
- Plain selects `system-ui, sans-serif`, which actually resolves to macOS
  `.SF NS` in this Chrome run. An application may supply a registered body
  stack through `--mikui-plain-font-family`, ending in a system/generic
  fallback. The probe verifies an unavailable custom body face falls back
  to system sans. It does not certify every script or font registration.
  The recipe preserves authored weight/style/size/line-height; this slice
  measures normal CSS weight/style with a visibly bold-italic serif outline.
- Shadcn parity's pinned Lato CSS/registration and fixture files are untouched
  and do not install or opt into this recipe. Native HUD font defaults,
  canvas worker #272 and #296 live-DOM reorder behavior are outside this patch.

See the [public integration recipe](../../../crates/web/README.md#selectable-application-plain-font-204).
Mark leaves rather than containers whose descendants have independent font
ownership. Application rules loaded later or `!important` family declarations
can intentionally override this optional recipe.

## Chrome rendering and reflow

Headless Chrome **159.0.8154.59**, macOS arm64, DPR 1. This is actual toolkit
DOM and trusted Chrome DevTools Protocol pointer/keyboard input. The probe
records computed families and **`CSS.getPlatformFontsForNode`**, including
font names, custom/system status and painted glyph counts, for paragraph,
Button and TextField. Thus a selected class or CSS family string alone does
not count as rendering evidence. Removing the font recipe while still saving
Plain fails the font assertion and retains painted serif glyphs (negative
control passed).

Authored at 1×:

![Authored decorative font](1280-1-authored.png)

Plain at 1×, keyboard focus on the same action:

![System plain face and focused action](1280-1-plain-focus.png)

At the same viewport and zoom, the paragraph's line boxes change from four
to five lines in three cases and the downstream action moves by the added
line height. It restores the exact authored line-width sequence on reversal.
The narrowest large-scale case keeps twelve lines but changes the line widths
and painted face. No paragraph/control-label horizontal clipping or document
horizontal overflow occurs in these cases.

| Viewport width | Host CSS zoom | Authored → plain lines | Paragraph height, rendered px | Action top, document px |
| --- | --- | --- | --- | --- |
| 1280 | 1 | 4 → 5 | 144 → 180 | 575 → 611 |
| 1280 | 2 | 4 → 5 | 288 → 360 | 1198 → 1270 |
| 360 | 1 | 4 → 5 | 144 → 180 | 599 → 635 |
| 360 | 2 | 12 → 12 | 864 → 864 | 2226 → 2226 |

Narrow evidence: [authored 1×](360-1-authored.png),
[plain/focus 1×](360-1-plain-focus.png),
[authored 2×](360-2-authored.png), [plain/focus 2×](360-2-plain-focus.png).

The single-line input retains normal browser horizontal text scrolling at
360/2× (scroll width 100 CSS px, client width 88 CSS px for the edited value).
This is measured rather than reported as fully visible wrapped text. Its box
fits the document; it stays editable, focused and hit-testable. Paragraphs and
Button labels wrap in normal flow. Scrolling to a control uses its current
rendered rectangle before pointer input.

For every size/zoom pair the probe verifies:

- Identical original Text, input, toggle and action DOM nodes after selection;
  the field's edited value and selection range survive font changes.
- Toggle focus survives its own change. Tab reaches the same enabled input
  and action, skips the disabled Button, and shows the action's actual
  computed 3px blue `:focus-visible` outline.
- Space dispatches the real action; pointer input at the reflowed center
  dispatches it again. A peer reverses the setting while the input is focused;
  input focus/value/selection remain stable. Pointer activation still works
  after restoring the authored font. Keyboard Space reverses the toggle too.
- Unmarked body/HUD samples and out-of-scope decorative content retain their
  computed font families in both modes. Normal theme changes leave the live
  font preference selected.

The host zoom values are actually applied CSS zoom, with 360×1050 and
1280×1050 viewports. There is no DOM `set_ui_scale` API. These are browser
reflow/hit/focus checks, not a replacement for #179's established native
OS/UI-scale contract. Existing native scale and hit-test tests pass unchanged.
The browser evidence is not a hardware screen-reader listening session.

## Reproduction and retained data

```sh
CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 wasm-pack build examples/web-recipe-smoke --target web --out-dir ../../target/plain-font-pkg --dev -- --locked
node examples/web-recipe-smoke/check-plain-font.mjs
```

Use a Rust toolchain with the Wasm target and matching wasm-bindgen installed.
Set `CHROME_BIN` for another Chrome binary. This host used the official Chrome
for Testing headless shell with
`CHROME_EXTRA_ARGS="--single-process --in-process-gpu --no-sandbox"` for the
host launch constraints. The probe uses no npm dependency or remote browser.
It closes the loopback server and its temporary Chrome profile on completion.
`--serve` prints an interactive loopback URL.

[Measurements](measurements.json) retain 27 selected states plus the
missing-recipe negative control. All 12 generated screenshots remain in
`target/plain-font-probe`; six are retained here. The
[source hash record](source-sha256.json) identifies executable inputs and the
unchanged pinned-font fixture. [Validation](validation.json) records commands,
exit statuses and the supplemental limitation below.

## Validation and limits

Every Cargo build/test/lint uses locked dependencies, one `target` directory,
`CARGO_BUILD_JOBS=2`, `CARGO_INCREMENTAL=0` and dev/test debug info disabled.
Rust is 1.100.1. No manifests, dependencies or lockfile change.

- Full workspace tests including doctests, build, strict all-target Clippy,
  formatting and strict no-dependency rustdoc passed. Aggregate invocations
  exclude the three mutually exclusive backend-pinned showcases and Python;
  each showcase and default Python test/build/strict Clippy passed separately.
- Native feature tests passed for core/runtime/text/web/console/vector crates,
  C console/web, bridge no-backend/console/web/WGPU bitmap/WGPU Slug, WGPU
  bitmap and the separate native-showcase bitmap test/build/strict lint.
  Python's separate interpreter-linked parity suite also passed.
- WGPU all-features is compile-only (`--no-run`). No Vulkan/Lavapipe GPU
  execution is claimed.
- Wasm DOM/WebGPU library builds and strict library Clippy, web-showcase Wasm
  build/strict library Clippy, `mikui-web` strict Wasm **all-target** Clippy and
  the proof fixture's strict Wasm **library** Clippy passed.
- The supplementary combined Wasm all-target fixture lint fails on an existing
  `clippy::useless_vec` in `examples/web-recipe-smoke/src/worker_ingress.rs:319`.
  That #272 test is unchanged as requested. No lint allowance or worker fix is
  added. This does not turn the failing supplemental command into a pass.

The initial Homebrew Rust executable lacked the Wasm target. Switching to the
installed Rustup toolchain of the same version completed the Wasm gates;
wasm-pack then used the installed matching wasm-bindgen after its automatic
setup was denied. These setup retries are distinct from source/test failures.
ChromeDriver's default temporary directories were also denied, including an
escalated retry. The local suite launcher used an explicit profile, excluded
its unused `load-extension` switch and seeded the headless shell's initial
`about:blank` tab for each session. The resulting **162 browser DOM tests**
and **seven windowless Node tests** passed, plus a compile doctest in each run;
two existing ignored doctests remain ignored. Browser and Node suite results
are recorded in the validation manifest.

This scope relies on normal DOM flow and browser font resolution. It does not
invalidate application-owned custom measurement caches, resize windowed
collection metric caches, implement a cross-backend font registry policy,
change canvas/worker rendering or live-DOM reorder, or establish native/AT
acceptance. Applications with fixed clipping or custom geometry still need
their own corresponding layout policy. #204 remains open.
