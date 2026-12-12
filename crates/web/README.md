# mikui-web component recipes

## Retained plain Text updates (#296)

`Mikui::mount()` returns a `DomMount` owner for explicit post-mount plain
leaf Text updates. Keep the owner in your application state; dropping it
removes its wrapper and disposes that mount's listeners and subscriptions.
`Mikui::run()` keeps its existing page-lifetime behavior.

```rust
fn mount_status() -> Result<mikui_web::DomMount, wasm_bindgen::JsValue> {
    use mikui_web::{Mikui, Text};
    let mounted = Mikui::new()?.child(Text::new("Waiting")).mount()?;
    let status = {
        let tree = mounted.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    mounted.set_text(status, "Ready")?;
    Ok(mounted)
}
```

`set_text` updates the runtime node and its existing DOM element without
recreating siblings or their action handlers. Equal content returns `false`
without writing the DOM. It rejects stale IDs, other node kinds, rich text,
Text with children, and detached targets before changing the tree. Drop the
read guard from `tree()` before calling `set_text`.

This is a narrow explicit update path, not a general dirty-tree reconciliation
loop. It leaves pending tree dirtiness intact. Worker ingress/wake (#272),
theme selection (#204), and custom projections (#597) remain separate. See
the [scope and verification record](../../docs/design/2026-12-12-dom-live-text-update.md).

## Component styling

`mikui-web` renders `Card` as `<div class="card ...">`, `Button` as a native
`<button class="btn ...">`, and `Image` (#196) as a native
`<img class="image image-contain|image-cover ...">` for its decoded-bytes
source, or a `<div class="image-texture-placeholder">` for a host GPU-texture
source (no web equivalent of that handle). Applications own the theme and may
supply all CSS themselves. Rendering does not install CSS or change theme
variables.

`Image`'s `<img>` sources from a `data:` URI built directly from the same
PNG/WebP bytes `mikui-core` already decoded once (to validate them and recover
`width`/`height`) — the browser's own decoder handles the rest, so no pixel
data is re-decoded or re-encoded in `mikui-web`. `border-radius` on the `<img>`
itself clips its bitmap directly; `object-fit: contain`/`cover` (from the
`image-contain`/`image-cover` class the node's `fit` picks) governs how it
fills a box whose aspect ratio differs from the image's own — set via an
ordinary `w-*`/`h-*`/`flex-1` class on the `Image`, the same as any other
element.

For default Card chrome and disabled Button styling, import the public
[`styles.css`](styles.css) before your application styles, or embed the exact
same stylesheet from Rust. When using reset/base layers such as Tailwind
Preflight, declare the layer order first as shown below.

```rust
fn install_component_recipe() -> Result<(), wasm_bindgen::JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let style = document.create_element("style")?;
    style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
    document.head().unwrap().append_child(&style)?;
    Ok(())
}
```

The recipe needs no Tailwind build or showcase assets. It defines Card's fill,
foreground, 1px border, radius, and shadow, plus disabled Button opacity and
pointer behavior. Other layout utilities and Button variant styles remain
application-owned. No global reset, palette, padding, or typography is installed.

Card reads `--card`, `--card-foreground`, `--border`, and `--radius-xl` (#647 —
previously the flat `--radius`, matching shadcn/ui's real `Card`, which uses
Tailwind's `rounded-xl` rather than its base radius) as complete CSS values,
with neutral fallbacks. Set them on the app root or a card; unstyled children
inherit the foreground. `Image` reads the plain `--radius` (unchanged — the
same clip radius every backend's `Image` applies unconditionally — see ADR
0015), and its host-texture placeholder reads `--muted`/`--muted-foreground`.
The `mikui-defaults` cascade layer and `:where()` selectors let application
classes override defaults, even when those unlayered classes appear earlier in
the stylesheet. For example:

```css
.my-app { --card: #202024; --card-foreground: #fafafa; --radius-xl: 12px; }
.featured-card { border-color: gold; }
```

A plain `@import "tailwindcss"` with no app-defined `--radius-xl` of its own
gets Tailwind's own default radius scale instead of this recipe's neutral
fallback — Tailwind's `@theme` variables are real CSS custom properties, so
one already being defined (by Tailwind itself) always outranks a `var(--x,
fallback)` fallback, which only ever applies when the variable is undefined
entirely. `--radius-md` (used by `TextField`'s own recipe, `crates/web/
styles.css`) behaves the same way.

Use `Card::new().class("featured-card")` to retain both classes. A consumer using
its own cascade layers should declare `mikui-defaults` after reset/base layers
and before its override layers.

With Tailwind 4, establish this order **before any imports or injected styles
first declare the layers** (adjust the recipe path for your application):

```css
@layer theme, base, mikui-defaults, components, utilities;
@import "tailwindcss";
@import "../../crates/web/styles.css";
@import "./app.css";
```

This places the recipe above [Tailwind Preflight](https://tailwindcss.com/docs/preflight)
in `base`, which resets borders and button opacity, while keeping application
`components`, Tailwind `utilities`, and unlayered rules able to override it.
Importing the recipe before Tailwind without that declaration lets Preflight
erase the defaults; importing it after Tailwind without the declaration puts
defaults above utilities. The same ordering applies when embedding
`DEFAULT_COMPONENT_CSS` from Rust. Tailwind-free consumers need no additional
layer declaration unless they use their own reset or override layers.

Disabled buttons keep native `disabled` semantics and `pointer-events: auto`:
they dim and block pointer hits on their painted surface without activating.
Do not add `pointer-events: none` to disabled buttons when overlapping controls
must remain blocked. Scope custom hover effects to `:enabled:hover`.

### `hover:`/`focus:`/`disabled:`/`active:` classes need no backend wiring (#294)

`mikui-runtime`'s class parser (#269) resolves these state-variant prefixes
into `ResolvedStyle::hover`/`::focus`/`::disabled`/`::active` for backends
that have no native state-pseudo-class equivalent (`mikui-console`'s
keyboard-selection treatment, `mikui-wgpu`'s pointer-hover-driven paint
walker). `mikui-web` is not one of those backends: `render.rs` forwards
`node.class.raw()` straight into `set_class_name` and never consumes
`ResolvedStyle`, so a `hover:bg-card`-shaped class already gets the
browser's own real `:hover`/`:focus`/`:disabled`/`:active` behavior, no
different from any other utility class on the element. This is a
documentation-only closure for this backend — there is nothing for
`mikui-web` to wire.

One caveat: the parser recognising a class does not make it real CSS on
its own. A Tailwind build still needs that literal class text under its
`content` globs, or in its `safelist` — `examples/web-showcase/tailwind.config.js`
safelists a few hand-picked `hover:*`/`focus-visible:*`/`disabled:*`
utilities today, not every role `ResolvedStyle`'s parser recognizes.

The standalone [browser smoke fixture](../../examples/web-recipe-smoke/README.md)
checks actual computed styles, consumer overrides, inheritance, and overlapping
disabled/active button dispatch through the public web entry point. Its separate
[Tailwind cascade check](../../examples/web-recipe-smoke/README.md#tailwind-cascade-regression)
compiles the public import recipe and showcase CSS, checks browser computed
styles and overrides, and rejects the old ordering as a negative control.
