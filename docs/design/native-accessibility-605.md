# Native accessibility evidence and adapter scope (#605)

## Explicit owner update/flush after #818

The [bounded owner integration](../reports/native-a11y-605/owner-ingress.md) adds
an opt-in `WgpuApp::update_owner_frame` boundary: clear native publication before
the change, release borrows across the owner closure, then capture the final
normal rebuild, including cached/windowed and hover reconciliation. Its native
test reuses the existing projection and AppKit pilot. Automatic platform dispatch
remains off; native Focus admission, complete event coverage, visible presentation
and physical AT are still gates. #676 and its independent platform proofs stay
unchanged. No dependency, feature or default policy changes; #605 remains open.

## Proposed AppKit owner protocol after #801

The [owner protocol](native-a11y-owner-605.md) and
[reusable measured pilot](../reports/native-a11y-605/owner-adapter.md) extend
the native lifecycle to bounded button/static-text/group trees, explicit
unsupported nodes, pre-mutation invalidation, redraw and notification review,
and Focus/Press reentry. Production dispatch remains off until the owner can
guarantee native query freshness and lifecycle/event ownership. No dependency
or opt-in policy changes; #676 and #250 stay independent. #605 remains open.

## Bounded macOS frame projection after #791

The [same-layout frame projection and native geometry proof](../reports/native-a11y-605/frame-projection.md)
extends the owned-element/host-ingress fixture with frozen render-space frames,
scroll viewport clipping, bounded zero-rotation scale composition, actual
NSView-to-window-to-screen conversion and explicit UI/backing-scale ownership.
Typed unsupported/absent geometry retires native attachment. The native probe
retains owner/tree/session/generation fencing and rejects stale geometry after
window movement, resize, detachment or owner-only publication. It adds no
production adapter and makes no physical AT claim. The earlier reports below
retain their historical scope; #676 text input and #250 blur are unchanged.

## Bounded WGPU host ingress after #782

The [native host focus/Press proof](../reports/native-a11y-605/host-ingress.md)
connects #782's owned AppKit object pattern to the existing WGPU walk,
`mikui_a11y::native::NativeSnapshot`, `InputRouter` and local
runtime action registry. An opt-in walker entry point moves out the actual
post-scroll layout and supplied current focus used for that same scene; it
adds no production dependency. The isolated main-thread test attaches one
button, queues generation-bound requests with separate acknowledgement,
revalidates on the owner and releases locks/borrows before user callbacks.
Explicit Metal readback renders that very scene before and after focus.

This supersedes the earlier missing-snapshot/host-route substeps below only
for the bounded fixture. It does not install a production shell adapter,
change #676's probe, #597 Dropdown or #204's font policy, or establish native
keyboard/IME focus and physical AT acceptance. Those gates remain open.

## Isolated AppKit node proof after #774

The [owned AppKit node lifecycle/query proof](../reports/native-a11y-605/appkit-node.md)
advances #741's projection and #763's platform review using #774's
process-main-thread, owned-object proof pattern. The new custom-harness test
in `mikui-a11y` consumes `AccessTree`/`NativeProjection`, attaches one
`NSAccessibilityElement` button to an owned `NSView` in a hidden owned
`NSWindow`, and queries actual AppKit objects. It adds no dependencies or
production adapter. The library remains unsafe-free and #676's APIs remain
unchanged.

The test covers stable native object identity, current projected focus and
metadata, a bounded queued Press route with fresh owner-side validation,
removal/arena reuse, deactivation/reactivation, stale notifications and
retained callbacks after close/reopen, then measured native deallocation.
Exact local SDK ABI checks cover both Darwin architectures, including
Objective-C callback encodings and Intel structure returns. Both arm64 and
Rosetta x86_64 execute real AppKit in debug and release. This is an isolated
attachment proof; it does not connect the WGPU snapshot/input owner or prove
cross-process AX traversal, native keyboard/IME focus or VoiceOver behavior.
The historical projection/platform evidence below retains its original scope;
the new report records the supported additional substeps and remaining gates.

## Platform review after #741

The [2026-12-12 platform vetting and architecture report](../reports/native-a11y-605/README.md)
advances the existing #605 after #741 shipped this projection. It supersedes
the dependency/release assessment below: current AccessKit retains adapter-side
`objc2` on macOS, contrary to #676's requirement for new owned macOS code,
and the separately resolved Unix graph fails existing unmaintained-advisory
policy. Independent locked fixtures, per-target trees/metadata, package
provenance and exact follow-up are included. No production adapter or
dependency is added. #56 is satisfied; platform attachment, host ownership
handoffs and physical assistive-technology acceptance remain open in #605.

