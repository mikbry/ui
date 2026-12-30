// The legs of the `test` job: each is one `cargo test` call of its own, so that
// Cargo never unifies the features of two legs. `run-test-legs.mjs` runs the
// legs of one group, one after the other, on one machine with one `target`.
// Legs that share dependencies are in the same group. `ci.yml` has a matrix of
// these groups and the systems; `test-legs.test.mjs` holds both against this
// list.
//
// Package-aware feature matrix (#105). The `workspace-default` leg runs default
// features only; feature-gated code (`mikui-runtime`'s `snapshot`,
// `mikui-core`'s `serde`, …) would rot undetected without exercising it where
// it lives. A naive workspace `--all-features` cannot be used: Cargo feature
// unification would enable conflicting backends on the `mikui` bridge at once
// and trip the #102 one-backend `compile_error!`, and `mikui-py`'s
// interpreter-linked `parity-test` mode is mutually exclusive with its default
// `extension-module` link. So the axis is PER-CRATE instead:
//
//   * Compatible crates get `--all-features` (mutually-compatible per crate).
//   * The `mikui` bridge is tested per-individual-backend AND
//     `--no-default-features` — NEVER all backends together (#102).
//
// Two crates can't take `--all-features` and are handled package-aware:
//   * `mikui-c` — its `web` + `console` features each forward a *different*
//     primary backend to `mikui`, so `--all-features` enables two backends and
//     hits the #102 guard. Tested per-backend instead.
//   * `mikui-graphics` — `--all-features` pulls `gpu-tests`, which asserts a
//     real Vulkan/Lavapipe adapter and fails (no silent skip) on the displayless
//     runner. Compiled with `--no-run` here; the `gpu-offscreen` job owns the
//     actual GPU execution of `gpu-tests` (+ `slug`).
//
// `mikui-py` has no leg of its own — its dedicated `mikui-py-bindings` job owns
// its interpreter-linked feature combinations.

export const GROUPS = ['workspace', 'graphics', 'crates'];

const leg = (group, name, args) => ({ group, name, args: args.split(' ') });

export const LEGS = [
  // Default-feature workspace test (integration + examples + default paths).
  // Backend-pinned examples excluded — they can't be unified into one build
  // under the #102 one-backend guard; the `mikui-examples` job covers them
  // package-aware.
  leg('workspace', 'workspace-default', '--workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase'),
  // Compatible crates: `--all-features` per-crate.
  leg('crates', 'mikui-core', '-p mikui-core --all-features'),
  leg('crates', 'mikui-runtime', '-p mikui-runtime --all-features'),
  leg('crates', 'mikui-text', '-p mikui-text --all-features'),
  leg('crates', 'mikui-web', '-p mikui-web --all-features'),
  leg('crates', 'mikui-console', '-p mikui-console --all-features'),
  leg('crates', 'mikui-color', '-p mikui-color --all-features'),
  leg('crates', 'mikui-vector', '-p mikui-vector --all-features'),
  leg('graphics', 'mikui-vector2d-wgpu', '-p mikui-vector2d-wgpu --all-features'),
  // mikui-graphics: compile-only `--all-features` (gpu-tests can't run here).
  // On Linux, `ci.yml` installs the AT-SPI headers before the `graphics` group
  // and runs the display and accessibility tests after it.
  leg('graphics', 'mikui-graphics-compile', '-p mikui-graphics --all-features --no-run'),
  // mikui-graphics, actual crate default (slug ON as of the 2026-11-17
  // promotion) — sanity check that the real default a consumer gets actually
  // builds and passes with no flags at all.
  leg('graphics', 'mikui-graphics-default', '-p mikui-graphics'),
  // mikui-graphics, `--no-default-features`: every other leg (workspace-default,
  // host-embed-wgpu's own default-on from #259, and mikui-graphics-default
  // above) now agrees on slug ON, so nothing exercises `mikui-graphics`'s
  // `cfg(not(feature = "slug"))` path (e.g.
  // `dot::tests::off_slug_dot_is_byte_identical_to_v0_10_0`) unless pinned
  // explicitly here. Bitmap/triangulated-`Quad` stays the permanent
  // debug-fallback and visual-regression oracle per ADR 0002 — this leg is what
  // keeps it from silently rotting.
  leg('graphics', 'mikui-graphics-no-slug', '-p mikui-graphics --no-default-features --features winit'),
  // mikui-c: per-backend (web+console can't coexist — #102).
  leg('crates', 'mikui-c-console', '-p mikui-c --no-default-features --features console'),
  leg('crates', 'mikui-c-web', '-p mikui-c --no-default-features --features web'),
  // mikui bridge: each primary backend separately + no-default-features.
  leg('crates', 'mikui-bridge-web', '-p mikui --no-default-features --features web'),
  leg('crates', 'mikui-bridge-console', '-p mikui --no-default-features --features console'),
  // `--no-default-features` here suppresses mikui's own `default = ["slug"]`
  // (#311): `wgpu` alone (without `--no-default-features`) still resolves `slug`
  // ON, same as every other consumer that doesn't explicitly opt out. This
  // leg's behavior flipped from implicit slug-on to real slug-off in #311 —
  // it's the bitmap/no-slug bridge-level coverage `native-showcase`'s own
  // `--no-default-features --features wgpu` opt-out path relies on.
  leg('graphics', 'mikui-bridge-wgpu', '-p mikui --no-default-features --features wgpu'),
  // The explicit `slug` forward (#311, `slug = ["mikui-graphics?/slug"]`, a
  // *weak* dependency feature) — what `native-showcase`'s own default now
  // exercises through the declarative bridge. `macos-winit` builds the winit
  // window on macOS, so `winit_state` runs its winit cases there; it changes
  // nothing on other systems. The leg above keeps the AppKit-only build.
  leg('graphics', 'mikui-bridge-wgpu-slug', '-p mikui --no-default-features --features wgpu,slug,macos-winit'),
  leg('crates', 'mikui-bridge-no-default', '-p mikui --no-default-features'),
];

export const SYSTEMS = ['linux', 'darwin'];

/** The arguments of `cargo` for a leg on a system, as `process.platform` names it. */
export function argumentsOf({ name, args }, system) {
  // `mikui-py` is out of the macOS runs: see the comment of the `clippy` job.
  // Every other leg names its package and never builds it.
  const excluded = system === 'darwin' && name === 'workspace-default' ? ['--exclude', 'mikui-py'] : [];
  return ['test', ...args, ...excluded, '--locked'];
}
