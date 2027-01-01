# mikui-web component recipes

The browser renderer of [mikui](https://crates.io/crates/mikui): it draws the
components in the DOM, or on a WebGPU canvas with the `webgpu` feature. The
recipes below show how to use it. Licensed under [MIT](https://github.com/mikbry/ui/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/mikbry/ui/blob/main/LICENSE-APACHE), at your option.

The sizes, colours and class recipes of the style sheet and of the components come from [shadcn/ui](https://github.com/shadcn-ui/ui) (MIT, Copyright (c) 2023 shadcn): see `LICENSE-shadcn-ui.txt`.

## Readable sRGB WebGPU canvas (#464)

With the `webgpu` feature, `canvas::mount_with_render_mode` accepts
`CanvasRenderMode::ReadableSrgb` for an opaque SDR canvas. It blends in linear
light and preserves the near-black Card halo through presentation. The
[canvas guide](../../docs/studies/precision-464/production-canvas.md) covers
theme setup, fallback behavior, and the Chrome screenshot check.

## Owned Generic Dialog (#597)

`dialog::WebDialog` mounts the shared headless Dialog policy as a native modal
surface with visible heading/description, named Close button, live Tab cycle,
validated focus restoration and explicit close reasons. `WebDialogLayer` shares
the host overlay stack and retains dismissal gestures through controlled reentry.
The [standalone fixture](../../examples/dialog-dom/README.md) includes the Chrome
keyboard/pointer harness and documents the bounded scope and validation status.

## Retained Toast viewport (#597)

Add the shared `ToastViewport` to an ordinary DOM tree. Bind its node ID once
after mounting, with a connected, focusable return control outside the list.
Keep the mount alive and push from a later event so assistive technology can
observe the initially empty live log.

```rust
use mikui_web::{DomMount, Mikui, toast::{ToastPlacement, ToastViewport, WebToastViewport}};

fn notifications(button: web_sys::HtmlElement)
    -> Result<(DomMount, WebToastViewport), wasm_bindgen::JsValue>
{
    let mount = Mikui::new()?
        .child(ToastViewport::new(ToastPlacement::BottomRight))
        .mount()?;
    let id = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    };
    let toasts = mount.bind_toast_viewport(id, button)?;
    Ok((mount, toasts))
}
```

`push(variant, message, lifetime)` returns a stable ID for `apply(ToastTarget)`.
Use `None` for persistent rows or `Some(Duration)` for a monotonic deadline.
The host schedules one timeout for the earliest deadline and sleeps when none
remain. Read and minimise actions preserve deadlines. The newest three entries
appear at the selected corner. The ninth active entry dismisses the oldest
through the shared stack. `stack()` returns a snapshot including history.

The list uses a manual HTML popover to stay in the selected viewport corner
even inside a transformed or clipped container. It remains a DOM descendant
of the mount, preserving local styles and Tab order.

New messages leave focus in place. Escape dismisses the focused row.
Removing that row focuses a surviving Dismiss button or the return control,
including when the viewport lives inside an open or closed shadow root.
A blur handler can inspect the stack, push another notification, redirect
focus or drop the mount. The owner reconciles any changes after blur returns.
A separate polite log announces unread additions in push order. Dropping
or replacing the mount releases the timer, listeners, rows and log, and
invalidates cloned handles. `WebRenderer::clear` retires mounts inside departing
light-DOM children, including mounts created during blur and those inside nested
open or closed shadow roots. Reattaching the host cannot revive them. Mounts in
the renderer root's own shadow tree stay live, including those in children
moved there by a blur handler during clear. New mounts at the root also survive
clear. An explicit `Mikui::mount` replaces all light-DOM children.

The [grouped showcase](../../examples/web-showcase/README.md)
uses `Mikui::new_in` to give this example an independent mount surface.

## Owned Dropdown action menu (#597)

`dropdown::WebDropdown` mounts the shared headless Dropdown through #271's
binding, stack and placement contract. Independent mounts share one
`WebDropdownLayer` per document. The [isolated DOM recipe](../../examples/dropdown-dom/README.md)
covers trusted keyboard/pointer input, disabled rows, wrap/dismissal, focus
return and teardown, and records the remaining submenu/backend work on #597.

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
    mounted.set_text_class(status, "text-primary font-bold")?;
    Ok(mounted)
}
```

`set_text` updates the runtime node and its existing DOM element without
recreating siblings or their action handlers. Equal content returns `false`
without writing the DOM. It rejects stale IDs, other node kinds, rich text,
Text with children, disturbed payloads, and detached targets before changing the tree. Drop the
read guard from `tree()` before calling `set_text`.

`set_text_class` replaces ordinary plain leaf Text's raw CSS class through the
normal renderer mapping and runtime style resolution. It retains the Element,
payload Text node, selection, listeners and unrelated siblings. Empty class
removes the attribute; equal values make no writes. Only ordinary Root/View
ancestry is supported. Rich text, component-owned contexts, structural DOM
disturbance and changes to the exact `hidden` token return `DomUpdateError`
before writes. A failed attribute write leaves the runtime unchanged; restoring
original bindings or browser methods permits retry. Release `tree()` guards
before this operation too. See the [class-update contract and browser proof](../../docs/design/2026-12-12-dom-live-text-class.md).

This is a narrow explicit update path, not a general dirty-tree reconciliation
loop. It leaves pending tree dirtiness intact. Worker ingress/wake (#272),
theme selection (#204), and custom projections (#597) remain separate. See
the [scope and verification record](../../docs/design/2026-12-12-dom-live-text-update.md).

## Retained Button state (#296)

`DomMount::set_button_state(id, label, disabled)` updates an ordinary leaf
Button under the mounted Root or an ordinary View. It keeps the native button,
variant, class and action. Label changes preserve focus on an enabled button.
Disabling uses the native disabled state and follows the browser's focus
behavior. An initially disabled Button can be enabled through the same API.

Get the Button's `NodeId` from `tree()` or from a retained insertion. Release
the tree read guard before calling the update. The original mount surface,
target and ancestor bindings must validate even when the requested state is
equal. Equal state returns `Ok(false)` without advancing revisions or writing
to the DOM. A changed state advances the runtime revision once and preserves
pending dirtiness. Restoring a disturbed DOM binding allows a retry.

Run the browser suite with `wasm-pack test --headless --chrome crates/web --locked`.
For trusted keyboard and pointer checks, start a ChromeDriver matching Chrome
with `chromedriver --port=9515` in a separate terminal. Use a `wasm-bindgen` CLI
matching the version in `Cargo.lock`.

```sh
wasm=$(cargo test -p mikui-web --target wasm32-unknown-unknown --test live_button \
  --no-run --locked --message-format=json | jq -r \
  'select(.reason == "compiler-artifact" and .target.name == "live_button") | .executable // empty')
fixture=$(mktemp -d)
wasm-bindgen --target web --out-name fixture --out-dir "$fixture" "$wasm"
node crates/web/tests/live_button.mjs "$fixture"
```

## Retained TextField and Checkbox state (#296)

`DomMount::set_text_field_state(id, value, placeholder, disabled)` updates an
ordinary leaf TextField under the Root or an ordinary View. It preserves the
input element, its HTML id and label association, class, validation state,
and editing listeners. A value replacement removes line breaks and keeps the
live selection's UTF-16 offsets and direction, clamped to the new value.
An offset inside a surrogate pair advances to the end of that pair in both
the native selection and the runtime edit state.
Placeholder-only changes keep the current focus and selection. Disabling
releases focus and removes the field from the tab order. An initially
disabled field can be enabled in place.

Browser editing, including composition, stays on the native input. Host value
replacements and disabling can interrupt an active IME composition. The
retained update API tracks value, selection and focus. Composition text and
session state remain browser-owned and are outside the rollback contract.

`DomMount::set_checkbox_props(id, props)` accepts the complete existing
Checkbox props object with changes to the boolean `checked`,
`indeterminate`, and `disabled` fields. Host updates preserve the input and
its change handler and do not invoke the application's change callback.
Checkboxes use this property API. The structural key APIs support ordinary
Views and leaf Text, Button and TextField. Component-owned projections keep
their typed scope rejection.

Release the `tree()` read guard before either update. Both APIs validate the
original mount and target even for equal state. A rejected write leaves the
tree unchanged, and restoring a disturbed binding permits retry.

The browser suite includes TextField state, binding rejection and retry, and
key removal followed by generation reuse. For trusted Tab and typing, use
the Button fixture commands above with `live_text_field` in place of
`live_button`.

## Keyed sibling permutations (#296)

`DomMount::reorder_children(parent, &ids)` permutes a complete mounted sibling
list using full generational `NodeId`s as keys. `keyed_children` binds your
application keys once to those IDs:

```rust
fn reorder_status() -> Result<mikui_web::DomMount, wasm_bindgen::JsValue> {
    use mikui_web::{Mikui, Text, TextField};
    let mounted = Mikui::new()?
        .child(Text::new("Status"))
        .child(TextField::new("Edit me"))
        .mount()?;
    let (parent, ids) = {
        let tree = mounted.tree();
        (tree.root(), tree.get(tree.root()).unwrap().children.clone())
    };
    {
        let keyed = mounted.keyed_children(parent, &[("status", ids[0]), ("editor", ids[1])])?;
        keyed.reorder(&["editor", "status"])?;
    }
    Ok(mounted)
}
```

`reorder_level(parent)` distinguishes the mount **Root** from an ordinary
**View** list. Both support whole retained View subtrees containing ordinary
Views, plain leaf Text, leaf Button and leaf TextField. Component-owned Views,
custom projections, ratio frames, rich Text, tables, scrolling/windowed
collections and other node kinds are rejected. An unsupported sibling outside
the reordered View is left alone, provided its ancestor context is ordinary.

Every request validates unique complete keys, generations, supported shape,
and creation-time DOM bindings before changes. Duplicate/unknown/omitted keys,
foreign children, detached/replaced/reparented/out-of-order DOM, and active tree
borrows return `DomUpdateError`. Restoring the original DOM permits retry;
no rejected target clears dirtiness or advances runtime revisions. Equal order
is DOM quiet. A native DOM exception is surfaced as `DomUpdateError::Dom`.

Moves use the browser's native state-preserving
[`Element.moveBefore`](https://developer.mozilla.org/en-US/docs/Web/API/Element/moveBefore)
and reuse the existing elements and handlers, including a moved input's focus
and backward selection. Browsers without it return `MoveBeforeUnavailable`
for changed order; equal order needs no browser capability. No remove/reinsert
fallback is used. Button callbacks can reorder or patch their own mount, and
mount disposal removes its listeners even after moves or during dispatch.

This path reuses the runtime keyed diff and `AppTree::reorder_children`.
It does not insert, remove, reparent or rebuild keys, acknowledge tree dirtiness,
subscribe to worker scheduling, or reconcile arbitrary props. Dropping the
key association leaves its children mounted; dropping `DomMount` disposes the
whole mount. See the [scope and browser proof](../../docs/design/2026-12-12-dom-live-keyed-reorder.md).

## Keyed child removal (#296)

`DomMount::remove_child(parent, child)` removes one direct child and its
descendants. A `keyed_children` association also supports `keyed.remove(&key)`.
It uses the same ordinary Root/View and supported subtree boundary as reorder.
All IDs, scope and exact container bindings are validated before writes.
Unknown keys, stale IDs, foreign children, unsupported subtrees, disturbed DOM
and busy tree borrows return typed `DomUpdateError`s and permit retry after
correction. A Button action shared with a surviving Button returns `SharedAction`.

Surviving nodes and listeners stay in place, preserving input focus/selection
and document selection in retained text. Removed descendant IDs become stale;
their Button registrations, DOM bindings and listeners are released immediately.
Saved detached controls are inert. A removed key cannot be rebound: removing
it again returns `MissingNode`; reorder accepts the surviving keys only.
Dropping a key association still leaves its remaining children mounted.

Removal uses native `removeChild` and does not require `moveBefore`. Callbacks
can remove their own subtree and keep updating the mount. Pending dirtiness
and processing epochs retain their existing contract. This is an explicit
operation; it adds no insertion, reparenting, arbitrary property reconciliation
or worker scheduling. See the [scope and browser controls](../../docs/design/2026-12-12-dom-live-keyed-removal.md).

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
foreground, radius, and edge (a 1px ring just outside the box, not a border),
plus disabled Button opacity and pointer behavior. Other layout utilities and Button variant styles remain
application-owned. No global reset, palette, padding, or typography is installed.

Card reads `--card`, `--card-foreground`, `--foreground` (its ring, at 10%), and
`--radius-xl`, or `--radius` times 1.4 when that is not set (#647 —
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
.featured-card { padding: 8px; box-shadow: 0 0 0 2px gold; }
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
keyboard-selection treatment, `mikui-graphics`'s pointer-hover-driven paint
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

### Selectable application contrast (#204)

Install [`high-contrast.css`](high-contrast.css) **after** the component recipe
and application theme CSS, or embed `mikui_web::HIGH_CONTRAST_CSS` in a final
`<style>`. Select it through the existing application theme owner:

```rust,no_run
use mikui_web::{ContrastMode, WebApp};
let mut app = WebApp::new("app")?;
app.set_contrast_mode(ContrastMode::High)?;
// Later, restore the selected light/dark mode and accent palette:
app.set_contrast_mode(ContrastMode::Standard)?;
# Ok::<(), wasm_bindgen::JsValue>(())
```

The preference is opt-in, defaults to `Standard`, and uses the independent
`mikui-contrast-mode` local-storage key (`standard`/`high`). Missing or unknown
values use `Standard`; unavailable storage still allows in-memory switching.
The first `WebApp` in a document reads that saved value. All mounts in the same
live document share subsequent selections, even if storage reads or writes fail
or every app is dropped. Mounting or changing light/dark or accent cannot restore
a stale contrast value. Storage is read again in a new document after reload.
`High` applies `mikui-high-contrast` to `<body>` and preserves the existing
light/dark and color-theme choices, including changes made while it is active.
The renderer continues to install no CSS automatically.

This DOM preset uses existing token names with opaque black surfaces, white
text, yellow primary/selection/focus, bright muted text and pink invalid
borders. Its intent is at least 7:1 text and 3:1 boundaries/focus for the
[measured controls and states](../../docs/reports/contrast-204/README.md).
The optional recipe replaces translucent input fills, uses opaque focus
outlines, and keeps disabled Button/TextField/SegmentedSelect content legible.
Native disabled semantics still apply. Browser forced colors remain enabled;
the existing #729 selection underline still applies there.

Applications own Button variants and any custom state CSS. Their variants
should read the tokens (see the standalone fixture). Descendant token
overrides, arbitrary opacity, images, custom controls, other component
recipes and other backends require their own measurements. This is one
application-level DOM path, not a screen-reader or all-components acceptance
claim. #179's native UI-scale setting is unchanged; the browser fixture
separately verifies host CSS zoom at 1×, 1.5× and 2×.

### Selectable application plain font (#204)

Install [`plain-font.css`](plain-font.css), exported as `PLAIN_FONT_CSS`, after
application font rules. Put `mikui-font-scope` on the owning application
container, and `mikui-font-decorative` on each decorative **leaf** Text,
Button or TextField. Only those leaves participate; keep icons, code, HUDs and
independently owned content unmarked. This recipe does not change font sizes,
weights, styles, line heights or existing defaults.

```rust,no_run
use mikui_web::{FontMode, Mikui};
use mikui_core::components::{Button, Card, Text};
let ui = Mikui::new()?;
let app = ui.app(); // Capture the real settings owner before run consumes ui.
ui.child(Card::new().class("mikui-font-scope")
    .child(Text::new("Decorative heading").class("mikui-font-decorative"))
    .child(Button::new("Use plain font").on_press(move || {
        let mut app = app.borrow_mut();
        let next = if app.get_font_mode() == FontMode::Plain {
            FontMode::Authored
        } else {
            FontMode::Plain
        };
        app.set_font_mode(next).unwrap();
    })))
    .run()?;
# Ok::<(), wasm_bindgen::JsValue>(())
```

`WebApp::set_font_mode(Plain)` selects system sans-serif; `Authored` restores
the application's original cascade. Optionally set `--mikui-plain-font-family`
on the scope to a registered body stack ending in `system-ui, sans-serif`.
The browser handles unavailable faces and missing glyphs through that stack.
The recipe intentionally replaces only family; author bold/italic semantics
remain. Consumers must avoid fixed heights or clipping that assume their
original font metrics, and update any separately cached geometry themselves.

The `mikui-font-mode` local-storage key stores `authored`/`plain`. Missing or
unknown values start in Authored. The live document selection is shared by
all `WebApp` instances, survives their drop/remount and cannot be overwritten
by a stale peer's mount or theme change. Reload reads storage again. Storage
failure still permits in-memory switching; it cannot promise persistence
through reload when writes are denied. Tabs do not synchronize live changes.

A class on `<html>` selects the optional recipe, but only marked leaves in
opted-in containers change. Browsers reflow existing DOM nodes with the same
resolved fonts used for paint; focus, input selection and action handlers do
not require remounting. This covers ordinary flowing DOM content; canvas,
workers, windowed collection metric caches and live DOM reorder changes are
outside the contract. See the [Chrome evidence](../../docs/reports/plain-font-204/README.md)
for narrow layout, 2× host CSS zoom, actual painted fonts, hit/focus, field state,
mount/reload and unavailable storage measurements. This advances one #204
acceptance case and does not close its native or screen-reader work.

### Resizable panels (#583)

`mikui_web::resizable::WebResizable` projects a bounded headless split into
two persistent DOM panel slots and one keyboard- and pointer-operable
separator. See the [Resizable contract and showcase](../../docs/resizable.md).
