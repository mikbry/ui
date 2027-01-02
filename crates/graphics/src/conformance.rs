//! Headless parity/conformance snapshot (#577, extended by #589).
//!
//! `mikui_runtime::snapshot::TreeSnapshot` has no computed layout and no
//! resolved theme values — it can't, since `mikui-layout` and `mikui-graphics`
//! both *depend on* `mikui-runtime` (the reverse dependency would be
//! circular). [`conformance_snapshot`] is the other half: it runs the exact
//! same [`mikui_layout::compute_layout`] pass `crate::walker`'s real paint
//! walk uses, against the caller's own [`WgpuLeafMeasure`] (so it reserves
//! space for whatever the caller's renderer will actually paint — Slug vs.
//! bitmap glyph metrics, real font ids — rather than a second, possibly
//! disagreeing measurer) — proved GPU-free and theme/measurer-compatible by
//! `crates/graphics/tests/mikui_layout_interop.rs` — and attaches the result to
//! a [`TreeSnapshot`], so this runs in a plain `cargo test`/CI process: no
//! GPU adapter, no live window, deterministic.
//!
//! ## Ancestor-aware theme resolution (#589)
//!
//! #577 shipped a *flat* per-node callback ([`TreeSnapshot::for_each_node_mut`])
//! with no ambient-ancestor or live-interaction-state context, so it
//! deliberately scoped to only the theme values that need neither. #589
//! replaces that flat callback with a real depth-first descent — mirroring
//! `crate::walker::walk_app_tree`'s own `WgpuRenderCtx::current_foreground`/
//! `current_background` ambient cascade — so the rest of `conformance.rs`'s
//! original gap list can close *without* a second, parallel color-resolution
//! path that could drift from `render_button`/`render_text`/
//! `render_text_field`'s real one (the "two copies that can drift" bug class
//! #577 exists to catch): every color below is resolved by calling the exact
//! same `pub(crate)` functions those `render_*` functions now call too
//! (`crate::walker::button_colors`, `resolve_card_colors`,
//! `resolve_text_color`, `resolve_text_field_style`,
//! `view_ambient_foreground`/`view_ambient_background`).
//!
//! What this builder now attaches:
//!
//! - **`Button`** — fill/border/text color + label font size, for *both*
//!   enabled and disabled buttons. A disabled button's colors are dimmed
//!   against the tracked ambient backdrop (the nearest ancestor `Card`/
//!   `bg-*` `View` fill, or the page itself with neither) — exactly
//!   `render_button`'s own `disabled_dim` branch. An enabled button also
//!   resolves its `hover:`/`active:` class-override colors, or the
//!   variant's built-in `active_*` fallback, whenever the caller opts into
//!   [`ConformanceInteractionState::hovered_node`]/`armed_node` naming this
//!   node — see "Interaction state" below.
//! - **`Card`** — fill/border, resolved through `resolve_card_colors` (#382):
//!   idle, unless the caller's [`ConformanceInteractionState::hovered_node`]
//!   names this node *and* its class declared a `hover:` override, in which
//!   case that override's background/foreground wins the same way a
//!   `Button`'s does — a `Card` has no built-in `active_*` hover fallback of
//!   its own, so an un-overridden hover is a no-op here, same as it is in
//!   `render_card`.
//! - **`Text`** — font size (unchanged from #577) *and* color: resolved
//!   against the node's own `text-*` class if any, else the tracked ambient
//!   foreground (the nearest ancestor `Card`'s or `bg-*`/`text-*` `View`'s
//!   cascade, or the theme's default body color with neither) — exactly
//!   `render_text`'s own inheritance.
//! - **`TextField`** — fill/border/text/placeholder color + font size,
//!   idle or `invalid`, dimmed while `disabled`, and reflecting the real
//!   [`mikui_runtime::AppTree::focused_text_field`] chrome (including a
//!   `focus:` class override) whenever the tree the caller built actually
//!   has this field focused — `render_text_field`'s own resolution, called
//!   verbatim. This needs no opt-in: a `TextField`'s focus is tree state
//!   (`AppTree::focused_text_field`), not a live pointer/keyboard signal, so
//!   it's always visible to a headless snapshot that walks the same tree.
//!
//! ## Interaction state
//!
//! A `Button`'s `hover:`/`active:` class overrides (and the built-in
//! `active_*` hover/press fallback) resolve against *live* pointer state
//! (`WalkOptions::hovered_node`/`armed_node`) that only a real host
//! (`WgpuApp`) tracks — `mikui-runtime`'s `AppTree` carries no such state
//! itself (unlike `focused_text_field`, above). [`ConformanceInteractionState`]
//! is the explicit, opt-in way for a caller that *does* have a live
//! `WgpuApp`/pointer state to hand (or simply wants to compute "what would
//! this button look like hovered/armed") to supply it; its `Default` is the
//! honest "no live host" baseline (no node named, `BlendSpace::Linear`,
//! guessed `tokens.surface` backdrop) — the same fallback
//! `crate::walker::walk_app_tree` itself uses when a caller passes no
//! [`crate::walker::WalkOptions::hovered_node`]/`armed_node`/`root_backdrop`.
//! One state per call: to inspect a button's idle, hovered, *and* armed
//! theme, call [`conformance_snapshot`] three times with three different
//! [`ConformanceInteractionState`] values, each diffed against the one
//! `NodeId` under test — it does not pack multiple simultaneous states into
//! one [`mikui_runtime::snapshot::ResolvedTheme`].
//!
//! `focused_node` (the keyboard Tab-focus cycle target, `WalkOptions::focused_node`)
//! is deliberately **not** a field here: `render_button` only ever reads it
//! to paint a focus *ring* (`emit_focus_ring`, outside this crate's own
//! fill/border/text paint, and with no corresponding
//! [`mikui_runtime::snapshot::ResolvedTheme`] field to report it through) —
//! a focused `Button`'s fill/border/text are identical to its idle look.
//! Adding a parameter that could never change anything this builder reports
//! would be dead weight, not a capability.
//!
//! ## A known, structural limitation: `Custom` renderers
//!
//! [`crate::bridge::WgpuRendererRegistry`] lets a caller register its own
//! paint function for a [`mikui_runtime::snapshot::KindSnapshot::Custom`]
//! node, with a live `&mut WgpuRenderCtx` — which *could*, in principle,
//! mutate `current_foreground`/`current_background` for its own children
//! the same way `render_view`/`render_card` do (this crate's walker has no
//! guard against it). A headless snapshot never calls that caller-registered
//! code at all, so it has no way to observe such a mutation — any ambient
//! state a `Custom` node's own renderer sets is invisible here. This is a
//! structural property of building a snapshot without a live renderer, not
//! a gap `conformance_snapshot` could close by tracking more state; no known
//! caller in this workspace does this today (`examples/showcase-common`'s
//! own custom-renderer fixtures don't touch ambient state), so it's
//! documented rather than tracked as a case.
//!
//! ## A second known, structural limitation: the native offscreen layer (#533)
//!
//! A disabled `Button` on `WgpuApp`'s own real windowed
//! [`crate::render::SurfaceRenderer`] paints its chrome into an offscreen layer, then
//! `render::disabled_layer::DisabledLayerCompositor` composites
//! that whole layer over whatever the real target *already holds* — a
//! fresh snapshot of actually-rendered pixels, taken at composite time, not
//! `WgpuRenderCtx::current_background`. This builder, with no GPU pass to
//! run, has no such snapshot to read — `button_colors` still
//! returns a dimmed-color prediction computed from `current_background`
//! unconditionally (the formula the embedded/web path actually paints), which both this
//! builder and the real native compositor's group-opacity step can
//! disagree with whenever `current_background` is itself wrong — e.g. the
//! two issue #533 review comments' finding that `render_card`'s
//! `current_background` doesn't fold in `card_elevated()`'s own shadow —
//! `card_ambient_background` now does fold it in, but only as a flat,
//! whole-subtree approximation (see that function's own doc for exactly
//! why, and its own numeric error bound against the review's worked
//! example), not the fully correct, per-descendant-position value a real
//! shadow's spatially-varying falloff would need.
//!
//! On native, this doesn't matter at all: a real `card_elevated()` shadow
//! is itself a spatially-varying, per-pixel blur (`Primitive::Shadow`'s own
//! analytic SDF), not a flat darkening `current_background` — one `Color`
//! threaded ambiently through the whole subtree — could ever represent
//! exactly regardless of what it folds in; the real compositor's pixel
//! snapshot sidesteps that representational limit entirely by reading what
//! was *actually painted* at each pixel, shadow included, rather than
//! approximating it as one scalar. So on native, the review comments' own
//! worked example (a disabled button over a translucent, shadowed card)
//! composites correctly by construction, with no `current_background` fix
//! needed for *that* step at all. This builder's prediction, and the
//! embedded/web path's own real dimmed-color output, both go through
//! `current_background` and so both inherit `card_ambient_background`'s
//! own documented approximation error whenever a descendant's disabled
//! color is computed inside a `Card` — closer to the review comments' own
//! figure than before this PR, never exact. A fully correct fix would need
//! per-descendant-position ambient tracking threaded down from
//! `render_card` through every intervening call, a materially larger
//! change than #533's own border-blend-space scope, not attempted here.
//! Same reasoning as the `Custom`-renderer limitation above: building a
//! snapshot without a live renderer can't observe what only that
//! renderer's own GPU pass computes, so it's documented rather than
//! tracked as a case.

