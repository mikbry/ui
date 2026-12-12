# Mounted plain Text class updates (#296)

This advances [#296](https://github.com/mikbry/ui/issues/296) after the owned
plain Text API in #753, state-preserving DOM reorder in #770 and retained
Console picker work in #780. It adds one explicit property operation to the
existing ordinary owned mount. #296 remains open for other properties and
structural operations.

## Supported operation

`DomMount::set_text_class(id, class) -> Result<bool, DomUpdateError>` replaces
the raw CSS class of ordinary plain leaf Text, including Label and empty Text.
It uses the same `apply_plain_class` mapping as initial Text rendering and
`AppTree::set_class` for normal raw-class storage, resolved style and revision
tracking. Utility classes, responsive classes and application CSS classes are
forwarded unchanged. Empty class removes the attribute, matching fresh output.

The supported class change must leave membership of the exact `hidden` token
unchanged. The normal renderer derives a second HTML visibility attribute from
that token. Changing it is deliberately outside this single-attribute slice
and returns `UnsupportedVisibility`. Existing hidden Text can change its other
classes while keeping `hidden`. Other attributes, inline transform styles,
Label's tag/`for`, content and descendants are never rewritten.

The owner records actual Elements at creation, as for the existing Text and
reorder operations. No selector or position is used to discover a target.
Generational NodeIds remain local to each owning mount.

Before either an equal or changed update, validation checks:

- A live plain leaf Text ID, without rich text or runtime children.
- An ordinary Root/View ancestor path, without ratio frames or Custom sibling
  projections which can own content visibility, semantics and handlers.
- Connected wrapper, original target/ancestor Elements and exact recorded
  parent relationships and complete container childNodes order along the path.
- A plain payload: zero children for empty content, or one Text node whose
  content still agrees with the runtime. Injected markup, extra nodes or
  externally changed content reject.

Unrelated subtrees are not reconciled or recursively validated. An unsupported
Card sibling can remain mounted beside the target's ordinary View. The shared
child-binding validator also serves existing reorder preflight; reorder's
supported kinds and behavior are unchanged.

Equal classes return `false` with no DOM writes or revision changes. Changed
classes resolve before a single fallible attribute write; only after that
succeeds does `AppTree::set_class` commit the tracked mutation. Only target and
ancestor revisions advance. Pending dirty state and processing epoch remain
untouched. No Element or Text node is replaced, so browser selection endpoints,
input focus/selection and render listeners retain their original objects.

Preflight errors make no writes. A native attribute-write exception is returned
as `Dom` before runtime mutation. There is no sticky failure state: restoring
original externally disturbed bindings, or removing an injected throwing DOM
method, permits the next valid update on the same owner. This does not promise
rollback against host scripts which mutate DOM themselves before throwing.
Borrow conflicts return `Busy`; release the `tree()` read guard before calling.

## Browser regression

`crates/web/tests/live_text_class.rs` mounts through public
`Mikui::new().child(...).mount()` and covers:

- Fresh-render class mapping, empty removal, runtime resolved style and ancestor
  revisions, DOM-quiet equality, and retained pending dirtiness/epoch.
- Actual Element/Text identity, backward Unicode document selection inside the
  patched Text, focused input selection/direction and absence of blur.
- An independent mount with equal NodeIds; untouched unsupported siblings,
  host attributes and inline style; retained button/input handlers, subsequent
  reorder and content patching, and owner disposal.
- Typed unsupported/rich/Card/ratio/component-context/visibility/stale-ID/busy
  rejections, with a disclosure trigger still working after rejection.
- Clone replacement, reparenting, external reorder, ancestor relocation,
  injected text/markup, external payload changes and detached wrapper rejection,
  including equal requests, followed by recovery using original objects.
- Failure negatives: throwing `setAttribute` and `removeAttribute` leave runtime
  revisions and class unchanged; restoring each browser method permits retry.

Input selection and document selection are exercised in separate phases because
creating a document selection itself changes input selection in Chrome.

## Scope and validation

This does not change Dropdown #769, parity #776, Console rendering or Worker
work #272. It adds no automatic subscription, dirty acknowledgement, key removal
or custom renderer update protocol. Existing mount disposal owns cleanup.

Validation details and exact command ledger are recorded locally under ignored
`target/issue-296-validation/`. All Cargo checks use `--locked`, two build jobs,
`CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0` and
`CARGO_PROFILE_TEST_DEBUG=0`. Native checks use a dedicated scoped target to
avoid contending with the occupied shared native-cache gate; Wasm checks reuse
the existing `issue-296-dom` target. No Git or public state writes are needed.

Completed on macOS with Rust 1.100.1, Python 3.14.3 and Chrome for Testing
**159.0.8154.59** with matching ChromeDriver. The final source passed:

| Check | Result |
| --- | --- |
| Full default DOM suite through the official wasm-bindgen runner in Chrome | 177 tests across 29 executables; zero failures, including all six new regressions |
| Windowless Wasm library suite, separately on Node | 7 passed |
| Native matrix | 74 command legs passed |
| Wasm builds/Clippy, final Chrome rerun, formatting and whitespace | 14 command legs passed |

The native matrix includes locked workspace tests, all-target builds and strict
all-target Clippy; workspace doctests and strict rustdoc; all three backend
showcases separately; interpreter-linked Python parity; compatible per-crate
all-feature tests/Clippy; separate bridge/C backends; WGPU default and bitmap;
bitmap examples; gamepad/host game features; and the opt-in Bevy example's
tests/build/strict Clippy. As in macOS CI, aggregate commands exclude
`console-showcase`, `web-showcase`, `native-showcase` and `mikui-py`, each of
which is checked separately. Mutually exclusive backends are never unified.
WGPU all-feature GPU acceptance tests are compiled, not executed.

The Wasm matrix includes DOM all-target Clippy, optional WebGPU test compilation
and library Clippy/build, WGPU bitmap Clippy/build, and web bridge/showcase
builds plus showcase Clippy. All Clippy commands use `-D warnings`.
The Chrome launcher uses the existing official runner's remote-driver mode,
a dedicated profile and the environment's headless single-process settings;
no environment accommodations enter library code. The regression also verifies
that application CSS changes computed color and font weight on the retained
Text element.

`validation-summary.json`, `native-results.json`, `wasm-results.json` and
`browser-results.json` in the ignored evidence directory retain the exact
successful command ledger, environment and browser counts. Per-command logs
and local launch scripts are alongside them. No commit, push, public state
write or private ref was used.
