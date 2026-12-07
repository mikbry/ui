# mikui Component Gallery

A native (`mikui-wgpu`) catalogue of every component currently promoted into
the shared `mikui-core` contract — today, [`Button`](../../crates/core/src/components/button.rs)
and [`Card`](../../crates/core/src/components/card.rs). One section per
component, with its meaningful state variants shown side by side.

This is the native counterpart to #278's web/shadcn-parity fixture, but
with no external reference to compare against — its only job is to keep
every contract-level component visible and inspectable on the native
backend as #270's promotion programme adds more of them. It is
**additive**: `examples/native-showcase` / `examples/showcase-common`'s
existing marketing-style landing page is unchanged.

Tracked at [#276](https://github.com/mikbry/ui/issues/276) (the
shadcn/ui catalogue tracker) — add this gallery's sections next to a
row there as each component clears the three-backend bar.

## Launch

```bash
cargo run -p component-gallery --release
```

Opens a window (title `mikui`) rendering the gallery. Close the window, or
`Ctrl+C` the process, to exit.

### CI / headless smoke

```bash
HEADLESS=1 cargo run -p component-gallery --release
```

Exits after a single walker pass with no display server required — the
same `HEADLESS` contract `native-showcase` and the other wgpu examples
use. This does not produce a screenshot; it only proves the tree builds
and walks without panicking.

## Capturing a screenshot

As of #354, capture is automated — no more manual OS screenshot tools.
`examples/wgpu-screenshot` drives each of this gallery's sections (via the
same `examples/showcase-common` section builders this gallery itself uses)
through #106's offscreen harness instead of a real window, and writes one
PNG per section:

```sh
cargo run -p wgpu-screenshot --release --features offscreen
```

See `examples/wgpu-screenshot/README.md` for the full command reference,
the per-section canvas sizes, and — for Button/Card/Input/Scroll Area — a
documented comparison table against the same pinned shadcn/ui reference
`examples/shadcn-parity` uses.

## Growing this gallery

As [#270](https://github.com/mikbry/ui/issues/270)'s promotion programme
lifts more components into the shared `mikui-core` contract, add that
component's section to `create_gallery_ui` in
[`examples/showcase-common/src/lib.rs`](../showcase-common/src/lib.rs) in
the same PR — see the doc comment on `create_gallery_ui` for the
convention each section follows (a heading naming the component and its
variants, then the variants rendered side by side).