use mikui_layout::{compute_layout, LayoutResult, Size as LayoutSize};
use mikui_runtime::snapshot::{
    KindSnapshot, LayoutBox, NodeSnapshot, ResolvedTheme, Rgba, TreeSnapshot,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};

use crate::components::{disabled_dim, BlendSpace};
use crate::theme::{ButtonSize, WgpuTheme};
use crate::types::Color;
use crate::walker::{
    border_over_ring, button_colors, button_invalid, button_open, card_ambient_background,
    field_foreground, map_button_variant, resolve_card_colors, resolve_text_color,
    resolve_text_field_placeholder_color, resolve_text_field_style, seed_ambient_background,
    seed_ambient_foreground, sized_invalid_border, sized_invalid_ring, solid_fill,
    text_font_size_px, view_ambient_background, view_ambient_foreground, ButtonColorInput,
    TextFieldStyleInput, WgpuLeafMeasure,
};

/// Opt-in live interaction state for [`conformance_snapshot`] (#589) — see
/// this module's "Interaction state" doc section above for what each field
/// does and why `focused_node` has no field here. `Default` reproduces the
/// honest no-live-host baseline `crate::walker::walk_app_tree` itself falls
/// back to for every field here.
#[derive(Clone, Copy)]
pub struct ConformanceInteractionState {
    /// Mirrors [`crate::walker::WalkOptions::hovered_node`] — the `NodeId`
    /// a real pointer currently hovers, or `None` for no live host.
    pub hovered_node: Option<NodeId>,
    /// Mirrors [`crate::walker::WalkOptions::armed_node`] — the `NodeId`
    /// [`crate::pointer::PointerState::armed`] currently names, or `None`
    /// for no live host.
    pub armed_node: Option<NodeId>,
    /// Mirrors [`crate::bridge::WgpuRenderCtx::highlighted_node`] (#582) —
    /// the highlighted button, or `None` for no live host.
    pub highlighted_node: Option<NodeId>,
    /// Mirrors [`crate::walker::WalkOptions::root_backdrop`] — the real
    /// color behind the whole tree, if the caller knows it, or `None` to
    /// fall back to a guessed opaque `tokens.surface` (see that field's own
    /// doc comment for why there's no honest derivation otherwise).
    pub root_backdrop: Option<Color>,
    /// Mirrors [`crate::walker::WalkOptions::blend_space`] — which space a
    /// disabled-state bake (and the ambient-backdrop cascade feeding it)
    /// blends in. `BlendSpace::Linear` (this renderer's own native GPU
    /// blend, ADR 0006) matches every native `WgpuApp` mode and is the
    /// honest default for a caller with no embedded/web target to match.
    pub blend_space: BlendSpace,
}

