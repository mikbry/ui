# Native accessibility evidence and adapter scope (#605)

## Disposition

Audit dated 2026-12-12 against `f72ef8307bcc9b1723bc317e93d119e9e4d2a5fb`.
[#605](https://github.com/mikbry/ui/issues/605) tracks implementation and
live screen-reader verification.

[#56](https://github.com/mikbry/ui/issues/56) is closed as completed
(2026-05-28). Its bridge landed in ancestor `316f7bfa` (#60).
`WgpuApp::with_app_tree`, the renderer registry, walker and input handling
exist here. The closed bridge satisfies the prerequisite recorded in
[ADR 0016](../architecture/0016-backend-neutral-accessibility-tree.md).
The AppKit attachment and teardown paths require a separate runtime proof.

## Existing contracts

The authoritative code is `crates/runtime/src/semantics.rs` and
`crates/a11y/src/lib.rs`:

- `AccessTree` contains a preorder list keyed by runtime `NodeId`, with
  parent/children, role, name, description, disabled/focusable state,
  actions, bounds and numbered focus order. It excludes the synthetic
  `AppTree` root; multiple top-level nodes have `parent == None`.
- Inclusion follows the supplied `LayoutResult`, with omission pruning
  the entire subtree. Hidden/responsive-hidden nodes and overlays omitted
  by layout stay absent. An empty tree is valid. Both inputs must describe
  the same tree revision; the function does not validate provenance.
- Runtime IDs contain an index and generation, both `u32`. They are stable
  during mutations of a live node, not across destruction/reuse or across
  separate trees/windows. Using only the index for a native ID is unsafe.
- Focus order is eligibility/traversal order, **not current keyboard
  focus**. Buttons require both enabled state and an action handler;
  non-empty scroll areas are focusable without a Press action. Custom
  hints can independently specify disabled, focusable and actions, so a
  native consumer must not assume those fields are mutually consistent.
- Current metadata lacks text value/selection, text-run geometry,
  label relationships, image alternative text, toggle/expanded state,
  scroll ranges and virtualization position/count. A custom Press hint
  describes intent; it does not install an executable runtime handler.

Bounds are whatever coordinates the supplied layout contains. In
`crates/wgpu/src/walker.rs`, `walk_with_options` computes layout, then
`apply_scroll_offsets` mutates its rectangles before rendering. Transforms
are handled separately by the render walk. A fresh standalone layout pass
would miss that scroll adjustment; even the adjusted rectangles do not by
themselves establish final transformed, clipped, DPI-correct native bounds.
The local `layout_result` is not part of `WalkOutput`. Exposing a consistent
snapshot is future integration work, not a reason to duplicate layout.

The independent DOM path is already present in
`crates/web/src/render.rs`: `render_node` invokes `apply_aria_attributes`,
which calls runtime `access_semantics` and
`aria_attributes_for_semantics`. It does not construct an `AccessTree` or
use shared layout to position the DOM. Unhinted custom renderers retain
their own semantics. Opted-in nodes reconcile role, label, labelled-by,
disabled and tabindex; TextField deliberately leaves placeholder naming
to the browser, allowing real labels to take precedence. Generic roles
are not labelled, and unnamed scroll views use the non-landmark group
role. Existing browser coverage is `crates/web/tests/aria_attrs.rs`;
native Rust test execution would not run that wasm-only file. This audit
does not establish current browser or screen-reader behavior by execution.

## Candidate dependency and policy evidence

Use the already locked family as the first isolated candidate, not an
unbounded upgrade to the latest release:

| Package | Locked version | Declared license | Declared Rust floor |
| --- | --- | --- | --- |
| `accesskit` | 0.24.1 | MIT OR Apache-2.0 | 1.85 |
| `accesskit_consumer` | 0.38.0 | MIT OR Apache-2.0 | 1.85 |
| `accesskit_winit` | 0.33.2 | Apache-2.0 | 1.85 |
| `accesskit_macos` | 0.26.3 | MIT OR Apache-2.0 | 1.85 |
| `accesskit_windows` | 0.34.0 | MIT OR Apache-2.0 | 1.85 |
| `accesskit_ios` | 0.1.2 | MIT OR Apache-2.0 | 1.85 |

These are normalized registry-manifest and `cargo metadata` results.
Public upstream [common manifest](https://raw.githubusercontent.com/AccessKit/accesskit/a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969/common/Cargo.toml)
and [workspace metadata](https://raw.githubusercontent.com/AccessKit/accesskit/a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969/Cargo.toml)
agree. The [winit manifest](https://raw.githubusercontent.com/AccessKit/accesskit/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/winit/Cargo.toml)
requires `accesskit ^0.24.1`, `winit ^0.30.5` and optionally raw handles
0.6.2. The locked `winit 0.30.13` fits; no winit upgrade is necessary for
this candidate. Upstream commit identities come from each registry
package's `.cargo_vcs_info.json`.

Mikui declares Rust 1.87. The family and its locked `uuid 1.26.1` (floor
1.85.0, Apache-2.0 OR MIT) fit that declaration. This is metadata
compatibility, not a successful MSRV build. Reusing the Bevy integration
as the production seam would import its separate Rust 1.97.1 requirement.
Do not pull Bevy into the adapter.

`deny.toml` permits MIT and Apache-2.0 and restricts registry/git sources;
the candidate is registry sourced with locked checksums. On this checkout,
`cargo deny --offline --all-features check licenses` returned `licenses ok`
(unused Unicode-DFS-2016 allowance warning).
`cargo deny --offline --all-features check advisories` returned
`advisories ok`, with yanked `owned_ttf_parser 0.25.1` and
`pin-project-lite 0.2.17` warnings. This used the existing advisory cache
and existing ignores; it is not a fresh online security audit. No policy
exception or ignore was added. A new enabled dependency graph must be
checked again before integration, especially if Unix support is enabled.

## Target graph observed locally

Commands used `cargo tree --offline --locked`, selecting the package and
target explicitly; these are resolution checks, not cross compilation.

| Selected package/features and target | Observation |
| --- | --- |
| `mikui-wgpu`, aarch64 and x86_64 Apple Darwin | No `accesskit` package in selected graph |
| `mikui-web`, wasm32 unknown unknown | No `accesskit` package in selected graph |
| `host-embed-bevy --features bevy`, both Darwin targets | `bevy_winit → accesskit_winit → accesskit_macos → accesskit_consumer → accesskit` |
| Same Bevy selection, Windows MSVC x86_64 | Reaches `accesskit_windows 0.34.0` |
| Same Bevy selection, Linux GNU x86_64 | Reaches `accesskit_winit`, but **no `accesskit_unix`** |
| Same Bevy selection, wasm32 unknown unknown | Reaches common AccessKit and the winit wrapper; this is not proof of a functioning platform adapter |

The macOS chain uses `objc2 0.5.2` and AppKit/Foundation bindings 0.2.2.
Locked presence through an optional example does not make the native
renderer accessible. In particular, a wrapper compiled without Unix
support cannot substantiate an AT-SPI support claim.

Reproduce the useful distinctions with:

```sh
cargo metadata --offline --locked --format-version 1 --all-features
cargo tree --offline --locked -p mikui-wgpu --target aarch64-apple-darwin -i accesskit
cargo tree --offline --locked -p host-embed-bevy --features bevy --target aarch64-apple-darwin -i accesskit
cargo tree --offline --locked -p host-embed-bevy --features bevy --target x86_64-unknown-linux-gnu -i accesskit_unix
```

The second and fourth commands currently report an unmatched package;
that absence is the expected evidence, not a passing compilation check.

## Isolated opt-in scope proposed for a later implementation

Keep [ADR 0017](../architecture/0017-macos-native-windowing-and-input.md)
proposed. A mapper can live in a separate adapter crate depending on
`mikui-a11y` and common AccessKit only. It must consume existing
`AccessTree`; it must not replace the runtime semantics or construct a
parallel application tree. A native-only, default-off feature can then
attach a window-specific implementation. No feature or manifest is added
by this evidence change.

The first mapper should accept a consistent snapshot plus explicit window
root ID/title and current focus. Allocate native IDs in an adapter-owned,
per-window map keyed by the **complete** runtime ID, reserve a distinct
synthetic window root, and retain a reverse map for requests. Never assume
that zero or an arbitrary packed `u64` cannot collide with a runtime node.
Preserve preorder and children. Use the root when focus is absent or stale.
Map only supported metadata; unknown future roles/actions need an explicit
fallback. Candidate role mapping includes StaticText to Label, Generic to
GenericContainer, TextField to TextInput, and corresponding button, group,
scroll, image and table roles. Keep ARIA-specific naming rules out of this
native mapping.

The [versioned common API](https://raw.githubusercontent.com/AccessKit/accesskit/a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969/common/src/lib.rs)
requires an initial tree and current focus on updates. Start with complete
snapshots; rebuild parent child lists on removal, including transition to
an empty root. A production path can later emit diffs. Translate Press to
Click only when the host can execute it. Advertise Focus only after a host
focus route exists. Reject stale, disabled or unsupported requests using
the live tree, and execute handlers after dropping tree borrows. Do not
advertise text editing or scrolling merely because those roles exist.

The window owner attaches the platform adapter. For today's winit path,
keep that attachment in the winit shell, never in `mikui-native`'s portable
interface or the WGPU renderer. For the proposed AppKit path, the native
window/view owner must audit AccessKit attachment against its view
hierarchy; introducing `accesskit_macos` would retain an `objc2` path even
if winit were removed. That requires an explicit ADR 0017 dependency
decision, not a silent claim that native FFI stays dependency free.

The [versioned winit adapter contract](https://raw.githubusercontent.com/AccessKit/accesskit/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/winit/src/lib.rs)
requires construction before first visibility and event forwarding before
application handling. Direct callbacks can arrive on platform-dependent
threads; queue requests to the UI owner rather than capturing its
`Rc<RefCell<AppTree>>`. Define activation/deactivation, fresh initial
snapshots, window identity, dropped-window request rejection, and teardown
while the view still exists before enabling this in a live window.

After #693/#690 settle, add the smallest shell/walker seam for the actual
post-scroll snapshot, current focus and host actions. Their public changed
file lists both include `crates/wgpu/src/app.rs`, `lib.rs` and `walker.rs`;
#693 also changes TextField/IME, while #690 changes shared layout/runtime
and DOM windowing. This documentation touches none of those files and
does not preempt their focus, text, or scroll-state ownership.

## Validation and remaining gates

This audit checked source, dependency metadata, licenses and cached advisory
data. Compilation and screen-reader testing are pending for the adapter.

Before code promotion, run the full package-aware workspace checks and
explicitly cover the optional adapter feature, feature-off native builds,
Wasm without native dependencies, both macOS architectures and the declared
MSRV. Mapper tests must cover multiple/empty roots, generation reuse,
removal, hidden/overlay omission, focus fallback, disabled/custom actions
and metadata updates. Consumer validation should apply successive updates
to a real AccessKit consumer tree. Host tests must cover activation,
requests after removal/close, reentrancy, scroll/transformed bounds and DPI.
Record a physical VoiceOver session with navigation, activation, focus,
resize/scroll and teardown before asserting macOS accessibility. Text input,
overlays, virtualized collections and other platforms need their own
evidence; a passing pure mapper alone cannot close #605.
