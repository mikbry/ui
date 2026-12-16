# #302: bounded opt-in OpenType shaping after #773

Base: `1c935503` (#773). Public repository sources and public upstream packages
only. No public issue mutation, commit, push, GPU integration, or default text
behavior change. No `AGENTS.md` was present in the checkout, its ancestors, or
the corresponding main checkout/ancestors at inspection time.

## Implemented boundary

`mikui-text/opentype-shaping` exposes
`shaping::opentype::shape_latin_span(&CompositeTextSystem, source, size, candidates)`.
It returns the existing `ClusterLine`, with original UTF-8 byte ranges, resolved
font/lane identity, font-derived glyphs, horizontal advances, and y-down offsets.
No HarfRust types enter the public API. The adapter uses the registered font's
same backing bytes and collection index, without copying the font payload.

The contract is one independent, unwrapped LTR span, `latn`/`und`, default
OpenType features, static fonts, no variations or synthesis. Accepted source is
printable ASCII, U+00A0..U+024F, and U+0300..U+036F, excluding U+00AD and U+034F.
A combining mark must follow an alphabetic base (or its marks). This bounded
repertoire is not a claim of full Latin language or Unicode conformance.

Hard adapter limits: 4096 input bytes, 8 ordered candidates, 16 MiB font data per
candidate, 16384 accepted output glyphs, finite size in `(0, 4096]` px. Limits
reject rather than split shaping context. HarfRust has its own internal work
and allocation budgets; the adapter additionally checks
`Buffer::allocation_successful()` because `shape()` errors alone do not report
resource exhaustion. These are operational bounds, not a real-time guarantee or
a complete hostile-font memory budget. HarfRust's preprocessing can discard
over-budget lookups internally; there is no public complete-lookup diagnostic.

Every candidate shapes the **whole** span. Missing/out-of-range shaped glyphs,
unavailable outlines, variable faces, invalid clusters, vertical advances,
negative advances or nonfinite geometry discard that candidate's complete
result. Later candidates recompute all metrics. A valid empty outline, such as
space, retains its advance. Exhaustion returns `NoUsableFace`, never a partial
line or split-face mark. The caller retains the exact input and may explicitly
degrade the whole input with the existing bitmap/legacy layout. Scalar fallback
chains and their caches remain separate; the adapter mutates no registry state
and retains no shaping cache.

## Independent correctness evidence

The checked-in four Lato styles retain their existing OFL-1.1 provenance and
hashes. `generate_shaping_oracle.py` invokes **C++ HarfBuzz 11.2.1**, not HarfRust
or mikui, with `ot`, `ltr`, `Latn`, `und`, monotone grapheme clusters, original
UTF-8 offsets and beginning/end flags. The adjacent `.shaping.txt` files pin
every glyph ID, cluster start, advance, and offset in font units.

The engine tests compare all of those values at 11, 23 and 47.5 px, then check
placement and complete logical byte ranges. Source
`éffi fi fl q\u{301} é\u{301} e\u{301} ` exercises a multibyte prefix, three
ligatures, real mark attachment including a raised mark, normalization into a
precomposed glyph without losing original bytes, and trailing advancing space.
The first `ffi` is one glyph at bytes `2..5`; `é + acute` retains bytes `16..20`
and two glyphs; internally composed `e + acute` retains `21..24`.

Other tests verify whole-span Abel-to-Lato retry, failure of a deliberately
broken **shaped ligature outline**, successful retry using another complete
face, empty input, source/candidate/font caps, TTC index 1 identity, unsupported
controls/direction/orphan marks, unchanged registry revisions and unchanged
legacy `TextEngine` wrapping at three widths. Grouping the result at every
tested run cap preserves its original source and placement; those caps still
do not establish safe shaping or line-break boundaries.

The #773 supplied-mark measurement/paint fixture is retained unchanged. Its
`e + acute` geometry deliberately differs from an engine that normalizes to
`é`; it remains a placement proof rather than an engine oracle. No new GPU
fixture or claimed mixed-direction shaping fixture was added. `aאבz` is tested
as a rejected source; the older supplied visual-order unit fixture remains
explicitly synthetic.

## Engine and dependency review

[HarfRust 0.16.2](https://docs.rs/crate/harfrust/0.16.2) is a maintained safe Rust
HarfBuzz port, matching upstream HarfBuzz 15.2.0. Its published manifest declares
Rust 1.85 and MIT; its package also ships `LICENSE-UNICODE` (Unicode-3.0). Both
notices need retention when distributing the optional engine. The fontations
dependencies use MIT OR Apache-2.0; the small support crates use existing allowed
permissive licenses. `deny.toml` needs no license exception or ban removal.

Only `std` is enabled. No ICU, font-embedded Wasm interpreter, platform text
library, renderer, or GPU dependency is added. HarfRust's `wasm` feature means
an interpreter for font-provided modules; it is unrelated to compiling this
adapter for `wasm32-unknown-unknown` and stays disabled.

The lock adds 8 package versions: `harfrust 0.16.2`, `read-fonts 0.47.0`,
`font-types 0.12.7`, `yoke 0.8.4`, `yoke-derive 0.8.4`, `zerofrom 0.1.8`,
`zerofrom-derive 0.1.8`, `synstructure 0.14.0`. When this report was written
the lock also pinned Skrifa's read-fonts, so the gate carried two versions of
read-fonts and font-types; Skrifa has since been removed (static CFF decoding
is owned by `mikui-text`), leaving one. Two shared bumps are required: read-fonts requires
`once_cell >=1.21.4` (was 1.21.3), and yoke-derive requires `quote >=1.0.44`
(resolved 1.0.47, was 1.0.40). Attempts to preserve those two exact old versions
were rejected by Cargo. No other existing package version or frontend manifest
was changed. This is a deliberate feature-isolated footprint tradeoff, not a
silent upgrade of the default font decoder.

The default graph excludes HarfRust and the new font parsing/Unicode support
path. Enabling the adapter retains font selection and orchestration in mikui;
the narrow exception is documented in ADR 0002. RustyBuzz was not selected
because its upstream redirects new development to HarfRust. Broader layout
engines would own substantially more than the required shaping step.

`cargo tree --edges normal,build` counts 12 unique package versions including
mikui-text by default, 26 with the gate; native and wasm gate graphs are equal.
The 14 newly reachable versions (including host proc macros) are:

| Packages | License | Declared MSRV |
| --- | --- | --- |
| harfrust 0.16.2 | MIT + bundled Unicode-3.0 data notice | 1.85 |
| read-fonts 0.47.0, font-types 0.12.7 | MIT OR Apache-2.0 | 1.85 |
| yoke 0.8.4, yoke-derive 0.8.4 | Unicode-3.0 | 1.82 |
| zerofrom 0.1.8, zerofrom-derive 0.1.8 | Unicode-3.0 | 1.71.1 |
| synstructure 0.14.0 | MIT | 1.71 |
| syn 3.0.10 | MIT OR Apache-2.0 | 1.71 |
| bitflags 2.9.3 | MIT OR Apache-2.0 | 1.56 |
| foldhash 0.2.0 | Zlib | 1.60 |
| once_cell 1.21.4 | MIT OR Apache-2.0 | 1.65 |
| smallvec 1.15.1, stable_deref_trait 1.2.1 | MIT OR Apache-2.0 | not declared |

The workspace's 1.87 floor exceeds these declarations; a locked native
`cargo check` of all text targets with the gate was also run on Rust 1.87.0.

## Target footprint

The adjacent `302-shaping-footprint.py` builds the same exported CPU consumer
with the same embedded Lato font and legacy layout call in both variants. The
enabled variant additionally calls the actual adapter and consumes its placed
width. Release, debug=0, incremental=0, strip=none, two jobs. Both native and
wasm exports are executed at 23 px to detect a dead-code-only measurement.
These are linked consumer artifact sizes, not `.rlib` sizes or renderer-size
estimates. Sizes are deliberately unstripped. Timings use scoped warm caches
and are not performance benchmarks.

| Target | Gate off bytes | Gate on bytes | Delta | Gzip delta |
| --- | ---: | ---: | ---: | ---: |
| aarch64-apple-darwin cdylib | 1,314,296 | 2,748,920 | 1,434,624 | 548,655 |
| wasm32-unknown-unknown module | 2,560,022 | 3,842,340 | 1,282,318 | 388,718 |

Both native and Node 22.14.0 wasm calls return `133.23899841308594` with the
gate off and `264.9024963378906` with it on. The difference is the additional
shaped width, checked against the independent HarfBuzz sum of 11449 font units
at 23/2000 px per unit (`131.6635` px). The script asserts cross-target equality
and oracle agreement, not merely successful linking. Default and enabled
variants embed the same font. Raw results and exact subprocess commands are in
`target/issue302-evidence/footprint.json`.

This measured cost fits the explicitly opt-in CPU experiment: defaults exclude
the new engine path, no renderer forwards the feature, and no system text
toolchain or GPU dependency is introduced. It does not justify expanding the
scope without another dependency, cache, layout and target review.

## Completed validation

Completed 2026-12-13. See the [exact command ledger](302-opentype-shaping-commands.md)
for every command, scope, exit status, duration, common environment, and raw-log
locations. The final set passes, including:

- Locked aggregate workspace tests (**3370 passed**), dev build, release build,
  and strict all-target Clippy, with the three mutually exclusive showcases
  separated and mikui-py excluded per the macOS CI matrix.
- Separate test/build/strict-Clippy for all three showcases and supported
  embedded-Python parity mode; package-aware compatible all-feature suites,
  C/bridge backend combinations, Slug/bitmap example paths, gamepad and Bevy
  feature suites. GPU features compile with `--no-run`.
- Text gate test/build/strict-Clippy, **209 passing all-feature text tests**,
  compiler-pinned Rust **1.87.0** all-target check, and strict wasm all-target
  Clippy plus wasm test compilation for the gate.
- Locked wasm builds/Clippy for default text, core, DOM/web, bridge web,
  web-showcase, bitmap wgpu, WebGPU web, and shadcn WebGPU; core/web wasm test
  compilation. These are compile checks, not browser conformance execution.
- Four intentional conflicting-backend failures with the required guard
  message; full all-feature cargo-deny license audit; formatting and whitespace.
- Actual native and Node wasm execution of the separately linked consumer,
  with cross-target and independent advance-oracle assertions.

All Cargo build/test/check/Clippy invocations use at most two jobs, no
incremental compilation and debug=0 for dev/test/release and build overrides.
Tests use two harness threads. Native, wasm, compiler-pinned MSRV and footprint
caches are scoped separately and compatible within each scope. Lockfiles are
required for every validation build; only dependency/probe lock preparation
uses metadata resolution.

Initial wasm attempts exposed a Homebrew/rustup installation mismatch despite
matching 1.100.1 versions: Homebrew lacked wasm std. The final reruns pin PATH,
RUSTC and RUSTDOC to the rustup installation with that target. The original
`rustup run 1.87.0 cargo` check also inherited Homebrew rustc from PATH; its
success is superseded by the explicitly compiler-pinned 1.87.0 check. Original
failures and the two frontend Clippy no-target selections are retained in the
ledger; real `--lib` checks replaced the no-target selections. No source fix
was needed for those environmental failures. Existing Cargo manifest/license
allowance and SDK cache warnings remain in raw logs; strict Rust Clippy passes.

## Remaining production gates

#302 remains incomplete. `TextSystem`, its scalar cluster convention, bitmap
provider, width-invariant preparation/wrapping, rich-text consumers, and paint
paths retain their existing contracts. This adapter does not provide production
measurement/paint integration. Its returned `ClusterLine` has endpoint geometry,
not complete generation/style/cache identity or editing/caret semantics.

Before a renderer consumes engine output, define complete immutable run
identity, safe breaks plus context-dependent reshaping, cluster-aware fallback
and line metrics, and shared final measurement/paint geometry. Add script and
language itemization, UAX #9 paragraph and line ordering, grapheme/editing stops,
bidi caret affinity and tested mixed-direction fonts before claiming that
behavior. Variations, language/feature selection, missing sequence support,
broader scripts and adversarial-font coverage need separate work. Do not feed
`uniform_runs` cuts back into this independent-span adapter as safe breaks.

## Reproduction

From the repository root, apply the common scoped environment in the command
ledger before running Cargo directly:

```sh
python3 crates/text/tests/fixtures/lato/generate_shaping_oracle.py
cargo test -p mikui-text --features opentype-shaping --test opentype_shaping --locked
python3 docs/reports/302-shaping-footprint.py
```

CI retains its package-aware test/frontend matrices. New strict-Clippy native
and wasm gate checks plus the explicit MSRV gate ensure that renderer-default
builds do not need to enable shaping merely to validate it.