impl Default for ConformanceInteractionState {
    fn default() -> Self {
        Self {
            hovered_node: None,
            armed_node: None,
            highlighted_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        }
    }
}

/// The ambient foreground/background cascade threaded down through
/// [`visit_node`]'s recursion — `crate::conformance`'s own mirror of
/// [`crate::bridge::WgpuRenderCtx::current_foreground`]/`current_background`.
struct Ambient {
    foreground: Color,
    background: Color,
}

/// Everything [`visit_node`] needs that doesn't change per-node — bundled
/// so the recursive call stays a 3-argument function
/// (`clippy::too_many_arguments`) instead of threading six loose
/// parameters through every level of recursion.
struct VisitCtx<'a> {
    tree: &'a AppTree,
    theme: &'a WgpuTheme,
    viewport_width: f32,
    layout: &'a LayoutResult,
    interaction: &'a ConformanceInteractionState,
    /// [`AppTree::focused_text_field`], resolved once up front — tree
    /// state, not part of `interaction` (see this module's "Interaction
    /// state" doc section for why `TextField` focus needs no opt-in at
    /// all).
    focused_text_field: Option<NodeId>,
}

/// Build a [`TreeSnapshot`] of `tree` with every node's computed layout box
/// and resolved theme values attached — see this module's doc comment for
/// exactly which `NodeKind`s/fields, and for what `interaction` opts into.
///
/// `measure` should be the same [`WgpuLeafMeasure`] a real render of `tree`
/// would use (same `theme`, same font ids) so the layout this attaches
/// matches what actually paints. A caller with no live renderer (a
/// fixture-diff test with no opinion on fonts) can build one from
/// `mikui_text::BitmapTextSystem::new()` + `WgpuTheme::default()` with every
/// `slug_font_id*` field `None` — the same combination
/// `crates/graphics/tests/mikui_layout_interop.rs` already proved headless.
pub fn conformance_snapshot(
    tree: &AppTree,
    viewport: LayoutSize,
    measure: &WgpuLeafMeasure<'_>,
    interaction: ConformanceInteractionState,
) -> TreeSnapshot {
    let theme = measure.theme;
    let layout = compute_layout(tree, viewport, measure);

    let mut snapshot = TreeSnapshot::of(tree);
    let ctx = VisitCtx {
        tree,
        theme,
        viewport_width: measure.viewport_width,
        layout: &layout,
        interaction: &interaction,
        focused_text_field: tree.focused_text_field(),
    };
    let mut ambient = Ambient {
        foreground: seed_ambient_foreground(theme),
        background: seed_ambient_background(theme, interaction.root_backdrop),
    };
    for node in &mut snapshot.nodes {
        visit_node(node, &ctx, &mut ambient);
    }
    snapshot
}