## Disposition

Audit refreshed 2026-12-12 against `4ab210af9ae2ade53bc5651aef5ecdbe178cdcf2`.
[#605](https://github.com/mikbry/ui/issues/605) tracks implementation and
live screen-reader verification.

[#56](https://github.com/mikbry/ui/issues/56) is closed as completed
(2026-05-28). Public [PR #60](https://github.com/mikbry/ui/pull/60) merged as
`316f7bfac858d45b6095e0f82b06f7055319ff4a`; this checkout contains the
rebased equivalent `89d546b51a0766bc9150609d0ecbc628f2dc07f0` as an ancestor
(independently checked with `git merge-base --is-ancestor`). The public merge
SHA itself is not an ancestor here; closure alone was not used as proof.
`WgpuApp::with_app_tree`, the renderer registry, walker and input handling
exist here. The closed bridge satisfies the prerequisite recorded in
[ADR 0016](../architecture/0016-backend-neutral-accessibility-tree.md).
The AppKit attachment and teardown paths require a separate runtime proof.

This step implements the dependency-free `mikui_a11y::native` projection
seam described below. It does not attach an OS adapter. No dependency,
feature, lockfile, advisory ignore or license exception is added. Native
dependency adoption remains gated; #605 remains open.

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
`crates/graphics/src/walker.rs`, `walk_with_options` computes layout, then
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

### Published releases, provenance and vendoring

The public, versioned release notes were inspected independently of the
lockfile and package manifests:

- [accesskit 0.24.1](https://github.com/AccessKit/accesskit/releases/tag/accesskit-v0.24.1)
  updates its optional PyO3 dependency to 0.29. The common crate has no
  default feature set; `pyo3`, `serde`, `schemars` and `enumn` are optional.
  A native mapper needs none of those optional integrations. `uuid` remains
  a mandatory dependency; common-only does not mean dependency-free.
- [accesskit_winit 0.33.2](https://github.com/AccessKit/accesskit/releases/tag/accesskit_winit-v0.33.2)
  updates the platform adapter family; [macOS 0.26.3](https://github.com/AccessKit/accesskit/releases/tag/accesskit_macos-v0.26.3)
  updates its consumer from 0.37 to 0.38. These notes substantiate the locked
  family rather than assuming matching version numbers across packages.
- [winit adapter 0.34.0](https://github.com/AccessKit/accesskit/releases/tag/accesskit_winit-v0.34.0)
  is a newer release with common 0.25, macOS 0.27, Windows 0.35 and Unix
  0.23. Its release is not an authorization to upgrade this lockfile or
  reuse the older family's vetting for that changed graph.

All six cached AccessKit-family `.crate` archives were SHA-256 checked
against their `Cargo.lock` checksums. Their `.cargo_vcs_info.json` records
the public revisions linked above. Their normalized manifests declare
`build = false` and no custom build target. This checks package provenance
and declared build surface; it is not a full unsafe-code or transitive
source audit. The macOS platform crate uses unsafe Objective-C integration.

No AccessKit source is vendored or copied by this change. No Cargo source
replacement or mandatory-vendoring rule was found in the inspected public
checkout. The
applicable policy is ADR 0016's dependency-vetting requirement,
[`deny.toml`](../../deny.toml)'s license/source/bans/advisory rules and
[`.cargo/audit.toml`](../../.cargo/audit.toml)'s existing advisory ignores.
The cached AccessKit archives do not bundle LICENSE/NOTICE files; before
any source vendoring or binary redistribution, preserve the applicable
upstream license and source copyright notices and check attribution for the
selected transitive graph. Public upstream texts are
[MIT](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/LICENSE-MIT)
and [Apache-2.0](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/LICENSE-APACHE).
Metadata acceptance by cargo-deny alone does not establish notice packaging.

For this refresh, `cargo deny --offline --all-features check licenses
advisories sources bans` passed with existing duplicate, unused-allowance
and yanked-crate warnings. `cargo audit --no-fetch --stale --json` returned
zero vulnerabilities but reported informational
[RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486.html)
for locked `rustix 1.0.8` (xattr uninitialized bytes), plus the two yanked
versions noted above. It used 1,641 cached advisories and reported no cache
timestamp/commit, so freshness is unproven. No ignore was added for that
warning, and this result is not a clean online supply-chain audit.

### Native dependency decision

Defer the dependency. The locked family's declared Rust 1.85 floor and
licenses fit project metadata, but the production platform boundary and
attachment have not been implemented or verified. The following must travel
with an eventual dependency change rather than being inferred from Bevy:

| Boundary | Required decision or evidence |
| --- | --- |
| Common mapper | Separate adapter dependency, no native types in runtime/layout/a11y; explicit role/action mapping, real AccessKit-consumer update tests, Rust 1.87 build of the selected graph |
| Native winit shell | Default-off native feature, target-isolated dependencies and `default-features = false`; select `rwh_06` to match winit, never both raw-handle versions |
| Unix | Wrapper defaults enable `accesskit_unix`, `async-io`, X11 and Wayland. Choose exactly one supported async executor (`async-io` or `tokio`), vet the newly resolved AT-SPI graph, and verify it on the target; the current Bevy graph omits it |
| macOS/AppKit | Audit view attachment, callback threading and teardown. Direct `accesskit_macos` retains `objc2`; ADR 0017 is still proposed and does not approve that dependency decision |
| Other targets | Show feature-off native and Wasm graphs stay free of native adapters; cross-compile both Darwin architectures and explicitly selected Windows/Unix targets before claiming support |

The [published winit adapter source](https://github.com/AccessKit/accesskit/blob/c88605b96d04431f9c3c792464a0f2f253480e94/platforms/winit/src/lib.rs)
enforces mutually exclusive raw-handle features and, on Unix with the
adapter enabled, exactly one executor. Its platform dependency tables
alone do not prevent an unconditional wrapper/common dependency from
entering a Wasm graph. Nothing is enabled merely to obtain a passing local
build. `deny.toml` and `audit.toml` remain unchanged because this seam adds
no external graph, not because future AccessKit integration is exempt.

## Target graph observed locally

Commands used `cargo tree --offline --locked`, selecting the package and
target explicitly; these are resolution checks, not cross compilation.
The refresh rechecked both Darwin WGPU and Bevy graphs, the Bevy Windows
and Linux graphs, and `mikui-a11y` on Wasm (no AccessKit). The web and Bevy
Wasm rows below are retained earlier evidence; no browser work was done.

| Selected package/features and target | Observation |
| --- | --- |
| `mikui-graphics`, aarch64 and x86_64 Apple Darwin | No `accesskit` package in selected graph |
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
cargo tree --offline --locked -p mikui-graphics --target aarch64-apple-darwin -i accesskit
cargo tree --offline --locked -p host-embed-bevy --features bevy --target aarch64-apple-darwin -i accesskit
cargo tree --offline --locked -p host-embed-bevy --features bevy --target x86_64-unknown-linux-gnu -i accesskit_unix
```

An empty inverse tree or unmatched-package diagnostic establishes absence
in that selected graph, not a passing compilation check. The refresh used
full forward trees as well, avoiding reliance on those diagnostics.

## Implemented backend-neutral native projection seam

[`mikui_a11y::native`](../../crates/a11y/src/native.rs) consumes the existing
`AccessTree`. It has no WGPU, winit, OS or AccessKit types or dependencies.
It does not replace runtime semantics, perform another layout pass, or
invent platform role mappings. This is the bounded executable step toward
the future adapter, outside #601/#253's shared app, walker and cache paths.
No renderer, native windowing or web implementation is edited.

`NativeProjection::update` returns an owned-data full `NativeSnapshot`
(borrowed from the projection; cloneable for retention). A distinct window
root carries the host title and ordered top-level children. Source nodes
preserve roles, names, descriptions and supplied rectangles verbatim,
including translated coordinates. Root geometry is absent and belongs to
the window owner. The projection cannot prove clipping, transforms, scale
or screen coordinates.

The per-window map keys the complete runtime ID and allocates monotonic
native IDs above the reserved root. Surviving included nodes keep IDs;
removal or layout omission retires IDs, so restored nodes receive fresh
native IDs even when their runtime IDs survive. Current map storage is
bounded by the included tree; retired IDs cannot wrap or be reused.
Exhaustion returns an error without replacing the advertised snapshot.
Every snapshot rebuilds child lists, including an empty window root.

The host supplies actual current focus separately. Absent, stale, disabled
or non-focusable focus falls back to the window; traversal order never
selects current focus. Enabled semantic focusability is preserved even if
the host has not installed a Focus request route.

`HostActions::default()` advertises no actions. A Focus or Press request is
advertised only if both current semantics and that node's host route allow
it. Disabled custom hints cannot override that gate; Press need not imply
focusability. `resolve_request` checks the latest advertised snapshot,
fresh source semantics and fresh host route availability and returns only a
runtime ID. It never invokes a handler. The UI owner must validate the
window/session envelope, obtain current source data from the same tree,
drop borrows and revalidate before execution. IDs are intentionally local
to a projection; this API cannot detect a caller passing an unrelated tree
with coincident runtime IDs. Drop the projection on window close and reject
that closed session's requests before a new window can receive them.

Six tests in [`native/tests.rs`](../../crates/a11y/src/native/tests.rs) use
real `AppTree` mutation, `compute_layout` and `compute_accessibility_tree`:

- Multiple roots, reciprocal hierarchy, source order, metadata/title
  updates, translated bounds, owned earlier snapshots and explicit focus
  on a later tab stop.
- Subtree removal, arena-slot reuse with changed generations, empty output
  and repopulation without native ID reuse.
- Responsive omission/restoration and overlay pruning, including rejection
  of an omitted node before the next projection update and retired IDs
  after restoration.
- Default-off host actions, inconsistent disabled/custom hints, independent
  Press eligibility, stale live semantics, lost host routes, unsupported
  requests and unknown/root request IDs.
- Missing/non-focusable focus fallback and allocation exhaustion preserving
  the last advertised tree.

Run the new tests with `cargo test --locked -p mikui-a11y native::tests`;
all 25 accessibility tests run with `cargo test --locked -p mikui-a11y`.
These are projection and request-resolution proofs only. They neither
apply AccessKit consumer updates nor execute a host route or attach to an
OS accessibility service.

## Platform integration proposed for a later implementation

Keep [ADR 0017](../architecture/0017-macos-native-windowing-and-input.md)
proposed. A mapper can live in a separate adapter crate depending on
`mikui-a11y` and common AccessKit only. It must consume existing
`AccessTree`; it must not replace the runtime semantics or construct a
parallel application tree. A native-only, default-off feature can then
attach a window-specific implementation. No feature or manifest is added
by this projection change.

The first AccessKit mapper can consume `NativeSnapshot`'s consistent tree,
reserved root/title and explicit current focus, converting its native IDs
without repacking runtime IDs. Preserve preorder and children, and the
window fallback when focus is absent or stale.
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

After shared focus/collection/cache ownership work settles, add the
smallest shell/walker seam for the actual post-scroll snapshot, current
focus and host actions. In particular, [#601](https://github.com/mikbry/ui/issues/601)
owns native Toggle/MenuList focus/dispatch and
[#253](https://github.com/mikbry/ui/issues/253) concerns shared walker cache
behavior. This change touches none of their shared walker/app paths and
does not preempt their focus, text, scroll-state or cache ownership.

## Validation and remaining gates

### Earlier projection conformance prerequisite (after #699/#707)

The previous step added executable conformance coverage of the existing
production `compute_accessibility_tree`, in
[`crates/a11y/src/lib.rs`](../../crates/a11y/src/lib.rs). It implements no
native attachment or new adapter API and adds no dependencies. The tests
use real `AppTree` mutations and `compute_layout`; only leaf measurement
is a deterministic fixture, with an explicit overlay exclusion callback.

- `successive_projections_preserve_generations_and_rebuild_removed_children`
  covers multiple roots, subtree removal, reuse of both removed arena slots
  with new generations, source preorder despite lower reused indices,
  reciprocal parent/child links, metadata/action eligibility updates on a
  surviving ID, owned earlier snapshots, empty output and repopulation.
  Removed IDs must fail lookup even while their indices are occupied again.
- `successive_projections_reconcile_layout_omission_and_restore_canonical_ids`
  repeatedly crosses the responsive hiding breakpoint. Hidden descendants
  disappear together, restoration retains complete IDs, focus eligibility
  is renumbered, and layout-excluded overlays and their descendants remain
  absent. This pins today's overlay gap; it does not make open overlays
  accessible.
- `projection_consumes_supplied_translated_bounds_without_relayout`
  translates supplied layout rectangles and verifies the projection retains
  those exact bounds while preserving IDs, graph and semantics. It proves
  consumption of a supplied snapshot, not delivery of the walker's actual
  snapshot, native coordinates, clipping, transforms or DPI conversion.

That step had nineteen accessibility tests; the native seam brings the
total to 25. Each conformance test can run individually using its
`tests::`-qualified name
and `-- --exact`; verify that the output reports one executed test.
These tests establish the canonical projection prerequisite only. They
do not apply AccessKit updates to a consumer or validate platform lifecycle
and action routing. #605 remains open, and the shell/walker integration
still waits for the #690 focus/collection ownership contract. This step
changes no #676 native windowing paths, App/WGPU picker or focus machinery.

Live VoiceOver scope is **required and not performed** for this step.
Once an adapter is attached, record the macOS and assistive-technology
versions, hardware/backend and named screen/control inventory, then observe
reading order, names/roles/states, navigation and executable activation,
current focus and fallback after removal, resize/scroll and existing UI scale,
and window close/reopen with stale request rejection and clean teardown.
Check text input, open overlays and virtualized collections separately as
their semantics become available. Pure projection tests and native builds
provide no evidence of VoiceOver announcements or successful OS attachment.

### Native seam validation (2026-12-12)

Passed on macOS 15.7.3 arm64 with stable Rust 1.100.1. Aggregate commands
use `--workspace --exclude console-showcase --exclude web-showcase
--exclude native-showcase --exclude mikui-py`, matching the CI macOS
package/feature boundaries. No global `--all-features` compilation combines
mutually exclusive primary backends.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check`, `git diff --check` | Pass |
| Workspace `test --all-targets` | 3,262 passed, zero failed, one existing ignored |
| Workspace `test --doc` | 10 passed, zero failed, eight existing ignored |
| Workspace `build`, `build --release` | Pass in both profiles |
| Workspace `clippy --all-targets -- -D warnings` | Pass |
| Workspace `doc --no-deps`, `RUSTDOCFLAGS="-D warnings"` | Pass |
| Each of console/web/native showcases and default-feature Python, separately | Tests, debug/release builds and strict all-target Clippy pass |
| `mikui-graphics --no-default-features` and `native-showcase --no-default-features --features wgpu`, separately | Tests, debug builds and strict all-target Clippy pass |
| All 25 accessibility tests | Pass on stable debug, stable release and Rust **1.87.0**; final focused strict Clippy passes |
| Existing release Metal HUD profiling test | One explicitly selected ignored test executed and passed; 122 frame rows, ordered advancing timestamps and no warm Slug geometry uploads |

All Cargo compilation commands used `--offline --locked`. Final focused
checks include the translated-bounds test refinement. Cargo emitted
existing unused-dependency manifest warnings; no manifest or lockfile
changed. Local `target` and temporary paths, CommandLineTools SDK and
direct compiler/linker paths avoided the environment's restricted system
temporary/Xcode cache paths. Validation logs and commands are retained
locally under `target/605-validation/` (untracked build output).

The profile command was `WGPU_BACKEND=metal cargo test --release --locked
-p host-embed-wgpu profile_embedded_hud_geometry -- --ignored --nocapture
--test-threads=1`. This is the existing offscreen renderer correctness and
profiling gate, not a benchmark of the unwired accessibility seam or a
physical accessibility test. It does not establish #230's representative
hardware/windowed acceptance. Other ignored tests remain ignored.

In this single profile process, Open/QuitConfirm cold UI CPU times were
3.594/1.236 ms and warm maxima were 0.551/1.262 ms. Maximum HUD GPU time was
0.158 ms and maximum frame-accounted UI memory was 573,512 bytes. The
timestamp/upload test passed, while the 1 ms UI CPU target was not met by
every sample. No general performance acceptance is inferred from this run.

No browser, Wasm test execution, full optional GPU suite,
interpreter-embedded Python suite, Intel/Windows/Linux compilation or
workspace-wide MSRV run is claimed. The 1.87 test executes only the
backend-neutral accessibility crate and its selected dependency graph.

### Adapter promotion gates

This step validates the neutral projection and request lookup. Real
AccessKit mapping/consumer updates, native attachment compilation and
screen-reader testing remain pending for the adapter.

Before promoting a platform adapter, run the full package-aware workspace checks and
explicitly cover the optional adapter feature, feature-off native builds,
Wasm without native dependencies, both macOS architectures and the declared
MSRV. AccessKit mapper tests must retain the seam's multiple/empty roots,
generation reuse,
removal, hidden/overlay omission, focus fallback, disabled/custom actions
and metadata updates. Consumer validation should apply successive updates
to a real AccessKit consumer tree. Host tests must cover activation,
requests after removal/close, reentrancy, scroll/transformed bounds and DPI.
Record a physical VoiceOver session with navigation, activation, focus,
resize/scroll and teardown before asserting macOS accessibility. Text input,
overlays, virtualized collections and other platforms need their own
evidence; a passing pure mapper alone cannot close #605.