/// Depth-first visit of `node` and every descendant (root-first, same order
/// [`mikui_runtime::snapshot::NodeSnapshot::of`] built the tree in — see
/// that type's own doc comment) — `crate::conformance`'s own mirror of
/// `crate::walker::walk_children`/`render_view`/`render_card`'s recursion,
/// so the ambient foreground/background cascade a disabled `Button`'s
/// dimming and a `Text`/`TextField`'s color need sees exactly what the real
/// walk would have seen at this point in the tree.
fn visit_node(node: &mut NodeSnapshot, ctx: &VisitCtx<'_>, ambient: &mut Ambient) {
    if let Some(rect) = ctx.layout.get(node.id) {
        node.layout = Some(LayoutBox {
            x: rect.origin.x,
            y: rect.origin.y,
            width: rect.size.width,
            height: rect.size.height,
        });
    }

    let saved_foreground = ambient.foreground;
    let saved_background = ambient.background;

    // Ambient cascade: only a `View`/`Card` changes what its children see —
    // mirrors `render_view`/`render_card` exactly (see this module's own
    // doc comment on why a `Custom` node's own caller-registered renderer
    // is the one case this can't see).
    match &node.kind {
        KindSnapshot::View => {
            ambient.foreground = if let Some(color) = ctx
                .tree
                .presentation::<mikui_style::element::Foreground>(node.id)
            {
                let color = crate::walker::preformatted::color(color.0, ctx.theme);
                crate::theme::srgb_over(color, ambient.background)
            } else {
                let inherited = field_foreground(ctx.tree, node.id, ctx.theme, ambient.foreground);
                view_ambient_foreground(&node.resolved, ctx.theme, inherited)
            };
            ambient.background = view_ambient_background(
                &node.resolved,
                ctx.theme,
                ambient.background,
                ctx.interaction.blend_space,
            );
        }
        KindSnapshot::Card => {
            let hovered = ctx.interaction.hovered_node == Some(node.id);
            let (style, foreground) = resolve_card_colors(
                ctx.theme,
                &node.resolved,
                hovered,
                ambient.background,
                ctx.interaction.blend_space,
            );
            ambient.foreground = foreground;
            ambient.background = card_ambient_background(
                style.fill,
                style.shadow,
                ambient.background,
                ctx.interaction.blend_space,
            );
        }
        _ => {}
    }

    match &node.kind {
        KindSnapshot::Button {
            variant, disabled, ..
        } => {
            let theme_variant = map_button_variant(*variant);
            // #533: `button_colors` also returns the button's
            // undimmed "base" colors, for the real renderer's own native
            // offscreen-layer disabled path — this CPU-only, GPU-free
            // conformance snapshot has no layer compositor to run and
            // intentionally keeps reporting the dimmed formula
            // unconditionally (see this module's own doc comment). Of the
            // three, only the border's is read, for a sized button.
            let sized = match ctx.tree.get(node.id).map(|node| &node.kind) {
                Some(NodeKind::Button(button)) => button.details.as_deref().and_then(|d| {
                    let size = d.size.map(mikui_runtime::ButtonSize::as_str);
                    let link = d.href.is_some();
                    mikui_style::button::sized(size, d.has_adornments(), link)
                        .map(|_| (link, saved_foreground))
                }),
                _ => None,
            };
            let grouped = ctx.tree.get(node.id).is_some_and(|node| {
                mikui_core::components::input_group::slot_parent(ctx.tree, node).is_some()
            });
            let open = button_open(ctx.tree, None, node.id);
            let invalid = matches!(ctx.tree.get(node.id).map(|node| &node.kind),
                Some(NodeKind::Button(button)) if button_invalid(ctx.tree, node.id, button));
            let (style, fill, mut border, text, base_fill, base_stroke, _) = button_colors(
                ctx.theme,
                theme_variant,
                ButtonSize::Default,
                ButtonColorInput {
                    resolved: &node.resolved,
                    disabled: *disabled,
                    hovered: ctx.interaction.hovered_node == Some(node.id),
                    armed: ctx.interaction.armed_node == Some(node.id),
                    highlighted: ctx.interaction.highlighted_node == Some(node.id),
                    backdrop: saved_background,
                    blend_space: ctx.interaction.blend_space,
                },
                grouped,
                sized,
                open,
                invalid,
            );
            // A sized button's fill stops inside a translucent border, so a
            // disabled one is faded over the page alone.
            if *disabled && sized.is_some() && base_stroke.a < 1.0 {
                let space = ctx.interaction.blend_space;
                border = disabled_dim(base_stroke, saved_background, saved_background, space);
            }
            // The border of an invalid button lies over its ring where the fill
            // is opaque. A segment of a Button Group keeps its own.
            let joined = ctx.tree.get(node.id).is_some_and(|node| {
                node.parent
                    .and_then(|id| ctx.tree.get(id))
                    .is_some_and(|parent| {
                        matches!(&parent.kind, NodeKind::View(view) if view.button_group.is_some())
                            && parent.children.len() > 1
                    })
            });
            let name = variant.as_str();
            let link = sized.is_some_and(|(link, _)| link);
            if invalid
                && !grouped
                && !joined
                && solid_fill(
                    ctx.theme,
                    name,
                    link,
                    open,
                    base_fill,
                    saved_background,
                    ctx.interaction.blend_space,
                )
            {
                border = border_over_ring(
                    sized_invalid_border(ctx.theme, name, link),
                    sized_invalid_ring(ctx.theme, name, link),
                    saved_background,
                );
                if *disabled {
                    let space = ctx.interaction.blend_space;
                    border = disabled_dim(border, saved_background, saved_background, space);
                }
            }
            node.theme = Some(ResolvedTheme {
                fill: Some(to_rgba(fill)),
                border: Some(to_rgba(border)),
                text: Some(to_rgba(text)),
                placeholder: None,
                font_size_px: Some(style.label_style.font_size_px),
            });
        }
        KindSnapshot::Card => {
            let hovered = ctx.interaction.hovered_node == Some(node.id);
            let (style, _foreground) = resolve_card_colors(
                ctx.theme,
                &node.resolved,
                hovered,
                saved_background,
                ctx.interaction.blend_space,
            );
            node.theme = Some(ResolvedTheme {
                fill: Some(to_rgba(style.fill)),
                border: Some(to_rgba(style.stroke)),
                text: None,
                placeholder: None,
                font_size_px: None,
            });
        }
        KindSnapshot::Text { variant, .. } => {
            let style = ctx.layout.text_style(node.id, &node.resolved);
            let color = resolve_text_color(&style, ctx.theme, saved_foreground);
            node.theme = Some(ResolvedTheme {
                fill: None,
                border: None,
                text: Some(to_rgba(color)),
                placeholder: None,
                font_size_px: Some(text_font_size_px(*variant, &style)),
            });
        }
        KindSnapshot::TextField {
            disabled, invalid, ..
        } => {
            let focused = !*disabled && ctx.focused_text_field == Some(node.id);
            // This GPU-free conformance snapshot, like `Button`'s own case
            // just above, always wants the dimmed `style` — `base_style`
            // only matters to a real GPU render's `Scene::push_layer` path
            // (#558 vibrancy review round 8).
            let (style, _base_style) = resolve_text_field_style(
                ctx.theme,
                TextFieldStyleInput {
                    resolved: &node.resolved,
                    invalid: *invalid,
                    disabled: *disabled,
                    focused,
                    viewport_width: ctx.viewport_width,
                    blend_space: ctx.interaction.blend_space,
                    backdrop: saved_background,
                    inherited: None,
                },
            );
            // #1240: a translucent border is solved against its own fill and
            // the backdrop on a `Linear` target. That solved alpha is how it
            // is *painted*, not the colour the CSS declares, and the oracle
            // (`getComputedStyle`) reports the declared one. `Card` and
            // `Button` already report the declared stroke (their solve
            // happens at the paint site), so the `TextField` border is
            // read the same way: resolved for `SrgbDirect`, which keeps the
            // CSS value. The solved Linear stroke is pinned by the theme's
            // own tests and by the offscreen captures.
            let (declared, _) = resolve_text_field_style(
                ctx.theme,
                TextFieldStyleInput {
                    resolved: &node.resolved,
                    invalid: *invalid,
                    disabled: *disabled,
                    focused,
                    viewport_width: ctx.viewport_width,
                    blend_space: BlendSpace::SrgbDirect,
                    backdrop: saved_background,
                    inherited: None,
                },
            );
            let (placeholder_color, _base_placeholder_color) =
                resolve_text_field_placeholder_color(ctx.theme, *disabled);
            node.theme = Some(ResolvedTheme {
                fill: Some(to_rgba(style.fill)),
                border: Some(to_rgba(declared.stroke)),
                text: Some(to_rgba(style.text_color)),
                placeholder: Some(to_rgba(placeholder_color)),
                font_size_px: Some(style.text_style.font_size_px),
            });
        }
        _ => {}
    }

    for child in &mut node.children {
        visit_node(child, ctx, ambient);
    }

    ambient.foreground = saved_foreground;
    ambient.background = saved_background;
}

/// `WgpuTheme`'s own [0,1] `f32` channels, rounded to the nearest byte —
/// not a gamma-correct conversion, just a lossless-enough readout of a
/// theme *token* (not a rendered pixel) for exact-equality diffing (#577).
fn to_rgba(color: Color) -> Rgba {
    let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba {
        r: channel(color.r),
        g: channel(color.g),
        b: channel(color.b),
        a: channel(color.a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::DISABLED_CSS_ALPHA_FACTOR;
    use mikui_core::components::{Button, Card, Mikui, Text as CoreText, TextField, View};
    use mikui_core::headless::{ButtonVariant, TextVariant};
    use mikui_text::BitmapTextSystem;

    fn sample_app() -> Mikui {
        Mikui::new().child(
            View::new()
                .class("flex items-center justify-between px-4 h-16")
                .child(CoreText::new("miklabs/ui").variant(TextVariant::Heading2))
                .child(Button::new("GitHub").variant(ButtonVariant::Ghost))
                .child(Button::new("Disabled").disabled(true))
                .child(Card::new().class("p-6"))
                .child(TextField::new("").placeholder("Email")),
        )
    }

    fn headless_measure<'a>(
        theme: &'a WgpuTheme,
        text_system: &'a BitmapTextSystem,
    ) -> WgpuLeafMeasure<'a> {
        WgpuLeafMeasure {
            theme,
            text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            viewport_width: 800.0,
        }
    }

    #[test]
    fn conformance_snapshot_attaches_a_layout_box_to_every_non_root_node() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let mut with_layout = 0;
        let mut total = 0;
        snapshot.for_each_node_mut(&mut |node| {
            total += 1;
            if node.layout.is_some() {
                with_layout += 1;
            }
        });
        // Root + row View + heading Text + 2 Buttons + Card + TextField ==
        // 7 nodes; `compute_layout` (per `mikui_layout_interop.rs`) produces
        // a rect for every non-root node, so exactly 6 carry a layout box.
        assert_eq!(total, 7);
        assert_eq!(with_layout, 6);
    }

    #[test]
    fn conformance_snapshot_attaches_idle_button_colors_and_font_size() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let expected = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Ghost),
            ButtonSize::Default,
        );
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "GitHub" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("enabled Button node must have theme attached");
        assert_eq!(resolved.fill, Some(to_rgba(expected.idle_fill)));
        assert_eq!(resolved.border, Some(to_rgba(expected.idle_stroke)));
        assert_eq!(resolved.text, Some(to_rgba(expected.idle_label)));
        assert_eq!(
            resolved.font_size_px,
            Some(expected.label_style.font_size_px)
        );
    }

    #[test]
    fn conformance_snapshot_dims_a_disabled_buttons_colors_against_the_page_backdrop() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let style = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Primary),
            ButtonSize::Default,
        );
        let backdrop = seed_ambient_background(&theme, None);
        let expected_fill = crate::components::disabled_dim(
            style.idle_fill,
            backdrop,
            backdrop,
            BlendSpace::Linear,
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "Disabled" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("Disabled button node must have theme attached");
        assert_eq!(
            resolved.fill,
            Some(to_rgba(expected_fill)),
            "a disabled Button's fill must be dimmed against the tracked ambient backdrop, \
             the same as render_button's own disabled_dim branch"
        );
    }

    #[test]
    fn conformance_snapshot_has_the_border_a_dark_outline_button_is_painted_with() {
        let (theme, text) = (WgpuTheme::dark(), BitmapTextSystem::new());
        let size = LayoutSize::new(800.0, 600.0);
        for disabled in [false, true] {
            let button = Button::new("Go").size(mikui_core::components::ButtonSize::Sm);
            let button = button.variant(mikui_runtime::ButtonVariant::Outline);
            let app = Mikui::new().child(button.disabled(disabled));
            let painted = crate::walker::test_walk_themed(&app, theme).scene;
            let border = painted.primitives.iter().find_map(|p| match p {
                crate::types::Primitive::Quad(quad) => quad.stroke.map(|s| to_rgba(s.color)),
                _ => None,
            });
            let measure = headless_measure(&theme, &text);
            let mut snapshot = conformance_snapshot(app.tree(), size, &measure, Default::default());
            let mut reported = None;
            snapshot.for_each_node_mut(&mut |node| {
                if let KindSnapshot::Button { .. } = node.kind {
                    reported = node.theme.and_then(|theme| theme.border);
                }
            });
            assert!(border.is_some());
            assert_eq!(reported, border, "disabled={disabled}");
        }
    }

    #[test]
    fn conformance_snapshot_dims_a_disabled_buttons_colors_against_a_card_ancestor_backdrop() {
        let app = Mikui::new().child(Card::new().child(Button::new("Disabled").disabled(true)));
        let text_system = BitmapTextSystem::new();
        // `WgpuTheme::dark()`, not `::default()`/`::light()`: light's own
        // `card_fill` happens to equal `surface` exactly (both pinned to
        // the same token), which would make this test pass vacuously —
        // dark's own 0.92-alpha `card_fill` (the HUD-panel translucency
        // choice `wgpu_known_gaps` already tracks) genuinely composites
        // to a different color than the bare page.
        let theme = WgpuTheme::dark();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let style = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Primary),
            ButtonSize::Default,
        );
        let page_backdrop = seed_ambient_background(&theme, None);
        let card_backdrop = card_ambient_background(
            theme.tokens.card_fill,
            theme.card_elevated().shadow,
            page_backdrop,
            BlendSpace::Linear,
        );
        let expected_fill = crate::components::disabled_dim(
            style.idle_fill,
            card_backdrop,
            card_backdrop,
            BlendSpace::Linear,
        );
        let page_only_fill = crate::components::disabled_dim(
            style.idle_fill,
            page_backdrop,
            page_backdrop,
            BlendSpace::Linear,
        );
        assert_ne!(
            expected_fill, page_only_fill,
            "the fixture must actually push a different ambient background once nested in \
             a Card, or the assertion below would pass vacuously even if the Card's own \
             backdrop were never tracked at all"
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "Disabled" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("Disabled button node must have theme attached");
        assert_eq!(
            resolved.fill,
            Some(to_rgba(expected_fill)),
            "a disabled Button nested inside a Card must dim against the Card's own \
             tracked ambient backdrop, not the bare page's"
        );
    }

    #[test]
    fn conformance_snapshot_restores_ambient_background_after_visiting_a_cards_subtree() {
        let app = Mikui::new()
            .child(Card::new().child(CoreText::new("inside")))
            .child(Button::new("Disabled").disabled(true));
        let text_system = BitmapTextSystem::new();
        // dark, not light/default, for the same reason as the Card-nested
        // test above: light's own card_fill coincides with surface, which
        // would make the "would leak" assertion below pass vacuously.
        let theme = WgpuTheme::dark();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let style = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Primary),
            ButtonSize::Default,
        );
        let page_backdrop = seed_ambient_background(&theme, None);
        let expected_fill = crate::components::disabled_dim(
            style.idle_fill,
            page_backdrop,
            page_backdrop,
            BlendSpace::Linear,
        );
        let card_backdrop = card_ambient_background(
            theme.tokens.card_fill,
            theme.card_elevated().shadow,
            page_backdrop,
            BlendSpace::Linear,
        );
        let wrong_fill_if_leaked = crate::components::disabled_dim(
            style.idle_fill,
            card_backdrop,
            card_backdrop,
            BlendSpace::Linear,
        );
        assert_ne!(
            expected_fill, wrong_fill_if_leaked,
            "the preceding Card sibling must actually push a different ambient background, \
             or this test couldn't tell a real restoration bug from a passing one"
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "Disabled" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("Disabled button node must have theme attached");
        assert_eq!(
            resolved.fill,
            Some(to_rgba(expected_fill)),
            "visiting the preceding Card's own subtree must not leak its ambient \
             background into this later sibling — visit_node must restore the ambient \
             state it saved before recursing into each child"
        );
    }

    #[test]
    fn conformance_snapshot_dims_a_disabled_buttons_colors_against_a_custom_srgb_direct_backdrop() {
        let app = Mikui::new().child(
            Button::new("Disabled")
                .variant(ButtonVariant::Destructive)
                .disabled(true),
        );
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let custom_backdrop = Color {
            r: 0.2,
            g: 0.4,
            b: 0.6,
            a: 1.0,
        };
        let interaction = ConformanceInteractionState {
            root_backdrop: Some(custom_backdrop),
            blend_space: BlendSpace::SrgbDirect,
            ..ConformanceInteractionState::default()
        };
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            interaction,
        );

        let style = theme.button_style(
            map_button_variant(mikui_runtime::ButtonVariant::Destructive),
            ButtonSize::Default,
        );
        let expected_fill_srgb = crate::components::disabled_dim(
            style.idle_fill,
            custom_backdrop,
            custom_backdrop,
            BlendSpace::SrgbDirect,
        );
        let expected_fill_linear = crate::components::disabled_dim(
            style.idle_fill,
            custom_backdrop,
            custom_backdrop,
            BlendSpace::Linear,
        );
        assert_ne!(
            expected_fill_srgb, expected_fill_linear,
            "Destructive's own idle_fill must have fractional alpha, or this assertion \
             below would pass vacuously no matter which BlendSpace the \
             ConformanceInteractionState actually requested"
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "Disabled" {
                    found = node.theme;
                }
            }
        });
        let resolved = found.expect("Disabled button node must have theme attached");
        assert_eq!(
            resolved.fill,
            Some(to_rgba(expected_fill_srgb)),
            "conformance_snapshot must honor the caller's own root_backdrop/blend_space, \
             not fall back to seed_ambient_background's guessed tokens.surface or \
             BlendSpace::Linear"
        );
    }

    #[test]
    fn conformance_snapshot_attaches_idle_card_colors() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let expected = theme.card_elevated();
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::Card) {
                found = node.theme;
            }
        });
        let resolved = found.expect("Card node must have theme attached");
        assert_eq!(resolved.fill, Some(to_rgba(expected.fill)));
        assert_eq!(resolved.border, Some(to_rgba(expected.stroke)));
        assert_eq!(resolved.text, None);
    }

    #[test]
    fn conformance_snapshot_attaches_text_font_size_and_the_ambient_foreground_color() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::Text { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("Text node must have theme attached");
        // The `Text` node sets no `text-*` class of its own and sits under
        // a row `View` that sets no `bg-*`/`text-*` class either, so it
        // must inherit the theme's plain default body color (#589) — the
        // seeded root ambient, not left unset as #577 did.
        assert_eq!(
            resolved.text,
            Some(to_rgba(seed_ambient_foreground(&theme)))
        );
        assert!(resolved.font_size_px.is_some());
    }

    #[test]
    fn conformance_snapshot_text_color_inherits_an_ancestor_views_text_class() {
        let app = Mikui::new().child(
            View::new()
                .class("text-muted-foreground")
                .child(CoreText::new("muted")),
        );
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::Text { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("Text node must have theme attached");
        assert_eq!(resolved.text, Some(to_rgba(theme.tokens.muted_foreground)));
    }

    /// #1240: on the dark theme the snapshot's `TextField` border is the
    /// declared (CSS) `--input` stroke, like `Card`/`Button`, not the alpha
    /// solved for a `Linear` target that `theme.input()` paints.
    #[test]
    fn conformance_snapshot_reports_the_declared_dark_input_border() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::dark();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::TextField { .. }) {
                found = node.theme;
            }
        });
        let border = found
            .expect("TextField node must have theme attached")
            .border;
        let painted = theme
            .input_for_viewport(false, measure.viewport_width)
            .stroke;
        assert_eq!(border, Some(to_rgba(theme.tokens.input)));
        assert_ne!(
            border,
            Some(to_rgba(painted)),
            "the painted stroke is solved"
        );
    }

    #[test]
    fn conformance_snapshot_attaches_text_field_idle_colors_and_font_size() {
        let app = sample_app();
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let expected = theme.input_for_viewport(false, measure.viewport_width);
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::TextField { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("TextField node must have theme attached");
        assert_eq!(resolved.fill, Some(to_rgba(expected.fill)));
        assert_eq!(resolved.border, Some(to_rgba(expected.stroke)));
        assert_eq!(resolved.text, Some(to_rgba(expected.text_color)));
        assert_eq!(
            resolved.placeholder,
            Some(to_rgba(theme.tokens.muted_foreground)),
            "an enabled TextField's placeholder is the plain muted_foreground token"
        );
        assert_eq!(
            resolved.font_size_px,
            Some(expected.text_style.font_size_px)
        );
    }

    #[test]
    fn conformance_snapshot_dims_a_disabled_text_fields_placeholder() {
        let app = Mikui::new().child(TextField::new("").placeholder("Email").disabled(true));
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::TextField { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("TextField node must have theme attached");
        assert_eq!(
            resolved.placeholder,
            Some(to_rgba(
                theme
                    .tokens
                    .muted_foreground
                    .multiply_alpha(DISABLED_CSS_ALPHA_FACTOR)
            )),
            "a disabled TextField's placeholder is alpha-dimmed, not backdrop-composited"
        );
    }

    #[test]
    fn conformance_snapshot_reflects_a_really_focused_text_field_without_any_opt_in() {
        let mut app = Mikui::new().child(TextField::new("").placeholder("Email"));
        let field_id = app
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, mikui_runtime::NodeKind::TextField(_)))
            .expect("fixture has a TextField")
            .id;
        app.tree_mut().focus_text_field(field_id);

        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        // No `ConformanceInteractionState` opt-in at all — focus is tree
        // state (`AppTree::focused_text_field`), always visible.
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );

        let expected = theme.input_for_viewport(true, measure.viewport_width);
        let mut found = None;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::TextField { .. }) {
                found = node.theme;
            }
        });
        let resolved = found.expect("TextField node must have theme attached");
        assert_eq!(
            resolved.fill,
            Some(to_rgba(expected.fill)),
            "a focused TextField's fill must reflect its real focused chrome"
        );
    }

    #[test]
    fn conformance_snapshot_resolves_hover_and_active_class_override_colors_when_opted_in() {
        let app = Mikui::new()
            .child(Button::new("GitHub").class("hover:bg-accent active:text-foreground"));
        let button_id = app
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, mikui_runtime::NodeKind::Button(_)))
            .expect("fixture has a Button")
            .id;
        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);

        let theme_of = |app: &Mikui, interaction: ConformanceInteractionState| {
            let mut snapshot = conformance_snapshot(
                app.tree(),
                LayoutSize::new(800.0, 600.0),
                &measure,
                interaction,
            );
            let mut found = None;
            snapshot.for_each_node_mut(&mut |node| {
                if matches!(&node.kind, KindSnapshot::Button { .. }) {
                    found = node.theme;
                }
            });
            found.expect("Button node must have theme attached")
        };

        let idle_theme = theme_of(&app, ConformanceInteractionState::default());
        let hovered_theme = theme_of(
            &app,
            ConformanceInteractionState {
                hovered_node: Some(button_id),
                ..ConformanceInteractionState::default()
            },
        );
        let armed_theme = theme_of(
            &app,
            ConformanceInteractionState {
                armed_node: Some(button_id),
                ..ConformanceInteractionState::default()
            },
        );

        // `hover:bg-accent` resolves to the same token `render_button`'s own
        // `color_role_fill(ColorRole::Accent, ..)` does (walker.rs) —
        // asserted here against that token directly, since the resolver
        // itself is module-private.
        assert_eq!(
            hovered_theme.fill,
            Some(to_rgba(theme.tokens.button_ghost_active_fill)),
            "hover:bg-accent must resolve to the same fill render_button's own class-override \
             branch would paint"
        );
        assert_ne!(
            hovered_theme.fill, idle_theme.fill,
            "a hover: class override must actually change the resolved fill, not just \
             happen to equal the idle one"
        );

        // `active:text-foreground` resolves to `color_role_foreground(ColorRole::Foreground, ..)`
        // (walker.rs), i.e. `theme.tokens.surface_foreground`.
        assert_eq!(
            armed_theme.text,
            Some(to_rgba(theme.tokens.surface_foreground)),
            "active:text-foreground must resolve to the same label color render_button's own \
             class-override branch would paint"
        );
        assert_ne!(
            armed_theme.text, idle_theme.text,
            "an active: class override must actually change the resolved text color, not just \
             happen to equal the idle one"
        );
    }

    #[test]
    fn destructive_and_ghost_hover_colors_match_the_pinned_css_through_pointer_press() {
        use mikui_runtime::ButtonVariant;

        let text_system = BitmapTextSystem::new();
        let rgba = |[r, g, b, a]: [u8; 4]| Some(Rgba { r, g, b, a });
        // RGB bytes are rounded from the pinned OKLCH colors in tokens.css.
        // Alpha comes from the registry utilities, including the dark
        // destructive /60 and ghost /50 fills and opaque accent foreground.
        for (theme, destructive_hover, ghost_hover, ghost_label) in [
            (
                WgpuTheme::light(),
                [231, 0, 11, 230],
                [245, 245, 245, 255],
                [23, 23, 23, 255],
            ),
            (
                WgpuTheme::dark(),
                [255, 100, 103, 153],
                [38, 38, 38, 128],
                [250, 250, 250, 255],
            ),
        ] {
            let measure = headless_measure(&theme, &text_system);
            let tokens = theme.tokens;
            for (variant, hover_fill, hover_label, pressed_fill, pressed_label) in [
                (
                    ButtonVariant::Destructive,
                    rgba(destructive_hover),
                    rgba([255, 255, 255, 255]),
                    tokens.destructive,
                    tokens.destructive_foreground,
                ),
                (
                    ButtonVariant::Ghost,
                    rgba(ghost_hover),
                    rgba(ghost_label),
                    tokens.button_ghost_active_fill,
                    tokens.surface_foreground,
                ),
            ] {
                let paint = |class: &str, hovered: bool, armed: bool| {
                    let app = Mikui::new().child(
                        Button::new("Action")
                            .variant(variant)
                            .class(class)
                            .on_press(|| {}),
                    );
                    let button_id = app
                        .tree()
                        .nodes()
                        .find(|node| matches!(node.kind, mikui_runtime::NodeKind::Button(_)))
                        .expect("fixture has a Button")
                        .id;
                    let mut snapshot = conformance_snapshot(
                        app.tree(),
                        LayoutSize::new(800.0, 600.0),
                        &measure,
                        ConformanceInteractionState {
                            hovered_node: hovered.then_some(button_id),
                            armed_node: armed.then_some(button_id),
                            // This test pins literal CSS utility alpha, so
                            // use the browser canvas target. Native Linear
                            // calibration is covered by GPU pixel tests.
                            blend_space: BlendSpace::SrgbDirect,
                            ..ConformanceInteractionState::default()
                        },
                    );
                    let mut found = None;
                    snapshot.for_each_node_mut(&mut |node| {
                        if matches!(&node.kind, KindSnapshot::Button { .. }) {
                            found = node.theme;
                        }
                    });
                    let colors = found.expect("Button node must have theme attached");
                    (colors.fill, colors.text)
                };

                let style = theme.button_style(map_button_variant(variant), ButtonSize::Default);
                assert_eq!(
                    paint("", false, false),
                    (
                        Some(to_rgba(style.idle_fill)),
                        Some(to_rgba(style.idle_label))
                    ),
                    "{variant:?} idle"
                );
                let hover = (hover_fill, hover_label);
                assert_eq!(paint("", true, false), hover, "{variant:?} hovered");
                assert_eq!(paint("", true, true), hover, "{variant:?} held over button");
                assert_eq!(
                    paint("active:text-foreground", true, true),
                    (hover_fill, Some(to_rgba(tokens.surface_foreground))),
                    "{variant:?} held over button with an active text override"
                );
                assert_eq!(
                    paint("active:bg-card", true, true),
                    (Some(to_rgba(tokens.card_fill)), hover_label),
                    "{variant:?} held over button with an active background override"
                );
                let pressed = (Some(to_rgba(pressed_fill)), Some(to_rgba(pressed_label)));
                assert_eq!(
                    paint("", false, true),
                    pressed,
                    "{variant:?} armed without hover"
                );
                assert_eq!(
                    (style.active_fill, style.active_label),
                    (pressed_fill, pressed_label),
                    "{variant:?} active style used by selected chips"
                );
            }
        }
    }

    #[test]
    fn to_rgba_rounds_and_clamps() {
        assert_eq!(
            to_rgba(Color {
                r: 0.0,
                g: 1.0,
                b: 2.0,
                a: -1.0
            }),
            Rgba {
                r: 0,
                g: 255,
                b: 255,
                a: 0
            }
        );
    }

    #[test]
    fn conformance_snapshot_masks_a_password_and_still_themes_it() {
        let mut app = Mikui::new().child(TextField::new("pä日ss-Zq9").placeholder("Secret"));
        let tree = app.tree_mut();
        let id = tree.get(tree.root()).unwrap().children[0];
        let mikui_runtime::NodeKind::TextField(field) = &mut tree.get_mut(id).unwrap().kind else {
            panic!("not a text field");
        };
        field.kind = mikui_runtime::TextFieldKind::Password;
        tree.set_text_field_value(id, "pä日ss-Zq9", 7, Some(9));

        let text_system = BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let measure = headless_measure(&theme, &text_system);
        let mut snapshot = conformance_snapshot(
            app.tree(),
            LayoutSize::new(800.0, 600.0),
            &measure,
            ConformanceInteractionState::default(),
        );
        for text in [snapshot.to_json(), format!("{snapshot:?}")] {
            for part in ["pä", "日", "Zq9"] {
                assert!(!text.contains(part), "{part:?} is in {text}");
            }
        }
        let json = snapshot.to_json();
        assert!(json.contains(r#""field_kind":"password""#));
        assert!(json.contains(&format!(r#""value":"{}","#, "•".repeat(9))));
        assert!(json.contains(r#""caret":12,"anchor":18,"#));
        let mut themed = false;
        snapshot.for_each_node_mut(&mut |node| {
            if matches!(&node.kind, KindSnapshot::TextField { .. }) {
                themed = node.theme.is_some_and(|theme| theme.placeholder.is_some());
            }
        });
        assert!(themed);
    }
}
