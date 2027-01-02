//! Opt-in WebGPU `<canvas>` render path for `mikui-web` (#277, ADR 0013).
//!
//! The production entry point stays [`crate::high_level::Mikui`]'s DOM
//! renderer — this module is the explicitly-selected alternative for
//! embedded HUDs, editors, and graphics-heavy surfaces that want
//! `mikui-graphics`'s pipeline inside a browser `<canvas>` instead. It shares
//! the exact same `mikui-core` component contract as the DOM path: the
//! caller builds a [`mikui_core::components::Mikui`] tree the same way it
//! would for [`crate::high_level::Mikui`], and [`mount`] walks it through
//! `mikui-graphics`'s [`mikui_graphics::walk_app_tree`] + draws it with
//! [`mikui_graphics::EmbeddedRenderer`] — the same host-owned-GPU pipeline
//! `examples/host-embed-wgpu` drives natively (ADR 0012).
//!
//! ## What this module owns vs. what the caller owns
//!
//! - **This module**: WebGPU instance/surface/device/queue negotiation
//!   (including the unsupported-adapter error contract), a new device after
//!   a loss (see the `device` module for the `mikui-graphics-lost` event), per-frame scene
//!   rebuild + draw, resize/device-pixel-ratio tracking, pointer/wheel
//!   input, click-to-focus + keyboard text editing for a canvas
//!   `TextField` (#372), keyboard Tab-focus traversal (#391), real-OS-
//!   clipboard Ctrl/Cmd+C/X/V (#447, routed through a [`WebClipboardHost`]
//!   — a [`mikui_core::platform::PlatformHost`] implementation, same seam
//!   the native `WgpuApp` routes through, rather than either backend
//!   calling an OS/browser clipboard API inline) — routed through the
//!   same backend-neutral state machines
//!   ([`mikui_graphics::PointerState`], [`mikui_graphics::ScrollState`],
//!   [`mikui_core::headless::TextEditState`]) the native `InputRouter`
//!   (#176) is itself built from — and, as of #374 review round 5, the
//!   `<canvas>` element's own inline CSS `height`: [`CanvasApp::
//!   rebuild_and_render`] writes a taller one whenever the mounted tree's
//!   natural content height exceeds it, so the element grows to fit its
//!   content the same way ordinary page-flow content does, needing no
//!   scroll chrome of its own. Its own main-tree Tab-focus traversal
//!   (#391) still ports `mikui_graphics::app::WgpuApp`'s own hand-rolled
//!   `focus_order`/`apply_tab_press` approach (#388) directly onto
//!   [`CanvasApp`]'s `layouts`/`focused_node` state, rather than through
//!   `InputRouter` — see [`focus_order`]/[`next_tab_focus`]/
//!   [`CanvasApp::apply_tab_press`]'s own doc comments — because that
//!   traversal has no modal/dialog concept to begin with, not because
//!   `InputRouter` itself was unusable here.
//!
//!   As of #385, `CanvasApp::confirm_dialog` *is* a real
//!   `mikui_graphics::input_router::InputRouter` caller: a
//!   `mikui_graphics::confirm_dialog::ConfirmDialogController` this module
//!   feeds every DOM pointer/keyboard press *and* release (from the top of
//!   [`CanvasApp::on_pointer_down`]/[`CanvasApp::on_pointer_up`]/
//!   [`CanvasApp::on_pointer_move`]/[`CanvasApp::on_key_down`]/
//!   `CanvasApp::on_key_up`), the same modal-stack/Escape/Tab-trap
//!   contract the native `InputRouter` (#176/#188) exercises. This
//!   module's own body only runs when a dialog was *not* already open
//!   before the event and the dialog's own outcome doesn't report it
//!   consumed either (review round 2: a press/release or a held key's OS
//!   repeat can straddle the dialog's own close, and still be its to
//!   swallow — see [`CanvasApp::on_pointer_down`]/[`CanvasApp::on_key_down`]'s
//!   own doc comments for why) — nothing here opens a dialog on its own
//!   behalf, so this addition is a no-op for every pre-#385 caller.
//!   `CanvasHandle::debug_open_confirm_dialog` and the `shadcn-parity`
//!   fixture's `?testConfirmDialog=1` scenario (`webgpu-smoke.mjs`) are
//!   this PR's own proof that the wiring fires for real, not dead code:
//!   open → Tab/Shift+Tab cycles OK/Cancel → Enter/Space or a click fires
//!   the trapped control → a backdrop click or Escape cancels → a held
//!   key's trailing repeat/release after any of those stays swallowed.
//! - **The caller** (e.g. `examples/shadcn-parity`'s canvas pane): the
//!   component tree's content, the `<canvas>` element's existence and its
//!   own CSS otherwise, and whatever light/dark [`mikui_graphics::WgpuTheme`]
//!   values its own UI toggles select — `mikui-graphics` ships no built-in
//!   light theme, so a caller that wants one builds its own
//!   [`mikui_graphics::theme::ThemeTokens`]. The caller's CSS must still give
//!   `canvas` some *definite* height (`height: 100vh`, a fixed pixel
//!   value, anything that resolves to a number, never `auto` or
//!   `min-height` alone) — see [`CanvasApp::rebuild_and_render`]'s own
//!   doc comment for why. A caller that truly needs a fixed-height canvas
//!   (never growing to content) is not supported today — not something
//!   this module builds unasked, but worth raising if it comes up.
//!
//! ## Known gaps (Phase 1, mirrors [`mikui_graphics::EmbeddedRenderer`]'s own)
//!
//! The embedded renderer draws images (#321). This canvas does not supply
//! a host backdrop snapshot for blur (#250). Tab-focus
//! traversal (#391) scrolls a newly-focused node that sits scrolled out
//! of view inside a `ScrollArea` back into view (#416), porting the
//! native `WgpuApp::scroll_into_view`/`ancestor_scroll_areas` pair onto
//! [`CanvasApp::scroll_into_view`]/[`CanvasApp::ancestor_scroll_areas`] —
//! see [`CanvasApp::apply_tab_press`]'s own doc for how it wires in.
//!
//! Two more, web-specific (no native counterpart), were filed as #423 (a
//! WCAG 2.1.2 keyboard trap, plus a missing-ring nuance) and fixed for
//! real rather than left deferred — see [`at_tab_cycle_boundary`] and
//! [`CanvasApp::on_canvas_focus`]'s own docs for how, including the
//! forward-vs-backward Tab-in direction ([`tab_in_entry`]), resolved via
//! the arriving `FocusEvent`'s own `related_target`. Rounds 4 and 5
//! attempted to patch around `related_target` going `null` whenever focus
//! crosses a different browsing context's boundary (regardless of real
//! document order) with a capture-phase `keydown` listener on
//! `Window::top` and, later, every same-origin sibling `<iframe>` — both
//! rounds found a new failure mode in turn (round 5's own sibling-frame
//! gap; a round-6 review additionally found the round-5 fix itself could
//! crash on a genuinely cross-origin ancestor, since `Window::document()`
//! throws rather than returning an error there, contradicting this
//! module's own prior claim that it degraded gracefully). Round 6 deleted
//! that entire direction and replaced it with the standard focus-trap
//! sentinel pattern (MUI's `FocusTrap`, react-focus-lock): [`mount`]
//! inserts two invisible, keyboard-focusable sentinel elements immediately
//! before/after the canvas, so the browser's own native sequential focus
//! navigation — which already crosses frame boundaries correctly on its
//! own, same-origin or not, with no introspection needed — always lands
//! on one of them first, which immediately redirects onto the canvas.
//! That redirect's own `focus` event is same-document and so always
//! carries a real, resolvable `related_target` (the sentinel itself); see
//! [`mount`]'s own doc for the full mechanism.
//!
//! A `FocusEvent` with no `related_target` at all still lands on the
//! *first* Tab-order entry unconditionally — now only reachable via a
//! direct, non-Tab-driven `.focus()` call (e.g. a real OS-level
//! window/app focus change, or this crate's own test harness simulating
//! one) rather than any real Tab navigation, since a real Tab/Shift+Tab
//! always passes through one sentinel or the other first. A fix attempt
//! in round 3 that instead stashed and restored the last-focused node on
//! exactly that signal (unable to tell a genuine window-switch apart from
//! Tabbing out past the last stop and immediately back in, which produces
//! the identical null `related_target`) was reverted after a regression
//! test (`?testTabOutAndBackIn=1` in `webgpu-smoke.mjs`) demonstrated it
//! permanently traps forward Tab progress at the last stop once reached
//! once — the same class of bug #423 itself was filed over. Landing on
//! the first entry in this remaining no-signal-at-all case is simpler and
//! never traps; it just means a real OS-level window-switch-and-back
//! mid-edit on e.g. the third of three fields currently re-focuses the
//! first field instead of where you left off, same as a fresh Tab-in
//! would.
//!
//! ## Text input
//!
//! Each editor has a transparent native `<input>` or `<textarea>`, and the
//! focused one holds DOM focus, so input methods, dictation and tools that
//! write a value work as in a page. The `text_input` module has the rules.
//!
//! ## Fonts (#374)
//!
//! [`mount`] takes the [`TextSystem`] and (optionally) a registered
//! [`FontId`] to route component text through the Slug vector-glyph lane,
//! same contract as the native [`mikui_graphics::WgpuApp::with_app_tree_and_text_system`]
//! / [`mikui_graphics::WgpuApp::set_slug_font_id`] pair — a caller that only
//! wants the pre-#374 bitmap-only behavior passes
//! [`mikui_text::BitmapTextSystem::new()`] and `None`. The Slug lane itself
//! has no browser-specific restriction (`mikui-vector2d-wgpu` has no
//! platform-specific dependencies), so a caller that registers a real SFNT
//! face gets the same sharp, correctly-shaped glyphs the native backend
//! does — see `examples/shadcn-parity`'s `canvas_demo` module for the Abel
//! face this crate's own parity fixture registers.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use mikui_core::headless::{TextEditState, TextareaEditState};
use mikui_core::input::Key;
use mikui_core::interaction::InteractionState;
use mikui_graphics::components::{word_range_at, ScrollAreaViewport};
use mikui_graphics::confirm_dialog::ConfirmDialogController;
use mikui_graphics::render::browser_present::OpaqueSrgbPresent;
use mikui_graphics::types::{ActiveTransform, NodeTransform};
use mikui_graphics::{
    clamped_physical_size, dispatch_custom_click, growth_target, hit_test, rect_contains,
    text_field_caret_hit, text_field_word_click_hit, textarea_caret_hit_for_viewport,
    walk_app_tree_windowed_with_scroll_x, ClickHit, EmbeddedColorSpace, EmbeddedRenderer,
    HitTestEntry, NodeLayout, Point, PointerCursor, PointerState, Primitive, Rect, Scene,
    ScrollState, Size, WalkOptions, WgpuRendererRegistry, WgpuTheme, WheelDelta,
};
use mikui_runtime::{tree::Retired, ActionId, AppTree, NodeId, NodeKind};
use mikui_text::{FontId, TextSystem};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::HtmlCanvasElement;

#[path = "canvas/attachment.rs"]
mod attachment;
mod calendar;
mod card_report;
mod combobox;
#[cfg(test)]
#[path = "canvas/declared_transform_tests.rs"]
mod declared_transform_tests;
mod device;
mod element_presentation;
mod file_input;
#[path = "canvas_links.rs"]
mod links;
mod overlay;
mod reveal;
mod scrim_backdrop;
mod scroll_input;
mod select_list;
mod sliders;
mod table_report;
mod text_input;
mod view_input;
use mikui_graphics::dropdowns;
pub use mikui_graphics::dropdowns::{CanvasDropdown, CanvasDropdownItem};

/// Error surfaced by [`mount`] — the Rust-side half of the unsupported-
/// WebGPU contract (ADR 0013); the JS-side half is the caller checking
/// `navigator.gpu` before ever invoking the wasm module at all (see
/// `examples/shadcn-parity/webgpu.html`). A browser can expose
/// `navigator.gpu` while still failing here — e.g. a blocklisted GPU or a
/// headless/CI Chrome instance, where `requestAdapter()` legitimately
/// resolves to no adapter rather than throwing.
#[derive(Debug, Clone)]
pub struct CanvasError(pub String);

impl std::fmt::Display for CanvasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CanvasError {}

impl From<CanvasError> for JsValue {
    fn from(err: CanvasError) -> JsValue {
        js_sys::Error::new(&err.0).into()
    }
}

/// Color storage policy requested at mount time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CanvasRenderMode {
    /// Draw directly into the browser canvas using its existing blend policy.
    #[default]
    Direct,
    /// Blend in linear light using a readable, sRGB-encoded intermediate,
    /// then present to an opaque SDR canvas. See [`mount_with_render_mode`].
    ReadableSrgb,
}

struct ReadableCanvas {
    renderer: EmbeddedRenderer,
    present: OpaqueSrgbPresent,
}

/// Whether pressing `key` shows the focus ring on what is focused next:
/// Escape only dismisses, and a modifier alone does nothing.
fn shows_focus_ring(key: &str) -> bool {
    !matches!(
        key,
        "Escape" | "Shift" | "Control" | "Alt" | "Meta" | "CapsLock"
    )
}

/// The quads that lie inside `within` before their transforms, as
/// [`CanvasHandle::debug_painted_nodes`] returns them.
fn painted_quads(primitives: &[Primitive], within: Rect) -> Vec<serde_json::Value> {
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut quads = Vec::new();
    for primitive in primitives {
        let active = transforms[transforms.len() - 1];
        match primitive {
            Primitive::PushTransform(local) => transforms.push(active.compose_local(*local)),
            Primitive::PopTransform => {
                transforms.pop();
            }
            Primitive::Quad(quad) if within.expand(0.5).intersect(quad.rect) == quad.rect => {
                let rect = active.affine.transform_rect_bounds(quad.rect);
                let scale = active.affine.a.hypot(active.affine.b);
                let fill = quad.fill;
                let corners = quad.corner_radii;
                let radii = [
                    corners.top_left,
                    corners.top_right,
                    corners.bottom_right,
                    corners.bottom_left,
                ]
                .map(|radius| radius * scale);
                quads.push(serde_json::json!({
                    "rect": [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height],
                    "fill": [fill.r, fill.g, fill.b, fill.a],
                    "radii": radii,
                    "stroke": quad.stroke.is_some(),
                    "opacity": active.opacity,
                }));
            }
            _ => {}
        }
    }
    quads
}

mod tabs_report;

/// See [`CanvasHandle::debug_painted_turns`]. A recorded turn the scene does
/// not push is left out.
fn painted_turns(
    primitives: &[Primitive],
    turns: &[(NodeTransform, Rect)],
) -> Vec<serde_json::Value> {
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut turns = turns.iter().peekable();
    // The depth of each turn that still waits for its colour.
    let mut open = None;
    let mut painted: Vec<serde_json::Value> = Vec::new();
    for primitive in primitives {
        let active = transforms[transforms.len() - 1];
        match primitive {
            Primitive::PushTransform(local) => {
                let composed = active.compose_local(*local);
                if let Some((_, turned)) = turns.next_if(|(turn, _)| turn == local) {
                    let m = active.affine;
                    let placed =
                        |p: Point| [m.a * p.x + m.c * p.y + m.tx, m.b * p.x + m.d * p.y + m.ty];
                    let scale = composed.affine.a.hypot(composed.affine.b);
                    painted.push(serde_json::json!({
                        "pivot": placed(local.pivot),
                        "middle": placed(turned.center()),
                        "angle": composed.affine.b.atan2(composed.affine.a).to_degrees(),
                        "size": [turned.size.width * scale, turned.size.height * scale],
                        "color": null,
                    }));
                    open = Some(transforms.len());
                }
                transforms.push(composed);
            }
            Primitive::PopTransform => {
                transforms.pop();
                if open == Some(transforms.len()) {
                    open = None;
                }
            }
            Primitive::VectorPath(path) if open.is_some() => {
                let c = if path.stroke.is_some() {
                    Some(path.stroke_color)
                } else {
                    path.fill_color
                };
                if let (Some(c), Some(turn)) = (c, painted.last_mut()) {
                    turn["color"] = serde_json::json!([c.r, c.g, c.b, c.a]);
                    open = None;
                }
            }
            _ => {}
        }
    }
    painted
}

/// How far outside its node a shape still counts as the node's, as a ring does.
const PAINT_REACH: f32 = 8.0;

/// Every quad and vector path painted on or just around `within`, as
/// [`CanvasHandle::debug_painted_shapes`] returns them.
/// With `strokes`, also each stroked path, by its geometry and stroke colour.
fn painted_shapes(primitives: &[Primitive], within: Rect, strokes: bool) -> Vec<serde_json::Value> {
    let mut transforms = vec![ActiveTransform::IDENTITY];
    let mut layers = Vec::new();
    let mut clips: Vec<Rect> = Vec::new();
    let mut shapes = Vec::new();
    for primitive in primitives {
        let active = transforms[transforms.len() - 1];
        let shape = match primitive {
            Primitive::PushTransform(local) => {
                transforms.push(active.compose_local(*local));
                None
            }
            Primitive::PopTransform => {
                transforms.pop();
                None
            }
            Primitive::PushLayer(layer) => {
                let rect = layer.rect;
                layers.push(serde_json::json!({
                    "opacity": layer.opacity,
                    "rect": [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height],
                }));
                None
            }
            Primitive::PopLayer => {
                layers.pop();
                None
            }
            Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                let rect = active.affine.transform_rect_bounds(*rect);
                clips.push(clips.last().map_or(rect, |outer| outer.intersect(rect)));
                None
            }
            Primitive::PopClip => {
                clips.pop();
                None
            }
            Primitive::Quad(quad) => {
                let corners = quad.corner_radii;
                Some(PaintedShape {
                    rect: quad.rect,
                    fill: Some(quad.fill),
                    radii: Some([
                        corners.top_left,
                        corners.top_right,
                        corners.bottom_right,
                        corners.bottom_left,
                    ]),
                    border: quad.stroke.map(|stroke| (stroke.color, stroke.width)),
                })
            }
            Primitive::VectorPath(path) if strokes && path.stroke.is_some() => {
                let mut outline = path.clone();
                outline.fill_color = Some(path.stroke_color);
                PaintedShape::path(&outline)
            }
            Primitive::VectorPath(path) => PaintedShape::path(path),
            Primitive::VectorPathWithBorder {
                fill,
                border,
                border_color,
            } => PaintedShape::path(fill).map(|shape| PaintedShape {
                // The border is the fill's contour and then the inner one.
                border: contours(&border.commands)
                    .get(1)
                    .map(|inner| (*border_color, left(inner) - fill.path.bounds.min.x)),
                ..shape
            }),
            _ => None,
        };
        let Some(shape) = shape else { continue };
        let reach = within.expand(PAINT_REACH);
        if shape.rect.origin.x < reach.origin.x
            || shape.rect.origin.y < reach.origin.y
            || shape.rect.width_end() > reach.width_end()
            || shape.rect.height_end() > reach.height_end()
        {
            continue;
        }
        let rect = active.affine.transform_rect_bounds(shape.rect);
        let scale = active.affine.a.hypot(active.affine.b);
        let color = |c: mikui_graphics::Color| [c.r, c.g, c.b, c.a];
        shapes.push(serde_json::json!({
            "rect": [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height],
            "fill": shape.fill.map(color),
            "radii": shape.radii.map(|radii| radii.map(|radius| radius * scale)),
            "border": shape.border.map(|(ink, width)| {
                serde_json::json!({"color": color(ink), "width": width * scale})
            }),
            "opacity": active.opacity,
            "layers": layers,
            // What of it shows, where something clips it.
            "clip": clips.last().map(|clip| {
                [clip.origin.x, clip.origin.y, clip.size.width, clip.size.height]
            }),
        }));
    }
    shapes
}

struct PaintedShape {
    rect: Rect,
    fill: Option<mikui_graphics::Color>,
    /// Unknown for a path that is not a rounded box.
    radii: Option<[f32; 4]>,
    border: Option<(mikui_graphics::Color, f32)>,
}

impl PaintedShape {
    /// A filled path, or the ring between two contours.
    fn path(path: &mikui_graphics::PlacedVectorPath) -> Option<Self> {
        let ink = path.fill_color?;
        let bounds = path.path.bounds;
        let scale = path.scale_px_per_unit;
        // Path space is y-up, from the origin.
        let rect = Rect::new(
            Point::new(
                path.origin_px[0] + bounds.min.x * scale,
                path.origin_px[1] - bounds.max.y * scale,
            ),
            Size::new(
                (bounds.max.x - bounds.min.x) * scale,
                (bounds.max.y - bounds.min.y) * scale,
            ),
        );
        let contours = contours(&path.path.commands);
        let radius = contours.first().and_then(|outer| rounded_box_radius(outer));
        let radii = radius.map(|radius| [(radius - bounds.min.x) * scale; 4]);
        Some(match contours.get(1) {
            Some(inner) => Self {
                rect,
                fill: None,
                radii,
                border: Some((ink, (left(inner) - bounds.min.x) * scale)),
            },
            None => Self {
                rect,
                fill: Some(ink),
                radii,
                border: None,
            },
        })
    }
}

fn contours(commands: &[mikui_vector::PathCommand]) -> Vec<&[mikui_vector::PathCommand]> {
    commands
        .split_inclusive(|command| matches!(command, mikui_vector::PathCommand::Close))
        .collect()
}

/// The leftmost x of a contour's on-curve points.
fn left(contour: &[mikui_vector::PathCommand]) -> f32 {
    use mikui_vector::PathCommand;
    contour
        .iter()
        .filter_map(|command| match command {
            PathCommand::MoveTo(point)
            | PathCommand::LineTo(point)
            | PathCommand::CubicTo { to: point, .. } => Some(point.x),
            _ => None,
        })
        .fold(f32::INFINITY, f32::min)
}

/// Where the top edge of a rounded box starts: a move, four edges each with a
/// corner, and a close.
fn rounded_box_radius(contour: &[mikui_vector::PathCommand]) -> Option<f32> {
    use mikui_vector::PathCommand;
    match contour {
        [PathCommand::MoveTo(start), corners @ .., PathCommand::Close]
            if corners.len() == 8
                && corners.chunks(2).all(|pair| {
                    matches!(pair, [PathCommand::LineTo(_), PathCommand::CubicTo { .. }])
                }) =>
        {
            Some(start.x)
        }
        _ => None,
    }
}

/// What the frame's target is cleared with. The canvas ignores alpha except
/// while a scrim is mixed by the browser, and a scrim reads the target back as
/// premultiplied values: a target that is sampled is cleared opaque, or a
/// translucent theme surface would turn dark under a modal, or let the colour
/// behind the canvas through.
fn clear_color(surface: mikui_graphics::Color, mode: CanvasRenderMode, sampled: bool) -> [f32; 4] {
    let [r, g, b, a] = match mode {
        CanvasRenderMode::Direct => [surface.r, surface.g, surface.b, surface.a],
        CanvasRenderMode::ReadableSrgb => surface.to_linear_rgba(),
    };
    [r, g, b, if sampled { 1.0 } else { a }]
}

fn supports_readable_srgb(
    config: &wgpu::SurfaceConfiguration,
    features: wgpu::TextureFormatFeatures,
) -> bool {
    // The browser WebGPU backend maps Auto to an opaque canvas.
    matches!(
        config.alpha_mode,
        wgpu::CompositeAlphaMode::Auto | wgpu::CompositeAlphaMode::Opaque
    ) && matches!(
        config.color_space,
        wgpu::SurfaceColorSpace::Auto | wgpu::SurfaceColorSpace::Srgb
    ) && matches!(
        config.format,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
    ) && features.allowed_usages.contains(OpaqueSrgbPresent::USAGE)
        && features.flags.contains(
            wgpu::TextureFormatFeatureFlags::BLENDABLE
                | wgpu::TextureFormatFeatureFlags::FILTERABLE,
        )
}

/// The self-referencing `Rc<RefCell<Option<Closure>>>` cell
/// [`CanvasApp::arm_focus_ring_fade_frame`]/[`focus_ring_fade_frame_tick`]
/// share to keep a recursive `requestAnimationFrame` loop's own `Closure`
/// alive across reschedulings — named only to keep `clippy::type_complexity`
/// quiet at both of this type's two use sites.
type AnimationFrameClosureCell = Rc<RefCell<Option<Closure<dyn FnMut()>>>>;

/// Live canvas-backed mikui app: the GPU objects, the component tree, and
/// the per-frame input/scroll state [`CanvasHandle`]'s event listeners
/// mutate. Not exported to `wasm_bindgen` itself — callers hold it only
/// through a [`CanvasHandle`].
struct CanvasApp {
    canvas: HtmlCanvasElement,
    inputs: text_input::CanvasTextInputs,
    /// Shared with the request for a new device.
    surface: Rc<wgpu::Surface<'static>>,
    graphics: device::Graphics,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: EmbeddedRenderer,
    readable: Option<ReadableCanvas>,
    /// Direct mode's readable attachment, held only while a scrim is painted.
    scrim_present: Option<OpaqueSrgbPresent>,
    /// Whether the canvas format can be sampled. Without it a scrim paints its
    /// flat fallback.
    scrim_target_supported: bool,
    /// The colour behind the canvas while the browser mixes a scrim.
    scrim_backdrop: Option<scrim_backdrop::ScrimBackdrop>,
    active_render_mode: CanvasRenderMode,
    core: mikui_core::components::Mikui,
    retired: Retired,
    registry: WgpuRendererRegistry,
    text_system: Box<dyn TextSystem>,
    /// This mount's part of the layouts the text system keeps.
    text_owner: mikui_text::LayoutOwner,
    /// The `FontId` component text routes through the Slug lane against, or
    /// `None` for the bitmap default (#374, mirrors
    /// [`mikui_graphics::WgpuApp::slug_font_id`]). Must already be registered
    /// on `text_system` — [`mount`]'s caller is responsible for that, same
    /// contract as the native bridge.
    slug_font_id: Option<FontId>,
    /// #434: the bold counterpart of `slug_font_id` — mirrors
    /// [`mikui_graphics::EmbeddedRenderer::set_slug_font_bold`]'s doc. `None`
    /// means no bold face is registered; `font-semibold`/`font-bold` text
    /// then falls back to `slug_font_id`'s own (regular) face, same
    /// no-op-when-absent contract `slug_font_id` itself has.
    slug_font_id_bold: Option<FontId>,
    /// #434: the medium counterpart of `slug_font_id` — mirrors
    /// [`mikui_graphics::EmbeddedRenderer::set_slug_font_medium`]'s doc. `None`
    /// means no medium face is registered; a themed `Button` label (always
    /// `FontWeight::Medium`) then falls back to `slug_font_id`'s own
    /// (regular) face, same no-op-when-absent contract `slug_font_id`
    /// itself has.
    slug_font_id_medium: Option<FontId>,
    theme: WgpuTheme,
    pointer: PointerState,
    overlay: overlay::Input,
    lists: select_list::Lists,
    /// The [`PointerCursor`] last written to [`CanvasApp::canvas`]'s own
    /// CSS `cursor` style (#445), or `None` before the first write —
    /// tracked so [`CanvasApp::rebuild_and_render`] only calls `web_sys`'s
    /// `set_property("cursor", ..)` on an actual change. Deliberately
    /// `Option<PointerCursor>`, not a bare `PointerCursor` defaulting to
    /// `PointerCursor::Default` the way the native `WgpuApp::current_cursor`
    /// does: a fresh `<canvas>` can inherit a non-`default` CSS `cursor`
    /// from the surrounding page (the issue's own evidence cites
    /// `examples/shadcn-parity/index.html`'s `body { cursor: pointer }`),
    /// so the very first resolved `PointerCursor::Default` still has to be
    /// written — see [`css_cursor_write`]'s own doc for why a bare
    /// `PointerCursor` field would wrongly treat that first write as a
    /// no-op. A native window needs no such guard: winit already starts
    /// every fresh window at the OS's own default cursor.
    current_cursor: Option<PointerCursor>,
    /// The text and quad primitives of the last frame with an open Alert
    /// Dialog, for [`CanvasHandle::debug_alert_dialogs`].
    modal_paint: Vec<Primitive>,
    /// Set while [`CanvasHandle::debug_texts`] draws a frame to read.
    keep_paint: bool,
    hit_tests: Vec<HitTestEntry>,
    /// The Table rows of the last walk, and those under the pointer.
    row_areas: Vec<mikui_graphics::RowArea>,
    hovered_rows: Vec<NodeId>,
    links: links::CanvasLinks,
    sliders: sliders::CanvasSliders,
    files: file_input::CanvasFiles,
    /// Focus, scroll offsets and text-gesture state of this canvas's one window.
    interaction: InteractionState,
    scroll_areas: Vec<(NodeId, Rect)>,
    /// Each live `ScrollArea`'s last-rebuild content length (#416), from
    /// `WalkOutput::scroll_content_lens` — mirrors `WgpuApp::
    /// scroll_content_lens`'s own role natively: [`CanvasApp::
    /// scroll_into_view`] needs it to build a [`ScrollState`] that clamps
    /// correctly, same reason the native method does.
    scroll_content_lens: HashMap<NodeId, f32>,
    /// `WalkOutput::scroll_content_widths`.
    scroll_content_widths: HashMap<NodeId, f32>,
    held_bar: Option<scroll_input::HeldBar>,
    finger_pan: Option<scroll_input::FingerPan>,
    /// Each live `ScrollArea`'s unified border-inset geometry as of the
    /// last rebuild (#513 review round 9), from
    /// `mikui_graphics::walker::WalkOutput::scroll_viewports` — mirrors
    /// `WgpuApp::scroll_viewports`'s own role natively: read by
    /// [`CanvasApp::apply_key_to_scroll_area`] and [`CanvasApp::
    /// scroll_into_view`] instead of either re-deriving it from
    /// `scroll_areas`'s outer rect at its own call site (the bug this
    /// field fixes — both previously clamped/compared against the outer
    /// box directly) or, like `scroll_areas` itself, serving `rect_contains`
    /// consumers that need the outer box, not this box's own narrower
    /// content space. Same population rule as `scroll_content_lens`: one
    /// entry per live `ScrollArea`, written back wholesale on every
    /// rebuild.
    scroll_viewports: HashMap<NodeId, ScrollAreaViewport>,
    /// The last rebuild's per-node layout snapshot (#391), same shape and
    /// source `WgpuApp::focus_order` reads from natively — see
    /// [`focus_order`]'s own doc comment for why this is sourced from here
    /// rather than `hit_tests`.
    layouts: Vec<NodeLayout>,
    /// The focused Button/Toggle and physical key awaiting a matching release.
    key_pressed_button: Option<(NodeId, String, mikui_graphics::pointer::KeyboardActivation)>,
    /// `true` from [`CanvasApp::on_pointer_down`] until the matching
    /// [`CanvasApp::on_pointer_up`]/[`CanvasApp::on_pointer_leave`] (#423
    /// review round 2): a mousedown on a focusable element — this canvas,
    /// once [`mount`] calls `set_tab_index(0)` on it — runs the browser's
    /// own default focus-shift *before* the matching `pointerup`/`click`,
    /// which fires this element's DOM `focus` event (and so
    /// [`CanvasApp::on_canvas_focus`]) mid-click, before
    /// [`CanvasApp::on_pointer_up`] has even run the hit-test that decides
    /// what was actually clicked. Without checking this,
    /// `on_canvas_focus` would auto-focus the *first* Tab-order entry on
    /// every single click anywhere on the canvas — not just the one that
    /// actually lands on a focusable control — immediately clobbered a
    /// moment later by `on_pointer_up`'s own correct decision, but still
    /// wrong, wasted work in between.
    pointer_press_active: bool,
    reveal: reveal::PageReveal,
    /// `(node, cursor, now_ms, click_count)` from the most recent
    /// `pointerdown` that resolved to a live, enabled `TextField` (#574,
    /// porting the native `WgpuApp::last_text_field_press` onto this
    /// backend's own `now_ms()`-based clock rather than `std::time::
    /// Instant`, which isn't available on `wasm32-unknown-unknown`).
    /// `click_count` is `1`/`2`/`3`, capped at `3` — a single-line
    /// `TextField` has nothing further to extend to past "select
    /// everything". Compared against the *next* press by
    /// [`CanvasApp::text_field_click_count`] to decide whether that press
    /// continues this same click chain: same node, within
    /// [`CanvasApp::DOUBLE_CLICK_INTERVAL_MS`]/
    /// [`CanvasApp::DOUBLE_CLICK_RADIUS`] of this one. `None` whenever the
    /// most recent press missed every `TextField` (or hit a disabled
    /// one) — a miss must not let some unrelated later click on the same
    /// field be treated as a continuation of this chain.
    last_text_field_press: Option<(NodeId, Point, f64, u8)>,
    /// #580/#598: press-and-hold drag counterpart to `text_field_drag`,
    /// for an enabled `"slider"` node — `Some(node)` from
    /// [`CanvasApp::begin_slider_drag`] (which, on press, also jumps the
    /// value to the press position immediately, matching a native
    /// `<input type="range">`) until the matching [`CanvasApp::
    /// on_pointer_up`], an Escape press, or a lost/interrupted capture.
    /// Every `pointermove` while this is `Some`
    /// ([`CanvasApp::update_slider_drag`]) re-reads the node's *current*
    /// `HitTestEntry` rect from `self.hit_tests` (not a rect cached at
    /// drag start) and calls `dispatch_custom_click` again — the same
    /// click-to-position math a plain click already gets, just repeated
    /// on every move instead of only at release. Mutually exclusive with
    /// `text_field_drag` by construction: `on_pointer_down` only tries to
    /// begin a slider drag when the press did *not* land on a `TextField`.
    slider_drag: Option<NodeId>,
    /// The `pointer_id` [`CanvasApp::on_pointer_down`] captured (via
    /// `web_sys::Element::set_pointer_capture`) for the duration of
    /// [`CanvasApp::text_field_drag`] or [`CanvasApp::slider_drag`],
    /// whichever (if either) is active, or `None` whenever both are
    /// `None` (codex review follow-up to #446). A `pointerup`/`pointermove`
    /// fires on whatever element is actually under the cursor — without
    /// capture, dragging past the canvas's own bounds and releasing there
    /// sends this canvas no `pointerup` at all, leaving the drag set
    /// indefinitely. Capturing the pointer keeps both events routed here
    /// regardless of where on the page the cursor physically is, so the
    /// drag still completes correctly.
    drag_pointer_id: Option<i32>,
    /// A disabled thumb is shown held.
    disabled_press: bool,
    /// The `pointer_id` [`CanvasApp::on_pointer_down`] most recently
    /// admitted through its multi-pointer gate (#454) — set the moment a
    /// press passes [`pointer_may_drive_the_drag`] there (the same
    /// instant `pointer_press_active` flips to `true`), **regardless of
    /// whether that press goes on to begin a `text_field_drag`/
    /// `slider_drag` at all**. Unlike [`CanvasApp::drag_pointer_id`],
    /// never reset to `None` once set — only ever overwritten by the next
    /// pointer whose own press is admitted.
    ///
    /// Exists because `drag_pointer_id` answers a different, narrower
    /// question ("is a drag *currently* active, and if so, whose") that
    /// stops being true the instant the owning pointer's own
    /// [`CanvasApp::on_pointer_up`] completes that drag — but a *second*
    /// pointer whose press was ignored while that drag was active (e.g.
    /// pointer A dragging a `TextField`'s selection, pointer B pressing
    /// elsewhere and being correctly ignored by the same gate) can still
    /// have its own release arrive *after* A's release already cleared
    /// `drag_pointer_id` back to `None`. Gating `on_pointer_up` on
    /// `drag_pointer_id` alone made that stale `None` read as "no drag to
    /// protect, B's release may proceed" — letting B's release fall
    /// through to the ordinary click path and blur the field A's drag had
    /// just (correctly) focused. Gating on this field instead — which
    /// still holds `Some(A)` at that point, since B's own ignored press
    /// never overwrote it — keeps `on_pointer_up`'s guard correct
    /// regardless of release ordering/interleaving. See
    /// [`CanvasApp::on_pointer_up`]'s own doc for the actual gate.
    armed_pointer_id: Option<i32>,
    /// Logical (CSS) pixel size of the canvas's last known layout box.
    logical_size: (f32, f32),
    device_pixel_ratio: f64,
    /// The real-OS-clipboard seam (#447) a focused `TextField`'s
    /// Ctrl/Cmd+C/X/V routes through — [`WebClipboardHost`] in practice,
    /// never swapped at runtime today, but typed as the trait object
    /// (matching the native `WgpuApp::platform_host` field) rather than
    /// the concrete type so [`CanvasApp::on_key_down`]'s dispatch code
    /// doesn't need to know which implementation it's holding.
    platform_host: Rc<dyn mikui_core::platform::PlatformHost>,
    /// Anchor timestamp for the caret blink's phase (#425, porting #351's
    /// native blink onto the shared `mikui_runtime::animation` primitive
    /// and closing #444 — this canvas had no blink timer of any kind
    /// before this), as `Performance::now()` milliseconds — mirrors the
    /// native `WgpuApp::caret_blink_anchor`'s own role and its *always-
    /// valid-from-construction* shape exactly: a plain `f64`, never
    /// `Option`, set to [`mount`]'s own `now_ms()` up front and only ever
    /// overwritten again by [`CanvasApp::restart_caret_blink`] — see that
    /// method's own doc for the full list of call sites (focus
    /// transitions, applied edits, click-driven caret moves, and a
    /// successful clipboard cut/paste, #459).
    ///
    /// Deliberately **not** `Option<f64>` defaulting to "always visible"
    /// (a prior version of this field was, and regressed: a tree handed to
    /// [`mount`] with a `TextField` already focused — reachable via
    /// `AppTree::focus_text_field` before ever calling `mount` — got no
    /// focus-transition event of its own to set the anchor, so it read
    /// `None` forever and painted a permanently steady, non-blinking caret
    /// even once a user later interacted with it, since re-clicking an
    /// *already*-focused field fires no `focus_changed` either). Whether
    /// anything is focused at all is `focused_text_field().is_some()`'s own
    /// question — this field only ever answers "since when", so it never
    /// needs a sentinel absent state.
    caret_blink_anchor_ms: f64,
    /// Blink phase as of the last poll tick that actually looked at it
    /// (#425) — mirrors `WgpuApp::caret_blink_last_visible`'s redraw-only-
    /// on-change contract exactly: [`CanvasApp::tick_caret_blink`] only
    /// reports "redraw" on a genuine on/off transition, not on every poll
    /// that happens to land while a field is focused.
    caret_blink_last_visible: Option<bool>,
    /// Anchor timestamp for the text-field focus-ring color fade's phase
    /// (#457, the second real `mikui_runtime::animation` consumer #425's
    /// own Scope section deferred), as a `Performance::now()` millisecond
    /// timestamp — mirrors `caret_blink_anchor_ms`'s own anchor shape, but
    /// drives a *oneshot*, non-boolean animation instead of blink's
    /// repeating boolean one (see `rebuild_and_render`'s
    /// `focus_ring_fade_delta` computation). Unlike that field, this one
    /// stays `Option`: `None` means "no fade in flight", which is exactly
    /// the right answer both before any field has ever been focused and
    /// for a tree `mount`ed with a `TextField` already focused (no
    /// `focus_changed` event of its own ever sets this) — that field's
    /// chrome just renders at its resting focused state (mix factor
    /// `1.0`), the same "nothing to interpolate" case `caret_blink_anchor_ms`
    /// itself had to work around by never being absent. Fade-in only:
    /// losing focus clears this back to `None` rather than animating the
    /// reverse direction, so a blurred field's chrome snaps to idle
    /// instantly, exactly as it did before this field existed — see the
    /// #457 PR description's scope-decision note.
    focus_ring_fade_anchor_ms: Option<f64>,
    /// `requestAnimationFrame` handle for the focus-ring fade's own poll
    /// loop (#457 review follow-up), when one is currently scheduled —
    /// `None` whenever nothing is mid-fade. Replaced an always-on 16ms
    /// `setInterval` armed once at `mount` and never cleared, which woke
    /// every mounted canvas ~62 times/second for its entire lifetime even
    /// with nothing ever focused; `CanvasApp::arm_focus_ring_fade_frame`/
    /// `disarm_focus_ring_fade_frame` now start and stop this handle
    /// exactly around a fade's own 150ms lifetime, driven by
    /// [`focus_ring_fade_poll_decision`]'s pure start/stop/no-op contract
    /// — see that function's own doc and tests for the actual regression
    /// coverage (this module's test suite can construct neither a real
    /// `CanvasApp` nor a `window` to exercise the rAF scheduling calls
    /// themselves directly; see the module header comment).
    focus_ring_fade_raf_handle: Option<i32>,
    /// The time transitions are shown at, when a test sets it.
    motion_time_ms: Option<f64>,
    /// The time of the frame being laid out.
    frame_time: std::time::Duration,
    /// A weak handle back to this `CanvasApp`'s own `Rc<RefCell<_>>`
    /// wrapper (set once, in [`mount`], right after that `Rc` is created —
    /// before that, `Weak::new()`, which always upgrades to `None` and is
    /// a harmless no-op anywhere it's read). `arm_focus_ring_fade_frame`'s
    /// recursive `requestAnimationFrame` loop needs its own `Rc` clone to
    /// re-borrow `self` from inside a callback that runs *after* the
    /// borrow that triggered arming has already ended — an ordinary
    /// `&mut self` method has no way to obtain that `Rc` on its own, and
    /// every existing `Rc`-needing callback in this module
    /// ([`spawn_clipboard_paste`], [`start_caret_blink_timer`], …) instead
    /// takes it as an explicit parameter from a caller that already holds
    /// one; arming happens from three different call sites nested several
    /// methods deep ([`CanvasApp::apply_tab_press`],
    /// [`CanvasApp::handle_text_field_focus_click`],
    /// [`CanvasApp::on_canvas_focus`]), so threading an explicit parameter
    /// through all three would touch far more of this module than owning
    /// a weak self-reference does.
    self_weak: Weak<RefCell<CanvasApp>>,
    /// A real `mikui_graphics::input_router::InputRouter` caller (#385 PR
    /// review: expanding this PR's scope to a genuine wiring rather than
    /// deferring it — see the module doc's "#385" section). Every DOM
    /// pointer/keyboard press *and* release this type's own
    /// `on_pointer_*`/`on_key_down`/`on_key_up` handlers see is fed into
    /// this controller first; each handler's own body below only runs
    /// when a dialog wasn't already open before that event *and* this
    /// controller's own outcome doesn't report it consumed either (review
    /// round 2: a gesture or a held key can straddle the dialog's own
    /// close and still be its to swallow — see
    /// [`CanvasApp::on_pointer_down`]/[`CanvasApp::on_key_down`]'s own doc
    /// comments), so this addition is a provable no-op for every pre-#385
    /// caller — nothing in this module calls
    /// [`ConfirmDialogController::open`] on its own behalf.
    /// `debug_open_confirm_dialog` ([`CanvasHandle`]'s own new method) and
    /// the `shadcn-parity` fixture's `?testConfirmDialog=1` scenario are
    /// this PR's own proof of use.
    confirm_dialog: ConfirmDialogController,
    /// The `pointer_id` that owns `confirm_dialog`'s current in-flight
    /// gesture — `Some` from a press it's consumed while the dialog was
    /// open until the matching release, mirroring
    /// [`CanvasApp::drag_pointer_id`]'s own shape (review round 6, #385).
    /// `ConfirmDialogController`'s own private `InputRouter` has no
    /// pointer-identity concept at all (its `PointerState` tracks one
    /// armed node, full stop) — with two simultaneous touches, one
    /// pressing OK and a second then moving onto OK and releasing would
    /// otherwise fire OK's click for the *second* touch's release, before
    /// the first touch (the one that actually armed it) has released at
    /// all. A press from any pointer other than the one already recorded
    /// here is rejected outright before it ever reaches `confirm_dialog`
    /// — see [`CanvasApp::on_pointer_down`]'s own doc. Cleared on the
    /// owning pointer's own release ([`CanvasApp::on_pointer_up`]), on
    /// the round-3 orphaned-gesture recovery in
    /// [`CanvasApp::on_pointer_move`], on [`CanvasApp::on_canvas_blur`],
    /// on a `pointercancel` for the owning pointer (review round 7,
    /// [`CanvasApp::on_pointer_cancel`]), and — review round 8 — on the
    /// owning pointer's own return with no buttons held, checked in
    /// [`CanvasApp::on_pointer_move`] *before* its open-dialog early
    /// return (a press directly on OK/Cancel, unlike a backdrop press,
    /// leaves the dialog open rather than closing it immediately, so
    /// the round-3 recovery just mentioned — which only ever runs once
    /// already closed — would otherwise never get a chance to run for
    /// this pointer at all). A `pointerleave` from some *other* pointer
    /// must not touch it at all (review round 7, see
    /// [`CanvasApp::on_pointer_leave`]'s own doc).
    ///
    /// Review round 9: this pointer is also now captured
    /// (`set_pointer_capture`/`release_pointer_capture` in
    /// [`CanvasApp::on_pointer_down`]/[`CanvasApp::on_pointer_up`]) —
    /// the actual root fix for the whole class of bug rounds 3, 7, and
    /// 8 each found a different trigger for ("the release/cancel ends
    /// up somewhere this canvas never hears about at all"). Every
    /// clearing site above stays in place as defense in depth regardless
    /// (capture can silently fail, same as
    /// [`CanvasApp::drag_pointer_id`]'s own).
    ///
    /// Review round 10: also cleared, for the owning pointer, on
    /// [`CanvasApp::on_lost_pointer_capture`] — a chorded-button release
    /// (press left, press middle, release left then middle) ends the
    /// pointer via the *middle* button per the Pointer Events spec, and
    /// `wire_listeners`' own `pointerup` listener filters out anything
    /// but the primary button before `on_pointer_up` ever runs, so
    /// `lostpointercapture` is the only reliable signal left for that
    /// case. The round-3 recovery's own `pointer_owns_the_drag` gate
    /// (see that branch's own doc) was also tightened this round — it
    /// previously cleared this for *any* pointer's own buttons-released
    /// move, not just the owning one.
    confirm_dialog_pointer_id: Option<i32>,
    dropdowns: dropdowns::Dropdowns,
    context_long_press: Option<crate::long_press::LongPress>,
    context_touch_pointer: Option<i32>,
    comboboxes: combobox::Comboboxes,
    /// The composition in the focused editor, which the walk underlines.
    composing: Option<mikui_graphics::Composing>,
    /// The focused editor's painted caret, where a candidate window opens.
    caret_rect: Option<Rect>,
    /// The focused editor's caret, also where a scroll area hides it.
    caret_line: Option<Rect>,
    popovers: mikui_core::components::popover::Popovers,
    dismissed_tooltip: Option<NodeId>,
    input_views: Vec<NodeId>,
    input_intervals: Vec<view_input::Interval>,
    live_views: Vec<NodeId>,
    view_notifications: Vec<Box<dyn FnOnce()>>,
    member_press: Option<view_input::MemberPress>,
    /// Where Tab goes on from while nothing has the focus.
    tab_place: Option<NodeId>,
    swipe_start: Option<(NodeId, Point, i32)>,
    view_drag: Option<view_input::Drag>,
    cancelled_view_pointer: Option<i32>,
    browser_dialogs: HashMap<NodeId, Rc<crate::dialog::WebDialog>>,
    browser_date_pickers: HashMap<NodeId, attachment::BrowserDatePicker>,
}

/// A focused `TextField`'s `(value, caret, anchor)` at some prior point in
/// time, plus the field's own [`NodeId`] (#447 review follow-up). Lets a
/// deferred/async clipboard callback (currently only
/// [`spawn_clipboard_cut`]'s) tell whether the field it's about to mutate
/// is still in exactly the state it captured it in, rather than blindly
/// trusting that nothing changed while the real OS clipboard write was in
/// flight.
#[derive(Clone, PartialEq, Debug)]
struct FocusedTextFieldSnapshot {
    field: NodeId,
    value: String,
    caret: usize,
    anchor: Option<usize>,
}

/// Work that must start after releasing the key handler's canvas borrow.
enum PendingKeyOp {
    Tab,
    /// Ctrl/Cmd+V: dispatch [`spawn_clipboard_paste`] with the snapshot
    /// the paste must still match once the clipboard read resolves —
    /// same reasoning as `Cut`'s own snapshot below (review follow-up:
    /// without this, a paste that outlives a refocus to a different
    /// field would land in whichever field happens to be focused when
    /// the read settles, not the one Ctrl/Cmd+V was actually pressed in).
    Paste {
        snapshot: FocusedTextFieldSnapshot,
    },
    /// Ctrl/Cmd+X: dispatch [`spawn_clipboard_cut`] with the selection
    /// text already read (`attempt_copy`-free — collecting it is a pure
    /// `AppTree` read, no reason to defer it) and the snapshot the delete
    /// must still match once the clipboard write resolves.
    Cut {
        snapshot: FocusedTextFieldSnapshot,
        text: String,
    },
}

// Test-only: the menu list tests read `focused_node` and the other fields off
// the app directly. Production code names `self.interaction`.
#[cfg(test)]
impl std::ops::Deref for CanvasApp {
    type Target = InteractionState;

    fn deref(&self) -> &InteractionState {
        &self.interaction
    }
}

#[cfg(test)]
impl std::ops::DerefMut for CanvasApp {
    fn deref_mut(&mut self) -> &mut InteractionState {
        &mut self.interaction
    }
}

impl CanvasApp {
    // All event paths that can rebuild a scene share this boundary. A walk
    // may run more than once (e.g. direct blend fallback) within one borrow.
    fn update<R>(owner: &RefCell<Self>, operation: impl FnOnce(&mut Self) -> R) -> R {
        let (result, notifications) = Retired::with_borrow(owner, |app, retired| {
            let focused = app.interaction.focused_node;
            let result = operation(app);
            app.reveal.moved(focused, app.interaction.focused_node);
            app.reveal_caret();
            *retired = std::mem::take(&mut app.retired);
            let mut notifications = std::mem::take(&mut app.view_notifications);
            notifications.extend(app.live_views.iter().filter_map(|&root| {
                mikui_core::components::view_input::EditorProjection::take_notification(
                    app.core.tree(),
                    root,
                )
            }));
            (result, notifications)
        });
        Self::settle_page_focus(owner);
        for notify in notifications {
            notify();
        }
        Self::follow_focus(owner);
        Self::reveal_in_page(owner);
        result
    }

    /// Pixel line height for a wheel "notch" — same constant the native
    /// `WgpuApp` uses (`WHEEL_LINE_HEIGHT_PX`) for the conventional
    /// notch-to-pixel conversion; kept local since that constant is
    /// native-only (`#[cfg(not(target_arch = "wasm32"))]`).
    const WHEEL_LINE_HEIGHT_PX: f32 = 20.0;

    /// Whether the caret should currently paint (#425/#351/#444) — freshly
    /// computed from wall-clock elapsed time on every call, never cached,
    /// mirroring the native `WgpuApp::rebuild_scene_from_tree`'s own
    /// `caret_visible` field doc exactly: whatever triggered a rebuild, the
    /// caret must paint the phase that's actually current right now.
    /// Whether this value is ever actually *shown* is the walker's own
    /// `focused && ctx.caret_visible` decision — this always returns a real
    /// blinking phase relative to `caret_blink_anchor_ms`, never a "nothing
    /// is focused yet" sentinel, so there's nothing here to get stuck
    /// returning `true` forever (see that field's own doc for the
    /// regression this replaced).
    fn caret_blink_phase(&self) -> bool {
        caret_blink_phase_at(self.caret_blink_anchor_ms, now_ms())
    }

    /// Restarts the caret blink phase (#425/#459): resets
    /// [`CanvasApp::caret_blink_anchor_ms`] to "now" and clears
    /// [`CanvasApp::caret_blink_last_visible`] so the next
    /// [`CanvasApp::tick_caret_blink`] comparison starts fresh rather than
    /// comparing against a phase anchored before this call. Mirrors native
    /// `WgpuApp::restart_caret_blink` exactly — shared by every site that
    /// needs the caret to read as visible right now: a focus transition
    /// (via [`CanvasApp::restart_caret_blink_if_newly_focused`] below), an
    /// applied edit (`on_key_down`), a click-driven caret move within an
    /// already-focused field that doesn't itself change focus
    /// (`begin_text_field_drag`, `extend_text_field_drag_selection`,
    /// `select_word_at_text_field_click`,
    /// `select_all_at_text_field_click`), and a clipboard cut/paste that
    /// actually mutates the field (#459, `spawn_clipboard_cut`/
    /// `spawn_clipboard_paste`) — the two gaps #459 itself was filed for.
    fn restart_caret_blink(&mut self) {
        self.caret_blink_anchor_ms = now_ms();
        self.caret_blink_last_visible = None;
    }

    /// Restarts the caret blink phase (#425, mirrors native `WgpuApp`'s
    /// identical focus-transition call sites — `handle_text_field_focus_click`,
    /// `apply_tab_press`'s own inline check) when `focus_changed` just made
    /// a `TextField` the tree's text-editing focus: a newly-focused field's
    /// caret must start visible instead of silently joining whatever phase
    /// already happens to be running (which could be "off"). A no-op on a
    /// blur, or on a click/Tab that lands on anything other than a
    /// `TextField` (`focus_changed` is only ever `true` alongside a real
    /// text-editing focus change in both call sites this is used from).
    fn restart_caret_blink_if_newly_focused(&mut self, focus_changed: bool) {
        if focus_changed && self.core.tree().focused_text_field().is_some() {
            self.restart_caret_blink();
        }
    }

    /// Starts or clears the text-field focus-ring color fade's anchor
    /// (#457) at the same focus-transition call sites that restart the
    /// caret blink via [`CanvasApp::restart_caret_blink_if_newly_focused`]
    /// above — `focus_changed` is that same decision. Unlike the blink,
    /// this is *not* also restarted by [`CanvasApp::restart_caret_blink`]'s
    /// other call sites (an applied edit, a click-driven caret move that
    /// doesn't change focus, a clipboard cut/paste, #459) — re-fading the
    /// ring on every one of those isn't the behavior being ported here,
    /// only an actual focus transition does. `Some(now_ms())`
    /// when the tree's own text-editing focus landed on a field (fade in
    /// from idle chrome, same as a fresh click/Tab focus natively); `None`
    /// when `focus_changed` moved it to anything else — a miss, a
    /// `Button`, or genuinely nothing — since there's no fade-out
    /// direction to animate (see [`Self::focus_ring_fade_anchor_ms`]'s own
    /// scope-decision doc). A no-op when `focus_changed` is `false`, same
    /// short-circuit [`Self::restart_caret_blink_if_newly_focused`] relies
    /// on. Also arms/disarms the `requestAnimationFrame` poll loop around
    /// exactly this transition, via [`focus_ring_fade_poll_decision`] —
    /// see that function's own doc for why this used to run a 16ms
    /// `setInterval` for the canvas's entire lifetime instead.
    fn sync_focus_ring_fade_anchor(&mut self, focus_changed: bool) {
        if !focus_changed {
            return;
        }
        let was_anchored = self.focus_ring_fade_anchor_ms;
        self.focus_ring_fade_anchor_ms =
            self.core.tree().focused_text_field().is_some().then(now_ms);
        match focus_ring_fade_poll_decision(was_anchored, self.focus_ring_fade_anchor_ms) {
            FocusRingFadePoll::Start => self.arm_focus_ring_fade_frame(),
            FocusRingFadePoll::Stop => self.disarm_focus_ring_fade_frame(),
            FocusRingFadePoll::NoOp => {}
        }
    }

    /// The caret blink timer's poll tick (#425/#444) — mirrors native
    /// `WgpuApp::on_about_to_wait_tick`'s own redraw-only-on-change
    /// contract: returns whether the phase actually flipped since the last
    /// tick, the caller's ([`start_caret_blink_timer`]'s) signal to call
    /// [`CanvasApp::rebuild_and_render`]. Resets `caret_blink_last_visible`
    /// to `None` whenever nothing is focused, same as native, so the next
    /// focus starts its own on/off comparison fresh rather than comparing
    /// against a stale phase from a previously-focused field.
    fn tick_caret_blink(&mut self) -> bool {
        if self.core.tree().focused_text_field().is_none() {
            self.caret_blink_last_visible = None;
            return false;
        }
        let now_visible = self.caret_blink_phase();
        if self.caret_blink_last_visible == Some(now_visible) {
            return false;
        }
        self.caret_blink_last_visible = Some(now_visible);
        true
    }

    /// The focus-ring fade's own "is there still something to animate"
    /// check (#457), read from inside [`focus_ring_fade_frame_tick`]'s
    /// `requestAnimationFrame` loop — unlike
    /// [`Self::tick_caret_blink`]'s redraw-only-on-change contract, every
    /// tick this reports `true` requests a redraw, not only a discrete
    /// on/off transition: the fade is a continuous interpolation, so every
    /// tick's mix factor is new. Reports presence
    /// (`focus_ring_fade_anchor_ms.is_some()`), not "not yet done": the one
    /// read of [`mikui_runtime::animation::advance`]'s `done` that actually
    /// matters happens inside `rebuild_and_render` itself, which is also
    /// what clears the anchor back to `None` — this method and that clear
    /// must never race off two separate elapsed-time reads, or the fade's
    /// own final `1.0` frame could be dropped (polled here as "already
    /// done, skip the redraw" microseconds before a rebuild would have
    /// painted it). A settled or unfocused field needs no extra redraws,
    /// same "idle means no polling cost" invariant `tick_caret_blink` keeps
    /// once nothing is focused.
    fn tick_focus_ring_fade(&self) -> bool {
        self.focus_ring_fade_anchor_ms.is_some() || self.registry.motion_running()
    }

    /// Schedules the first `requestAnimationFrame` tick of the focus-ring
    /// fade's poll loop (#457 review follow-up — see
    /// [`focus_ring_fade_poll_decision`]'s own doc for the resource-waste
    /// bug this replaced: an always-on 16ms `setInterval`, armed once at
    /// `mount` and never cleared, that polled every mounted canvas
    /// forever even with nothing ever focused). Idempotent
    /// (`focus_ring_fade_raf_handle.is_some()` is treated as "already
    /// armed, nothing to do") and a silent no-op with no `window` or no
    /// live `self_weak` (headless/non-browser hosts, or — defensively —
    /// a call after this `CanvasApp` has somehow outlived its own `Rc`).
    ///
    /// Only the *first* tick's handle is stored directly on `self` here —
    /// `self` is already `&mut CanvasApp`, i.e. an active borrow of the
    /// exact `RefCell` `self_weak` points at, so the closure built here
    /// must not try to re-borrow it via `app.borrow_mut()` until *after*
    /// this call returns and that borrow ends. Every later tick, from
    /// inside [`focus_ring_fade_frame_tick`]'s own asynchronous callback
    /// (which holds no such borrow), is free to use `app.borrow_mut()`
    /// directly.
    fn arm_focus_ring_fade_frame(&mut self) {
        if self.focus_ring_fade_raf_handle.is_some() {
            return;
        }
        let Some(app) = self.self_weak.upgrade() else {
            return;
        };
        let Some(window) = web_sys::window() else {
            return;
        };
        let cell: AnimationFrameClosureCell = Rc::new(RefCell::new(None));
        let armed_cell = Rc::clone(&cell);
        let frame_app = Rc::clone(&app);
        *armed_cell.borrow_mut() = Some(Closure::wrap(Box::new(move || {
            focus_ring_fade_frame_tick(&frame_app, &cell);
        }) as Box<dyn FnMut()>));
        let handle = window
            .request_animation_frame(
                armed_cell
                    .borrow()
                    .as_ref()
                    .unwrap()
                    .as_ref()
                    .unchecked_ref(),
            )
            .ok();
        if handle.is_none() {
            let _ = armed_cell.borrow_mut().take();
        }
        self.focus_ring_fade_raf_handle = handle;
    }

    /// Cancels the focus-ring fade's pending `requestAnimationFrame` tick,
    /// if one is scheduled (#457 review follow-up). Called the instant a
    /// fade's anchor is cleared — on blur, and from `rebuild_and_render`'s
    /// own settle-on-`done` — so a blurred or just-settled field's canvas
    /// goes straight back to zero polling cost rather than waiting out one
    /// more already-redundant tick. A no-op with no handle currently
    /// scheduled (every call site reaches this immediately after setting
    /// `focus_ring_fade_anchor_ms` to `None`, whether or not a loop
    /// happened to be running) or no `window`.
    fn disarm_focus_ring_fade_frame(&mut self) {
        if self.registry.motion_running() {
            return;
        }
        let Some(handle) = self.focus_ring_fade_raf_handle.take() else {
            return;
        };
        if let Some(window) = web_sys::window() {
            let _ = window.cancel_animation_frame(handle);
        }
    }

    /// Walks `core` through `mikui-graphics`'s pipeline and draws it, and (as
    /// of #374 review round 5) grows the `<canvas>` element's own inline
    /// CSS `height` to fit the mounted tree's real content whenever it's
    /// taller than the element's current layout box — see the module
    /// doc's "What this module owns vs. what the caller owns" section for
    /// the contract this implies for the caller's own CSS.
    ///
    /// **Why the caller's CSS must give `canvas` a *definite* height**
    /// (not `auto`, not `min-height` alone with nothing else): a
    /// `<canvas>` with no definite height is a CSS replaced element, and
    /// its auto-height for a given width is derived from its own
    /// `width`/`height` HTML attributes' ratio — the exact same
    /// attributes `resize()` keeps rewriting to match whatever box height
    /// this very algorithm just produced. That's a self-referential loop
    /// with no connection to the mounted tree's real content height at
    /// all (confirmed empirically: without a definite CSS height, this
    /// settles on the browser's unrelated default 300×150 canvas ratio,
    /// not anything derived from `core`).
    ///
    /// An inline style this method writes overrides the caller's
    /// stylesheet `height` specifically (that property, and *only* that
    /// property — not `min-height`, which keeps applying as a floor on
    /// top of whatever `height` resolves to, inline or not). A caller
    /// that pairs its own definite `height` with a `min-height` of the
    /// same value (see `examples/shadcn-parity/webgpu.html`'s own
    /// `#mikui-canvas` rule) gets both: no auto-height loop on the very
    /// first render, *and* the canvas still grows back toward a taller
    /// viewport on a later resize even after this grow-only write has
    /// pinned its `height` below that — `min-height` alone (with no
    /// definite `height` to pair it with) still hits the loop above on
    /// that very first render, so it isn't a substitute for the pairing.
    fn rebuild_and_render(&mut self) {
        if let Some((scene, mode)) = self.rebuild_scene() {
            self.draw(&scene, mode);
        }
    }

    fn rebuild_scene(&mut self) -> Option<(Scene, CanvasRenderMode)> {
        // The canvas owns its tree and nothing can replace it, so binding
        // never clears and input paths need no bind of their own.
        let replaced = self.interaction.bind(self.core.tree());
        debug_assert!(!replaced, "the canvas tree cannot be replaced");
        let now = self.motion_time_ms.unwrap_or_else(now_ms).max(0.);
        self.frame_time = std::time::Duration::from_secs_f64(now / 1000.);
        let text_walk = self.text_owner.walk(self.text_system.as_ref());
        let frame = self.layout_scene(2);
        // No scene, so not all that is shown was asked for: nothing ages.
        if frame.is_some() {
            text_walk.finish();
            self.registry.commit_frame();
            // Transitions and the ring's fade share one loop.
            if self.registry.motion_running() {
                self.arm_focus_ring_fade_frame();
            }
        }
        // Last, after the focus repairs that read a dead id.
        self.interaction.prune(self.core.tree());
        frame
    }

    fn layout_scene(&mut self, remaining: u8) -> Option<(Scene, CanvasRenderMode)> {
        self.dropdowns.sync_contexts(self.core.tree());
        for &root in &self.live_views {
            mikui_core::components::ViewUpdate::refresh(self.core.tree_mut(), root);
        }
        self.retain_composing();
        if self.logical_size.0 <= 0.0 || self.logical_size.1 <= 0.0 {
            return None;
        }
        let viewport = Size::new(self.logical_size.0, self.logical_size.1);
        if !self.input_views.is_empty() {
            self.resize_input_views();
        }
        let overlay_viewport = self.refresh_overlay_layers();
        // Keep raised content within the browser window even when the canvas
        // has grown to the full height of the document.
        let visible = self.has_raised_focus().then(|| self.visible_viewport());
        self.registry.set_visible_viewport(visible);
        // #473 review follow-up: this canvas pane walks the tree through
        // the same `walk_app_tree`/`ResolvedStyle::at_viewport` resolution
        // as the native `WgpuApp` (it is not the DOM path — that one gets
        // `sm:`/`md:` for free from real CSS media queries), so it has the
        // identical bug class: a resize crossing an `sm:`/`md:` breakpoint
        // can hide the currently-focused `TextField` — directly, or via a
        // `hidden sm:block` ancestor — out from under a live edit session.
        // Mirrors `WgpuApp::try_rebuild_scene_from_tree`'s own #473 fix,
        // reusing this module's `blur_focused_text_field` (#391/#457) the
        // same way that one reuses `WgpuApp::blur_focused_text_field`.
        // A Combobox that is disabled loses its editor's focus as a hidden
        // one does, so enabling it again does not give the focus back.
        let lost_focus = match self.core.tree().focused_text_field() {
            Some(id) => {
                self.core.tree().is_hidden_at_viewport(id, viewport.width)
                    || combobox::is_disabled_editor(self.core.tree(), id)
            }
            None => false,
        };
        if lost_focus
            && blur_focused_text_field(self.core.tree_mut(), &mut self.interaction.focused_node)
        {
            // #457: no fade to animate into idle chrome on this blur either.
            self.focus_ring_fade_anchor_ms = None;
            self.disarm_focus_ring_fade_frame();
        }
        // #581 review round 8, mirroring `WgpuApp`'s own #588 review
        // follow-up fix: the same idea, generalized to `self.focused_node`
        // itself rather than just the tree's `focused_text_field` slot
        // above. The one real call site for a Custom control's own key
        // dispatch (`on_key_down`'s `apply_focused_custom_control_key`
        // branch) trusts `self.focused_node` to already be accurate by the
        // time it runs rather than re-checking visibility itself — the
        // same contract native's own single call site relies on — so this
        // is the one place that contract has to actually hold. See
        // `clear_focused_node_if_hidden_at_viewport`'s own doc.
        if clear_focused_node_if_hidden_at_viewport(
            self.core.tree_mut(),
            &mut self.interaction.focused_node,
            viewport.width,
        ) {
            self.focus_ring_fade_anchor_ms = None;
            self.disarm_focus_ring_fade_frame();
        }
        self.reconcile_overlay_focus();
        self.reconcile_keyboard_activation();
        let editor = self.core.tree().focused_text_field().filter(|&id| {
            self.overlay_node_allowed(id)
                && !self.confirm_dialog.is_open()
                && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree())
                    .is_empty()
        });
        self.comboboxes
            .prepare(&mut self.retired.scope(self.core.tree_mut()), editor);
        let hovered_node = self
            .links
            .hovered
            .or_else(|| {
                self.pointer
                    .hovered(&self.hit_tests, self.device_pixel_ratio)
            })
            .or_else(|| {
                let point = self.pointer.cursor_logical(self.device_pixel_ratio)?;
                mikui_graphics::slider_input::disabled_thumb_at(
                    self.core.tree(),
                    &self.hit_tests,
                    point,
                )
            })
            .filter(|&id| {
                self.overlay_node_allowed(id)
                    && !self.over_bar()
                    && !self
                        .pointer
                        .cursor_logical(self.device_pixel_ratio)
                        .is_some_and(|point| {
                            self.dropdowns.contains(point) || !self.overlay_hit_allowed(id, point)
                        })
            });
        self.interaction.hovered_node = hovered_node;
        self.hovered_rows = self.rows_hovered();
        self.registry.set_hovered_rows(self.hovered_rows.clone());
        self.registry.set_host_expanded(self.dropdowns.open_on());
        let cursor = self
            .pointer
            .present_cursor(self.device_pixel_ratio)
            .filter(|&point| !self.over_bar() && !self.dropdowns.contains(point));
        // A change is drawn by the walk below.
        self.registry
            .hover_passive(self.core.tree(), &self.hit_tests, cursor, |id| {
                self.overlay_node_allowed(id)
                    && cursor.is_some_and(|point| self.overlay_hit_allowed(id, point))
            });
        if self
            .dismissed_tooltip
            .is_some_and(|id| hovered_node != Some(id) && self.interaction.focused_node != Some(id))
        {
            self.dismissed_tooltip = None;
        }
        let armed_node = self
            .pointer
            .armed()
            // #717/#276: Primary pointer paint follows hover, while the
            // PointerState stays armed for re-entry and release dispatch.
            // Keep this canvas-only adapter separate from keyboard paint
            // and the shared native walker's activation contract.
            .filter(|&id| {
                hovered_node == Some(id)
                    || !matches!(
                        self.core.tree().get(id).map(|n| &n.kind),
                        Some(NodeKind::Button(b))
                            if b.variant == mikui_runtime::ButtonVariant::Primary
                    )
            })
            .or_else(|| self.links.armed())
            .or_else(|| self.key_pressed_button.as_ref().map(|(node, _, _)| *node))
            .filter(|&id| {
                matches!(self.core.tree().get(id).map(|node| &node.kind), Some(NodeKind::Button(b)) if !b.disabled)
                    || mikui_graphics::pointer::KeyboardActivation::is_actionable(
                    self.core.tree(),
                    id,
                    viewport.width,
                )
            });
        // #457: computed once, here, rather than inline in the `WalkOptions`
        // literal below — this is the single place that both reads the
        // fresh elapsed time *and* clears `focus_ring_fade_anchor_ms` back
        // to `None` the instant `advance` reports the fade `done`, so the
        // frame that paints mix factor `1.0` and the write that stops
        // `tick_focus_ring_fade` from waking this timer again come from the
        // exact same `now_ms()` read. Splitting those across two separate
        // calls (one to decide whether to redraw, a later one to decide
        // whether to keep polling) let the two drift: a fade could finish
        // between them and never actually paint its `1.0` end state until
        // some unrelated redraw happened to land later.
        let focus_ring_fade_delta = match self.focus_ring_fade_anchor_ms {
            None => 1.0,
            Some(anchor) => {
                let (delta, done) = focus_ring_fade_progress_at(anchor, now_ms());
                if done {
                    self.focus_ring_fade_anchor_ms = None;
                    self.disarm_focus_ring_fade_frame();
                }
                delta
            }
        };
        let mut mode = if self.readable.is_some() && self.theme.tokens.surface.a == 1.0 {
            CanvasRenderMode::ReadableSrgb
        } else {
            CanvasRenderMode::Direct
        };
        let caret_visible = self.caret_blink_phase();
        let shown = |node: &NodeId| {
            self.native_link_is_focus_visible(*node) && !self.dropdowns.is_open_on(*node)
        };
        let ring = self.interaction.ring_focus(self.core.tree()).filter(shown);
        let focus = self.interaction.focused_node.filter(shown);
        let mut options = WalkOptions {
            viewport,
            theme: self.theme,
            text_system: self.text_system.as_ref(),
            // #374 review follow-up to #311: the walker must measure
            // against the same font the render pass actually paints with
            // (see `WgpuApp::rebuild_scene_from_tree`'s identical comment) —
            // otherwise a wider/narrower Slug face can silently truncate or
            // re-wrap text the walker measured against bitmap metrics.
            slug_font_id: self.slug_font_id,
            slug_font_id_bold: self.slug_font_id_bold,
            slug_font_id_medium: self.slug_font_id_medium,
            // #425/#444: freshly computed from wall-clock elapsed time on
            // every rebuild, same as the native `WgpuApp::
            // rebuild_scene_from_tree`'s own `caret_visible` field — see
            // `CanvasApp::caret_blink_phase`'s own doc for why this isn't
            // cached.
            caret_visible,
            focus_ring_fade_delta,
            scroll_offsets: &self.interaction.scroll_offsets,
            hovered_node: self.interaction.hovered_node,
            armed_node,
            // #391: the canvas-pane half of #388's native Tab-focus
            // traversal — see [`CanvasApp::apply_tab_press`]'s own doc
            // comment for how `self.focused_node` gets set.
            focused_node: ring,
            // Keep the canvas walker's existing backdrop policy in both modes.
            root_backdrop: None,
            blend_space: match mode {
                CanvasRenderMode::Direct => self.renderer.color_space().into(),
                CanvasRenderMode::ReadableSrgb => EmbeddedColorSpace::Linear.into(),
            },
        };
        // As the renderer has it: the surface can be clamped.
        self.registry
            .set_device_pixel_ratio(self.config.width as f32 / viewport.width.max(1.0));
        self.popovers.reconcile(self.core.tree());
        // A dialog is centred in the canvas's own window while it can be seen
        // there; a fixed panel and what hangs off an anchor stay clear of
        // every frame's edge.
        let modal = (!mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree())
            .is_empty())
        .then(|| self.window_viewport());
        let visible = overlay_viewport.unwrap_or_else(|| {
            if self.popovers.top().is_none()
                && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree())
                    .is_empty()
            {
                Rect::new(Point::new(0.0, 0.0), viewport)
            } else {
                self.visible_viewport()
            }
        });
        let output = loop {
            // Only the last walk of a frame is drawn.
            mikui_graphics::components::forget_painted_scroll_areas();
            self.registry.begin_frame(self.frame_time);
            match walk_app_tree_windowed_with_scroll_x(
                &mut self.retired.scope(self.core.tree_mut()),
                &self.registry,
                &options,
                focus,
                visible,
                modal,
                // As `draw` chooses: it lowers the target's alpha for a scrim.
                self.scrim_target_supported
                    || self.readable.is_some() && mode == CanvasRenderMode::ReadableSrgb,
                Some(&self.popovers),
                self.dismissed_tooltip,
                Some(&self.interaction.text_offsets),
                self.composing,
                Some(&self.interaction.scroll_offsets_x),
            ) {
                Ok((output, _)) => {
                    // Linear group opacity is native-only. Walk again in the
                    // direct blend space so custom layers keep their usual paint.
                    if mode == CanvasRenderMode::ReadableSrgb
                        && output.scene.primitives.iter().any(|primitive| {
                            matches!(primitive, Primitive::PushLayer(_) | Primitive::PopLayer)
                        })
                    {
                        mode = CanvasRenderMode::Direct;
                        options.blend_space = self.renderer.color_space().into();
                        continue;
                    }
                    break output;
                }
                Err(err) => {
                    web_sys::console::error_1(
                        &format!("mikui-web canvas: walk_app_tree: {err}").into(),
                    );
                    return None;
                }
            }
        };
        let blend_space = options.blend_space;
        mikui_graphics::select_host::keep_places(self.core.tree_mut(), &output.select_lists);
        if self.project_overlay_panel_bounds(&output.layouts) {
            return self.layout_scene(remaining);
        }
        if remaining > 0 && !output.scroll_viewports.is_empty() {
            use mikui_core::components::scroll_projection::{ScrollProjection, ScrollSample};
            let mut dirty = false;
            for &root in &self.live_views {
                let Some(projection) = self.core.tree().binding::<ScrollProjection>(root).cloned()
                else {
                    continue;
                };
                let id = projection.viewport;
                let Some(area) = output.scroll_viewports.get(&id) else {
                    continue;
                };
                let offset = output.scroll_offsets.get(&id).copied().unwrap_or_default();
                let viewport = area.rect.size.height;
                let extent = output
                    .scroll_content_lens
                    .get(&id)
                    .copied()
                    .unwrap_or(viewport);
                let bounds = projection
                    .items
                    .iter()
                    .filter_map(|&node| {
                        if self.core.tree().get(node)?.resolved.hidden {
                            return Some((0., 0.));
                        }
                        let rect = output.layouts.iter().find(|l| l.node == node)?.rect;
                        Some((
                            rect.origin.y - area.rect.origin.y + offset,
                            rect.size.height,
                        ))
                    })
                    .collect();
                let result = projection.observe(
                    self.core.tree_mut(),
                    ScrollSample {
                        width: area.rect.size.width,
                        offset,
                        viewport,
                        extent,
                        bounds,
                    },
                );
                dirty |= result.changed;
                if let Some(target) = result.target {
                    self.interaction.scroll_offsets.insert(id, target);
                    dirty = true;
                }
            }
            // A changed output may resize the viewport. Measure its new
            // geometry once before committing the corrected offset.
            if dirty {
                return self.layout_scene(remaining - 1);
            }
        }
        self.hit_tests = output.hit_tests;
        self.row_areas = output.row_areas;
        if view_input::needs_hit_projection(self.core.tree(), &self.input_views) {
            view_input::project_hits(
                self.core.tree(),
                &output.layouts,
                &mut self.hit_tests,
                &mut self.row_areas,
                &output.scroll_viewports,
                Rect::new(Point::new(0.0, 0.0), viewport),
                &self.theme,
            );
        }
        // A scroll or a new layout can bring another row under a still pointer.
        if remaining > 0 && self.rows_hovered() != self.hovered_rows {
            return self.layout_scene(remaining - 1);
        }
        // #445 follow-up (codex review): must run against *this* walk's
        // fresh `hit_tests`, not the previous frame's — unlike the native
        // `WgpuApp::update_cursor_icon` call sites (each already gated on
        // a rebuild having just replaced `self.hit_tests`), this method
        // rebuilds unconditionally on every call, so computing the cursor
        // before this assignment would resolve it one frame stale on
        // every layout-affecting change, not just a real pointer move —
        // the same stale-cursor shape the reviewer's repro caught
        // natively for a stationary-pointer scroll, here for every
        // `rebuild_and_render` call regardless of what triggered it.
        self.update_cursor_icon();
        self.scroll_areas = output
            .layouts
            .iter()
            .filter(|l| {
                self.overlay_node_allowed(l.node)
                    && matches!(
                        self.core.tree().get(l.node).map(|n| &n.kind),
                        Some(NodeKind::ScrollArea(_))
                    )
            })
            .map(|l| (l.node, l.rect))
            .collect();
        // #391: snapshot this frame's layouts for `focus_order` — same
        // source (not `hit_tests`) and same reasoning as the native
        // `WgpuApp::focus_order`'s own doc comment.
        self.layouts = output.layouts.clone();
        self.follow_browser_date_pickers();
        if self.reveal_list_item() {
            return self.layout_scene(remaining);
        }
        self.schedule_windowed_ticks();
        if let Some(top) = self.popovers.top() {
            use mikui_core::geometry as geo;
            if let Some(layout) = self.layouts.iter().find(|layout| layout.node == top.body) {
                let rect = layout.rect;
                self.popovers.set_bounds(geo::Rect::new(
                    geo::Point::new(rect.origin.x, rect.origin.y),
                    geo::Size::new(rect.size.width, rect.size.height),
                ));
            } else {
                self.popovers.close();
            }
        }
        // #328: write back the *clamped* offsets this walk actually used —
        // same reasoning as the native `WgpuApp::try_rebuild_scene_from_tree`
        // (see that method's own comment): otherwise an over-scroll only
        // ever grows.
        // An area that was not laid out keeps its offset; `prune` drops dead ones.
        self.interaction
            .scroll_offsets
            .extend(output.scroll_offsets);
        self.interaction
            .scroll_offsets_x
            .extend(output.scroll_offsets_x);
        // #416: same write-back-every-rebuild contract as `scroll_offsets`
        // above — [`CanvasApp::scroll_into_view`] always reads this frame's
        // fresh value, never a stale one from a resized/removed `ScrollArea`.
        self.scroll_content_lens = output.scroll_content_lens;
        self.scroll_content_widths = output.scroll_content_widths;
        // #513 review round 9: same write-back-every-rebuild contract as
        // `scroll_content_lens` above — `scroll_into_view`/
        // `apply_key_to_scroll_area` always read this frame's fresh
        // border-inset geometry, never a stale one.
        self.scroll_viewports = output.scroll_viewports;
        self.drop_removed_bar();
        if self.restore_focus_after_overlay_reconcile() {
            return self.rebuild_scene();
        }

        // #374 review round 5: grow the canvas element itself to its
        // content's natural (unclamped) height instead of emulating page
        // scroll inside the canvas (rounds 2-4's approach, which kept
        // surfacing new edge cases around content-height measurement and
        // wheel-input routing) — the DOM/shadcn panes already get ordinary
        // browser page scroll for free once their content overflows a
        // short viewport; sizing the canvas to its content means nothing
        // inside it ever needs to overflow in the first place. The actual
        // measurement (and why a `ScrollArea`'s own descendants must be
        // excluded from it) lives in `mikui_graphics::natural_content_height`'s
        // own doc comment, shared with this crate's test suite so the
        // same logic that decides whether to grow the real `<canvas>` is
        // what any regression coverage for this exercises.
        //
        // Deliberately *not* built here: viewport culling/pagination
        // (rendering only the currently-visible slice of a very tall
        // canvas) and resizing on every single frame regardless of
        // whether the content's natural height actually changed — real
        // future work once pages get tall enough for either to matter,
        // but not needed for this crate's own parity fixture's content
        // size today.
        let natural_height =
            mikui_graphics::natural_content_height(self.core.tree(), &output.layouts);
        // #518: expose the mounted tree's own natural (unclamped) content
        // height to JS, in CSS px — `natural_height` is already in that
        // unit (it's measured against `viewport` above, built straight
        // from `self.logical_size`, the same CSS-px values `resize()`
        // receives, never multiplied by `device_pixel_ratio`). A sibling
        // DOM overlay positioned from `canvas.height` instead (the HTML
        // attribute) gets this wrong whenever content is shorter than the
        // viewport: that attribute is `max(viewport_height, content_
        // height)` in *device* px (`growth_target`'s own doc below), so a
        // short-content page reads back the viewport's height, not the
        // content's. Written on every rebuild (unconditionally, not just
        // when `growth_target` decides to grow the canvas itself) so it
        // never goes stale relative to whatever this frame actually
        // measured, the same "write DOM state directly from this method"
        // pattern `self.canvas.style().set_property("height", …)` below
        // already uses for the same reason.
        let _ = self
            .canvas
            .set_attribute("data-content-height", &natural_height.to_string());
        // A higher display density must not hide rows that fit at 1x.
        // Bound CSS growth at one backing pixel per CSS pixel (or the
        // actual density when zoomed out). ResizeObserver then calls
        // resize with the real DPR. clamped_physical_size preserves as
        // much resolution as the adapter supports, uniformly on both axes.
        // Documents beyond this bound still need viewport culling.
        if let Some(target_height) = growth_target(
            natural_height,
            self.logical_size.1,
            self.device_pixel_ratio.min(1.0),
            self.device.limits().max_texture_dimension_2d,
        ) {
            let _ = self
                .canvas
                .style()
                .set_property("height", &format!("{target_height}px"));
        }

        // #385: drawn after the main tree's own scene content (never
        // before it), so a dialog's backdrop/panel composite on top — the
        // same stacking contract `mikui_graphics::components::titled_dialog`'s
        // own doc documents. A no-op when `confirm_dialog` is closed,
        // which — absent any real caller of `ConfirmDialogController::
        // open` other than `CanvasHandle::debug_open_confirm_dialog` and
        // the `shadcn-parity` fixture's own `?testConfirmDialog=1`
        // scenario — is every pre-#385 frame.
        let mut scene = output.scene;
        let combo_viewport = if editor.is_some() {
            self.visible_viewport()
        } else {
            Rect::new(Point::new(0.0, 0.0), viewport)
        };
        // `editor` is `None` under a dialog; chrome still covers that caret.
        let combo_caret = self.core.tree().focused_text_field().and_then(|id| {
            let NodeKind::TextField(field) = &self.core.tree().get(id)?.kind else {
                return None;
            };
            Some(combobox::EditorCaret {
                node: id,
                text: field.value.clone(),
                position: field.caret,
                visible: caret_visible && editor == Some(id),
                composing: self
                    .composing
                    .filter(|mark| mark.node == id)
                    .map(|mark| mark.range),
                rect: output.caret_rect,
            })
        });
        use mikui_core::components::alert_dialog;
        let legacy_modal = alert_dialog::open_trigger_ids(self.core.tree())
            .into_iter()
            .next();
        let combo_hits = if self.confirm_dialog.is_open() {
            Vec::new()
        } else {
            self.hit_tests
                .iter()
                .filter(|hit| {
                    combobox::is_editor(self.core.tree(), hit.node)
                        && self.overlay_node_allowed(hit.node)
                        && legacy_modal.is_none_or(|trigger| {
                            alert_dialog::trigger_for(self.core.tree(), hit.node) == Some(trigger)
                        })
                })
                .collect()
        };
        let mut combo_paint = combobox::Paint {
            scene: &mut scene,
            theme: &self.theme,
            cursor: self.pointer.cursor_logical(self.device_pixel_ratio),
            blend: blend_space,
            system: self.text_system.as_ref(),
            font: self.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
            width: self.logical_size.0,
            own: None,
            caret: combo_caret,
            queries: Vec::new(),
        };
        self.comboboxes.paint(
            self.core.tree(),
            &combo_hits,
            editor,
            &mut combo_paint,
            combo_viewport,
            |id, bounds| self.overlay.allows_anchor(self.core.tree(), id, bounds),
        );
        // A textarea has no combobox text: the walk's answer stands.
        self.caret_rect = match combo_paint.caret {
            _ if self.confirm_dialog.is_open() => None,
            Some(caret) => caret.rect,
            None => output.caret_rect,
        };
        self.caret_line = output.caret_line.filter(|_| !self.confirm_dialog.is_open());
        if self.confirm_dialog.is_open()
            || legacy_modal.is_some()
            || self.overlay_modal_open()
                && self
                    .interaction
                    .focused_node
                    .is_none_or(|id| !self.overlay_node_allowed(id))
        {
            self.dropdowns.close();
        }
        self.dropdowns.focus_changed(self.interaction.focused_node);
        self.dropdowns
            .paint(&mut scene, &self.theme, &self.layouts, &self.hit_tests);
        self.update_cursor_icon();
        // #1240: the walk's own blend space (`Linear` in `ReadableSrgb`
        // mode) and root backdrop policy (`None`).
        self.confirm_dialog
            .render_for_blend_space(&mut scene, &self.theme, blend_space, None);
        if self.sync_native_links(viewport) {
            return self.rebuild_scene();
        }
        self.sync_native_files(viewport);
        self.sync_native_sliders(viewport);
        self.sync_text_inputs(viewport);
        let drawer_open = self.overlay.top().is_some_and(|layer| {
            self.core
                .tree()
                .presentation::<mikui_style::element::PanelFrame>(layer.panel)
                .is_some()
        });
        self.modal_paint = if !self.keep_paint
            && !drawer_open
            && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree()).is_empty()
        {
            Vec::new()
        } else {
            let painted = |primitive: &&Primitive| {
                matches!(
                    primitive,
                    Primitive::Text(_)
                        | Primitive::Quad(_)
                        | Primitive::PushClip(_)
                        | Primitive::PushClipRounded(..)
                        | Primitive::PopClip
                        | Primitive::PushTransform(_)
                        | Primitive::PopTransform
                        | Primitive::PushLayer(_)
                        | Primitive::PopLayer
                )
            };
            scene.primitives.iter().filter(painted).cloned().collect()
        };
        Some((scene, mode))
    }

    /// The Table rows under the pointer, by the last walk.
    fn rows_hovered(&self) -> Vec<NodeId> {
        let Some(point) = self
            .pointer
            .is_cursor_present()
            .then(|| self.pointer.cursor_logical(self.device_pixel_ratio))
            .flatten()
        else {
            return Vec::new();
        };
        if self.row_areas.is_empty() || self.over_bar() || self.under_popup(point) {
            return Vec::new();
        }
        let mut rows =
            mikui_graphics::rows_under(self.core.tree(), &self.row_areas, &self.hit_tests, point);
        rows.retain(|&row| self.overlay_node_allowed(row) && self.overlay_hit_allowed(row, point));
        rows
    }

    /// Writes the CSS `cursor` [`mikui_graphics::PointerState::cursor_icon`]
    /// resolves for the current hover onto the `<canvas>` element itself
    /// (#445) — `"text"` over an enabled `TextField`, `"pointer"` over a
    /// clickable control, `"default"` elsewhere — mirroring the native
    /// `WgpuApp::update_cursor_icon`'s identical role for
    /// `winit::window::Window::set_cursor`. The actual write-vs-skip
    /// decision is [`css_cursor_write`] (a plain function so it's
    /// testable without a real `<canvas>`); this runs on every
    /// `rebuild_and_render`, not just on a real pointer move.
    fn update_cursor_icon(&mut self) {
        let cursor = self.pointer.cursor_logical(self.device_pixel_ratio);
        let hit = cursor.and_then(|point| hit_test(&self.hit_tests, point));
        let blocked = cursor.is_some_and(|point| {
            self.over_bar()
                || self.dropdowns.contains(point)
                || !self.overlay.permits_position(point)
                || hit.is_some_and(|hit| !self.overlay_hit_allowed(hit.node, point))
        });
        let desired = if blocked {
            PointerCursor::Default
        } else if hit.is_some_and(|hit| view_input::is_interactive(self.core.tree(), hit.node)) {
            PointerCursor::Pointer
        } else {
            self.pointer
                .cursor_icon(self.core.tree(), &self.hit_tests, self.device_pixel_ratio)
        };
        let Some(css) = css_cursor_write(self.current_cursor, desired) else {
            return;
        };
        self.current_cursor = Some(desired);
        let _ = self.canvas.style().set_property("cursor", css);
    }

    fn draw(&mut self, scene: &Scene, mode: CanvasRenderMode) {
        // Until there is a new device. The scene stays current for input.
        if self.graphics.lost {
            return;
        }
        let _text = self.text_owner.draw(self.text_system.as_ref());
        // A scrim samples what is under it. Where the frame's target can be
        // sampled, the browser is left to mix the scrim's colour: see
        // `scrim_backdrop`.
        let can_sample = self.scrim_target_supported
            || self.readable.is_some() && mode == CanvasRenderMode::ReadableSrgb;
        let through = can_sample
            .then(|| scrim_backdrop::shared_color(scene))
            .flatten();
        let previous_alpha_mode = self.config.alpha_mode;
        let alpha_mode = scrim_backdrop::alpha_mode(through);
        // Configuring discards the canvas's contents, so it comes before the
        // frame is taken.
        if alpha_mode != previous_alpha_mode {
            self.config.alpha_mode = alpha_mode;
            self.surface.configure(&self.device, &self.config);
        }
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            other => {
                // `Timeout`/`Occluded` — skip this frame, the next input or
                // resize event retries. `Outdated`/`Lost`/`Validation` need
                // a fresh `configure` before the surface is usable again;
                // the next `resize` call (device-pixel-ratio/layout change)
                // does that, same contract as the native `Renderer`'s own
                // `RenderOutcome::NeedsReconfigure`.
                web_sys::console::warn_1(
                    &format!("mikui-web canvas: get_current_texture: {other:?}").into(),
                );
                // The element's background still belongs to the last frame.
                if alpha_mode != previous_alpha_mode {
                    self.config.alpha_mode = previous_alpha_mode;
                    self.surface.configure(&self.device, &self.config);
                }
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mikui-web canvas encoder"),
            });

        let physical = (self.config.width, self.config.height);
        let mut readable = self
            .readable
            .as_mut()
            .filter(|_| mode == CanvasRenderMode::ReadableSrgb);
        // A scrim samples what is under it, and the canvas itself cannot be
        // sampled: draw into an attachment of its format while one is open.
        let has_scrim = scene
            .primitives
            .iter()
            .any(|primitive| matches!(primitive, Primitive::Scrim(_)));
        if !has_scrim || readable.is_some() {
            self.scrim_present = None;
        } else if self.scrim_target_supported && self.scrim_present.is_none() {
            self.scrim_present = Some(OpaqueSrgbPresent::unchanged(
                &self.device,
                self.config.format,
            ));
        }
        let sampleable = readable.is_some() || self.scrim_present.is_some();
        let (renderer, target) = match (&mut readable, &mut self.scrim_present) {
            (Some(readable), _) => (
                &mut readable.renderer,
                readable.present.target(&self.device, physical),
            ),
            (None, Some(present)) => (&mut self.renderer, present.target(&self.device, physical)),
            (None, None) => (&mut self.renderer, &view),
        };
        renderer.set_scrims_in_alpha(through.is_some());
        // In the same task as the frame that needs it.
        scrim_backdrop::ScrimBackdrop::show(
            &mut self.scrim_backdrop,
            &self.canvas.style(),
            through,
        );
        let surface = self.theme.tokens.surface;
        let [r, g, b, a] = clear_color(surface, mode, sampleable);

        // EmbeddedRenderer loads its target. Initialize it before drawing.
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mikui-web canvas clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: r as f64,
                            g: g as f64,
                            b: b as f64,
                            a: a as f64,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        if sampleable {
            renderer.render_into_readable(
                &self.device,
                &self.queue,
                &mut encoder,
                target,
                physical,
                scene,
                self.text_system.as_ref(),
            );
        } else {
            renderer.render_into(
                &self.device,
                &self.queue,
                &mut encoder,
                target,
                physical,
                scene,
                self.text_system.as_ref(),
            );
        }

        if let Some(readable) = readable {
            readable.present.present(&mut encoder, &view);
        } else if let Some(present) = &self.scrim_present {
            present.present(&mut encoder, &view);
        }
        self.queue.submit(Some(encoder.finish()));
        self.queue.present(frame);
        self.dropdowns.presented();
        self.active_render_mode = mode;
    }

    /// `css_width`/`css_height` arrive from whatever the `<canvas>`
    /// element's own layout box currently is — `resize_from_current_layout`
    /// (ordinary window/host resizes) or, as of #374 review round 5,
    /// `rebuild_and_render`'s own content-driven growth write landing back
    /// through the `ResizeObserver` it's already wired to. Neither source
    /// is bounded on its own, so [`clamped_physical_size`] (#374 review
    /// follow-up) is what actually keeps `self.surface.configure` below
    /// here from ever requesting a physical surface dimension past what
    /// this device supports — see that function's own doc comment.
    fn resize(&mut self, css_width: f64, css_height: f64, device_pixel_ratio: f64) {
        self.device_pixel_ratio = device_pixel_ratio.max(0.0001);
        self.logical_size = (css_width.max(0.0) as f32, css_height.max(0.0) as f32);
        self.resize_input_views();
        // #385 review round 5: `confirm_dialog`'s own geometry is computed
        // once, at `open` time, against whatever `logical_size` was then —
        // nothing revisited it on a later resize, so a shrinking canvas
        // could leave `panel_rect`/`ok_rect`/`cancel_rect` sitting off the
        // now-smaller viewport entirely. A no-op while closed; see
        // `ConfirmDialogController::resize`'s own doc.
        //
        // Review round 11, #385: passes `self.visible_viewport()`, not
        // the full `logical_size` — see that method's own doc for why
        // (a canvas taller than the browser window centering the dialog
        // against its full height can place it below the fold, with no
        // way to scroll down to it since the open modal itself blocks
        // wheel/keyboard scrolling).
        self.confirm_dialog.resize(self.visible_viewport());
        let max_dim = self.device.limits().max_texture_dimension_2d;
        let (physical_width, physical_height) =
            clamped_physical_size(css_width, css_height, self.device_pixel_ratio, max_dim);
        self.canvas.set_width(physical_width);
        self.canvas.set_height(physical_height);
        self.config.width = physical_width;
        self.config.height = physical_height;
        if self.graphics.lost {
            // A canvas put back into the document tries again here.
            self.recover();
        } else {
            self.surface.configure(&self.device, &self.config);
        }
        self.rebuild_and_render();
        self.place_graphics_message();
    }

    /// Review round 11, #385: the portion of this canvas's own
    /// coordinate space that's actually visible within the browser
    /// window right now — distinct from `self.logical_size`, which is
    /// the canvas element's own full layout-box size and can be far
    /// taller/wider than the window (`rebuild_and_render`'s own
    /// content-driven growth, review round 5's own doc, is exactly how:
    /// an 800x3000 canvas on a 600px-tall window). `confirm_dialog`
    /// centers itself within whatever `Rect` it's given
    /// ([`mikui_graphics::confirm_dialog::ConfirmDialogController::open`]/
    /// `resize`'s own doc) — against the full `logical_size` that can
    /// land it below the fold, and since the open modal itself blocks
    /// wheel/keyboard scrolling (review round 5's own `on_wheel` gate;
    /// [`CanvasApp::on_key_down`]'s own modal-first dispatch), there
    /// would be no way to scroll down and reach it at all.
    ///
    /// Intersects the canvas's own on-screen box
    /// (`get_bounding_client_rect`) against the window's own
    /// `inner_width`/`inner_height`, then translates back into
    /// canvas-local coordinates — the same relationship
    /// [`canvas_origin`]'s own callers already use for a single point
    /// (pointer events' `clientX`/`clientY`), applied here to a region
    /// instead. Falls back to the full `logical_size` at `(0, 0)` if no
    /// `window` is reachable (never expected in a real browser; see
    /// [`now_ms`]'s own doc for the same fallback shape elsewhere in
    /// this module).
    fn visible_viewport(&self) -> Rect {
        let rect = self.canvas.get_bounding_client_rect();
        let visible = crate::render::clipped_element_viewport(
            web_sys::window(),
            (rect.left(), rect.top()),
            (self.logical_size.0 as f64, self.logical_size.1 as f64),
            Some(&self.canvas),
        );
        Rect::new(
            Point::new(visible.origin.x, visible.origin.y),
            Size::new(visible.size.width, visible.size.height),
        )
    }

    /// The part of the canvas inside its own window, whatever clips the
    /// frames around it.
    fn window_viewport(&self) -> Rect {
        let rect = self.canvas.get_bounding_client_rect();
        let size =
            |value: Result<wasm_bindgen::JsValue, _>| value.ok().and_then(|value| value.as_f64());
        let window = web_sys::window();
        let width = window.as_ref().and_then(|w| size(w.inner_width()));
        let height = window.as_ref().and_then(|w| size(w.inner_height()));
        let x = (-rect.left()).max(0.0) as f32;
        let y = (-rect.top()).max(0.0) as f32;
        let end = |limit: Option<f64>, start: f64, own: f32| {
            limit.map_or(own, |limit| own.min((limit - start) as f32))
        };
        let right = end(width, rect.left(), self.logical_size.0);
        let bottom = end(height, rect.top(), self.logical_size.1);
        Rect::new(
            Point::new(x, y),
            Size::new((right - x).max(0.0), (bottom - y).max(0.0)),
        )
    }

    fn has_raised_focus(&self) -> bool {
        self.interaction.focused_node.is_some_and(|id| {
            self.core
                .tree()
                .presentation::<mikui_style::element::Raised>(id)
                .is_some_and(|raised| raised.0)
        })
    }

    /// #446: besides the ordinary hover-rebuild, extends whichever
    /// `TextField` drag-selection [`CanvasApp::on_pointer_down`] may have
    /// started — see [`CanvasApp::text_field_drag`]'s own doc — or, if a
    /// `Slider` drag is active instead (#580/#598, see
    /// [`CanvasApp::slider_drag`]'s own doc), keeps its value tracking the
    /// cursor via [`CanvasApp::update_slider_drag`]. `pointer_id`
    /// gates that extension to the pointer that actually owns the drag
    /// (#446 follow-up, codex review: multi-pointer isolation) — a second
    /// simultaneous pointer (multi-touch, pen+touch) moving must not steer
    /// a selection (or a slider) some other pointer is dragging. `buttons`
    /// is the DOM `PointerEvent`'s own `buttons` bitmask: a drag-owning
    /// pointer reporting none held is a defensive signal that capture was
    /// lost without a `lostpointercapture` event ever arriving (codex
    /// review follow-up — [`CanvasApp::on_pointer_down`]'s own
    /// `set_pointer_capture` call discards its `Result`, so a silent
    /// failure there is exactly this shape), so the drag is settled right
    /// here instead of left dangling.
    fn on_pointer_move(&mut self, x: f64, y: f64, pointer_id: i32, buttons: u16) {
        self.reveal.pointer();
        if let Some(owner) = self.held_bar.as_ref().map(|held| held.pointer) {
            if owner == pointer_id {
                self.pointer.update_cursor_raw(x, y);
                if buttons & 1 == 0 {
                    self.let_go_of_bar();
                } else if let Some(point) = self.pointer.cursor_logical(self.device_pixel_ratio) {
                    self.move_held_bar(point);
                }
                self.rebuild_and_render();
            }
            return;
        }
        if self.pan_of_another(pointer_id) {
            return;
        }
        let at = Point::new(
            (x / self.device_pixel_ratio) as f32,
            (y / self.device_pixel_ratio) as f32,
        );
        if self.pan_to(at, pointer_id) {
            self.pointer.update_cursor_raw(x, y);
            if buttons & 1 == 0 {
                self.end_pan(pointer_id);
            }
            self.rebuild_and_render();
            return;
        }
        if self.view_drag.is_some() {
            if self.drag_pointer_id == Some(pointer_id) {
                self.pointer.update_cursor_raw(x, y);
                if buttons & 1 == 0 {
                    self.finish_view_drag(true);
                } else if let Some(point) = self.pointer.cursor_logical(self.device_pixel_ratio) {
                    self.move_view_drag(point);
                }
                self.rebuild_and_render();
            }
            return;
        }
        // #385: fed unconditionally so its own latched cursor position is
        // never stale the instant a dialog opens. The gate below also
        // honors the outcome itself, not just `is_open()` (review round 2)
        // — see [`CanvasApp::on_pointer_down`]'s own doc for why.
        let dialog_outcome = self.confirm_dialog.route_cursor_moved(x, y);
        // Review round 8, #385: recover the *owning* pointer's own
        // abandoned press before the open-dialog early return just below
        // ever sees it. Pressing directly on OK/Cancel (unlike a
        // backdrop press, which pops the modal synchronously) only arms
        // it — the actual decision waits for a matching release. Press
        // OK with the mouse, drag outside the canvas, and release
        // outside: the press was never captured (`confirm_dialog`'s own
        // press doesn't call `set_pointer_capture`, same reason
        // `on_pointer_cancel` exists), so no `pointerup` ever reaches
        // this canvas, and the dialog is still `is_open()` the whole
        // time. The round-3 recovery below never gets a chance to run —
        // it only ever fires once already closed — so without this, the
        // mouse coming back with no buttons held left
        // `confirm_dialog_pointer_id` wedged on the abandoned mouse
        // forever, rejecting every subsequent touch/pen press (a
        // different `pointer_id`) outright.
        if buttons == 0 && pointer_owns_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            self.confirm_dialog.route_focus_lost();
            self.confirm_dialog_pointer_id = None;
        }
        if self.confirm_dialog.is_open() {
            self.rebuild_and_render();
            return;
        }
        if dialog_outcome.routed.is_consumed() {
            if buttons != 0 {
                self.rebuild_and_render();
                return;
            }
            // #385 review round 3: a backdrop press that dismissed the
            // dialog right inside `route_pointer_input` itself (see
            // `InputRouter::route_pointer_input`'s own "nothing behind an
            // open modal may react" branch) leaves `gesture_owned` set so
            // the eventual release still reports `Consumed` — but
            // `CanvasApp::on_pointer_down`'s own dialog branch returns
            // before ever reaching its `set_pointer_capture` call, so if
            // that release lands outside the canvas, no `pointerup` ever
            // arrives here to clear it, and every move after would stay
            // swallowed forever (blocking ordinary hover updates). This
            // move reporting no buttons held is the same "a release
            // happened that we never saw" signal
            // `pointer_owns_the_drag`/`settle_interrupted_drag` below
            // already uses for an interrupted text-field drag — settle
            // `confirm_dialog`'s own stale gesture the same way, via
            // `route_focus_lost` (clears `gesture_owned` without touching
            // anything else), and let this move fall through normally
            // rather than swallowing it too. Settling it here is the
            // same "a release happened that we never saw" signal for
            // `confirm_dialog_pointer_id` too (review round 6) — nothing
            // else will ever clear it for this orphaned gesture
            // otherwise.
            //
            // Review round 10, #385: gated to the *owning* pointer, same
            // check as the round-8 recovery just above — this branch
            // predates that one and was never updated to match. Without
            // the gate, an unrelated pointer's own ordinary hover (e.g.
            // an idle mouse moving while a touch's own backdrop press is
            // still settling) incorrectly cleared the touch's own
            // ownership before its real release ever arrived, letting
            // that release fall through to whatever is underneath the
            // dialog instead of being swallowed.
            if pointer_owns_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
                self.confirm_dialog.route_focus_lost();
                self.confirm_dialog_pointer_id = None;
            }
        }
        if buttons == 0 && self.overlay.cancel(pointer_id) {
            self.clear_overlay_press();
        }
        self.pointer.update_cursor_raw(x, y);
        if let Some(point) = self.pointer.cursor_logical(self.device_pixel_ratio) {
            // Nothing under a bar stays hovered.
            if self.over_bar() {
                self.overlay.clear_hovered_control();
            }
            self.dropdowns.pointer_move(point);
            if buttons != 0 {
                self.move_overlay_scroll(point, pointer_id);
                self.list_scrolled();
            }
            // A held thumb marks no item.
            let thumb = self.list_drag(point, pointer_id, buttons);
            if !thumb {
                self.list_moved(point);
            }
            if !thumb && self.list_holds(pointer_id) && !self.overlay.owns(pointer_id) {
                self.hover_overlay_control(point);
            }
            if buttons == 0
                && !self.over_bar()
                && self.mouse_input_allowed_given_open_alert_dialog(point)
            {
                self.hover_overlay_control(point);
                if let Some(hit) = hit_test(&self.hit_tests, point).filter(|hit| {
                    hit.value_rect.is_none() && self.overlay_hit_allowed(hit.node, point)
                }) {
                    mikui_graphics::chart_point_at(
                        self.core.tree_mut(),
                        hit.node,
                        hit.rect,
                        hit.local_cursor.unwrap_or(point),
                    );
                }
            }
        }
        if pointer_owns_the_drag(self.drag_pointer_id, pointer_id) {
            if buttons == 0 {
                self.settle_interrupted_drag();
            } else if let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) {
                if self.slider_drag.is_some() {
                    self.update_slider_drag(cursor);
                } else {
                    self.extend_text_field_drag_selection(cursor.x);
                }
            }
        }
        self.rebuild_and_render();
    }

    /// `x`/`y` are the same physical-pixel coordinates `on_pointer_move`
    /// takes — a `pointerdown` carries its own position independently of
    /// whatever `pointermove` last recorded (a touch tap, or any down/up
    /// that fires with no preceding move, would otherwise hit-test against
    /// a stale or absent cursor). `pointer_id` is the DOM `PointerEvent`'s
    /// own id — needed both to capture it when a drag actually begins (see
    /// [`CanvasApp::drag_pointer_id`]'s own doc) and for multi-pointer
    /// isolation below.
    fn on_pointer_down(&mut self, x: f64, y: f64, pointer_id: i32, touch: bool) {
        self.reveal.pointer();
        if let Some(owner) = self.held_bar.as_ref().map(|held| held.pointer) {
            if owner != pointer_id {
                return;
            }
            // Its release never arrived.
            self.let_go_of_bar();
        }
        if self.pan_refuses(pointer_id) {
            return;
        }
        // Its release never arrived.
        self.member_press
            .take_if(|press| press.pointer == pointer_id);
        let at = Point::new(
            (x / self.device_pixel_ratio) as f32,
            (y / self.device_pixel_ratio) as f32,
        );
        let mut bar = self.bar_under(at);
        // A press on a bar leaves the focus, and its ring, as they are.
        if bar.is_none() {
            let member = self.member_at(at);
            // A finger on a member does nothing before the tap is complete.
            if !(touch && member.is_some()) {
                let pressed = hit_test(&self.hit_tests, at).map(|hit| hit.node);
                self.interaction.pointer_input(member.or(pressed));
            }
        }
        if self.view_drag.is_some() {
            return;
        }
        if self.cancelled_view_pointer == Some(pointer_id) {
            self.cancelled_view_pointer = None;
        }
        // #446 follow-up (codex review): multi-pointer isolation — a
        // second simultaneous pointer (multi-touch, pen+touch) must not
        // hijack a drag some other pointer already owns. Neither
        // `PointerState` nor `text_field_drag` have any concept of
        // concurrent gestures, so the simplest correct behavior is to
        // ignore this press outright while that's the case, leaving the
        // existing drag completely undisturbed.
        // #385: `confirm_dialog` must see every press unconditionally —
        // `ConfirmDialogController::route_pointer_input`'s own doc covers
        // why that's safe even while it's closed (empty hit targets, not
        // stale ones). This module's own existing body below yields to it
        // either when a dialog was already open *before* this press, or
        // when the outcome itself reports consumed (review round 2): a
        // press/release pair can straddle a dialog's close — e.g. press on
        // OK, Escape while still held, then release — and
        // `InputRouter::pop_modal`'s own doc says a gesture it already
        // owns at press time stays `Consumed` on release regardless, so
        // that release must still be swallowed here even though
        // `dialog_was_open` is already `false` by then.
        let dialog_was_open = self.confirm_dialog.is_open();
        self.confirm_dialog.route_cursor_moved(x, y);
        // #385 review round 6: a press from a pointer other than the one
        // that already owns `confirm_dialog`'s in-flight gesture must
        // never reach it at all — forwarding it would re-arm/re-decide
        // the dialog's own single-pointer state machine against the
        // *wrong* touch's position, corrupting whatever the owning
        // pointer already armed (e.g. a second touch pressing OK while a
        // first touch's own press against OK is still held). Swallowed
        // the same as any other dialog-owned event — a modal still
        // blocks everything underneath — just without ever calling
        // `route_pointer_input` for it. See
        // [`CanvasApp::confirm_dialog_pointer_id`]'s own doc.
        if !pointer_may_drive_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            if dialog_was_open {
                self.rebuild_and_render();
            }
            return;
        }
        let dialog_outcome = self
            .confirm_dialog
            .route_pointer_input(true, self.device_pixel_ratio);
        if dialog_was_open {
            self.confirm_dialog_pointer_id = Some(pointer_id);
            // Review round 9, #385: the actual root cause behind three
            // separate review rounds (3, 7, 8) of "the release/cancel
            // ends up somewhere this canvas never hears about" is that
            // `confirm_dialog`'s own press was never captured at all —
            // unlike a text-field drag (see that branch's own
            // `set_pointer_capture` call below), nothing told the
            // browser this pointer's *entire* remaining gesture belongs
            // to this canvas. Capturing it here is the standard fix for
            // this whole class of bug: the browser now guarantees
            // `on_pointer_up`/`on_pointer_cancel` fire on this element
            // for this `pointer_id` no matter where it ends up on
            // screen — dragged outside, released outside with no
            // `pointerleave`/blur ever following, cancelled by a
            // right-click or OS gesture — rather than this app having
            // to reconstruct that fact after it already happened from
            // whatever indirect signal (a stray move, a blur) happens to
            // arrive next, if one ever does. The round-3/7/8 recovery
            // paths stay in place regardless, same as
            // [`CanvasApp::drag_pointer_id`]'s own `buttons == 0`
            // fallback stays alongside *its* capture call — capture can
            // silently fail (`set_pointer_capture`'s `Result` is
            // discarded, same as that one), so they're defense in depth,
            // not dead code.
            let _ = self.canvas.set_pointer_capture(pointer_id);
        }
        if dialog_was_open || dialog_outcome.routed.is_consumed() {
            self.key_pressed_button = None;
            self.rebuild_and_render();
            return;
        }
        // #672 round 3: a press outside an open `AlertDialog`'s own
        // trigger-plus-content subtree does nothing at all here either
        // — checked first, ahead of even `admit_press` below, mirroring
        // the native `WgpuApp::handle_mouse_press`'s own placement (see
        // `Self::mouse_input_allowed_given_open_alert_dialog`'s own
        // doc). Computed from the raw event coordinates directly, the
        // same math `PointerState::cursor_logical` itself uses, rather
        // than through `self.pointer` — nothing below this point has
        // run yet to update it for *this* press.
        let scale = self.device_pixel_ratio.max(f64::EPSILON);
        let precheck_cursor = Point::new((x / scale) as f32, (y / scale) as f32);
        if !self.overlay.accepts_press(pointer_id)
            || (self.overlay.top().is_some()
                && self.pointer_press_active
                && self
                    .armed_pointer_id
                    .is_some_and(|owner| owner != pointer_id))
        {
            return;
        }
        // An open list may reach past the dialog that holds it.
        let over_list = mikui_graphics::select_host::over_list(
            self.core.tree(),
            &self.layouts,
            precheck_cursor,
        );
        // A bar has no hit entry for the dialog's gate to find.
        if !over_list
            && bar.is_none()
            && !self.mouse_input_allowed_given_open_alert_dialog(precheck_cursor)
        {
            // A list closes on its own, before the dialog around it.
            if self.close_list_on_escape() {
                self.pointer.cancel();
                self.rebuild_and_render();
                return;
            }
            // Nor has the content of an area, which a finger pans.
            if touch {
                self.arm_pan(precheck_cursor, pointer_id);
            }
            if let Some((_, panel)) = self.generic_dialog_bounds() {
                if !rect_contains(panel, precheck_cursor) {
                    close_all_open_alert_dialogs(
                        self.core.tree_mut(),
                        &mut self.interaction.focused_node,
                    );
                    self.core.tree_mut().blur_text_field();
                    self.pointer.cancel();
                    self.rebuild_and_render();
                }
            }
            return;
        }
        let over_dropdown = self.dropdowns.contains(precheck_cursor);
        if !self.pointer_press_active
            && !over_dropdown
            && bar.is_none()
            && self.comboboxes.press(precheck_cursor, pointer_id)
        {
            self.pointer.update_cursor_raw(x, y);
            let _ = self.canvas.set_pointer_capture(pointer_id);
            return;
        }
        let list_was_open = self.open_list().is_some();
        // A floating menu owned by the modal can extend beyond its panel.
        // Its rows must arm a menu press before considering the backdrop.
        if !self.pointer_press_active
            && !over_dropdown
            && self.overlay_outside_press(precheck_cursor, pointer_id)
        {
            self.pointer.update_cursor_raw(x, y);
            self.rebuild_and_render();
            return;
        }
        if self.dropdowns.pointer_busy() {
            return;
        }
        if !self.pointer_press_active {
            let hit_node = hit_test(&self.hit_tests, precheck_cursor)
                .filter(|hit| self.overlay_hit_allowed(hit.node, precheck_cursor))
                .map(|hit| hit.node);
            let popover_point =
                mikui_core::geometry::Point::new(precheck_cursor.x, precheck_cursor.y);
            // A press that closes a list leaves the popover around it.
            if self.popovers.outside(popover_point, hit_node) {
                if list_was_open {
                    // The release must not reach the popover either.
                    self.pointer.update_cursor_raw(x, y);
                    self.swallow_gesture(pointer_id);
                    self.rebuild_and_render();
                    return;
                }
                self.popovers.close();
                self.rebuild_and_render();
                bar = self.bar_under(precheck_cursor);
            }
            // A menu lies over the Select that is under it.
            if !over_dropdown
                && (bar.is_none() || list_was_open)
                && self.list_press(precheck_cursor, pointer_id, touch)
            {
                self.key_pressed_button = None;
                self.pointer.update_cursor_raw(x, y);
                self.rebuild_and_render();
                self.list_drawn();
                return;
            }
            if self.dropdowns.pointer_down(
                precheck_cursor,
                pointer_id,
                hit_node.filter(|_| bar.is_none()),
            ) {
                self.key_pressed_button = None;
                self.pointer.update_cursor_raw(x, y);
                let _ = self.canvas.set_pointer_capture(pointer_id);
                self.rebuild_and_render();
                return;
            }
        }
        if let Some(hit) = bar {
            if !self.pointer_press_active && self.drag_pointer_id.is_none() {
                self.pointer.update_cursor_raw(x, y);
                self.comboboxes.dismiss(self.core.tree_mut());
                self.press_bar(hit, precheck_cursor, pointer_id);
                self.rebuild_and_render();
            }
            return;
        }
        // #454: gates on `drag_pointer_id` (same check as before) and, if
        // admitted, records it into `armed_pointer_id` independent of
        // whether this press goes on to begin a drag at all — see that
        // field's own doc for why `on_pointer_up` needs it instead of
        // re-checking `drag_pointer_id`.
        if !admit_press(self.drag_pointer_id, &mut self.armed_pointer_id, pointer_id) {
            return;
        }
        self.key_pressed_button = None;
        self.tab_place = None;
        if !self.input_views.is_empty() {
            self.begin_swipe(precheck_cursor, pointer_id);
        }
        self.pointer_press_active = true;
        self.pointer.update_cursor_raw(x, y);
        self.interaction.text_field_drag = None;
        self.interaction.text_field_click_gesture = None;
        self.slider_drag = None;
        self.drag_pointer_id = None;
        let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) else {
            return;
        };
        // A disabled thumb takes no press, and still shows one, as `:active`
        // does.
        if let Some(thumb) = mikui_graphics::slider_input::disabled_thumb_at(
            self.core.tree(),
            &self.hit_tests,
            cursor,
        ) {
            self.disabled_press = true;
            self.registry.set_held_thumb(Some(thumb));
            self.rebuild_and_render();
        }
        let armed = if hit_test(&self.hit_tests, cursor)
            .is_none_or(|hit| self.overlay_hit_allowed(hit.node, cursor))
        {
            self.pointer
                .on_press_with_tree(&self.hit_tests, cursor, Some(self.core.tree()))
        } else {
            self.pointer.cancel();
            None
        };
        self.member_press = self
            .member_at(cursor)
            .map(|member| view_input::MemberPress {
                pointer: pointer_id,
                member,
                touch,
            });
        if let Some(press) = self.member_press.filter(|press| !press.touch) {
            self.press_view_member(press.member);
        }
        if armed.is_some_and(|hit| self.begin_view_drag(hit, cursor, pointer_id)) {
            self.rebuild_and_render();
            return;
        }
        if self.member_press.is_none() {
            self.press_blank(cursor, touch);
        }
        let now = now_ms();
        let click_count = self.text_field_click_count(armed, cursor, now);
        // #574: a 2nd/3rd press within the double-click interval/radius of
        // the last one that landed on this same `TextField` selects the
        // whole word/entire value under the pointer instead of just moving
        // the caret there (the #446 behavior below) — and, mirroring the
        // native `WgpuApp`'s own #571 fix, never seeds `text_field_drag`
        // the way a plain single-click press does.
        let text_field_hit = match click_count {
            1 => {
                // #446: a press landing on an enabled `TextField` positions
                // its caret under the pointer immediately — not just once
                // `on_pointer_up`'s own click-to-focus decision runs — and
                // seeds `text_field_drag` so a drag before release extends
                // a selection from this same point.
                self.interaction.text_field_drag = self.begin_text_field_drag(armed, cursor.x);
                self.interaction.text_field_drag.map(|(node, _)| node)
            }
            2 => self.select_word_at_text_field_click(armed, cursor.x),
            _ => self.select_all_at_text_field_click(armed),
        };
        self.last_text_field_press = text_field_hit.map(|node| (node, cursor, now, click_count));
        // #574, mirroring the native `WgpuApp`'s own #571 follow-up:
        // record this press's field, independent of whether it began a
        // drag, so a release landing outside the field still knows which
        // one to keep focused — see `text_field_click_gesture`'s own doc.
        self.interaction.text_field_click_gesture = text_field_hit;
        if text_field_hit.is_some() {
            // #446 follow-up (codex review): see `drag_pointer_id`'s own
            // doc for why this gesture needs the pointer captured — #574
            // extends that same need to a double-/triple-click, whose
            // release must reach this canvas's `on_pointer_up` even when
            // it lands outside the canvas element entirely.
            let _ = self.canvas.set_pointer_capture(pointer_id);
            self.drag_pointer_id = Some(pointer_id);
        } else {
            // #580/#598: same immediate-capture rationale, for a press
            // landing on an enabled `Slider` instead of a `TextField` —
            // mutually exclusive with the branch above by construction.
            self.slider_drag = self.begin_slider_drag(armed, cursor);
            if self.slider_drag.is_some() {
                let _ = self.canvas.set_pointer_capture(pointer_id);
                self.drag_pointer_id = Some(pointer_id);
            }
        }
        // #581 review round 4: a press landing on an enabled `"textarea"`
        // node places its caret immediately, same reasoning as the
        // `TextField` case above — but with no drag-selection/
        // double-click tracking of its own
        // ([`CanvasApp::place_textarea_caret`]'s own doc), so there is
        // nothing to seed into `text_field_click_gesture` here: an
        // ordinary click's ambient press-then-release-on-the-same-node
        // flow already focuses it on release
        // ([`CanvasApp::handle_text_field_focus_click`], extended to
        // admit this node kind) with no extra bookkeeping needed.
        self.place_textarea_caret(armed, cursor);
        if self.drag_pointer_id.is_none() {
            let canvas = self.canvas.clone();
            self.begin_overlay_gesture(cursor, pointer_id, touch, canvas.as_ref());
        }
        // A slider keeps its finger.
        if touch && self.slider_drag.is_none() {
            self.arm_pan(cursor, pointer_id);
        }
        self.rebuild_and_render();
    }

    /// Returns whether the browser's context menu should be suppressed.
    fn dispatch_context_command(&mut self) {
        if let Some((id, index)) = self.dropdowns.take_context_command() {
            if let Some(action) =
                mikui_core::components::context_menu::rich_action(self.core.tree(), id, index)
            {
                self.fire_action_id(action);
            }
        }
    }

    fn on_context_menu(&mut self, cursor: Point) -> bool {
        if self.confirm_dialog.is_open()
            || !self.overlay.permits_position(cursor)
            || !self.mouse_input_allowed_given_open_alert_dialog(cursor)
        {
            return true;
        }
        if self.pointer_press_active {
            return false;
        }
        let Some(hit) = mikui_graphics::pointer::hit_test(&self.hit_tests, cursor) else {
            return false;
        };
        if self.dropdowns.is_context(hit.node) {
            self.handle_text_field_focus_click(None);
            self.set_focused_node(Some(hit.node));
            self.dropdowns.open_context(hit.node, cursor);
            self.inputs.focus_canvas = true;
            self.rebuild_and_render();
            return true;
        }
        let tree = self.core.tree_mut();
        if !mikui_core::components::open_context_menu(tree, hit.node)
            && !mikui_core::components::is_context_menu_open(tree, hit.node)
        {
            return false;
        }
        self.handle_text_field_focus_click(None);
        self.set_focused_node(Some(hit.node));
        self.inputs.focus_canvas = true;
        self.rebuild_and_render();
        true
    }

    /// Same rationale as [`Self::on_pointer_down`]'s `x`/`y`. `pointer_id`
    /// gates the drag-completion handling below to the pointer that
    /// actually owns [`CanvasApp::text_field_drag`] (#446 follow-up, codex
    /// review: multi-pointer isolation) — a second pointer's release must
    /// not complete or cancel a drag some other pointer owns; it still
    /// resolves its own click normally, just without touching that state.
    ///
    /// The early return mirrors [`CanvasApp::on_pointer_down`]'s own guard
    /// exactly (#446 follow-up, codex review) — a pointer whose *press*
    /// was ignored because some other pointer already owns the active
    /// drag must have its *release* ignored just as completely, before
    /// touching anything, not just the drag-node-specific state below.
    /// `self.pointer` (the shared armed/click state machine) has no
    /// concept of which pointer armed it; running `on_release` for a
    /// pointer that never got to run `on_press` would consume whatever
    /// the drag-owning pointer armed and could blur its field — the
    /// exact failure this guard prevents.
    ///
    /// #454: that guard checks [`CanvasApp::armed_pointer_id`], not
    /// [`CanvasApp::drag_pointer_id`] — interleaved multi-pointer
    /// ordering (pointer A dragging a `TextField`, pointer B's press
    /// ignored by the gate above, A releasing and completing its drag,
    /// *then* B releasing) means `drag_pointer_id` can already be back
    /// to `None` by the time B's own release arrives here, which a
    /// `drag_pointer_id`-based check would misread as "no drag to
    /// protect, let B's release through" — exactly the stale-release
    /// path that let B's release fall through to the ordinary click path
    /// and blur the field A's drag had just (correctly) focused.
    /// `armed_pointer_id` still holds `Some(A)` at that point (B's own
    /// ignored press never touched it), so the guard correctly rejects
    /// B's release regardless of how the two pointers' releases
    /// interleave. A click on a passive file label returns its native picker
    /// so the listener can transfer browser focus after releasing the app borrow.
    fn on_pointer_up(
        &mut self,
        x: f64,
        y: f64,
        pointer_id: i32,
    ) -> Option<web_sys::HtmlInputElement> {
        if self.cancelled_view_pointer == Some(pointer_id) {
            self.cancelled_view_pointer = None;
            return None;
        }
        self.release_disabled_thumb();
        if self.view_drag.is_some() {
            if self.drag_pointer_id == Some(pointer_id) {
                self.pointer.update_cursor_raw(x, y);
                if let Some(point) = self.pointer.cursor_logical(self.device_pixel_ratio) {
                    self.move_view_drag(point);
                }
                self.finish_view_drag(false);
                self.rebuild_and_render();
            }
            return None;
        }
        if let Some(owner) = self.held_bar.as_ref().map(|held| held.pointer) {
            if owner == pointer_id {
                self.pointer.update_cursor_raw(x, y);
                if let Some(point) = self.pointer.cursor_logical(self.device_pixel_ratio) {
                    self.move_held_bar(point);
                }
                self.let_go_of_bar();
                self.rebuild_and_render();
            }
            return None;
        }
        if self.pan_of_another(pointer_id) {
            return None;
        }
        let at = Point::new(
            (x / self.device_pixel_ratio) as f32,
            (y / self.device_pixel_ratio) as f32,
        );
        let panned = self.pan_to(at, pointer_id);
        self.end_pan(pointer_id);
        if panned {
            self.pointer.update_cursor_raw(x, y);
            self.rebuild_and_render();
            return None;
        }
        if self.context_touch_pointer == Some(pointer_id) {
            self.context_touch_pointer = None;
            return None;
        }
        // #385: same gate as `on_pointer_down`'s own — see that call
        // site's comment.
        let dialog_was_open = self.confirm_dialog.is_open();
        self.confirm_dialog.route_cursor_moved(x, y);
        // #385 review round 6: same reasoning as `on_pointer_down`'s own
        // — a release from a pointer other than the one that owns
        // `confirm_dialog`'s in-flight gesture must never reach it
        // either, or a second touch releasing over OK/Cancel could fire
        // its click before the pointer that actually pressed it has
        // released at all.
        if !pointer_may_drive_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            if dialog_was_open {
                self.rebuild_and_render();
            }
            return None;
        }
        let dialog_outcome = self
            .confirm_dialog
            .route_pointer_input(false, self.device_pixel_ratio);
        // A release always ends this pointer's ownership of the
        // gesture, win or lose — same as `InputRouter::route_pointer_
        // input`'s own release branch terminates `gesture_owned`
        // unconditionally.
        self.confirm_dialog_pointer_id = None;
        // Review round 9, #385: release the capture `on_pointer_down`'s
        // own dialog branch set, for the same reason
        // [`CanvasApp::on_pointer_up`]'s text-field-drag branch below
        // already releases its own — the browser already does this
        // automatically once the pointer itself ends, but releasing
        // explicitly ties its lifetime obviously to
        // `confirm_dialog_pointer_id`'s own rather than relying on that
        // implicit behavior.
        let _ = self.canvas.release_pointer_capture(pointer_id);
        if dialog_was_open || dialog_outcome.routed.is_consumed() {
            self.rebuild_and_render();
            return None;
        }
        // #672 round 3 review (adversarial self-review, same class as
        // finding #3): mirrors `on_pointer_down`'s own gate exactly —
        // without this, a release matching a press that gate already
        // swallowed still reached `clicked_keyboard_focus(.., None)`
        // (a plain click-miss, since nothing was armed) unconditionally
        // below, which wipes `self.focused_node` off Cancel/Action even
        // though nothing else about the dialog's own state changed. No
        // `AlertDialog` content ever contains a `TextField`, so gating
        // before `admit_release`/the text-field-drag captures can never
        // cut off a legitimate drag-release-outside-the-dialog
        // completion.
        //
        // Review (request-changes): see
        // `cancel_armed_press_if_alert_dialog_blocks_release`'s own doc
        // for why this can no longer be a bare early return — it must
        // also cancel any stale armed press, or a later release could
        // wrongly fire it. `rebuild_and_render` (unlike native,
        // `armed_node` here is derived fresh on every walk rather than
        // cached, so no separate sync step is needed) picks up the
        // now-cleared pressed visual.
        let scale = self.device_pixel_ratio.max(f64::EPSILON);
        let precheck_cursor = Point::new((x / scale) as f32, (y / scale) as f32);
        if self.list_holds(pointer_id) {
            self.pointer.update_cursor_raw(x, y);
            self.list_release(precheck_cursor, pointer_id);
            self.rebuild_and_render();
            return None;
        }
        if self.overlay.release_backdrop(pointer_id) {
            self.clear_overlay_press();
            self.pointer.update_cursor_raw(x, y);
            self.rebuild_and_render();
            return None;
        }
        if let Some(editor) =
            self.comboboxes
                .release(self.core.tree_mut(), precheck_cursor, pointer_id)
        {
            if let Some(editor) = editor {
                self.handle_text_field_focus_click(Some(editor));
                self.set_focused_node(Some(editor));
            }
            let _ = self.canvas.release_pointer_capture(pointer_id);
            self.rebuild_and_render();
            return None;
        }
        if self.dropdowns.pointer_up(precheck_cursor, pointer_id) {
            self.dispatch_context_command();
            self.pointer.update_cursor_raw(x, y);
            self.rebuild_and_render();
            return None;
        }
        if cancel_armed_press_if_alert_dialog_blocks_release(
            self.core.tree(),
            &self.hit_tests,
            &mut self.pointer,
            precheck_cursor,
        ) {
            self.rebuild_and_render();
            return None;
        }
        // #454: `armed_pointer_id`, not `drag_pointer_id` — see this
        // method's own doc for why.
        if !admit_release(self.armed_pointer_id, pointer_id) {
            return None;
        }
        self.pointer_press_active = false;
        if self.finish_overlay_gesture(precheck_cursor, pointer_id) {
            self.swipe_start = None;
            self.pointer.update_cursor_raw(x, y);
            self.rebuild_and_render();
            return None;
        }
        // #446 regression: a release that ends a text-field drag can
        // land outside the field's own rect (dragging past its edge) —
        // capture which field (if any) was mid-drag BEFORE clearing, so
        // that case is handled as completing the drag rather than
        // falling through to the ordinary click-miss path below, which
        // would otherwise blur it. #574 follow-up (mirrors the native
        // `WgpuApp`'s own #571 follow-up fix): also capture
        // `text_field_click_gesture` the same way — a word-/select-all-
        // click never sets `text_field_drag` (see
        // `CanvasApp::select_word_at_text_field_click`'s own doc), so
        // without this separate token a release landing outside the
        // field after one of those gestures had no way to know which
        // field to keep focused, and fell through to the click-miss path
        // below, wrongly blurring the field and dropping the selection
        // the double-/triple-click had just made.
        let (drag_node, gesture_node) = if pointer_owns_the_drag(self.drag_pointer_id, pointer_id) {
            self.drag_pointer_id = None;
            let node = self
                .interaction
                .text_field_drag
                .take()
                .map(|(node, _)| node);
            let gesture_node = self.interaction.text_field_click_gesture.take();
            // #580/#598: clear a `Slider` drag the same way — it has no
            // `drag_node`-style focus consequence of its own (unlike
            // `text_field_drag`, which `text_field_release_focus_target`
            // below still needs), so just drop it here.
            self.slider_drag = None;
            // #446 follow-up (codex review): release the capture
            // `on_pointer_down` set for this drag — the browser already
            // does this automatically on `pointerup`, but releasing
            // explicitly ties its lifetime obviously to
            // `text_field_drag`'s own rather than relying on that
            // implicit behavior. Done before the early-return below so
            // it still runs even if `cursor_logical` comes back `None`.
            let _ = self.canvas.release_pointer_capture(pointer_id);
            (node, gesture_node)
        } else {
            (None, None)
        };
        self.pointer.update_cursor_raw(x, y);
        let cursor = self.pointer.cursor_logical(self.device_pixel_ratio)?;
        let (pressed_node, click) = if hit_test(&self.hit_tests, cursor)
            .is_none_or(|hit| self.overlay_hit_allowed(hit.node, cursor))
        {
            self.pointer
                .on_release_with_tree(&self.hit_tests, cursor, Some(self.core.tree()))
        } else {
            self.pointer.cancel();
            (None, None)
        };
        let click = if self.end_swipe(cursor, pointer_id) {
            None
        } else {
            click
        };
        let press = self
            .member_press
            .take()
            .filter(|press| press.pointer == pointer_id);
        if let Some(press) = press {
            // Released elsewhere: the focus stays where the press left it.
            if click.is_none_or(|hit| hit.node != press.member) {
                // A tap on a disabled member drops the focus, as a mouse does.
                if press.touch
                    && self.pressed_disabled_member(press.member)
                    && self.member_at(cursor) == Some(press.member)
                {
                    self.press_view_member(press.member);
                }
                self.rebuild_and_render();
                return None;
            }
        }
        let tapped = press.filter(|press| press.touch).map(|press| press.member);
        if let Some(member) = tapped {
            self.interaction.pointer_input(Some(member));
        }
        // #372/#446: a click on a `TextField` focuses it instead of firing
        // (text fields never carry an action); a click anywhere else — a
        // miss, or a hit on some other node — blurs whichever field was
        // focused. Decided regardless of whether `click` also fires an
        // action, same as the native `WgpuApp`'s own `MouseInput` handling.
        // #574: `gesture_node` (falling back to `drag_node` for a caller
        // that pokes `text_field_drag` directly without going through
        // `on_pointer_down`, as this module's own tests do) always
        // resolves to the same field `drag_node` would when both are
        // `Some` — see `text_field_click_gesture`'s own doc.
        let editor = click
            .and_then(|hit| {
                mikui_core::components::view_input::editor_target(self.core.tree(), hit.node)
            })
            // Labels must not transfer focus to a disabled editor. A native
            // picker would reject it and clear the containing popover's focus.
            .filter(|&id| {
                clicked_keyboard_focus(self.core.tree(), Some(id)).is_some()
                    && self.overlay_node_allowed(id)
                    && self.layouts.iter().any(|entry| entry.node == id)
            });
        let focus_target =
            text_field_release_focus_target(gesture_node.or(drag_node), editor.or(pressed_node));
        if focus_target.is_none()
            && (self.overlay_modal_open()
                || self.inside_focused_anchor(cursor)
                || mikui_graphics::pointer::hit_entry(&self.hit_tests, cursor).is_some_and(
                    |entry| {
                        entry.disabled
                            && self.overlay_hit_allowed(entry.node, cursor)
                            && view_input::preserves_focus(self.core.tree(), entry.node)
                    },
                ))
        {
            self.rebuild_and_render();
            return None;
        }
        self.handle_text_field_focus_click(focus_target);
        if let (Some(target), Some(hit)) = (editor, click) {
            mikui_core::components::view_input::EditorProjection::activate(
                self.core.tree(),
                target,
                hit.node,
            );
        }
        if let Some(editor) = focus_target.filter(|&editor| pressed_node == Some(editor)) {
            self.comboboxes.open(self.core.tree_mut(), editor);
        }
        // #391: a click's keyboard-focus consequence, independent of the
        // text-editing one above — see `clicked_keyboard_focus`'s own doc
        // for why a `Button` click still clears a stale Tab-focus ring even
        // though it changes nothing `handle_text_field_focus_click` cares
        // about, same as the native `WgpuApp::sync_focused_node_on_click`.
        let menu_trigger = click.and_then(|hit| {
            use mikui_core::components::context_menu::trigger_for;
            trigger_for(self.core.tree(), hit.node).filter(|&trigger| trigger != hit.node)
        });
        let dropdown_trigger = click
            .map(|hit| hit.node)
            .filter(|&node| self.dropdowns.is_trigger(node));
        let popover_trigger = click.map(|hit| hit.node).filter(|&node| {
            mikui_core::components::popover::Parts::for_trigger(self.core.tree(), node).is_some()
        });
        let within_popover = self.popovers.top().is_some_and(|parts| {
            pressed_node.is_some_and(|node| parts.contains(self.core.tree(), node))
        });
        let pointer_focus = focus_target
            .filter(|&id| mikui_core::components::overlay::hover_anchor(self.core.tree(), id));
        self.set_focused_node(
            menu_trigger
                .or(dropdown_trigger)
                .or(popover_trigger)
                // A passive label transfers both editing and keyboard focus.
                // Preserve the popover position for the next Tab or Shift+Tab.
                .or_else(|| within_popover.then_some(focus_target).flatten())
                .or_else(|| {
                    focus_target.filter(|&id| view_input::is_interactive(self.core.tree(), id))
                })
                .or_else(|| {
                    focus_target.filter(|&id| {
                        self.overlay.top().is_some()
                            && pointer_focus != Some(id)
                            && self.overlay_node_allowed(id)
                            && matches!(
                                self.core.tree().get(id).map(|node| &node.kind),
                                Some(NodeKind::Button(button)) if !button.disabled
                            )
                    })
                })
                .or_else(|| clicked_keyboard_focus(self.core.tree(), focus_target)),
        );
        if let Some(member) = tapped {
            self.focus_view_member(member);
        }
        if let Some(click) = click {
            self.fire_action(click, cursor);
            self.activate_overlay(click.node);
            self.toggle_popover(click.node);
            if let Some(trigger) = dropdown_trigger {
                self.dropdowns.toggle(trigger);
            }
            if let Some(trigger) = menu_trigger {
                mikui_core::components::close_context_menu(self.core.tree_mut(), trigger);
            }
            // #672 round 3: a click on a (closed) `AlertDialog` trigger
            // opens it; a click on an open dialog's own Cancel/Action
            // closes it — both after `fire_action` above, so closing
            // never undoes whatever dirty/redraw state the clicked
            // button's own action just set, same ordering the native
            // `WgpuApp::handle_mouse_release` already follows.
            self.open_alert_dialog_if_trigger(click.node);
            self.close_alert_dialog_if_button_is_its_own(click.node);
            // #582 round 4: a click on a disclosure trigger (`Collapsible`/
            // `AccordionItem`) toggles it, same ordering as the
            // `AlertDialog` open/close calls just above.
            self.element_command(click.node);
            self.dispatch_view_control(click.node, None);
            self.toggle_disclosure_if_trigger(click.node);
        }
        self.rebuild_and_render();
        editor
            .filter(|&id| self.interaction.focused_node == Some(id))
            .and_then(|id| {
                let input = self.files.focusable_input(id)?;
                self.reveal.press(id);
                Some(input)
            })
    }

    fn automatic_tooltip_trigger(&self) -> Option<NodeId> {
        [
            self.pointer
                .hovered(&self.hit_tests, self.device_pixel_ratio)
                .filter(|_| !self.over_bar()),
            self.interaction.focused_node,
        ]
        .into_iter()
        .flatten()
        .find(|&id| {
            Some(id) != self.dismissed_tooltip
                && mikui_core::components::tooltip::for_trigger(self.core.tree(), id).is_some()
        })
    }

    fn toggle_popover(&mut self, trigger: NodeId) {
        let Some(parts) =
            mikui_core::components::popover::Parts::for_trigger(self.core.tree(), trigger)
        else {
            return;
        };
        if self.popovers.top() == Some(parts) {
            self.popovers.close();
        } else {
            self.popovers.open(self.core.tree(), parts);
        }
    }

    /// The one place `self.focused_node` is ever assigned a *different*
    /// value — every other write site in this file now goes through
    /// this setter (#581 review round 7: "WebGPU Select stays expanded
    /// when focus moves away" — canvas's own half of native's identical
    /// `WgpuApp::set_focused_node`). Thin wrapper around the pure
    /// [`set_focused_node`] free function below, split out the same way
    /// [`close_focused_open_select`] already is, so round 7's own
    /// regression test can exercise the real logic directly without
    /// having to spin up a full `CanvasApp` (which needs a live WebGPU
    /// device/surface this crate's plain `#[wasm_bindgen_test]`s, run via
    /// `wasm-pack test --node`, don't have).
    ///
    /// Returns whether it actually closed an open select on its way —
    /// see the free function's own doc (#581 review round 8) for why a
    /// caller that immediately scrolls the new focus target into view,
    /// as [`CanvasApp::apply_tab_press`] does, must recompute layout
    /// first when this returns `true`.
    fn set_focused_node(&mut self, new_focus: Option<NodeId>) -> bool {
        if new_focus != self.interaction.focused_node {
            self.key_pressed_button = None;
            self.dropdowns.focus_changed(new_focus);
            if let Some(top) = self.popovers.top() {
                if new_focus
                    .is_none_or(|node| node != top.trigger && !top.contains(self.core.tree(), node))
                {
                    self.popovers.close();
                }
            }
        }
        if new_focus.is_some() {
            self.tab_place = None;
        }
        set_focused_node(
            self.core.tree_mut(),
            &mut self.interaction.focused_node,
            new_focus,
        )
    }

    /// Move [`CanvasApp::focused_node`] to the next (`shift == false`) or
    /// previous (`shift == true`, i.e. Shift+Tab) entry in this frame's
    /// [`focus_order`] — the canvas-pane half of #388's native
    /// `WgpuApp::apply_tab_press` (#391), same wrap-around math (split
    /// into the pure [`next_tab_focus`] below) and same click-equivalent
    /// `TextField` focus sync (split into the pure
    /// [`sync_text_field_focus_for_tab`] below) as a click applies via
    /// [`CanvasApp::handle_text_field_focus_click`]. As of #416, also
    /// re-scrolls the newly-focused node's ancestor `ScrollArea`(s) back
    /// into view via [`CanvasApp::scroll_into_view`], same as the native
    /// method's own #388 review follow-up.
    ///
    /// **Deliberately does not wrap at the cycle's boundary (#423
    /// review), unlike the native method.** Native `WgpuApp` always wraps
    /// because a winit window's Tab scope ends at the OS window — there's
    /// no "rest of the page" to escape into, so wrapping forever is the
    /// only sensible behavior. The canvas embeds in a real DOM page: with
    /// 2+ focusable nodes, always wrapping (and always consuming the
    /// event via `event.prevent_default()`, as the first shipped version
    /// of this method did) made it impossible for a keyboard user to Tab
    /// *out* of the canvas at all — a WCAG 2.1.2 keyboard trap. See
    /// [`at_tab_cycle_boundary`] for the boundary check this uses instead.
    ///
    /// One consequence of that boundary check (#416 scope decision): the
    /// native method's own "single-focusable-entry wrap-around" case
    /// (Tab recomputes the very same node already in `focused_node`,
    /// still worth a [`CanvasApp::scroll_into_view`] call even though
    /// tree-level focus doesn't change) can't actually occur here via a
    /// live keyboard press — with exactly one focusable entry,
    /// [`at_tab_cycle_boundary`] already matches (`index == 0` for both
    /// `index == 0` and `index + 1 == order.len() == 1`) and returns
    /// `false` first, handing Tab to the browser's own default action
    /// instead of ever reaching [`next_tab_focus`]. The `new_focus ==
    /// focused_node` branch below is kept anyway, calling
    /// [`CanvasApp::scroll_into_view`] and reporting its own result
    /// instead of unconditionally `false` — matching the native method's
    /// handling exactly, and correct defense-in-depth should `order`
    /// or `focused_node` ever desync (e.g. a stale `focused_node` that
    /// happens to coincide with a freshly recomputed `order`'s only
    /// entry) in a way that lets this branch run after all.
    ///
    /// The listener resolves the target before borrowing the app here.
    /// Leave default Tab navigation to the browser if focus did not move.
    fn apply_tab_press(&mut self, new_focus: NodeId) -> bool {
        self.interaction.keyboard_input();
        self.reveal.arrive();
        self.reveal.keyboard();
        self.move_focus(new_focus)
    }

    /// [`CanvasApp::apply_tab_press`] without saying that a key did it.
    fn move_focus(&mut self, new_focus: NodeId) -> bool {
        // Also where the focus stays, out of view.
        self.reveal.request(new_focus);
        if Some(new_focus) == self.interaction.focused_node {
            return self.scroll_into_view(new_focus);
        }
        let overlay_closed = self.close_overlay_on_tab(new_focus);
        let select_closed = self.set_focused_node(Some(new_focus));
        // Reconcile editing before a closing overlay hides the old editor.
        // Otherwise the rebuild blurs that editor and clears the new Tab target.
        let focus_changed = sync_text_field_focus_for_tab(self.core.tree_mut(), new_focus);
        self.restart_caret_blink_if_newly_focused(focus_changed);
        self.sync_focus_ring_fade_anchor(focus_changed);
        if select_closed || overlay_closed {
            // #581 review round 8: closing the select focus just left
            // changed its own measured height, which can shift
            // `new_focus`'s own layout position — recompute before
            // deciding how far (if at all) to scroll it into view below,
            // or that call would read `self.layouts` as it stood *while
            // the list was still open*. Mirrors the native
            // `WgpuApp::apply_tab_press`'s own identical fix.
            self.rebuild_and_render();
        }
        // #416: `new_focus` may be a real, focusable node `focus_order`
        // found in `self.layouts`, but which currently sits scrolled out
        // of its ancestor `ScrollArea`'s own viewport — bring it on
        // screen the same way a browser scrolls a newly-Tabbed-to control
        // into a scrolled container's view, same as the native
        // `WgpuApp::apply_tab_press`'s own call.
        self.scroll_into_view(new_focus);
        true
    }

    fn tab_order(&self) -> Vec<NodeId> {
        let tree = self.core.tree();
        let mut order = focus_order(tree, &self.layouts);
        order.retain(|&id| {
            self.overlay_node_allowed(id)
                && (links::control_link(tree, id).is_none() || self.links.anchor(id).is_some())
        });
        order
    }

    /// Where a Tab key goes on to from a press on a blank place.
    fn resumed_tab(&self, reverse: bool) -> Option<Option<NodeId>> {
        let place = self
            .tab_place
            .filter(|_| self.interaction.focused_node.is_none())?;
        mikui_graphics::tab_place::next(self.core.tree(), &self.tab_order(), place, reverse)
    }

    fn tab_target(owner: &RefCell<Self>, current: Option<NodeId>, reverse: bool) -> Option<NodeId> {
        let (order, width, gaps) = {
            let app = owner.borrow();
            let mut order = app.tab_order();
            if let Some(position) = current.filter(|&id| app.overlay_node_allowed(id)) {
                include_tab_position(app.core.tree(), &mut order, position, app.logical_size.0);
            }
            let mut gaps =
                mikui_graphics::windowed_tab_gaps(app.core.tree(), &order, current, reverse, false);
            gaps.retain(|gap| app.overlay_node_allowed(gap.area));
            (order, app.logical_size.0, gaps)
        };
        for mut gap in gaps {
            let mut next_target = || gap.next_retained(owner, width, |app| app.core.tree_mut());
            let Some(mut target) = next_target() else {
                continue;
            };
            let area = target.area;
            let original_offsets = {
                let mut app = owner.borrow_mut();
                app.core.tree_mut().retain_windowed_rows(area);
                app.interaction.scroll_offsets.clone()
            };
            let focus = loop {
                let found = Self::update(owner, |app| {
                    app.interaction.scroll_offsets.insert(area, target.offset);
                    app.rebuild_scene()?;
                    let order = app.tab_order();
                    target.focus(app.core.tree(), &order, reverse)
                });
                if found.is_some() {
                    break found;
                }
                let Some(next) = next_target() else {
                    Self::update(owner, |app| {
                        app.interaction.scroll_offsets = original_offsets;
                        app.rebuild_scene();
                    });
                    break None;
                };
                target = next;
            };
            Retired::with_borrow(owner, |app, retired| {
                retired
                    .scope(app.core.tree_mut())
                    .release_windowed_rows(area);
            });
            if focus.is_some() {
                return focus;
            }
        }
        let target = if current.is_none() {
            tab_in_entry(&order, reverse)
        } else {
            let app = owner.borrow();
            if !app.overlay_modal_open()
                && tab_escapes_canvas(app.core.tree(), &order, current, reverse)
            {
                None
            } else {
                next_tab_focus(&order, current, reverse)
            }
        };
        if target.is_none() {
            owner.borrow_mut().reveal.arrive();
        }
        target
    }

    /// Every enclosing `ScrollArea` ancestor of `target`, innermost first,
    /// each paired with its last-rebuild **outer** box from
    /// `self.scroll_areas` — thin `&self`-reading wrapper around
    /// [`ancestor_scroll_areas`] below, same split-for-testability
    /// rationale as [`focus_order`]. [`CanvasApp::scroll_into_view`]
    /// resolves each entry's real border-inset viewport itself (#513
    /// review round 9) rather than this method doing it, so its signature
    /// — and the free function's — stay the plain `(NodeId, Rect)` shape
    /// [`scroll_areas_into_view`]'s existing tests already cover.
    fn ancestor_scroll_areas(&self, target: NodeId) -> Vec<(NodeId, Rect)> {
        ancestor_scroll_areas(self.core.tree(), &self.scroll_areas, target)
            .into_iter()
            .filter(|(parent, _)| self.overlay_scroll_parent(target, *parent))
            .collect()
    }

    /// Scroll every ancestor `ScrollArea` of `target`, innermost first,
    /// just far enough that `target`'s own rect — as of the last rebuild,
    /// in `self.layouts` — lands fully inside each one's border-inset
    /// viewport. Ported from the native `WgpuApp::scroll_into_view` (#416,
    /// #388 review follow-up): resolves `target`'s ancestors + its current
    /// rect from `self`, then hands the actual scroll-offset math off to
    /// [`scroll_areas_into_view`] below (split out the same way
    /// [`next_tab_focus`] is) — this module's test suite can construct
    /// neither a real `CanvasApp` nor an `AppTree` fixture with a GPU
    /// device (see this module's test-suite header comment), so the pure
    /// math is what's actually covered. A no-op (returns `false`) when
    /// `target` has no `ScrollArea` ancestor, or its rect isn't known yet
    /// (no rebuild has run).
    ///
    /// #513 review round 9: `ancestor_scroll_areas` hands back each
    /// ancestor's *outer* box (`self.scroll_areas`) — resolved here into
    /// its real border-inset viewport via `self.scroll_viewports` (falling
    /// back to deriving one from the outer box, same resilience pattern
    /// `WgpuApp::scroll_into_view` uses) before handing off to
    /// `scroll_areas_into_view`, which has always treated whatever rect
    /// it's given as the viewport itself. Comparing `target_rect` against
    /// the outer box directly used to report a freshly Tab-focused control
    /// as still landing past the box's own bottom edge by exactly the
    /// border width — the same #513 review round 8 bug the native walker
    /// fixed, never ported to this consumer.
    fn scroll_into_view(&mut self, target: NodeId) -> bool {
        let ring = self.reveal.ring();
        self.scroll_control_into_view(target, ring)
    }

    /// [`CanvasApp::scroll_into_view`] with `ring` around the control.
    fn scroll_control_into_view(&mut self, target: NodeId, ring: f32) -> bool {
        // A list scrolls itself, and only for keys.
        if self.in_list(target) {
            return false;
        }
        let attachment_moved = self.reveal_attachment_child(target);
        let horizontally_revealed = attachment_moved.is_some();
        let Some(target_rect) = self
            .layouts
            .iter()
            .find(|l| l.node == target)
            .and_then(|l| keyboard_focus_rect(self.core.tree(), target, l.rect, &self.theme))
        else {
            return horizontally_revealed;
        };
        // The layouts are from before an attachment row moved.
        let mut moved_rect = target_rect.expand(ring);
        moved_rect.origin.x += attachment_moved.unwrap_or(0.0);
        self.scroll_rect_into_view(target, moved_rect) || horizontally_revealed
    }

    /// Scrolls the scroll areas around `target` until they show `rect`.
    fn scroll_rect_into_view(&mut self, target: NodeId, rect: Rect) -> bool {
        let areas = self.ancestor_scroll_areas(target);
        if areas.is_empty() {
            return false;
        }
        let revealed_x = self.reveal_x(target, rect);
        let viewports: Vec<(NodeId, Rect)> = areas
            .into_iter()
            .map(|(scroll_id, outer_rect)| {
                let viewport = self
                    .scroll_viewports
                    .get(&scroll_id)
                    .copied()
                    .unwrap_or_else(|| {
                        ScrollAreaViewport::new(
                            outer_rect,
                            self.theme.scroll_area_container().corner_radius,
                            self.theme.tokens.spacing.stroke_width_hairline,
                        )
                    });
                (scroll_id, viewport.rect)
            })
            .collect();
        scroll_areas_into_view(
            &viewports,
            rect,
            &mut self.interaction.scroll_offsets,
            &self.scroll_content_lens,
        ) || revealed_x
    }

    /// Scroll every ancestor `ScrollArea` of `select_id` just far enough
    /// that its *currently highlighted option row* — not the whole
    /// trigger-plus-list box [`CanvasApp::scroll_into_view`] would use —
    /// lands fully inside each one's viewport (#581 review round 9, ported
    /// from the native `WgpuApp::scroll_select_highlight_into_view` — see
    /// that method's own doc for the full rationale). The two pure reads
    /// this needs — the highlighted index, and the row's own rect from it
    /// — are factored out into [`open_select_highlighted_index`]/
    /// [`select_highlighted_option_rect`] so they're testable without a
    /// real `CanvasApp`/GPU device (this module's own repeated doc note on
    /// that limitation), the same way #581 review round 8's
    /// `clear_focused_node_if_hidden_at_viewport` already is. A no-op
    /// (returns `false`) for a closed or non-`"select"` node, or one with
    /// no `ScrollArea` ancestor.
    fn scroll_select_highlight_into_view(&mut self, select_id: NodeId) -> bool {
        let areas = self.ancestor_scroll_areas(select_id);
        if areas.is_empty() {
            return false;
        }
        let Some(select_rect) = self
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
        else {
            return false;
        };
        let Some(highlighted) = open_select_highlighted_index(self.core.tree(), select_id) else {
            return false;
        };
        // The popup windows its own rows. Only the trigger participates in flow.
        let option_rect = if self
            .core
            .tree()
            .presentation::<mikui_style::element::ChoiceField>(select_id)
            .is_some()
        {
            select_rect
        } else {
            select_highlighted_option_rect(select_rect, highlighted)
        };
        let revealed_x = self.reveal_x(select_id, option_rect);
        let viewports: Vec<(NodeId, Rect)> = areas
            .into_iter()
            .map(|(scroll_id, outer_rect)| {
                let viewport = self
                    .scroll_viewports
                    .get(&scroll_id)
                    .copied()
                    .unwrap_or_else(|| {
                        ScrollAreaViewport::new(
                            outer_rect,
                            self.theme.scroll_area_container().corner_radius,
                            self.theme.tokens.spacing.stroke_width_hairline,
                        )
                    });
                (scroll_id, viewport.rect)
            })
            .collect();
        scroll_areas_into_view(
            &viewports,
            option_rect,
            &mut self.interaction.scroll_offsets,
            &self.scroll_content_lens,
        ) || revealed_x
    }

    /// Click-to-focus/blur a canvas `TextField` (#372): applies
    /// [`focus_or_blur_text_field`]'s decision to this app's tree and, when
    /// a field ends up focused, moves real DOM focus onto the canvas so the
    /// `keydown` listener [`wire_listeners`] attaches actually receives
    /// events — a browser never grants a plain `<canvas>` keyboard focus on
    /// its own, even in response to the real pointer click that got us
    /// here.
    ///
    /// This `.focus()` call fires the canvas's own DOM `focus` event (and
    /// so [`CanvasApp::on_canvas_focus`]) *synchronously*, reentering this
    /// same `Rc<RefCell<CanvasApp>>` while this very method call (itself
    /// called from [`CanvasApp::on_pointer_up`]) still holds it borrowed
    /// mutably (#423 review round 2) — see [`CanvasApp::on_canvas_focus`]'s
    /// own doc for how it detects and declines that reentrant call rather
    /// than panicking.
    fn handle_text_field_focus_click(&mut self, clicked: Option<NodeId>) -> bool {
        let changed = focus_or_blur_text_field(self.core.tree_mut(), clicked);
        self.restart_caret_blink_if_newly_focused(changed);
        self.sync_focus_ring_fade_anchor(changed);
        if self.core.tree().focused_text_field().is_some() {
            self.inputs.focus_canvas = true;
        }
        changed
    }

    /// #446: resolve a `pointerdown`'s armed node (from
    /// [`PointerState::on_press`]) to a caret position inside its
    /// `TextField`, if `armed` names a live, enabled one — writing the
    /// resolved caret straight into the tree via
    /// `AppTree::edit_text_field`, collapsing any prior selection
    /// (`anchor: None`), matching a plain, non-Shift click. Previously only
    /// [`CanvasApp::handle_text_field_focus_click`] (on release) touched a
    /// clicked field at all, and only to focus it — never to move the
    /// caret under the click point. Returns `Some((armed, caret))` to seed
    /// [`CanvasApp::text_field_drag`]'s anchor, or `None` when `armed`
    /// missed every `TextField` (nothing to drag-select).
    ///
    /// #459: restarts the caret blink whenever this actually moves the
    /// caret (`edit_text_field`'s own `bool` return — the "did the
    /// caret's position actually change" signal, independent of whether
    /// focus itself changed). A click within a field that's *already*
    /// focused reaches this same path but never touches
    /// `handle_text_field_focus_click`'s own focus-transition gate (focus
    /// itself didn't change), so without this the caret could land
    /// mid-click on the hidden half of the blink cycle and stay invisible
    /// — mirrors native `WgpuApp::begin_text_field_drag`'s identical fix.
    fn begin_text_field_drag(&mut self, armed: Option<NodeId>, x: f32) -> Option<(NodeId, usize)> {
        if armed
            .and_then(|id| self.core.tree().get(id))
            .and_then(file_input::props)
            .is_some()
        {
            return None;
        }
        let (node_id, value, caret) = text_field_caret_hit(
            self.core.tree(),
            &self.hit_tests,
            self.text_system.as_ref(),
            self.slug_font_id.unwrap_or(FontId::BITMAP),
            &self.theme,
            self.logical_size.0,
            armed,
            x,
        )?;
        let caret = self.combobox_caret_at(node_id, x, false).unwrap_or(caret);
        let changed = self
            .core
            .tree_mut()
            .edit_text_field(node_id, &value, caret, None);
        if changed {
            self.restart_caret_blink();
        }
        Some((node_id, caret))
    }

    /// [`combobox::Comboboxes::caret_at`] for this canvas.
    fn combobox_caret_at(&self, editor: NodeId, x: f32, word: bool) -> Option<usize> {
        self.comboboxes.caret_at(
            self.core.tree(),
            self.text_system.as_ref(),
            self.slug_font_id.unwrap_or(FontId::BITMAP),
            editor,
            x,
            word,
        )
    }

    /// Place a `"textarea"` node's caret at `cursor`'s resolved
    /// line/column (#581 review round 4) — the textarea counterpart of
    /// [`CanvasApp::begin_text_field_drag`], mirroring native
    /// `WgpuApp::place_textarea_caret` exactly, including its own "no
    /// drag-selection tracking" scope limit (a click places the caret;
    /// it never seeds a selection-extending drag the way a `TextField`
    /// press does — see that method's own doc). Focus itself is
    /// decided separately, on release, by
    /// [`CanvasApp::handle_text_field_focus_click`] (already extended to
    /// admit an enabled `"textarea"` node above) — this only moves the
    /// caret, matching `begin_text_field_drag`'s own "positions its
    /// caret under the pointer immediately" contract.
    fn place_textarea_caret(&mut self, armed: Option<NodeId>, cursor: Point) -> Option<NodeId> {
        let (node_id, caret) = textarea_caret_hit_for_viewport(
            self.core.tree(),
            &self.hit_tests,
            self.text_system.as_ref(),
            self.slug_font_id.unwrap_or(FontId::BITMAP),
            &self.theme,
            armed,
            cursor.x,
            cursor.y,
            self.logical_size.0,
        )?;
        let changed = mikui_core::components::textarea::edit(self.core.tree_mut(), node_id, |s| {
            let text = s.text().to_string();
            *s = TextareaEditState::from_parts(text, caret, None);
        });
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// #446: while [`CanvasApp::text_field_drag`] holds a `(node, anchor)`
    /// from the matching `on_pointer_down`, every subsequent `pointermove`
    /// before release extends the field's selection from that fixed
    /// anchor to the drag's current position — the same anchor/caret
    /// mechanics keyboard Shift+Arrow already drives through
    /// `TextEditState`, just driven by mouse position instead of a key
    /// repeat. `x` is the logical cursor x [`CanvasApp::on_pointer_move`]
    /// already resolved via `PointerState::cursor_logical`.
    ///
    /// #459: restarts the caret blink whenever the drag actually moves the
    /// caret, same signal/reasoning as [`CanvasApp::begin_text_field_drag`]
    /// — a drag never changes focus itself, so without this a selection
    /// dragged to a stop could leave the caret stuck on the hidden half of
    /// the blink cycle right where the user's attention is.
    fn extend_text_field_drag_selection(&mut self, x: f32) {
        let Some((node_id, anchor)) = self.interaction.text_field_drag else {
            return;
        };
        let Some((node_id, value, caret)) = text_field_caret_hit(
            self.core.tree(),
            &self.hit_tests,
            self.text_system.as_ref(),
            self.slug_font_id.unwrap_or(FontId::BITMAP),
            &self.theme,
            self.logical_size.0,
            Some(node_id),
            x,
        ) else {
            return;
        };
        let caret = self.combobox_caret_at(node_id, x, false).unwrap_or(caret);
        let changed = self
            .core
            .tree_mut()
            .edit_text_field(node_id, &value, caret, Some(anchor));
        if changed {
            self.restart_caret_blink();
        }
    }

    /// Standard double-click interval in milliseconds (#574, mirrors the
    /// native `WgpuApp::DOUBLE_CLICK_INTERVAL`) — the browser doesn't
    /// expose its own double-click timing/distance thresholds to a
    /// `pointerdown` listener, so this mirrors the same common default
    /// (Windows' own default is 500ms) the native backend already uses,
    /// rather than inventing a second, unrelated value for this backend.
    const DOUBLE_CLICK_INTERVAL_MS: f64 = 500.0;

    /// Standard double-click radius in logical pixels (#574, mirrors the
    /// native `WgpuApp::DOUBLE_CLICK_RADIUS`) — a second click has to land
    /// close to the first to count, or an unrelated click/drag elsewhere
    /// in the same field right after a first click would wrongly select a
    /// word under the second click.
    const DOUBLE_CLICK_RADIUS: f32 = 4.0;

    /// #574: how many consecutive clicks the press landing on `armed` at
    /// `cursor` continues — `1` for a plain click, `2` when it lands on
    /// the same node as [`CanvasApp::last_text_field_press`] within
    /// [`CanvasApp::DOUBLE_CLICK_INTERVAL_MS`]/
    /// [`CanvasApp::DOUBLE_CLICK_RADIUS`] of it (a double-click), `3` when
    /// it does the same again right after that (a triple-click) — capped
    /// at `3`, since a single-line `TextField` has nothing further to
    /// extend to past "select everything". Resets to `1` whenever `armed`
    /// is `None` (missed everything), the node differs from the last
    /// press, or no prior press resolved to a `TextField` at all. Thin
    /// `&self`-reading wrapper around [`text_field_click_count_at`], same
    /// split-for-testability rationale as [`CanvasApp::caret_blink_phase`]
    /// — this module's own test suite can construct no real `CanvasApp`
    /// (see this module's header comment), so the pure decision is what's
    /// actually covered.
    fn text_field_click_count(&self, armed: Option<NodeId>, cursor: Point, now_ms: f64) -> u8 {
        text_field_click_count_at(
            armed,
            cursor,
            now_ms,
            self.last_text_field_press,
            Self::DOUBLE_CLICK_INTERVAL_MS,
            Self::DOUBLE_CLICK_RADIUS,
        )
    }

    /// #574: a detected double-click's own effect — select the whole word
    /// (or, symmetrically, the whole run of non-word characters, e.g.
    /// whitespace) at the clicked byte offset, rather than placing a bare
    /// caret there the way a plain single click
    /// ([`CanvasApp::begin_text_field_drag`]) does. Resolves the click via
    /// [`text_field_word_click_hit`] — the clicked glyph's own byte
    /// offset, not `begin_text_field_drag`'s nearest-boundary one, since a
    /// double-click must select the word under the glyph the user actually
    /// clicked even when that lands past the glyph's own midpoint — then
    /// expands it with [`word_range_at`] and writes the resulting
    /// `anchor`/`caret` span straight into the tree. Returns `Some(node)`
    /// when the click landed on a live, enabled `TextField` — same "did
    /// this resolve at all" contract `begin_text_field_drag` has — and
    /// deliberately leaves `text_field_drag` untouched: unlike a plain
    /// click, a word-select never begins a drag (the issue's own fix
    /// bullet — "rather than starting a drag from a single caret
    /// position").
    ///
    /// #459: restarts the caret blink whenever this actually changes the
    /// selection — same "did the caret move" signal
    /// [`CanvasApp::begin_text_field_drag`] uses, for the identical reason:
    /// a double-click within an already-focused field never changes
    /// focus either.
    fn select_word_at_text_field_click(&mut self, armed: Option<NodeId>, x: f32) -> Option<NodeId> {
        if armed
            .and_then(|id| self.core.tree().get(id))
            .and_then(file_input::props)
            .is_some()
        {
            return None;
        }
        let (node_id, value, at) = text_field_word_click_hit(
            self.core.tree(),
            &self.hit_tests,
            self.text_system.as_ref(),
            self.slug_font_id.unwrap_or(FontId::BITMAP),
            &self.theme,
            self.logical_size.0,
            armed,
            x,
        )?;
        let at = self.combobox_caret_at(node_id, x, true).unwrap_or(at);
        let (start, end) = word_range_at(&value, at);
        let anchor = (start != end).then_some(start);
        let changed = self
            .core
            .tree_mut()
            .edit_text_field(node_id, &value, end, anchor);
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// #574: a detected triple-click's own effect — select the field's
    /// entire value, mirroring the native `WgpuApp::
    /// select_all_at_text_field_click`'s own "consider triple-click... if
    /// cheap" bullet. A single-line `TextField` has no separate "select
    /// line"/"select paragraph" tier the way a multi-line editor does, so
    /// triple-click and select-all collapse to the same gesture here.
    /// Unlike [`CanvasApp::select_word_at_text_field_click`]/
    /// [`CanvasApp::begin_text_field_drag`], this needs no x-position hit
    /// test at all — selecting everything doesn't depend on where in the
    /// field the third click landed, only that it landed on a live,
    /// enabled `TextField` at all (`armed` itself, re-checked directly
    /// against the tree). Returns `Some(node)` on success, `None` on a
    /// miss or a disabled field, same contract as its sibling.
    ///
    /// #459: restarts the caret blink whenever this actually changes the
    /// selection, same reason and same signal as
    /// [`CanvasApp::select_word_at_text_field_click`].
    fn select_all_at_text_field_click(&mut self, armed: Option<NodeId>) -> Option<NodeId> {
        let node_id = armed?;
        let value = match self.core.tree().get(node_id).map(|node| &node.kind) {
            Some(NodeKind::TextField(field))
                if !field.disabled && field.kind != mikui_runtime::TextFieldKind::File =>
            {
                field.value.clone()
            }
            _ => return None,
        };
        let anchor = (!value.is_empty()).then_some(0);
        let changed = self
            .core
            .tree_mut()
            .edit_text_field(node_id, &value, value.len(), anchor);
        if changed {
            self.restart_caret_blink();
        }
        Some(node_id)
    }

    /// #580/#598: press counterpart to `begin_text_field_drag`, for a
    /// press landing on an enabled `"slider"` node — `armed`, already
    /// resolved by `PointerState::on_press`, is already disabled-filtered
    /// and topmost-wins, so no re-hit-test is needed here, only a
    /// `NodeKind` check. Jumps the value to the press position
    /// immediately via `dispatch_custom_click`, matching a native
    /// `<input type="range">`'s own click-to-jump behavior, then returns
    /// the node so `on_pointer_move` can keep updating it for the rest of
    /// the drag. `None` when `armed` isn't a `"slider"` node (including
    /// `None` itself) — nothing to drag.
    fn begin_slider_drag(&mut self, armed: Option<NodeId>, cursor: Point) -> Option<NodeId> {
        let node_id = armed?;
        match self.core.tree().get(node_id).map(|n| &n.kind) {
            Some(NodeKind::Custom { type_name, .. }) if type_name == "slider" => {}
            _ => return None,
        }
        let entry = self.hit_tests.iter().find(|e| e.node == node_id)?;
        let rect = entry.value_rect.unwrap_or(entry.rect);
        dispatch_custom_click(self.core.tree_mut(), node_id, rect, cursor);
        Some(node_id)
    }

    /// #580/#598: move counterpart to [`CanvasApp::begin_slider_drag`] —
    /// re-reads [`CanvasApp::slider_drag`]'s node's *current*
    /// `HitTestEntry` rect from `self.hit_tests` (not a rect cached at
    /// drag start), the same "fresh geometry on every move" contract the
    /// native `WgpuApp::update_slider_drag` uses, so a resize mid-drag
    /// re-targets against up-to-date geometry instead of a stale
    /// snapshot. Clears `slider_drag` and returns `false` if the node
    /// dropped out of `self.hit_tests` since the press (mirrors
    /// `update_scroll_thumb_drag`'s identical stale-node guard on the
    /// native side); otherwise always returns `true`, since the
    /// write-back inside `dispatch_custom_click` is itself unconditional.
    fn update_slider_drag(&mut self, cursor: Point) -> bool {
        let Some(node_id) = self.slider_drag else {
            return false;
        };
        let Some(rect) = self
            .hit_tests
            .iter()
            .find(|e| e.node == node_id)
            .map(|e| e.value_rect.unwrap_or(e.rect))
        else {
            self.slider_drag = None;
            return false;
        };
        dispatch_custom_click(self.core.tree_mut(), node_id, rect, cursor);
        true
    }

    /// DOM `keydown` entry point for canvas keyboard text editing (#372),
    /// Tab-focus traversal (#391), and real-OS-clipboard copy/cut/paste
    /// (#447, routed through `self.platform_host` — see
    /// [`mikui_core::platform::PlatformHost`]'s own module doc for why
    /// neither this nor the native `WgpuApp` ever call an OS/browser
    /// clipboard API directly). Escape, then Tab, are both handled before
    /// [`apply_focused_text_field_key`] — same precedence as the native
    /// `WgpuApp`'s own top-level `Escape`/`Tab` handling in its
    /// `WindowEvent::KeyboardInput` match, so Tab always moves focus
    /// (never types a tab character into a field) and Escape always blurs
    /// whichever field is focused, rather than either being just another
    /// key [`apply_focused_text_field_key`] might decline. Ctrl/Cmd+C/X/V
    /// are handled next, *before* [`apply_focused_text_field_key`] too —
    /// same reason as Escape/Tab: that function's own #329 guard treats
    /// every unassigned Ctrl/Cmd-held key as a no-op, so these three must
    /// be intercepted here or they'd never reach a handler at all.
    /// Enter and Space arm a focused button for release.
    ///
    /// `event.prevent_default()` fires only when something was actually
    /// applied, so e.g. Tab still moves real DOM focus off the canvas when
    /// [`CanvasApp::apply_tab_press`] finds nothing focusable.
    ///
    /// Ctrl/Cmd+C goes through `self.platform_host.copy_to_clipboard`
    /// synchronously and never mutates anything, so it's handled
    /// entirely inline here. Clipboard callbacks and each Tab probe need
    /// independent access to the app, so the listener dispatches them after
    /// this borrow ends.
    fn on_key_down(&mut self, event: &web_sys::KeyboardEvent) -> Option<PendingKeyOp> {
        if belongs_to_input_method(event) {
            return None;
        }
        self.reveal.let_go();
        self.reveal.keyboard();
        if shows_focus_ring(&event.key()) && !event.ctrl_key() && !event.meta_key() {
            let before = self.interaction.ring_focus(self.core.tree());
            self.interaction.keyboard_input();
            // The key itself may not be one that anything handles.
            if self.interaction.ring_focus(self.core.tree()) != before {
                self.rebuild_and_render();
            }
        }
        // #385: fed unconditionally — `shift_held`/`key_ownership` must
        // already be current the instant a dialog opens, not just once
        // one already has — see `route_confirm_dialog_pointer`'s doc
        // comment (above `on_pointer_down`) for why this split (feed
        // always, act only when already open) is the right one.
        //
        // The swallow gate below is deliberately `dialog_was_open ||
        // dialog_outcome...is_consumed()`, not `dialog_was_open` alone
        // (review round 2, #385): an OS key-repeat for a still-held key
        // can arrive *after* the very press that closed the dialog (e.g.
        // holding Escape, or holding Space through a button activation),
        // at which point `dialog_was_open` is already `false` even though
        // this repeat is still that same physical press's to own —
        // `ConfirmDialogController::route_keyboard` reports it `Consumed`
        // regardless of whether its own modal is still open (see that
        // method's own doc), so checking its outcome here, not just
        // `dialog_was_open`, is what stops that repeat from leaking
        // through to whatever the dialog had been covering (e.g.
        // re-blurring a field Escape already blurred, or inserting a
        // stray space into a now-exposed `TextField`). `on_key_up`
        // (`wire_listeners`'s `keyup` closure) feeds the matching release
        // through the same controller for the same reason.
        let dialog_was_open = self.confirm_dialog.is_open();
        self.confirm_dialog
            .route_modifiers_changed(event.shift_key());
        let dialog_outcome =
            self.confirm_dialog
                .route_keyboard(&event.code(), true, event.repeat());
        if dialog_was_open || dialog_outcome.routed.is_consumed() {
            // #385 review round 5: `prevent_default` must fire whenever
            // this branch is taken at all, not only when `routed.
            // is_consumed()` says so — a key already held *before* the
            // dialog opened has a stale `Ignored` verdict latched into
            // `InputRouter::key_ownership` from before any modal existed
            // (see `ConfirmDialogController::route_keyboard`'s own repeat
            // handling; it has nothing of its own to correct this, since
            // the key's fresh press was never its to see), so its OS
            // repeat while the modal is open replays that stale verdict
            // and reports `Ignored` — correctly skipping this handler's
            // own key logic (`dialog_was_open` alone already does that),
            // but leaving the browser's native default (e.g. Tab
            // navigating focus out of the page entirely) unprevented,
            // which is exactly the leak a modal is supposed to close off.
            self.key_pressed_button = None;
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }

        let dom_key = event.key();
        if event.repeat()
            && !event.alt_key()
            && !event.is_composing()
            && (dom_key == "Enter" || !event.ctrl_key() && !event.meta_key())
            && self.interaction.focused_node.is_some_and(|id| {
                self.overlay_node_allowed(id)
                    && mikui_core::components::view_input::ViewInput::consume_repeat(
                        self.core.tree(),
                        id,
                        &dom_key,
                    )
            })
        {
            event.prevent_default();
            return None;
        }
        if dom_key == "Enter"
            && (event.ctrl_key() || event.meta_key())
            && !event.shift_key()
            && !event.alt_key()
            && !event.is_composing()
        {
            if let Some(id) = self.interaction.focused_node {
                let tree = self.core.tree();
                if mikui_core::components::view_input::ViewInput::owner(tree, id, false)
                    .and_then(|root| {
                        tree.binding::<mikui_core::components::view_input::ViewResponse>(root)
                    })
                    .is_some()
                    && self.overlay_node_allowed(id)
                    && self.dispatch_view_control(id, Some("Control+Enter"))
                {
                    event.prevent_default();
                    self.rebuild_and_render();
                    return None;
                }
            }
        }
        let activation_key = button_activation_key(event);
        if event.repeat()
            && activation_key
                .as_deref()
                .is_some_and(|key| self.overlay.owns_activation(key))
        {
            event.prevent_default();
            return None;
        }
        if !event.alt_key() && !event.ctrl_key() && !event.meta_key() && !event.is_composing() {
            if let Some(node) = self.interaction.focused_node {
                let repeat = event.repeat();
                if self.list_key(node, &dom_key, repeat, event.shift_key()) == Some(true) {
                    event.prevent_default();
                    self.rebuild_and_render();
                    return None;
                }
            }
        }
        if !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.is_composing()
            && dom_key != "Escape"
            && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree()).is_empty()
        {
            if let Some(node) = self.interaction.focused_node {
                if dom_key == "Tab" {
                    if let Some(trigger) = self.overlay.tab_from_panel(self.core.tree_mut(), node) {
                        self.focus_overlay_target(trigger);
                        self.rebuild_and_render();
                        return self.reveal.tab();
                    }
                }
                let routed = mikui_core::components::overlay::routed(self.core.tree(), node);
                if routed
                    && event.repeat()
                    && activation_key.is_some()
                    && matches!(
                        self.core.tree().get(node).map(|node| &node.kind),
                        Some(NodeKind::View(_))
                    )
                {
                    event.prevent_default();
                    return None;
                }
                if routed
                    && self
                        .route_overlay(node, mikui_core::components::overlay::Input::Key(&dom_key))
                {
                    if let Some(key) = activation_key {
                        self.overlay.hold_activation(key);
                    }
                    self.rebuild_and_render();
                    if dom_key == "Tab" {
                        return self.reveal.tab();
                    }
                    event.prevent_default();
                    return None;
                }
            }
        }
        if !event.alt_key() && !event.ctrl_key() && !event.meta_key() && !event.is_composing() {
            let focused = self.interaction.focused_node;
            if let Some(node) = focused.filter(|&id| open_dialog_allows(self.core.tree(), id)) {
                let held_activation = event.repeat()
                    && button_activation_key(event).is_some()
                    && view_input::may_hold_focus(self.core.tree(), node);
                if held_activation {
                    event.prevent_default();
                    return None;
                }
                // Held with shift, an arrow is offered under that name first.
                let shifted = event
                    .shift_key()
                    .then(|| mikui_core::components::view_input::shifted_key(&dom_key))
                    .flatten();
                if shifted.is_some_and(|key| self.dispatch_view_control(node, Some(key)))
                    || self.dispatch_view_control(node, Some(&dom_key))
                {
                    event.prevent_default();
                    self.rebuild_and_render();
                    return None;
                }
            }
        }

        if !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree()).is_empty()
            && self.handle_attachment_key(&dom_key)
        {
            event.prevent_default();
            return None;
        }

        if !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree()).is_empty()
            && self.dropdowns.key(
                self.interaction.focused_node,
                if dom_key == "F10" && event.shift_key() {
                    "ContextMenu"
                } else {
                    &dom_key
                },
                event.repeat(),
            )
        {
            self.dispatch_context_command();
            self.key_pressed_button = None;
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }
        if let Some(focused) = self.interaction.focused_node {
            if apply_context_menu_key(
                self.core.tree_mut(),
                focused,
                &dom_key,
                event.shift_key(),
                event.repeat(),
            ) {
                event.prevent_default();
                self.rebuild_and_render();
                let target = mikui_core::components::command::highlighted_button_id(
                    self.core.tree(),
                    focused,
                )
                .unwrap_or(focused);
                self.reveal.request(target);
                if self.scroll_into_view(target) {
                    self.rebuild_and_render();
                }
                return None;
            }
        }
        let key = key_from_dom_key_string(&dom_key);
        if key == Key::Down
            && !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.shift_key()
            && !event.is_composing()
            && !event.repeat()
            && self.open_date_picker_for_focused_input()
        {
            event.prevent_default();
            return None;
        }

        if !event.alt_key()
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.shift_key()
            && self
                .core
                .tree()
                .focused_text_field()
                .is_some_and(|editor| self.comboboxes.key(self.core.tree_mut(), editor, &dom_key))
        {
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }
        if !event.alt_key() && !event.ctrl_key() && !event.meta_key() {
            if let Some(target) = self.interaction.focused_node.and_then(|id| {
                mikui_core::components::toggle_group::navigate(
                    self.core.tree_mut(),
                    id,
                    key.clone(),
                )
            }) {
                self.set_focused_node(Some(target));
                self.scroll_into_view(target);
                self.rebuild_and_render();
                event.prevent_default();
                return None;
            }
        }

        // A held Space still belongs to the live Checkbox after its first
        // keydown toggles it. Declining activation alone lets Chrome's default
        // scroll/focus behavior run on repeats. Consume without mutating the
        // tree or rebuilding; unrelated, disabled and hidden controls retain
        // their ordinary Space handling.
        if event.repeat()
            && key == Key::Space
            && self.interaction.focused_node.is_some_and(|focused| {
                is_enabled_visible_checkbox(self.core.tree(), focused, self.logical_size.0)
            })
        {
            event.prevent_default();
            return None;
        }

        if key == Key::Escape && !event.repeat() && self.close_list_on_escape() {
            self.list_cancel();
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }

        if key == Key::Escape {
            let view_drag_cancelled = self.finish_view_drag(true);
            // #446 follow-up (codex review): Escape must also cancel an
            // in-progress text-field drag-selection (and the press-to-arm
            // state it rode in on) — matching the native `WgpuApp`'s own
            // `Escape` handling — so a stale `text_field_drag` can't let
            // a later release re-focus the very field Escape just
            // blurred (via `text_field_release_focus_target`'s
            // drag-takes-priority rule).
            let was_armed = self.pointer.armed().is_some();
            self.pointer.cancel();
            let key_press_cancelled = self.key_pressed_button.take().is_some();
            let text_drag_cancelled = self.interaction.text_field_drag.take().is_some();
            // #574 follow-up (mirrors the native `WgpuApp`'s own #571
            // follow-up): also clear an in-progress word-/select-all-
            // click gesture — `blur_focused_text_field` below already
            // blurs the field itself, but without also clearing this, the
            // *next* `pointerup` would still see `text_field_click_gesture`
            // pointing at it and wrongly re-focus the field Escape just
            // blurred.
            let gesture_cancelled = self.interaction.text_field_click_gesture.take().is_some();
            // #580/#598: Escape also cancels an in-progress `Slider`
            // drag, same rationale as the text-field case above.
            let slider_drag_cancelled = self.slider_drag.take().is_some();
            let drag_cancelled = view_drag_cancelled
                || text_drag_cancelled
                || gesture_cancelled
                || slider_drag_cancelled;
            if let Some(pointer_id) = self.drag_pointer_id.take() {
                // #446 follow-up (codex review): release the capture
                // `on_pointer_down` set for this drag — Escape cancels
                // the drag without a matching `pointerup`, so nothing
                // else would ever release it.
                let _ = self.canvas.release_pointer_capture(pointer_id);
            }
            // #581 review round 6: Escape must also close a focused,
            // open `"select"` without committing its highlight —
            // mirrors `WgpuApp::apply_escape_press`'s own
            // `close_focused_open_select` call (native's doc explains
            // why this is deliberately this method's job, not
            // `apply_focused_custom_control_key`'s: that function only
            // ever recognizes Space/Enter/Arrow for `"select"`, and
            // never ran for Escape anyway, since this whole `if key ==
            // Key::Escape` branch returns before reaching it). Doesn't
            // touch `self.focused_node` — the trigger stays the
            // keyboard-focus ring's target, same as native leaves it.
            let select_closed =
                close_focused_open_select(self.core.tree_mut(), self.interaction.focused_node);
            // #581 review round 11 (ported from the identical native
            // `WgpuApp::apply_escape_press` fix — see that method's own
            // doc for the full rationale): "Closing a keyboard-opened
            // Select can leave its focused trigger entirely offscreen."
            // Escape leaves focus on the very same, now-closed select —
            // nothing ever scrolled *it* back into view the way
            // `apply_tab_press` already scrolls a *new* Tab-away target.
            // Rebuilds first (closing shrinks the measured height, same
            // stale-geometry lesson round 8's `apply_tab_press` fix
            // already applied) before scrolling the trigger itself into
            // view — the final `rebuild_and_render` below (shared with
            // the `blurred`/`drag_cancelled`/`was_armed` cases) then
            // paints the corrected offset.
            if select_closed {
                self.rebuild_and_render();
                if let Some(focused) = self.interaction.focused_node {
                    self.reveal.request(focused);
                    self.scroll_into_view(focused);
                }
            }
            if !select_closed
                && self.popovers.top().is_none()
                && core_overlay_may_handle_escape(self.core.tree())
                && self.escape_overlay(event)
            {
                event.prevent_default();
                return None;
            }
            let blurred =
                blur_focused_text_field(self.core.tree_mut(), &mut self.interaction.focused_node);
            if blurred {
                // #457: no fade to animate into idle chrome on an Escape blur.
                self.focus_ring_fade_anchor_ms = None;
                self.disarm_focus_ring_fade_frame();
            }
            // #672 round 3 review: closes every open `AlertDialog` and
            // refocuses its trigger — same modal Escape every other
            // backend already gives this component.
            let alert_dialog_closed = close_all_open_alert_dialogs(
                self.core.tree_mut(),
                &mut self.interaction.focused_node,
            );
            let chart_closed = self.interaction.focused_node.is_some_and(|id| {
                mikui_core::components::chart::dismiss_tooltip(self.core.tree_mut(), id, true)
            });
            let popover_closed = if let Some(trigger) = self.popovers.close() {
                self.set_focused_node(Some(trigger));
                true
            } else {
                false
            };
            let tooltip_closed = self.automatic_tooltip_trigger().is_some_and(|id| {
                self.dismissed_tooltip = Some(id);
                true
            });
            if blurred
                || select_closed
                || drag_cancelled
                || was_armed
                || key_press_cancelled
                || alert_dialog_closed
                || popover_closed
                || tooltip_closed
                || chart_closed
            {
                event.prevent_default();
                self.rebuild_and_render();
            }
            return None;
        }

        if key == Key::Enter
            && !event.ctrl_key()
            && !event.meta_key()
            && !event.alt_key()
            && !event.is_composing()
        {
            let tree = self.core.tree();
            if let Some(submitter) = tree
                .focused_text_field()
                .and_then(|id| mikui_core::headless::form::implicit(tree, id))
                .filter(|&id| self.overlay_node_allowed(id))
            {
                event.prevent_default();
                if !event.repeat() {
                    if let Some(NodeKind::Button(props)) =
                        tree.get(submitter).map(|node| &node.kind)
                    {
                        if let Some(action) = props.on_press {
                            self.fire_action_id(action);
                        }
                    }
                    self.element_command(submitter);
                    self.rebuild_and_render();
                }
                return None;
            }
        }

        if key == Key::Tab {
            return self.reveal.tab();
        }

        // Review (#672 round 4): the focused node's own key-repeat
        // verdict was never this handler's to re-decide — an OS repeat
        // for a still-held Enter/Space would otherwise open/close the
        // same dialog over and over for one physical press, the same
        // `event.repeat()` guard the #385 dialog-routing branch above
        // already applies for the same reason.
        if key.is_activation() && !event.repeat() && self.activate_focused_alert_dialog_node() {
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }

        // #582 round 4: Enter/Space on a focused disclosure trigger
        // (`Collapsible`/`AccordionItem`, now Tab-reachable via
        // `focus_order`'s own fix) toggles it — same repeat-guard
        // reasoning as the `AlertDialog` branch just above.
        if key.is_activation() && !event.repeat() {
            if let Some(focused) = self.interaction.focused_node {
                let disabled_accordion = matches!(
                    self.core.tree().get(focused).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, props }) if type_name == "disclosure_trigger"
                        && props["accordion"] == true && props["disabled"] == true
                );
                if disabled_accordion || self.toggle_disclosure_if_trigger(focused) {
                    event.prevent_default();
                    self.rebuild_and_render();
                    return None;
                }
            }
        }

        let ctrl_or_cmd = event.ctrl_key() || event.meta_key();
        if !event.alt_key()
            && !event.is_composing()
            && self.on_command_key(&key, ctrl_or_cmd, event.shift_key(), event.repeat())
        {
            event.prevent_default();
            return None;
        }

        let button_key = button_activation_key(event)
            .filter(|_| !ctrl_or_cmd && !event.alt_key() && !event.is_composing());
        if let Some((code, id)) = button_key.zip(self.focused_activation_target()) {
            event.prevent_default();
            if !event.repeat() && self.key_pressed_button.is_none() {
                if let Some(press) = mikui_graphics::pointer::KeyboardActivation::new(
                    self.core.tree(),
                    id,
                    self.logical_size.0,
                    &event.key(),
                ) {
                    self.key_pressed_button = Some((id, code, press));
                }
                self.rebuild_and_render();
            }
            return None;
        }

        if !ctrl_or_cmd
            && !event.alt_key()
            && !event.is_composing()
            && self.apply_menu_list_key(&key)
        {
            event.prevent_default();
            self.rebuild_and_render();
            return None;
        }

        if ctrl_or_cmd && self.core.tree().focused_text_field().is_some() {
            match key {
                Key::Char('c') | Key::Char('C') => {
                    event.prevent_default();
                    let platform_host = Rc::clone(&self.platform_host);
                    apply_copy_shortcut(self.core.tree(), |text| {
                        let _ = platform_host.copy_to_clipboard(text);
                    });
                    return None;
                }
                Key::Char('x') | Key::Char('X') => {
                    event.prevent_default();
                    // Before the clipboard is touched.
                    if focused_editor_is_read_only(self.core.tree()) {
                        return None;
                    }
                    // Nothing for a password or without a selection.
                    copy_focused_text_field_selection(self.core.tree())?;
                    // #447 review regression: the snapshot here is what
                    // `delete_focused_text_field_selection_if_unchanged`
                    // re-checks once the deferred write resolves — see
                    // `spawn_clipboard_cut`'s own doc.
                    let snapshot = focused_text_field_snapshot(self.core.tree())?;
                    let text = cut_text(self.core.tree(), &snapshot)?;
                    return Some(PendingKeyOp::Cut { snapshot, text });
                }
                Key::Char('v') | Key::Char('V') => {
                    event.prevent_default();
                    if focused_editor_is_read_only(self.core.tree()) {
                        return None;
                    }
                    // #447 review regression: the snapshot here is what
                    // `paste_into_focused_text_field_if_unchanged`
                    // re-checks once the deferred read resolves — see
                    // `spawn_clipboard_paste`'s own doc.
                    let snapshot = focused_text_field_snapshot(self.core.tree())?;
                    return Some(PendingKeyOp::Paste { snapshot });
                }
                _ => {}
            }
        }

        // #581 review round 4: `apply_focused_textarea_key` is tried
        // alongside `apply_focused_text_field_key` — each declines
        // (returns `false`) for the other's own node kind (a `"textarea"`
        // `Custom` node is never a `NodeKind::TextField` and vice versa),
        // so exactly one of the two can ever apply for a given focused
        // node, mirroring native `WgpuApp::window_event`'s own
        // `apply_focused_text_field_key || apply_focused_textarea_key`
        // dispatch order.
        let text_field_handled = apply_focused_text_field_key(
            self.core.tree_mut(),
            &key,
            event.shift_key(),
            event.ctrl_key(),
            event.meta_key(),
        ) || apply_focused_textarea_key(
            self.core.tree_mut(),
            &key,
            event.shift_key(),
            event.ctrl_key(),
            event.meta_key(),
        );
        if text_field_handled {
            self.sync_date_picker_for_focused_input();
            fire_action_reports(self.core.tree_mut());
            event.prevent_default();
            // #425/#458 review: restart the blink phase on every applied
            // edit, mirroring native `WgpuApp::apply_focused_text_field_key`'s
            // own identical reset exactly — the caret must be visible right
            // at the insertion point instead of silently invisible for up
            // to half a blink period purely because of when the key
            // happened to land, and continuous typing must stay visible
            // throughout rather than keep blinking on an unrelated cadence.
            // `apply_focused_text_field_key` (the free function just above)
            // only has `&mut AppTree`, not `&mut CanvasApp`, so this can't
            // live there the way native's does — it has to happen here,
            // its sole caller.
            self.restart_caret_blink();
            self.rebuild_and_render();
            if let Some(id) = self.core.tree().focused_text_field() {
                self.caret_moved(id);
            }
            return None;
        }

        // #581 review round 5: tried before the `ScrollArea` key handling
        // below, same precedence the text-field path above already has
        // — an arrow/Home/End key aimed at a Tab-focused `checkbox`/
        // `radio_group`/`select` must reach it, not an enclosing/
        // hovered `ScrollArea` instead.
        if let Some(focused) = self.interaction.focused_node {
            if !event.shift_key() && !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                if let Some((_, target)) = mikui_core::components::calendar::navigate(
                    self.core.tree_mut(),
                    focused,
                    &event.key(),
                ) {
                    event.prevent_default();
                    self.set_focused_node(Some(target));
                    self.rebuild_and_render();
                    if self.scroll_into_view(target) {
                        self.rebuild_and_render();
                    }
                    return None;
                }
            }
            if mikui_core::components::chart::select_key(
                self.core.tree_mut(),
                focused,
                &event.key(),
            ) {
                event.prevent_default();
                self.rebuild_and_render();
                return None;
            }
            let select_shortcut = (event.ctrl_key()
                || event.meta_key()
                || event.alt_key()
                || event.is_composing())
                && matches!(key, Key::Char(_) | Key::Space | Key::Home | Key::End)
                && mikui_core::components::select::supports_typeahead(self.core.tree(), focused);
            if !select_shortcut
                && apply_focused_custom_control_key(
                    self.core.tree_mut(),
                    focused,
                    &key,
                    event.repeat(),
                )
            {
                event.prevent_default();
                // The arrows move inside a radio group, and a Select can
                // close: the focus stays.
                if matches!(
                    self.core.tree().get(focused).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. })
                        if matches!(type_name.as_str(), "radio_group" | "select")
                ) {
                    self.reveal.request(focused);
                }
                // #581 review round 9: an ArrowDown/ArrowUp that just
                // opened the select or moved its highlight can leave the
                // highlighted row outside an enclosing `ScrollArea`'s own
                // viewport even though the rest of the open list is
                // visible — see `CanvasApp::scroll_select_highlight_into_view`'s
                // own doc.
                //
                // #581 review round 10 (ported from the identical native
                // `WgpuApp::apply_custom_control_key_down` fix — see that
                // method's own doc for the full rationale): two gaps in
                // round 9's own fix here. First, the condition used to
                // only ever fire for `Key::Down`/`Key::Up`, so Enter/
                // Space *opening* the list (seeding the highlight at
                // `selected`, which may already be the last option)
                // never scrolled at all. Second, regardless of which key
                // opened or moved the highlight,
                // `scroll_select_highlight_into_view` reads `self.layouts`
                // and `self.scroll_content_lens`, both only ever
                // refreshed by `rebuild_and_render` — which this branch
                // always called *after*, never before, so both still
                // reflected the list's last-rebuilt (possibly still
                // closed, possibly one key behind) shape. Fixed the same
                // way `apply_tab_press`'s own round 8 fix handles an
                // analogous stale-geometry risk above: rebuild before
                // computing where to scroll. Broadened from the `Down`/
                // `Up`-only gate to every recognized `"select"` key —
                // `scroll_select_highlight_into_view` is already a no-op
                // once the select ends up closed (`confirm`), so there is
                // nothing to guard beyond "this was a select key at all".
                if matches!(
                    self.core.tree().get(focused).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. }) if type_name == "select"
                ) {
                    self.rebuild_and_render();
                    // #581 review round 11 (ported from the identical
                    // native `WgpuApp::apply_custom_control_key_down`
                    // fix — see that method's own doc for the full
                    // rationale): Enter/Space on an *open* select
                    // confirms the highlight and closes the list
                    // without moving focus away — the same "trigger can
                    // have scrolled off-screen while the list was open,
                    // and nothing ever scrolls it back" gap the Escape
                    // fix above closes. `scroll_select_highlight_into_
                    // view` is a no-op once closed, so this branches on
                    // the post-rebuild open state: still open (either
                    // Arrow key, or Enter/Space opening it) keeps round
                    // 10's own highlight-row scroll; closed (confirm)
                    // scrolls the now-collapsed trigger itself instead.
                    if matches!(
                        self.core.tree().get(focused).map(|node| &node.kind),
                        Some(NodeKind::Custom { type_name, props })
                            if type_name == "select"
                                && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
                    ) {
                        self.scroll_select_highlight_into_view(focused);
                    } else {
                        self.scroll_into_view(focused);
                    }
                }
                self.rebuild_and_render();
                return None;
            }
        }

        // #335, ported to web by #495 review: Arrow/Page Up/Down/Home/End
        // page whichever `ScrollArea` `CanvasApp::scroll_area_for_key`
        // resolves, once the focused-`TextField` path above has already
        // declined this key — Home/End stay the field's own caret-move
        // keys while one is focused, same precedence native `WgpuApp`'s
        // own `WindowEvent::KeyboardInput` handling applies (see that
        // call site's own "#335: only try scroll-area keys once the
        // focused `TextField` path (if any) has already declined this
        // key" comment). Without this, a `ScrollArea` that #390/#495 made
        // a real Tab stop would paint a focus ring but do nothing under
        // arrow/Page keys — a `<div tabindex="0">` with no keyboard
        // behavior behind it, and the event would otherwise fall through
        // unconsumed to the browser's own native page-scroll default.
        let plain = !(event.shift_key() || event.ctrl_key() || event.meta_key() || event.alt_key());
        if self.apply_key_to_scroll_area(&key, plain) {
            event.prevent_default();
            self.rebuild_and_render();
        } else if self.overlay_modal_open()
            && matches!(
                key,
                Key::Space
                    | Key::Up
                    | Key::Down
                    | Key::Left
                    | Key::Right
                    | Key::PageUp
                    | Key::PageDown
                    | Key::Home
                    | Key::End
            )
        {
            event.prevent_default();
        }
        None
    }

    /// MenuList owns Up/Down before its ancestor ScrollArea. Held navigation
    /// repeats, but cancels a release gesture even when it wraps to the same
    /// slot. Eligibility and navigation are shared with the native backend.
    fn apply_menu_list_key(&mut self, key: &Key) -> bool {
        use mikui_core::input::NavigationIntent;
        let intent = match key {
            Key::Down => NavigationIntent::Next,
            Key::Up => NavigationIntent::Previous,
            _ => return false,
        };
        let Some(focused) = self.interaction.focused_node else {
            return false;
        };
        if !matches!(self.core.tree().get(focused).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "menu_list")
        {
            return false;
        }
        if self.focused_activation_target() != Some(focused) {
            // A modal can open while background focus still names this menu.
            // Its arrows must not fall through to the background ScrollArea.
            return !mikui_core::components::alert_dialog::open_trigger_ids(self.core.tree())
                .is_empty();
        }
        self.key_pressed_button = None;
        let consumed =
            mikui_core::components::menu_list::navigate(self.core.tree_mut(), focused, intent)
                .is_consumed();
        if consumed {
            // Props can grow between frames: refresh geometry and scroll
            // limits before bringing the effective enabled row into view.
            self.rebuild_and_render();
            self.reveal.request(focused);
            if self.scroll_into_view(focused) {
                self.rebuild_and_render();
            }
        }
        consumed
    }

    fn on_command_key(&mut self, key: &Key, command: bool, shift: bool, repeat: bool) -> bool {
        use mikui_core::components::command::{self, CommandKey};
        let Some(id) = self.interaction.focused_node else {
            return false;
        };
        if !matches!(
            self.core.tree().get(id).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, props }) if type_name == "command_query" && props["disabled"] != true
        ) {
            return false;
        }
        let edit = match key {
            Key::Enter if !command => {
                if !repeat {
                    if let Some(Some(action)) = command::confirm_highlighted(self.core.tree(), id) {
                        self.fire_action_id(action);
                    }
                }
                return true;
            }
            Key::Char('a' | 'A') if command => CommandKey::SelectAll,
            _ if command => return false,
            Key::Char(ch) => CommandKey::Insert(*ch),
            Key::Space => CommandKey::Insert(' '),
            Key::Backspace => CommandKey::Backspace,
            Key::Delete => CommandKey::Delete,
            Key::Left => CommandKey::MoveLeft(shift),
            Key::Right => CommandKey::MoveRight(shift),
            Key::Home => CommandKey::MoveHome(shift),
            Key::End => CommandKey::MoveEnd(shift),
            Key::Up => CommandKey::Up,
            Key::Down => CommandKey::Down,
            _ => return false,
        };
        if command::apply_query_key(self.core.tree_mut(), id, edit) == Some(true) {
            self.rebuild_and_render();
            if let Some(highlighted) = command::highlighted_button_id(self.core.tree(), id) {
                self.reveal.request(highlighted);
                if self.scroll_into_view(highlighted) {
                    self.rebuild_and_render();
                }
            }
        }
        true
    }

    fn focused_activation_target(&self) -> Option<NodeId> {
        let id = self.interaction.focused_node?;
        if !self.overlay_node_allowed(id) || links::control_link(self.core.tree(), id).is_some() {
            return None;
        }
        mikui_graphics::pointer::KeyboardActivation::is_actionable(
            self.core.tree(),
            id,
            self.logical_size.0,
        )
        .then_some(id)
    }

    fn reconcile_keyboard_activation(&mut self) {
        if self.confirm_dialog.is_open()
            || self
                .key_pressed_button
                .as_ref()
                .is_some_and(|(id, _, press)| {
                    !self.overlay_node_allowed(*id)
                        || !press.is_valid(
                            self.core.tree(),
                            *id,
                            self.interaction.focused_node,
                            self.logical_size.0,
                        )
                })
        {
            self.key_pressed_button = None;
        }
    }

    /// Close out modal key ownership and activate a shared release target on
    /// the matching Enter/Space release if the button still has focus.
    fn on_key_up(&mut self, event: &web_sys::KeyboardEvent) {
        if belongs_to_input_method(event) {
            return;
        }
        let activation_key = button_activation_key(event);
        let overlay_consumed = activation_key
            .as_deref()
            .is_some_and(|key| self.overlay.release_activation(key));

        // Review round 13, #385: only redraws when the release actually
        // changed something visible — `is_open()` toggling is the only
        // way one could (`route_modifiers_changed` just latches
        // `shift_held`, a field `render()` never reads; neither of
        // `route_keyboard`'s own two reachable release branches —
        // `swallowed_keys.remove`'s own bookkeeping, or `InputRouter`'s
        // release-side `outcome` — ever returns a `click`, since every
        // `click`-producing branch in that function requires `pressed`).
        // Every mounted `CanvasApp` runs this on every `keyup` the
        // canvas receives, including releasing a modifier key mid-type
        // — unconditionally rebuilding and submitting a GPU frame here
        // cost ordinary typing an extra full render per keystroke
        // release, same waste class as review round 12's own scroll
        // listener.
        let was_open = self.confirm_dialog.is_open();
        self.confirm_dialog
            .route_modifiers_changed(event.shift_key());
        let dialog_outcome = self
            .confirm_dialog
            .route_keyboard(&event.code(), false, false);
        let modal_consumed = dialog_outcome.routed.is_consumed();
        if modal_consumed {
            event.prevent_default();
        }
        if self.confirm_dialog.is_open() != was_open {
            self.rebuild_and_render();
        }
        if was_open || modal_consumed {
            self.key_pressed_button = None;
            return;
        }
        if event.key() == "Escape" && self.overlay.release_escape() {
            event.prevent_default();
            return;
        }
        if overlay_consumed {
            event.prevent_default();
            return;
        }
        let Some((_, armed_key, _)) = self.key_pressed_button.as_ref() else {
            return;
        };
        if activation_key.as_ref() != Some(armed_key) {
            return;
        }
        let Some((id, _, press)) = self.key_pressed_button.take() else {
            return;
        };
        event.prevent_default();
        if !self.overlay_node_allowed(id) {
            self.rebuild_and_render();
            return;
        }
        // The release opens the panels that move the focus.
        self.reveal.keyboard();
        let activated = press.release(
            self.core.tree_mut(),
            id,
            self.interaction.focused_node,
            self.logical_size.0,
            &event.key(),
        );
        if let Some(Some(action)) = activated {
            self.fire_action_id(action);
            self.open_browser_dialog(id);
            self.open_browser_date_picker(id);
            self.element_command(id);
            self.dispatch_view_control(id, None);
            self.dropdowns.toggle(id);
            self.toggle_popover(id);
            let generic_dialog =
                mikui_core::components::alert_dialog::trigger_for(self.core.tree(), id)
                    .is_some_and(|trigger| {
                        mikui_core::components::dialog::is_dialog(self.core.tree(), trigger)
                    });
            if generic_dialog {
                self.close_alert_dialog_if_button_is_its_own(id);
            }
        }
        if activated.is_some() {
            self.activate_overlay(id);
        }
        self.rebuild_and_render();
    }

    /// DOM `blur` entry point (#372): the canvas itself losing real DOM
    /// keyboard focus — Tab away, or a click landing on some other real DOM
    /// element outside the canvas — must blur whichever `TextField` is
    /// focused too. Without this, [`Self::handle_text_field_focus_click`]'s
    /// click-elsewhere path and [`Self::on_key_down`]'s `Escape` path are
    /// the *only* ways to clear `focused_text_field`, so the caret/focus
    /// ring would keep rendering after the canvas has already lost keyboard
    /// focus by some other means — and the next `keydown` the canvas
    /// receives (once it regains focus) would silently resume editing a
    /// field the user never re-clicked.
    ///
    /// Also clears [`CanvasApp::focused_node`] (#391), same reasoning: a
    /// Tab-focused `Button`'s ring is purely a keyboard-focus indicator, so
    /// it must not keep painting once the canvas itself no longer holds
    /// real DOM keyboard focus at all — e.g. Tab away from a lone
    /// focusable `Button` (where [`CanvasApp::apply_tab_press`] correctly
    /// declines to claim the keypress, letting the browser's own default
    /// Tab action move DOM focus off the canvas) must not leave that
    /// `Button`'s ring stuck on screen.
    fn on_canvas_blur(&mut self) {
        self.reveal.let_go();
        self.finish_view_drag(true);
        let bar_let_go = self.let_go_of_bar();
        self.finger_pan = None;
        // #385: mirrors `InputRouter::route`'s own `WindowEvent::Focused(false)`
        // arm — cancels any gesture `confirm_dialog` has armed against its
        // own OK/Cancel, same reasoning `route_focus_lost`'s own doc gives
        // (a still-held mouse button's eventual release may never reach
        // this host once focus is gone).
        self.confirm_dialog.route_focus_lost();
        // Review round 6, #385: same reasoning — whichever pointer (if
        // any) owned the gesture this just cancelled no longer does.
        self.confirm_dialog_pointer_id = None;
        self.key_pressed_button = None;
        self.list_cancel();
        if let Some(pointer) = self.overlay.reset() {
            self.clear_overlay_press();
            let _ = self.canvas.release_pointer_capture(pointer);
        }
        let menu_closed = self.dropdowns.close();
        let preview_closed = self.cancel_timed_anchors();
        let anchored_closed = self.close_anchored_overlays_on_blur();
        self.tab_place = None;
        if clear_focus_on_canvas_blur(self.core.tree_mut(), &mut self.interaction.focused_node)
            || menu_closed
            || anchored_closed
            || preview_closed
            || bar_let_go
        {
            // #457: no fade to animate into idle chrome on a canvas blur.
            self.focus_ring_fade_anchor_ms = None;
            self.disarm_focus_ring_fade_frame();
            self.rebuild_and_render();
        }
    }

    /// DOM `focus` entry point (#423 review): the canvas gaining real DOM
    /// keyboard focus. The one case this exists for is a Tab *into* the
    /// canvas from elsewhere on the page — the browser's own default Tab
    /// action moves DOM focus onto the canvas as a consequence of a
    /// `keydown` that fired on whatever element *previously* had focus,
    /// not on the canvas, so [`CanvasApp::on_key_down`]'s own Tab handling
    /// never runs for it. Without this, `focused_node` would stay `None`
    /// through that transition — `examples/shadcn-parity/webgpu.html`
    /// already suppresses the browser's native focus outline
    /// unconditionally (#391), so with no internal ring painted either, a
    /// keyboard user Tabbing onto the canvas would see no focus indicator
    /// at all until their *next* keypress.
    ///
    /// `related_target` is the DOM `FocusEvent`'s own field of that name —
    /// the element that just lost focus, if any — used to tell a forward
    /// Tab-in from a backward Shift+Tab-in (a `FocusEvent` carries no
    /// Shift-key state of its own) via [`tab_in_entry`]'s own doc. As of
    /// #423 review round 6, the two sentinel elements [`mount`] inserts
    /// immediately before/after the canvas (see that function's own doc)
    /// are exactly what makes this reliable even across a same-origin
    /// frame boundary: whichever sentinel the browser's own native
    /// sequential focus navigation lands on first redirects immediately
    /// onto the canvas via its own `.focus()` call, so `related_target`
    /// here is that sentinel — a real, same-document node `node_follows`
    /// can always place relative to the canvas, never `None` for that
    /// reason. `related_target` can still be `None` for a cause unrelated
    /// to Tab navigation entirely (this module's own "Known gaps" doc
    /// covers the remaining case); [`tab_in_entry`] defaults forward there,
    /// same as before.
    ///
    /// Does nothing when [`CanvasApp::pointer_press_active`] is set (that
    /// field's own doc covers why: the browser's native mousedown-driven
    /// focus-shift fires this same event mid-click, before
    /// [`CanvasApp::on_pointer_up`] has even hit-tested what was actually
    /// clicked) or when `focused_node` is already `Some` (nothing to
    /// initialize). The other reentrant trigger —
    /// [`CanvasApp::handle_text_field_focus_click`]'s own explicit
    /// `canvas.focus()` call, from inside an already-mutably-borrowed
    /// `CanvasApp` — never reaches this method body at all: see
    /// [`wire_listeners`]'s `focus` listener, which declines the call
    /// itself via `try_borrow`.
    fn on_canvas_focus(&mut self, entry: NodeId) {
        self.set_focused_node(Some(entry));
        self.reveal.request(entry);
        // #416 review follow-up: `entry` may sit scrolled out of its
        // ancestor `ScrollArea`'s own viewport — bring it on screen the
        // same way [`CanvasApp::apply_tab_press`]'s own within-canvas Tab
        // path already does for every subsequent Tab press. Without this,
        // Tab-ing *into* the canvas when the very first (or, for a
        // backward Shift+Tab-in, the last) focusable control is off-screen
        // left it focused but invisible — with only one control, the next
        // Tab then just exits the canvas having never revealed it at all.
        self.scroll_into_view(entry);
        let focus_changed = sync_text_field_focus_for_tab(self.core.tree_mut(), entry);
        self.restart_caret_blink_if_newly_focused(focus_changed);
        self.sync_focus_ring_fade_anchor(focus_changed);
        self.focus_view_member(entry);
        self.rebuild_and_render();
    }

    /// `pointer_id` gates the `confirm_dialog` half below (review round
    /// 7, #385) — see that call site's own comment. The rest of this
    /// method (`self.pointer`, `pointer_press_active`) stays
    /// pointer-agnostic, same as it was before this review round; this
    /// is pre-existing canvas-path behavior outside the dialog's own
    /// scope, not something this round touches.
    fn on_pointer_leave(&mut self, pointer_id: i32) {
        // Without the capture a bar stays held: the next move tells.
        if self.held_bar.is_some() {
            return;
        }
        if self.view_drag.is_some() {
            if self.drag_pointer_id == Some(pointer_id)
                && !self.canvas.has_pointer_capture(pointer_id)
            {
                self.finish_view_drag(true);
                self.rebuild_and_render();
            }
            return;
        }
        // #385: mirrors `InputRouter::route`'s own `WindowEvent::CursorLeft`
        // arm on `self.pointer` just below — stops a dialog-armed click
        // from firing on a stray re-entry/release, without disturbing
        // `gesture_owned` (the physical button may still be held; see
        // `InputRouter::route_cursor_left`'s own doc).
        //
        // Review round 7, #385: per the Pointer Events spec, a
        // `pointerleave` fires after a non-hovering pointer's own
        // release too — with two simultaneous touches, A held on OK and
        // B pressing/releasing elsewhere, B's own `pointerleave` must
        // not clear A's still-armed OK just because *some* pointer left
        // the canvas. `pointer_may_drive_the_drag` (not
        // `pointer_owns_the_drag`) is the right gate here, not just
        // `on_pointer_down`/`on_pointer_up`'s exact-match one — an
        // ordinary mouse leave with no dialog gesture in flight at all
        // (`confirm_dialog_pointer_id` is `None`) must still clear
        // `confirm_dialog`'s own hover/cursor-absent state normally.
        if pointer_may_drive_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            self.confirm_dialog.route_cursor_left();
        }
        if self.overlay.owns(pointer_id) || !self.overlay.accepts_press(pointer_id) {
            return;
        }
        self.pointer_press_active = false;
        // #446 follow-up (codex review): deliberately does NOT clear
        // `text_field_drag` — a real text-selection drag (as in a
        // browser `<input>`) survives moving briefly outside the canvas
        // while the button is still held. Dropping it here meant moving
        // back in and releasing over the dragged field failed to extend
        // or complete the selection, and could blur the field via the
        // ordinary click-miss path instead (`on_pointer_up`'s own
        // `click` can't fire once `on_cursor_left` just cleared the
        // armed slot below, but `text_field_release_focus_target`'s
        // `drag_node` still takes priority over that `None` miss). No
        // `pointermove` arrives while the cursor is actually outside the
        // canvas, so the selection simply stops growing until the
        // cursor returns — never drops the gesture outright. This
        // leave itself is also why `on_pointer_down` captures the
        // pointer (`drag_pointer_id`) in the first place — without it,
        // a release past the canvas's bounds would fire no `pointerup`
        // on this element at all (pointer events fire on whatever
        // element is actually under the cursor), leaving the drag state
        // preserved here with no event left to ever complete it.
        self.pointer.on_cursor_left();
        if !self.list_holds(pointer_id) {
            self.list_moved(Point::new(-1., -1.));
        }
        self.overlay.clear_hovered_control();
        self.rebuild_and_render();
    }

    /// Ends an in-progress text-field drag (or #574 word-/select-all-
    /// click gesture) with no release position to hit-test against —
    /// settles its focus consequence exactly like [`CanvasApp::
    /// on_pointer_up`] does when one was in progress: completes it in
    /// place (keeps the field focused) rather than blurring it. Shared by
    /// [`CanvasApp::on_lost_pointer_capture`] and `on_pointer_move`'s
    /// `buttons() == 0` guard (#446 follow-up, codex review) — both
    /// detect the same underlying "this drag isn't really happening
    /// anymore" condition through different signals. Callers are
    /// responsible for the ownership check ([`pointer_owns_the_drag`])
    /// first; this unconditionally clears whatever drag/gesture is set.
    fn settle_interrupted_drag(&mut self) {
        self.pointer_press_active = false;
        self.drag_pointer_id = None;
        // #580/#598: no focus consequence to settle for a `Slider` drag
        // (unlike `text_field_drag` below) — just drop it.
        self.slider_drag = None;
        let drag_node = self
            .interaction
            .text_field_drag
            .take()
            .map(|(node, _)| node);
        // #574: a word-/select-all-click never sets `text_field_drag` —
        // without also taking this, an interrupted double-/triple-click
        // (e.g. the capture it set in `on_pointer_down` lost to a
        // browser-initiated `pointercancel`) would fall through to the
        // `None` miss case below and blur the field, dropping the
        // selection it had just made — the same regression #571's native
        // follow-up fixed for the ordinary release path.
        let gesture_node = self.interaction.text_field_click_gesture.take();
        let focus_target = text_field_release_focus_target(gesture_node.or(drag_node), None);
        self.handle_text_field_focus_click(focus_target);
        self.set_focused_node(clicked_keyboard_focus(self.core.tree(), focus_target));
        self.rebuild_and_render();
    }

    /// `lostpointercapture` entry point (#446 follow-up, codex review).
    /// Per the Pointer Events spec, this fires after **every** capture
    /// release — both the ordinary kind [`CanvasApp::on_pointer_up`]/
    /// [`CanvasApp::on_key_down`]'s Escape branch already perform
    /// themselves, *and* a browser-initiated `pointercancel` (a
    /// right-click/context-menu mid-drag, a gesture-recognition takeover,
    /// an OS-level interruption — the spec's "suppressing a pointer event
    /// stream"), which silently releases capture with **no** `pointerup`
    /// at all. One listener on this single event covers both: in the
    /// ordinary case `drag_pointer_id` is already `None` by the time this
    /// runs (cleared by whichever of those two paths released capture
    /// itself), so this is a no-op; it only does real work for a genuine,
    /// otherwise-unobserved cancellation — the "stuck drag" failure the
    /// pointer-capture fix just solved for the outside-release case,
    /// recurring through a different trigger.
    ///
    /// `pointer_id` gates this to the pointer that actually owns the drag
    /// (same multi-pointer isolation as `on_pointer_up`) — a second
    /// pointer losing capture must not disturb a drag some other pointer
    /// owns.
    ///
    /// Review round 10, #385: this also clears `confirm_dialog_pointer_
    /// id` now, for the pointer that actually owns it — round 9's own
    /// doc here claimed `on_pointer_up`'s explicit release or
    /// `on_pointer_cancel` always already clear it before this runs,
    /// but that assumed every release actually *reaches*
    /// `on_pointer_up` at all. A chorded-button release doesn't: press
    /// left on OK (arms it, captures the pointer), press middle while
    /// still holding left, release left then middle — per the Pointer
    /// Events spec the final `pointerup` (the one that actually ends
    /// the pointer and releases capture) belongs to the *middle*
    /// button, and `wire_listeners`' own `pointerup` listener filters
    /// out anything but the primary button before ever calling
    /// `on_pointer_up` at all. `lostpointercapture` is the one event
    /// that still fires unconditionally once capture is genuinely lost,
    /// regardless of which button's release triggered it — the
    /// authoritative backstop for exactly this gap, same role
    /// `on_pointer_cancel` already plays for cancellation.
    fn on_lost_pointer_capture(&mut self, pointer_id: i32) {
        if self.end_bar_of(pointer_id) {
            return;
        }
        self.end_pan(pointer_id);
        if self.drag_pointer_id == Some(pointer_id) && self.finish_view_drag(true) {
            self.rebuild_and_render();
            return;
        }
        if self.overlay.cancel(pointer_id) {
            self.clear_overlay_press();
            self.rebuild_and_render();
        }
        if self.dropdowns.cancel_press(pointer_id) {
            self.rebuild_and_render();
        }
        if self.list_holds(pointer_id) {
            self.list_cancel();
        }
        if pointer_owns_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            self.confirm_dialog.route_focus_lost();
            self.confirm_dialog_pointer_id = None;
            self.rebuild_and_render();
        }
        if !pointer_owns_the_drag(self.drag_pointer_id, pointer_id) {
            return;
        }
        self.settle_interrupted_drag();
    }

    fn release_disabled_thumb(&mut self) {
        if std::mem::take(&mut self.disabled_press) {
            self.registry.set_held_thumb(None);
            self.rebuild_and_render();
        }
    }

    /// `pointercancel` entry point (review round 7, #385). Fires
    /// regardless of whether the cancelled pointer ever held capture, so
    /// it fires reliably even for the ordinary (non-captured)
    /// case this handler was originally written for (review round 7);
    /// since review round 9 it also fires *before*
    /// [`CanvasApp::on_lost_pointer_capture`]'s own implicit capture
    /// loss for the exact same event, making this the authoritative
    /// handler either way. Signals that `confirm_dialog`'s own owning
    /// pointer (a right-click/context-menu mid-press, a
    /// gesture-recognition takeover, an OS-level interruption) is gone
    /// for good with no `pointerup` ever coming. Without this, a
    /// cancelled touch left `confirm_dialog_pointer_id` permanently set
    /// to a pointer that will never release, rejecting every subsequent
    /// touch's own press against the dialog forever (review round 7's
    /// own repro).
    ///
    /// `pointer_id` gates this to the pointer that actually owns
    /// `confirm_dialog`'s in-flight gesture (exact match, same as
    /// `on_pointer_down`/`on_pointer_up`) — a second pointer's own
    /// cancellation must not disturb a gesture some other pointer owns.
    fn on_pointer_cancel(&mut self, pointer_id: i32) {
        self.member_press
            .take_if(|press| press.pointer == pointer_id);
        self.release_disabled_thumb();
        if self.end_bar_of(pointer_id) {
            return;
        }
        // The browser took the finger, or the system did: its press is over.
        if self.finger_pan.is_some() {
            self.end_pan(pointer_id);
            if self.armed_pointer_id == Some(pointer_id) {
                self.clear_overlay_press();
                self.rebuild_and_render();
            }
        }
        if self.drag_pointer_id == Some(pointer_id) && self.finish_view_drag(true) {
            self.rebuild_and_render();
            return;
        }
        if self.context_touch_pointer == Some(pointer_id) {
            self.context_touch_pointer = None;
            return;
        }
        if self.overlay.cancel(pointer_id) {
            self.clear_overlay_press();
            self.rebuild_and_render();
        }
        self.comboboxes.cancel(pointer_id);
        if self.list_holds(pointer_id) {
            self.list_cancel();
        }
        if self.swipe_start.is_some_and(|(_, _, id)| id == pointer_id) {
            self.swipe_start = None;
        }
        if self.dropdowns.cancel_press(pointer_id) {
            self.rebuild_and_render();
        }
        if !pointer_owns_the_drag(self.confirm_dialog_pointer_id, pointer_id) {
            return;
        }
        self.confirm_dialog.route_focus_lost();
        self.confirm_dialog_pointer_id = None;
        self.rebuild_and_render();
    }

    /// Ends the bar drag of `pointer`, if it holds one.
    fn end_bar_of(&mut self, pointer: i32) -> bool {
        if self.held_bar.as_ref().map(|held| held.pointer) != Some(pointer) {
            return false;
        }
        self.let_go_of_bar();
        self.rebuild_and_render();
        true
    }

    fn clear_overlay_press(&mut self) {
        self.pointer_press_active = false;
        self.pointer.cancel();
    }

    /// `delta_mode` is `WheelEvent.deltaMode` (`DOM_DELTA_PIXEL` = 0,
    /// `DOM_DELTA_LINE` = 1, `DOM_DELTA_PAGE` = 2) — some mice/trackpads and
    /// browsers report line- or page-granularity deltas, not pixels;
    /// treating every mode's raw value as pixels under-scrolls a
    /// line/page-mode notch to a few pixels. Mirrors how the native
    /// `WgpuApp`'s `WindowEvent::MouseWheel` handling tells winit's
    /// `MouseScrollDelta::LineDelta` from `PixelDelta` before building a
    /// `WheelDelta`, generalized to DOM's third (page) mode.
    ///
    /// Returns whether to call `WheelEvent::prevent_default`: an offset
    /// changed, or an overlay has the wheel. Otherwise the page scrolls, the
    /// canvas's only scroll of its own (#374).
    fn on_wheel(
        &mut self,
        cursor_x: f64,
        cursor_y: f64,
        delta_x: f64,
        delta_y: f64,
        delta_mode: u32,
        shift: bool,
    ) -> bool {
        // #385 review round 5: a dialog has no scroll concept of its own
        // to feed this through (unlike pointer/keyboard, which always
        // route through `confirm_dialog` first) — nothing stops this from
        // reaching whatever `ScrollArea` the dialog is covering, or
        // falling through to the browser's own native page scroll,
        // unless it's gated here explicitly. `true` (rather than `false`)
        // keeps the wheel event fully inert while open: the caller only
        // calls `WheelEvent::prevent_default` when this returns `true`,
        // and letting it fall through to a native page scroll would be
        // just as much a modal leak as moving a covered `ScrollArea`.
        if self.confirm_dialog.is_open() {
            return true;
        }
        self.pointer.update_cursor_raw(cursor_x, cursor_y);
        let Some(cursor) = self.pointer.cursor_logical(self.device_pixel_ratio) else {
            return false;
        };
        let modal = self.generic_dialog_bounds();
        if !self.overlay.permits_position(cursor) {
            return true;
        }
        let list = self.open_list().map(|(_, panel)| panel);
        let over_list =
            mikui_graphics::select_host::over_list(self.core.tree(), &self.layouts, cursor);
        // The page stays where it is under an open list.
        if list.is_some() && !over_list {
            return true;
        }
        if !over_list && modal.is_some_and(|(_, panel)| !rect_contains(panel, cursor)) {
            return true;
        }
        if let Some(popup) =
            mikui_graphics::pointer::ChoiceScroll::at(self.core.tree(), &self.hit_tests, cursor)
        {
            popup.wheel(
                self.core.tree_mut(),
                Self::wheel_delta(delta_y, delta_mode, popup.height()),
            );
            self.rebuild_and_render();
            return true;
        }
        if self.comboboxes.wheel(cursor, delta_y as f32) {
            self.rebuild_and_render();
            return true;
        }
        let moved = self.wheel_areas(cursor, (delta_x, delta_y), delta_mode, shift);
        modal.is_some() || list.is_some() || self.overlay_modal_open() || moved
    }

    /// Converts a raw `WheelEvent` delta + its `deltaMode` into a
    /// `WheelDelta` `ScrollState::apply_wheel` understands. `viewport_height`
    /// is the scroll area's own current rect height, needed only for
    /// `DOM_DELTA_PAGE`'s conversion.
    ///
    /// `DOM_DELTA_PAGE`'s standard semantic is `deltaY == 1.0` meaning one
    /// full viewport height — converting straight to a pixel delta here
    /// (rather than rounding to a whole-page count and calling
    /// `ScrollState::scroll_pages`) preserves `deltaY == 0.0` as *no* scroll
    /// and a fractional `deltaY` as a proportionally fractional scroll. An
    /// earlier version of this function instead computed
    /// `(delta_y.abs().round().max(1.0) * delta_y.signum()) as i32` pages:
    /// `f64::signum()` returns `1.0` (never `0.0`) for a `0.0` input, so
    /// that version scrolled a full page on a zero delta, and `.max(1.0)`
    /// rounded every nonzero-but-fractional delta up to a full page too —
    /// see the regression tests below for both cases.
    fn wheel_delta(delta_y: f64, delta_mode: u32, viewport_height: f32) -> WheelDelta {
        const DOM_DELTA_LINE: u32 = 1;
        const DOM_DELTA_PAGE: u32 = 2;
        match delta_mode {
            DOM_DELTA_LINE => WheelDelta::Lines(delta_y as f32),
            DOM_DELTA_PAGE => WheelDelta::Pixels((delta_y * viewport_height as f64) as f32),
            _ => WheelDelta::Pixels(delta_y as f32),
        }
    }

    fn fire_action(&mut self, click: ClickHit, cursor: Point) {
        if links::control_link(self.core.tree(), click.node).is_some() {
            return;
        }
        // #580/#597/#598: mirrors the native `WgpuApp::fire_action`'s own
        // special case (same `WgpuRendererRegistry`, so the same gap
        // applies here) — a dynamically-activated Custom node's
        // `HitTestEntry` always carries `action: None`, since the real
        // action depends on where/how the click landed.
        // `dispatch_custom_click` resolves it through the node's own core
        // write-back helper instead of `click.action` directly; `None`
        // means `click.node` isn't one of those. No explicit
        // `mark_dirty`/redraw bookkeeping needed here (unlike the native
        // version): the caller always calls `rebuild_and_render` after a
        // release regardless of whether an action fired.
        let clicked_a_select = matches!(
            self.core.tree().get(click.node).map(|n| &n.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "select"
        );
        let dispatch_result =
            mikui_graphics::pointer::dispatch_custom_hit(self.core.tree_mut(), click, cursor);
        // #581 review round 11: ported from the identical native
        // `WgpuApp::fire_action` fix (see its own doc) — a pointer
        // click closing an open Select (an option row, or re-clicking
        // its own trigger) leaves `self.focused_node` on it with the
        // same "list scrolled deep, trigger now offscreen" risk every
        // keyboard close path already got fixed for this round.
        if clicked_a_select && self.interaction.focused_node == Some(click.node) {
            self.rebuild_and_render();
            if matches!(
                self.core.tree().get(click.node).map(|n| &n.kind),
                Some(NodeKind::Custom { type_name, props })
                    if type_name == "select"
                        && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
            ) {
                self.scroll_select_highlight_into_view(click.node);
            } else {
                self.scroll_control_into_view(click.node, 0.);
            }
        }
        let action_id = match dispatch_result {
            Some(action_id) => action_id,
            None => click.action,
        };
        let Some(action_id) = action_id else {
            return;
        };
        self.fire_action_id(action_id);
        self.open_browser_dialog(click.node);
        self.open_browser_date_picker(click.node);
    }

    fn fire_action_id(&self, action_id: ActionId) {
        let mut ctx = self.core.tree().actions().fire(action_id);
        let _ = ctx.drain_emitted();
    }

    /// `&mut self` wrapper around [`open_alert_dialog_trigger`] — same
    /// testability split as [`Self::apply_tab_press`]'s own
    /// [`focus_order`] call, since this whole module's test suite can
    /// only exercise plain `AppTree`/`NodeId` state, never a real
    /// `CanvasApp` (no GPU/canvas element to construct one against in
    /// `wasm-pack test --node`, per this module's own test-harness doc
    /// comment).
    fn open_alert_dialog_if_trigger(&mut self, node_id: NodeId) -> bool {
        open_alert_dialog_trigger(
            self.core.tree_mut(),
            &mut self.interaction.focused_node,
            node_id,
        )
    }

    /// `&mut self` wrapper around [`close_alert_dialog_trigger_button`] —
    /// same testability split as [`Self::open_alert_dialog_if_trigger`]
    /// above.
    fn close_alert_dialog_if_button_is_its_own(&mut self, button_id: NodeId) -> bool {
        close_alert_dialog_trigger_button(
            self.core.tree_mut(),
            &mut self.interaction.focused_node,
            button_id,
        )
    }

    /// `&mut self` wrapper around [`activate_alert_dialog_focused_node`]
    /// — same testability split as [`Self::open_alert_dialog_if_trigger`]
    /// above.
    fn activate_focused_alert_dialog_node(&mut self) -> bool {
        activate_alert_dialog_focused_node(self.core.tree_mut(), &mut self.interaction.focused_node)
    }

    /// `&mut self` wrapper around [`toggle_disclosure_trigger`] — same
    /// testability split as [`Self::open_alert_dialog_if_trigger`] above.
    fn toggle_disclosure_if_trigger(&mut self, node_id: NodeId) -> bool {
        toggle_disclosure_trigger(self.core.tree_mut(), node_id)
    }

    /// `&self` wrapper around [`mouse_input_allowed_given_open_alert_
    /// dialog`] — same testability split as [`Self::open_alert_dialog_
    /// if_trigger`] above.
    fn mouse_input_allowed_given_open_alert_dialog(&self, cursor: Point) -> bool {
        mouse_input_allowed_given_open_alert_dialog(self.core.tree(), &self.hit_tests, cursor)
    }

    fn generic_dialog_bounds(&self) -> Option<(NodeId, Rect)> {
        let tree = self.core.tree();
        let trigger = mikui_core::components::alert_dialog::open_trigger_ids(tree)
            .into_iter()
            .next()?;
        let panel = mikui_core::components::dialog::panel(tree, trigger)?;
        let bounds = self
            .layouts
            .iter()
            .find(|layout| layout.node == panel)?
            .rect;
        Some((trigger, bounds))
    }

    fn set_theme(&mut self, theme: WgpuTheme) {
        self.theme = theme;
        // A new theme is shown as it is.
        self.registry.settle_motion();
        self.rebuild_and_render();
        self.place_graphics_message();
    }

    /// `&self`-reading wrapper around [`scroll_area_for_key`] — same
    /// testability split as [`CanvasApp::ancestor_scroll_areas`]. Reads
    /// the pointer's last-known logical position (not updated here —
    /// a keydown event carries no coordinates of its own, same as the
    /// native `WgpuApp::scroll_area_for_key`'s own `self.pointer.
    /// cursor_logical(...)` read) only as the lowest-priority fallback
    /// [`scroll_area_for_key`] itself applies.
    fn scroll_area_for_key(&self) -> Option<(NodeId, Rect)> {
        let cursor = self.pointer.cursor_logical(self.device_pixel_ratio);
        scroll_area_for_key(
            self.core.tree(),
            &self.scroll_areas,
            self.interaction.focused_node,
            cursor,
        )
        .filter(|(id, _)| {
            self.interaction
                .focused_node
                .is_none_or(|focus| self.overlay_scroll_parent(focus, *id))
        })
    }

    /// `&mut self` wrapper around [`apply_key_to_scroll_area`], resolving
    /// the target via [`CanvasApp::scroll_area_for_key`] first — mirrors
    /// `WgpuApp::apply_key_to_scroll_area`'s own identical split (#335,
    /// ported to web by #495 review).
    ///
    /// #513 review round 9: `scroll_area_for_key` hands back the target's
    /// *outer* box (`self.scroll_areas`, used there for its own
    /// `rect_contains` cursor check) — resolved here into its real
    /// border-inset viewport via `self.scroll_viewports` (falling back to
    /// deriving one from the outer box, same resilience pattern
    /// `WgpuApp::apply_key_to_scroll_area` uses) before the free function
    /// clamps the scroll against it. Clamping against the outer box
    /// directly let Page/Home/End/arrow-key scrolling stop short of (or
    /// past) the real max offset the next rebuild would then clamp to
    /// anyway — the same #513 review round 8 bug the native walker fixed,
    /// never ported to this consumer.
    fn apply_key_to_scroll_area(&mut self, key: &Key, plain: bool) -> bool {
        // A modal can focus a choice inside a viewport without its own Tab
        // stop. Chain through its ancestors when an inner area cannot move.
        // Once focus owns a scroll chain, reaching its boundary must not
        // redirect the key into a different viewport under the pointer.
        if self.overlay_modal_open() {
            if let Some(id) = self.interaction.focused_node {
                let chain = self.ancestor_scroll_areas(id);
                if !chain.is_empty() {
                    return chain
                        .into_iter()
                        .any(|(area, rect)| self.scroll_by_key(key, plain, area, rect));
                }
            }
        }
        self.scroll_area_for_key()
            .is_some_and(|(area, rect)| self.scroll_by_key(key, plain, area, rect))
    }

    fn scroll_by_key(
        &mut self,
        key: &Key,
        plain: bool,
        scroll_id: NodeId,
        outer_rect: Rect,
    ) -> bool {
        if matches!(key, Key::Left | Key::Right) {
            return plain && self.apply_arrow_x(scroll_id, *key == Key::Right);
        }
        let viewport_rect = self
            .scroll_viewports
            .get(&scroll_id)
            .copied()
            .unwrap_or_else(|| {
                ScrollAreaViewport::new(
                    outer_rect,
                    self.theme.scroll_area_container().corner_radius,
                    self.theme.tokens.spacing.stroke_width_hairline,
                )
            })
            .rect;
        apply_key_to_scroll_area(
            key,
            scroll_id,
            viewport_rect,
            &self.scroll_content_lens,
            &mut self.interaction.scroll_offsets,
        )
    }
}

/// Whether a `Custom` node is a MenuList or one of the interactive controls —
/// `"checkbox"`/`"radio_group"`/`"select"`/`"textarea"` — with
/// real keyboard operability, the canvas counterpart of the native
/// `mikui_graphics::app::is_keyboard_focusable_custom` (not reusable directly:
/// that function is `#[cfg(not(target_arch = "wasm32"))]`-gated and not
/// `pub`, since `crates/graphics/src/app.rs` is entirely native-only — see
/// this module's own doc for why canvas ports its own, independently
/// written equivalents rather than sharing code with `WgpuApp`). Shared
/// by [`focus_order`]'s own `is_focusable`, [`clicked_keyboard_focus`]'s
/// click-vs-`Button` distinction, and [`apply_focused_custom_control_key`]'s
/// own dispatch gate — one definition of "which `Custom` kinds this
/// applies to", rather than repeating (and risking drifting) the same
/// five-way match in each, mirroring exactly why the native function
/// exists.
fn is_keyboard_focusable_custom(type_name: &str, props: &serde_json::Value) -> bool {
    if type_name == "chart" {
        return props["a11y"]["focusable"] == true;
    }
    if type_name == "menu_list" {
        return mikui_core::components::menu_list::model(props)
            .selected_index()
            .is_some();
    }
    let disabled = props
        .get("disabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    !disabled
        && matches!(
            type_name,
            "toggle"
                | "checkbox"
                | "radio_group"
                | "select"
                | "textarea"
                | "context_menu_trigger"
                | mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER
                | "command_query"
        )
}

/// Only a live Checkbox may own Space repeats; stale focus must not swallow
/// ordinary browser input after disabling, hiding or removing the control.
fn is_enabled_visible_checkbox(tree: &AppTree, focused: NodeId, viewport_width: f32) -> bool {
    matches!(tree.get(focused).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, props })
            if type_name == "checkbox" && is_keyboard_focusable_custom(type_name, props))
        && !tree.is_hidden_at_viewport(focused, viewport_width)
}

/// A MenuList is a composite Tab stop, but its effective enabled row is the
/// scroll target. Use unclipped layout, since offscreen rows have no hit entry.
fn keyboard_focus_rect(
    tree: &AppTree,
    id: NodeId,
    mut rect: Rect,
    theme: &WgpuTheme,
) -> Option<Rect> {
    if let Some(NodeKind::Custom { type_name, props }) = tree.get(id).map(|node| &node.kind) {
        if type_name == "menu_list" {
            let index = mikui_core::components::menu_list::model(props).selected_index()?;
            rect = rect.inset(theme.panel_compact().padding);
            let row_height = theme.body_style().line_height_px + 8.0;
            rect.origin.y += index as f32 * row_height;
            rect.size.height = row_height;
        }
    }
    Some(rect)
}

/// Keyboard Tab order for the canvas's current frame, in document order.
/// Stops include enabled actionable buttons, enabled text fields, nonempty
/// scroll areas, the controls handled by [`is_keyboard_focusable_custom`],
/// and enabled disclosure and alert dialog triggers. Context menu items
/// use arrow navigation from their trigger. An open alert dialog restricts
/// Tab order to its Cancel and Action buttons.
///
/// A pre-order walk of `tree`'s own `Node::children` from the root, not a
/// plain filter over `layouts` in its own iteration order (#495 — the
/// pre-#495 implementation, when it only ever listed leaf `Button`/
/// `TextField` nodes): `render_scroll_area` pushes a container's own
/// `NodeLayout` entry *after* walking its children (see that function's
/// own doc), so once `ScrollArea` itself can be a Tab stop, reusing
/// `layouts`' iteration order would land it *after* every control nested
/// inside it — the opposite of a real `<div tabindex="0">`, whose own Tab
/// stop comes at its position in the document, before its children.
/// `layouts` is still consulted, but only as a `HashSet` filter
/// (`walked` below) for "did the walker actually visit this node this
/// frame" — same role it plays in the native method's own doc: a
/// `ScrollArea`'s clipped-out-of-view descendants still get a
/// `NodeLayout` entry (so a scrolled-out-of-view control stays a real Tab
/// stop) but no hit-test entry.
///
/// #581 review round 5 (literal review finding): a `Custom` node's
/// `NodeLayout` entry used to come only from round 4's own `hit_tests`-
/// based fallback here, which `render_scroll_area`'s hit-filter drops
/// entirely once no part of the node's silhouette can be visible (see
/// that function's own "Drop entirely" comment) — so a `Custom` control
/// fully scrolled out of its `ScrollArea` vanished from this method's
/// output entirely, and even a merely partially-clipped one (which did
/// keep a hit-test entry) still couldn't be scrolled into view by
/// [`CanvasApp::scroll_into_view`], which reads `self.layouts` alone, not
/// `self.hit_tests`. Fixed at the shared root cause, not here:
/// `mikui_graphics::walker::walk_node_dispatch` now pushes a `NodeLayout` for
/// every `NodeKind::Custom` node unconditionally (the same walker both
/// this canvas backend and native `WgpuApp` share), so `walked` below is
/// sourced from `layouts` alone now, with no separate hit-test-based
/// fallback needed — same simplification applied to the native method's
/// own `focus_order`.
///
/// Split out from [`CanvasApp::apply_tab_press`] as a free function —
/// same testability rationale as [`focus_or_blur_text_field`] below —
/// taking `tree`/`layouts` directly instead of reading `&self`.
fn focus_order(tree: &AppTree, layouts: &[NodeLayout]) -> Vec<NodeId> {
    use std::collections::HashSet;

    // Review (#672 round 4): while an `AlertDialog` is open, Tab must
    // be trapped to its own two buttons — a real modal dialog's focus
    // never reaches the rest of the page at all. Reusing this same
    // function (rather than a separate wrap-around helper) for the
    // modal case means `CanvasApp::apply_tab_press`'s existing wrap-
    // around math already cycles Cancel↔Action correctly for free, same
    // as native `WgpuApp::focus_order`'s own identical short-circuit.
    if let Some(trigger_id) = mikui_core::components::alert_dialog::open_trigger_ids(tree)
        .into_iter()
        .next()
    {
        if mikui_core::components::dialog::is_dialog(tree, trigger_id) {
            return mikui_core::components::dialog::focus_stops(tree, trigger_id);
        }
        return [
            mikui_core::components::alert_dialog::description_link_id(tree, trigger_id),
            mikui_core::components::alert_dialog::cancel_button_id(tree, trigger_id),
            mikui_core::components::alert_dialog::action_button_id(tree, trigger_id),
        ]
        .into_iter()
        .flatten()
        .collect();
    }

    let walked: HashSet<NodeId> = layouts.iter().map(|layout| layout.node).collect();

    fn is_focusable(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
        let sequential = || {
            view_input::attribute_ref(tree, node.id, "tabindex")
                .and_then(|value| value.trim().parse::<i32>().ok())
                .is_none_or(|index| index >= 0)
        };
        match &node.kind {
            NodeKind::Button(b) => {
                !b.disabled
                    && sequential()
                    && mikui_core::components::calendar::is_tab_stop(node)
                    && (b.on_press.is_some()
                        || mikui_core::components::overlay::hover_anchor(tree, node.id)
                        || b.details
                            .as_ref()
                            .is_some_and(|details| details.href.is_some())
                        || mikui_core::components::tooltip::for_trigger(tree, node.id).is_some())
                    && mikui_core::components::context_menu::trigger_for(tree, node.id).is_none()
            }
            NodeKind::TextField(f) => !f.disabled,
            NodeKind::ScrollArea(_) => !node.children.is_empty() && sequential(),
            NodeKind::View(_) => {
                view_input::is_tab_stop(tree, node.id)
                    || (attachment::is_group(&node.class) && !node.children.is_empty())
            }
            // Review (#672 round 4): a closed `AlertDialog`'s trigger
            // was never Tab-reachable at all — see this function's own
            // doc for why only this one `Custom` type name is admitted
            // here, not native's full `custom_is_focus_targetable`
            // allow-list.
            NodeKind::Custom { type_name, props } if type_name == "alert_dialog_trigger" => !props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            // #582 round 4: a `Collapsible`/`AccordionItem` trigger now
            // has real Enter/Space activation too (see
            // `toggle_disclosure_trigger` below) — the exact gap this
            // `"hover_card_trigger"` still has.
            NodeKind::Custom { type_name, props } if type_name == "badge" => {
                props["href"].is_string()
            }
            NodeKind::Custom { type_name, props } if type_name == "disclosure_trigger" => {
                props["accordion"] == true || props["disabled"] != true
            }
            NodeKind::Custom { type_name, .. } if type_name == "toggle_button" => {
                use mikui_core::components::toggle_group;
                toggle_group::enabled(tree, node.id)
                    && toggle_group::group(tree, node.id)
                        .is_none_or(|group| toggle_group::tab_stop(tree, group) == Some(node.id))
            }
            NodeKind::Custom { type_name, props } => is_keyboard_focusable_custom(type_name, props),
            _ => false,
        }
    }

    fn visit(tree: &AppTree, id: NodeId, walked: &HashSet<NodeId>, out: &mut Vec<NodeId>) {
        let Some(node) = tree.get(id) else {
            return;
        };
        if walked.contains(&id) && is_focusable(tree, node) {
            out.push(id);
        }
        for &child in &node.children {
            visit(tree, child, walked, out);
        }
    }

    let mut order = Vec::new();
    visit(tree, tree.root(), &walked, &mut order);
    order.retain(|&id| !mikui_graphics::select_host::is_list_viewport(tree, id));
    order
}

/// Resolves which `ScrollArea` an arrow/Page Up/Down/Home/End key event
/// targets, mirroring `mikui_graphics::app::WgpuApp::scroll_area_for_key`'s
/// exact precedence (#335, ported to web by #495 review — a `ScrollArea`
/// Tab stop #495 added with no keyboard-scroll behavior behind it would
/// be a `<div tabindex="0">` that does nothing), highest-priority match
/// first:
///
/// 1. (#390) `focused_node` itself, when Tab last focused a `ScrollArea`
///    directly — the real scroll-area focus model this fixture's own
///    non-empty `ScrollArea` now participates in since #495.
/// 2. (#335) The nearest `ScrollArea` ancestor of the currently-focused
///    `TextField`, if any — so paging a long form scrolls it the same
///    way a native page would — walked via [`mikui_runtime::Node::parent`].
/// 3. (#328) Whichever `ScrollArea` `cursor` falls inside, mirroring
///    [`CanvasApp::on_wheel`]'s own hover-routing rule (innermost —
///    smallest viewport — tie-break) — the fallback once neither of the
///    above applies.
///
/// Split out from [`CanvasApp::scroll_area_for_key`] as a free function —
/// same testability rationale as [`focus_order`] — taking `tree`/
/// `scroll_areas`/`focused_node`/`cursor` directly instead of reading
/// `&self`.
fn scroll_area_for_key(
    tree: &AppTree,
    scroll_areas: &[(NodeId, Rect)],
    focused_node: Option<NodeId>,
    cursor: Option<Point>,
) -> Option<(NodeId, Rect)> {
    if let Some(focused) = focused_node {
        if matches!(
            tree.get(focused).map(|node| &node.kind),
            Some(NodeKind::ScrollArea(_))
        ) {
            if let Some(&entry) = scroll_areas.iter().find(|&&(sid, _)| sid == focused) {
                return Some(entry);
            }
        }
    }

    if let Some(mut id) = tree.focused_text_field() {
        while let Some(node) = tree.get(id) {
            if matches!(node.kind, NodeKind::ScrollArea(_)) {
                if let Some(&entry) = scroll_areas.iter().find(|&&(sid, _)| sid == id) {
                    return Some(entry);
                }
                break;
            }
            let Some(parent) = node.parent else { break };
            id = parent;
        }
    }

    let cursor = cursor?;
    scroll_areas
        .iter()
        .copied()
        .filter(|(_, rect)| rect_contains(*rect, cursor))
        .min_by(|(_, a), (_, b)| {
            (a.size.width * a.size.height).total_cmp(&(b.size.width * b.size.height))
        })
}

/// Applies one arrow/Page Up/Down/Home/End key press as scroll input to
/// `scroll_id`'s offset, mirroring `mikui_graphics::app::WgpuApp::
/// apply_key_to_scroll_area`'s exact step sizes (#335, ported to web by
/// #495 review) — line steps via [`ScrollState::scroll_lines`] at the
/// same [`CanvasApp::WHEEL_LINE_HEIGHT_PX`] notch size `on_wheel` already
/// uses, whole-viewport steps via [`ScrollState::scroll_pages`], and
/// Home/End jumping straight to either end. Returns whether the stored
/// offset actually changed — `false` for a key this function doesn't
/// handle, or one that would move the offset by less than `f32::EPSILON`
/// (already pinned at that end). Split out from [`CanvasApp::
/// apply_key_to_scroll_area`] as a free function — same testability
/// rationale as [`scroll_areas_into_view`] — taking `scroll_content_lens`/
/// `scroll_offsets` directly instead of reading `&self`. `rect` is this
/// `ScrollArea`'s real viewport (border-inset, not its outer box) —
/// `rect.size.height` is the scroll limit's extent, same contract
/// [`scroll_areas_into_view`]'s own `viewport` parameter has; the caller
/// (`CanvasApp::apply_key_to_scroll_area`, #513 review round 9) resolves
/// it before calling in.
fn apply_key_to_scroll_area(
    key: &Key,
    scroll_id: NodeId,
    rect: Rect,
    scroll_content_lens: &HashMap<NodeId, f32>,
    scroll_offsets: &mut HashMap<NodeId, f32>,
) -> bool {
    let content_len = scroll_content_lens
        .get(&scroll_id)
        .copied()
        .unwrap_or(rect.size.height);
    let current = scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
    let mut state = ScrollState::new(content_len, rect.size.height);
    state.scroll_to(current);
    match key {
        Key::Down => state.scroll_lines(1, CanvasApp::WHEEL_LINE_HEIGHT_PX),
        Key::Up => state.scroll_lines(-1, CanvasApp::WHEEL_LINE_HEIGHT_PX),
        Key::PageDown => state.scroll_pages(1),
        Key::PageUp => state.scroll_pages(-1),
        Key::Home => state.scroll_to_start(),
        Key::End => state.scroll_to_end(),
        _ => return false,
    }
    let new_offset = state.offset();
    if (new_offset - current).abs() < f32::EPSILON {
        return false;
    }
    scroll_offsets.insert(scroll_id, new_offset);
    true
}

/// A programmatically focused element can establish where sequential navigation
/// resumes without becoming a Tab stop. Preserve its pre-order position even
/// when the next control is in a windowed gap.
fn include_tab_position(tree: &AppTree, order: &mut Vec<NodeId>, current: NodeId, width: f32) {
    let programmatic = view_input::attribute_ref(tree, current, "tabindex")
        .and_then(|value| value.trim().parse::<i32>().ok())
        .is_some_and(|index| index < 0);
    if !programmatic || order.contains(&current) || tree.is_hidden_at_viewport(current, width) {
        return;
    }

    let mut before = 0;
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        if id == current {
            order.insert(before, current);
            return;
        }
        if order.get(before) == Some(&id) {
            before += 1;
        }
        if let Some(node) = tree.get(id) {
            pending.extend(node.children.iter().rev().copied());
        }
    }
}

/// Pure next-in-cycle computation for Tab (`shift == false`) / Shift+Tab
/// (`shift == true`) over `order`, wrapping at both ends — the same
/// cycling arithmetic `mikui_graphics::app::WgpuApp::apply_tab_press` uses
/// natively, extracted here with no `AppTree`/`CanvasApp` involved at all
/// so the wrap-around math itself is directly testable. `current` is the
/// presently-focused entry, if any (`None` before the first Tab press,
/// same convention as [`CanvasApp::focused_node`]). Returns `None` only
/// when `order` is empty — there's nothing to focus at all.
fn next_tab_focus(order: &[NodeId], current: Option<NodeId>, shift: bool) -> Option<NodeId> {
    let len = order.len();
    if len == 0 {
        return None;
    }
    let position = current.and_then(|id| order.iter().position(|&candidate| candidate == id));
    let next = match position {
        None => {
            if shift {
                len - 1
            } else {
                0
            }
        }
        Some(index) => {
            if shift {
                (index + len - 1) % len
            } else {
                (index + 1) % len
            }
        }
    };
    Some(order[next])
}

/// Whether `current`'s position in `order` already sits at the end of the
/// cycle in the pressed direction — the last entry for a forward Tab, or
/// the first entry for a backward Shift+Tab (#423 review). This is the
/// boundary at which [`CanvasApp::apply_tab_press`] must stop and let the
/// browser's own default Tab action move real DOM focus off the canvas,
/// rather than calling [`next_tab_focus`] and wrapping back around —
/// unconditional wrapping is exactly what made Tab unable to ever leave
/// the canvas (a WCAG 2.1.2 keyboard trap) once 2+ nodes were focusable.
///
/// `current == None` is never a boundary: it means no cycle is in
/// progress yet (the very first Tab press, or DOM focus just arrived from
/// elsewhere with nothing focused internally yet), so landing on the
/// first/last entry via `next_tab_focus` is the correct destination, not
/// something to escape from. A `current` not present in `order` at all
/// (stale after the tree changed) is likewise never a boundary, for the
/// same reason.
fn at_tab_cycle_boundary(order: &[NodeId], current: Option<NodeId>, shift: bool) -> bool {
    let Some(current) = current else {
        return false;
    };
    let Some(index) = order.iter().position(|&id| id == current) else {
        return false;
    };
    if shift {
        index == 0
    } else {
        index + 1 == order.len()
    }
}

/// Whether [`CanvasApp::apply_tab_press`] should decline this Tab press
/// and let the browser's own default action move real DOM focus off the
/// canvas, rather than cycling within `order` — [`at_tab_cycle_boundary`]
/// alone, *except* while an `AlertDialog` is open (review, #672 round
/// 4): a real modal dialog's Tab cycle never escapes to the rest of the
/// page at all, and `order` is already trapped to just `[cancel,
/// action]` in that case (see [`focus_order`]'s own doc), so escaping
/// here would be the exact keyboard-trap-shaped bug this round's
/// finding named (Tab moving real focus off the canvas while the dialog
/// is still visually open). Split out as its own function — rather than
/// inlining the `modal` check into [`CanvasApp::apply_tab_press`]
/// directly — so this interaction has a regression test with no real
/// `CanvasApp` required, same testability rationale as [`focus_order`].
fn tab_escapes_canvas(
    tree: &AppTree,
    order: &[NodeId],
    current: Option<NodeId>,
    shift: bool,
) -> bool {
    let modal = !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty();
    !modal && at_tab_cycle_boundary(order, current, shift)
}

/// Every enclosing `ScrollArea` ancestor of `id` — innermost first, via
/// repeated `Node::parent` walks — each paired with its last-rebuild
/// viewport rect from `scroll_areas`. Ported from the native
/// `WgpuApp::ancestor_scroll_areas` (#416, #388 review follow-up) — see
/// that method's own doc for why every ancestor is needed, not just the
/// innermost one. Split out from [`CanvasApp::ancestor_scroll_areas`] as
/// a free function — same testability rationale as [`focus_order`] —
/// taking `tree`/`scroll_areas` directly instead of reading `&self`.
fn ancestor_scroll_areas(
    tree: &AppTree,
    scroll_areas: &[(NodeId, Rect)],
    id: NodeId,
) -> Vec<(NodeId, Rect)> {
    let mut areas = Vec::new();
    let mut id = id;
    while let Some(node) = tree.get(id) {
        if matches!(node.kind, NodeKind::ScrollArea(_)) {
            if let Some(&entry) = scroll_areas.iter().find(|&&(sid, _)| sid == id) {
                areas.push(entry);
            }
        }
        let Some(parent) = node.parent else {
            break;
        };
        id = parent;
    }
    areas
}

/// Scroll every `(scroll_id, viewport)` ancestor in `areas` — innermost
/// first, same order [`ancestor_scroll_areas`] returns them in — just far
/// enough that `target_rect` lands fully inside each one's viewport,
/// mutating `scroll_offsets` in place. Ported from the native
/// `WgpuApp::scroll_into_view` (#416, #388 review follow-up) — see that
/// method's own doc for the full rationale, including why `target_rect`
/// is shifted in place between ancestors rather than re-read from a
/// layout snapshot each time (there's no such snapshot here to re-read:
/// the caller, [`CanvasApp::scroll_into_view`], resolves `target_rect`
/// from `self.layouts` once up front). Returns `false` when every
/// ancestor in `areas` is already fully visible — including when `areas`
/// itself is empty.
fn scroll_areas_into_view(
    areas: &[(NodeId, Rect)],
    mut target_rect: Rect,
    scroll_offsets: &mut HashMap<NodeId, f32>,
    scroll_content_lens: &HashMap<NodeId, f32>,
) -> bool {
    let mut changed = false;
    for &(scroll_id, viewport) in areas {
        let viewport_top = viewport.origin.y;
        let viewport_bottom = viewport_top + viewport.size.height;
        let target_top = target_rect.origin.y;
        let target_bottom = target_top + target_rect.size.height;
        let current = scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        // As CSS `nearest`: a target that covers the view stays, or it would go
        // from one edge to the other.
        let above = target_top < viewport_top;
        let under = target_bottom > viewport_bottom;
        if above == under {
            continue;
        }
        let desired = if above != (target_rect.size.height > viewport.size.height) {
            current + (target_top - viewport_top)
        } else {
            current + (target_bottom - viewport_bottom)
        };
        let content_len = scroll_content_lens
            .get(&scroll_id)
            .copied()
            .unwrap_or(viewport.size.height);
        let mut state = ScrollState::new(content_len, viewport.size.height);
        state.scroll_to(desired);
        let new_offset = state.offset();
        let applied = new_offset - current;
        if applied.abs() < f32::EPSILON {
            continue;
        }
        scroll_offsets.insert(scroll_id, new_offset);
        target_rect.origin.y -= applied;
        changed = true;
    }
    changed
}

/// The open `Select` at `select_id`'s own highlighted-option index, or
/// `None` if it's closed, not a `"select"`, or missing (#581 review round
/// 9) — the pure, `AppTree`-only read half of
/// [`CanvasApp::scroll_select_highlight_into_view`]'s own decision,
/// factored out the same way #581 review round 8's
/// `clear_focused_node_if_hidden_at_viewport` already is, so it's
/// testable without a real `CanvasApp`/GPU device.
fn open_select_highlighted_index(tree: &AppTree, select_id: NodeId) -> Option<u64> {
    match tree.get(select_id).map(|node| &node.kind) {
        Some(NodeKind::Custom { type_name, props }) if type_name == "select" => {
            let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
            if !open {
                return None;
            }
            let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0);
            Some(
                props
                    .get("highlighted")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(selected),
            )
        }
        _ => None,
    }
}

/// Pure geometry for the currently highlighted option row within an open
/// `Select`'s own `select_rect` (#581 review round 9) — the exact same
/// arithmetic the select renderer itself uses to position each row
/// ([`mikui_graphics::components::SELECT_TRIGGER_HEIGHT_PX`] plus
/// `highlighted * `[`mikui_graphics::components::SELECT_OPTION_ROW_HEIGHT_PX`]),
/// factored out so it's testable on its own without a real `CanvasApp`/
/// GPU device.
fn select_highlighted_option_rect(select_rect: Rect, highlighted: u64) -> Rect {
    Rect::new(
        Point::new(
            select_rect.origin.x,
            select_rect.origin.y
                + mikui_graphics::components::SELECT_TRIGGER_HEIGHT_PX
                + highlighted as f32 * mikui_graphics::components::SELECT_OPTION_ROW_HEIGHT_PX,
        ),
        Size::new(
            select_rect.size.width,
            mikui_graphics::components::SELECT_OPTION_ROW_HEIGHT_PX,
        ),
    )
}

/// Which end of `order` a DOM Tab-in should land on (#423 review round 2:
/// [`CanvasApp::on_canvas_focus`]), given whether the element that just
/// lost focus (a `FocusEvent`'s own `related_target`) sits *after* the
/// canvas in document order. A forward Tab-in always arrives from an
/// element before the canvas (or from nothing — e.g. a fresh page load
/// with the canvas already focused by other means) and should land on the
/// *first* entry, matching ordinary sequential Tab order; a backward
/// Shift+Tab-in arrives from an element after the canvas and should land
/// on the *last* entry instead, or the single Shift+Tab that follows
/// would immediately hit [`at_tab_cycle_boundary`] and exit again having
/// only ever reached one stop. Returns `None` only when `order` is empty.
fn tab_in_entry(order: &[NodeId], arrived_from_after: bool) -> Option<NodeId> {
    if arrived_from_after {
        order.last().copied()
    } else {
        order.first().copied()
    }
}

/// Closes every currently-open `AlertDialog` in `tree`, unconditionally,
/// and (unlike a plain Escape-blur) refocuses the last one's own
/// trigger — review (PR #672 round 3): `CanvasApp::on_key_down`'s own
/// `Escape` branch had no `AlertDialog` awareness at all before this,
/// even though this round's own click-handling fix means a dialog can
/// now actually be open here to begin with. Mirrors the native
/// `WgpuApp::close_all_open_alert_dialogs` exactly, minus that method's
/// `Rc<RefCell<_>>` indirection — same free-function split as
/// [`open_alert_dialog_trigger`] below, for the same testability reason.
/// Per `AlertDialog`'s own "no nested dialogs" scope decision, there's
/// realistically at most one open to iterate. Returns whether anything
/// closed, the caller's redraw signal.
fn close_all_open_alert_dialogs(tree: &mut AppTree, focused_node: &mut Option<NodeId>) -> bool {
    let mut changed = false;
    let mut last_trigger = None;
    for trigger_id in mikui_core::components::alert_dialog::open_trigger_ids(tree) {
        if mikui_core::components::alert_dialog::close_alert_dialog(tree, trigger_id) {
            changed = true;
            last_trigger = Some(trigger_id);
        }
    }
    if let Some(trigger_id) = last_trigger {
        *focused_node = Some(trigger_id);
    }
    changed
}

/// An AlertDialog rendered over a retained overlay owns Escape until closed.
fn core_overlay_may_handle_escape(tree: &AppTree) -> bool {
    mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
}

/// Opens `node_id`'s dialog if it's a (closed, enabled)
/// `"alert_dialog_trigger"` — review (PR #672 round 3): this canvas pane
/// had no `AlertDialog` click handling at all before this, so the
/// `shadcn-parity` fixture's own "Delete account" trigger did nothing
/// here despite opening correctly on every other backend. Mirrors the
/// native `WgpuApp::open_alert_dialog_if_trigger` exactly, minus that
/// method's `Rc<RefCell<_>>` indirection and split into a free function
/// — same testability rationale as [`focus_order`] above: this module's
/// test suite can only exercise plain `AppTree` state (no GPU/canvas
/// element to build a real `CanvasApp` against). Also blurs any focused
/// `TextField` and moves keyboard focus to the dialog's own Cancel
/// button, same Radix convention that native method's own doc cites.
fn open_alert_dialog_trigger(
    tree: &mut AppTree,
    focused_node: &mut Option<NodeId>,
    node_id: NodeId,
) -> bool {
    let is_trigger = matches!(
        tree.get(node_id).map(|n| &n.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == "alert_dialog_trigger"
    );
    if !is_trigger {
        return false;
    }
    let opened = mikui_core::components::alert_dialog::open_alert_dialog(tree, node_id);
    if opened {
        blur_focused_text_field(tree, focused_node);
        *focused_node = if mikui_core::components::dialog::is_dialog(tree, node_id) {
            mikui_core::components::dialog::focus_stops(tree, node_id)
                .first()
                .copied()
        } else {
            mikui_core::components::alert_dialog::description_link_id(tree, node_id)
                .or_else(|| mikui_core::components::alert_dialog::cancel_button_id(tree, node_id))
                .or(Some(node_id))
        };
        if let Some(target) = *focused_node {
            sync_text_field_focus_for_tab(tree, target);
        }
    }
    opened
}

/// If `button_id` is the Cancel or Action `Button` inside an open
/// `AlertDialog`'s content, closes that dialog and refocuses its
/// trigger — the canvas-pane half of [`open_alert_dialog_trigger`]
/// above, mirroring the native `WgpuApp::close_alert_dialog_if_button_
/// is_its_own` exactly, same free-function split.
fn close_alert_dialog_trigger_button(
    tree: &mut AppTree,
    focused_node: &mut Option<NodeId>,
    button_id: NodeId,
) -> bool {
    let Some(trigger_id) = mikui_core::components::alert_dialog::trigger_for(tree, button_id)
    else {
        return false;
    };
    if !mikui_core::components::alert_dialog::should_close_after_button(tree, trigger_id, button_id)
    {
        return false;
    }
    let closed = mikui_core::components::alert_dialog::close_alert_dialog(tree, trigger_id);
    if closed {
        tree.blur_text_field();
    }
    *focused_node = Some(trigger_id);
    closed
}

/// Activates whatever `AlertDialog`-related node `focused_node` names —
/// review (#672 round 4): Enter/Space on a focused `alert_dialog_
/// trigger` (now Tab-reachable via `focus_order`'s own fix) opened
/// nothing, and Enter/Space on a focused Cancel/Action once open did
/// nothing either, since this canvas pane had no keyboard-activation
/// path for *any* `Button` before this. Scoped narrowly to just these
/// two cases (not a general "Enter/Space activates the focused Button"
/// feature) because that's what the finding named; a general version
/// would need its own separate review of exactly which other
/// components already rely on *not* having one. Split into a free
/// function — same testability rationale as [`open_alert_dialog_
/// trigger`] above. Returns whether anything happened, so the caller
/// knows whether to `prevent_default`/redraw.
fn activate_alert_dialog_focused_node(
    tree: &mut AppTree,
    focused_node: &mut Option<NodeId>,
) -> bool {
    let Some(node_id) = *focused_node else {
        return false;
    };
    if open_alert_dialog_trigger(tree, focused_node, node_id) {
        return true;
    }
    let is_own_button = {
        let Some(trigger_id) = mikui_core::components::alert_dialog::trigger_for(tree, node_id)
        else {
            return false;
        };
        mikui_core::components::alert_dialog::cancel_button_id(tree, trigger_id) == Some(node_id)
            || mikui_core::components::alert_dialog::action_button_id(tree, trigger_id)
                == Some(node_id)
    };
    if !is_own_button {
        return false;
    }
    let action_id = match tree.get(node_id).map(|n| &n.kind) {
        Some(NodeKind::Button(b)) => b.on_press,
        _ => None,
    };
    if let Some(action_id) = action_id {
        // Same ordering `on_pointer_up` already follows for a real
        // click on these same buttons: fire the action first, then
        // close — closing never undoes whatever dirty/redraw state the
        // action itself just set.
        let mut ctx = tree.actions().fire(action_id);
        let _ = ctx.drain_emitted();
    }
    close_alert_dialog_trigger_button(tree, focused_node, node_id);
    true
}

/// Toggles `node_id`'s disclosure if it's a `"disclosure_trigger"` node
/// (#582 round 4) — a left click or focused-trigger Enter/Space both
/// route here (see [`CanvasApp::toggle_disclosure_if_trigger`]), same two
/// call sites [`open_alert_dialog_trigger`] has. `mikui_core::components::
/// disclosure::toggle_disclosure` already has real tree access and
/// performs the actual single/multiple-mode tree mutation (including any
/// sibling it must close); this just fires whatever `on_toggle` action it
/// returns right after — same two-step contract `mikui_core::components::
/// toggle::activate` already has. `false` for any other node, a disabled
/// trigger, or a stale `NodeId` — nothing to redraw.
fn toggle_disclosure_trigger(tree: &mut AppTree, node_id: NodeId) -> bool {
    let Some(action) = mikui_core::components::disclosure::toggle_disclosure(tree, node_id) else {
        return false;
    };
    if let Some(action) = action {
        let mut ctx = tree.actions().fire(action);
        let _ = ctx.drain_emitted();
    }
    true
}

/// Whether a real press at `cursor` should be allowed to do anything at
/// all, given whatever `AlertDialog` (if any) is currently open in
/// `tree` — `true` whenever none is open; while one is, `true` only for
/// a hit landing inside that dialog's own trigger-plus-content subtree.
/// Mirrors the native `WgpuApp::mouse_input_allowed_given_open_alert_
/// dialog` exactly — see that method's own doc for why modality is
/// enforced this way (gating the press, not every input channel) —
/// split into a free function for the same testability reason
/// [`open_alert_dialog_trigger`] above is.
fn mouse_input_allowed_given_open_alert_dialog(
    tree: &AppTree,
    hit_tests: &[HitTestEntry],
    cursor: Point,
) -> bool {
    let open_ids = mikui_core::components::alert_dialog::open_trigger_ids(tree);
    if open_ids.is_empty() {
        return true;
    }
    let Some(hit) = hit_test(hit_tests, cursor) else {
        return false;
    };
    open_ids.iter().any(|&trigger_id| {
        mikui_core::components::alert_dialog::trigger_for(tree, hit.node) == Some(trigger_id)
    })
}

/// Whether keys may reach `id`: with a dialog open, only what is inside it.
fn open_dialog_allows(tree: &AppTree, id: NodeId) -> bool {
    use mikui_core::components::alert_dialog;
    let open = alert_dialog::open_trigger_ids(tree);
    open.is_empty()
        || alert_dialog::trigger_for(tree, id).is_some_and(|trigger| open.contains(&trigger))
}

/// Review (request-changes): cancels a stale armed press on a release
/// [`mouse_input_allowed_given_open_alert_dialog`] above rejects
/// (landing outside the open dialog's own subtree) — same bug class
/// the native `WgpuApp::handle_mouse_release`'s own fix addresses. A
/// press that legitimately armed Cancel/Action *inside* the dialog,
/// then dragged outside before releasing, used to leave `pointer`'s
/// armed slot stale: the gate's own press-side check in
/// `on_pointer_down` swallows a press landing outside the dialog too,
/// so nothing else ever clears it either, and a *later* release
/// landing back on that same button — even one whose own press was
/// itself swallowed — would wrongly read as a real press-release pair
/// and fire it. Returns whether the release was actually blocked (so
/// the caller knows a redraw is worth it to clear the pressed visual);
/// split into a free function, same testability reason
/// [`open_alert_dialog_trigger`] above is.
fn cancel_armed_press_if_alert_dialog_blocks_release(
    tree: &AppTree,
    hit_tests: &[HitTestEntry],
    pointer: &mut PointerState,
    cursor: Point,
) -> bool {
    if mouse_input_allowed_given_open_alert_dialog(tree, hit_tests, cursor) {
        return false;
    }
    pointer.cancel();
    true
}

/// Blur whichever `TextField` is focused in `tree`, if any (#372), also
/// clearing `*focused_node` when it does (#391 review) — mirrors the
/// native `WgpuApp::blur_focused_text_field`'s own #388-review fix
/// exactly: without this, Escape blurs the tree's text-editing focus but
/// leaves `*focused_node` still pointing at that same node, so the next
/// Tab press's [`next_tab_focus`] computes that very same node as the
/// only candidate, sees it equal `*focused_node`, and
/// [`CanvasApp::apply_tab_press`] treats it as a same-node no-op —
/// permanently refusing to re-focus a field Escape just blurred. A
/// Tab-focused `Button` (where `blur_text_field` is always a no-op, since
/// it was never the tree's text-editing focus) keeps its ring across
/// Escape, same as native. Returns whether the tree's own text-editing
/// focus changed — the caller's redraw signal.
fn blur_focused_text_field(tree: &mut AppTree, focused_node: &mut Option<NodeId>) -> bool {
    let changed = tree.blur_text_field();
    if changed {
        // #581 review round 8 adversarial self-review: route through
        // `set_focused_node` like every other write site in this file
        // does (round 7's own fix), rather than a bare assignment — in
        // the unusual case where `*focused_node` was pointing at an open
        // `Select` distinct from the `TextField` this just blurred (the
        // two foci can diverge), a bare assignment would leave that
        // Select open and orphaned from `*focused_node` with no way to
        // ever close it again through the keyboard.
        set_focused_node(tree, focused_node, None);
    }
    changed
}

/// Clears `*focused_node` (through [`set_focused_node`], so an open
/// `Select` being cleared closes along with it) whenever it currently
/// points at a node `tree` reports hidden at `viewport_width` — #581
/// review round 8, mirroring the native `WgpuApp::try_rebuild_scene_from_tree`'s
/// own #588 review follow-up fix, generalized from
/// [`blur_focused_text_field`]'s text-field-only case to `focused_node`
/// itself: "Canvas controls can keep receiving keystrokes after a resize
/// hides them... A Select inside a `hidden sm:block` View can therefore
/// stay open and accept a selection after the View disappears." Returns
/// whether it actually cleared anything, so [`CanvasApp::rebuild_and_render`]
/// knows whether to also reset its own focus-ring fade bookkeeping.
fn clear_focused_node_if_hidden_at_viewport(
    tree: &mut AppTree,
    focused_node: &mut Option<NodeId>,
    viewport_width: f32,
) -> bool {
    let hidden = match *focused_node {
        Some(id) => tree.is_hidden_at_viewport(id, viewport_width),
        None => false,
    };
    if hidden {
        set_focused_node(tree, focused_node, None);
    }
    hidden
}

/// What losing real DOM keyboard focus on the canvas element itself (#391
/// review) does to both focus mechanisms: unlike [`blur_focused_text_field`]
/// (Escape, #391 review), `*focused_node` clears unconditionally here, not
/// only when `tree.blur_text_field()` reports a change — a Tab-focused
/// `Button` has no tree-level text-editing focus to blur at all, so without
/// this its ring would otherwise outlive the canvas losing real DOM focus
/// entirely (e.g. the user Tabs or clicks away to another element on the
/// page). Also closes the node being cleared if it's an open `"select"`
/// (#581 review round 7: "WebGPU Select stays expanded when focus moves
/// away"), via the same [`set_focused_node`] every other write site in
/// this file now goes through — without this, Tabbing all the way out
/// of the canvas while a `Select` was open left it expanded with
/// nothing left focused at all to ever reach it with Escape again.
/// Returns whether either changed — the caller's redraw signal.
fn clear_focus_on_canvas_blur(tree: &mut AppTree, focused_node: &mut Option<NodeId>) -> bool {
    let blurred_text_field = tree.blur_text_field();
    let cleared_focus_ring = focused_node.is_some();
    set_focused_node(tree, focused_node, None);
    blurred_text_field || cleared_focus_ring
}

/// Pure decision for what a mouse click does to [`CanvasApp::focused_node`]
/// (#391), mirroring `mikui_graphics::app::WgpuApp::sync_focused_node_on_click`:
/// a click on an enabled `TextField`, or one of #581's keyboard-operable
/// `Custom` controls ([`is_keyboard_focusable_custom`] — `checkbox`/
/// `radio_group`/`select`/`textarea`, round 4 scoped this to
/// `"textarea"` alone, widened to the rest by round 5's review), sets it;
/// any other outcome — a miss, a `Button`, anything else — clears it, so
/// a Tab-focused `Button`'s ring never lingers once the mouse clicks
/// elsewhere (real `:focus-visible` convention: a mouse-driven focus
/// change shows no ring of its own). Keeping `focused_node` in sync with
/// every click, not just Tab presses, means the next Tab press's
/// "current position" reflects whatever the mouse just focused, same as
/// native — without this, Tab to a `Button` (ring shows), then clicking
/// one of these controls elsewhere would leave the `Button`'s ring
/// painted (nothing clears `focused_node`) while the clicked control
/// separately shows its own state, and the *next* Tab press would resume
/// from the stale `Button` position instead of the control the user just
/// clicked (review finding, round 3's native equivalent: "clicking e.g. a
/// RadioGroup left `focused_node` unset, so arrow keys right after the
/// click did nothing, and the next Tab press restarted the cycle instead
/// of advancing from it").
fn clicked_keyboard_focus(tree: &AppTree, clicked: Option<NodeId>) -> Option<NodeId> {
    clicked.filter(|&id| {
        mikui_core::components::toggle_group::enabled(tree, id) || tree.get(id).is_some_and(|node| {
            matches!(&node.kind, NodeKind::TextField(f) if !f.disabled)
                || matches!(&node.kind, NodeKind::Button(button) if !button.disabled
                    && mikui_core::components::calendar::has_token(node, mikui_core::components::calendar::DAY))
                || matches!(&node.kind, NodeKind::Custom { type_name, props }
                    if (type_name == "disclosure_trigger" && props["accordion"] == true)
                        || (type_name == "disclosure_trigger" && props["composed"] == true && props["disabled"] != true)
                        || is_keyboard_focusable_custom(type_name, props))
        })
    })
}

/// Sync `tree`'s own `TextField`/`"textarea"` focus to a newly
/// Tab-focused `new_focus` (#391, extended to an enabled `"textarea"`
/// `Custom` node by #581 review round 4): focuses it for typing if it's
/// a live, enabled `TextField` or `"textarea"` (the same click-focus
/// rule [`focus_or_blur_text_field`] applies), otherwise blurs whichever
/// field (if any) was previously focused — landing Tab on a plain
/// `Button` must not leave a stale field looking focused. Split out
/// from [`CanvasApp::apply_tab_press`] so this half of the Tab-focus
/// sync is also testable against a plain [`AppTree`], with no
/// `CanvasApp`/GPU device to construct — same rationale as
/// [`focus_or_blur_text_field`]. Returns whether the tree's focus state
/// actually changed.
fn sync_text_field_focus_for_tab(tree: &mut AppTree, new_focus: NodeId) -> bool {
    let new_focuses_text_editing = matches!(
        tree.get(new_focus).map(|n| &n.kind),
        Some(NodeKind::TextField(f)) if !f.disabled && f.kind != mikui_runtime::TextFieldKind::File
    ) || matches!(
        tree.get(new_focus).map(|n| &n.kind),
        Some(NodeKind::Custom { type_name, props })
            if type_name == "textarea"
                && !props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false)
    );
    if new_focuses_text_editing {
        tree.focus_text_field(new_focus)
    } else {
        tree.blur_text_field()
    }
}

/// Pure click-to-focus/blur decision for a canvas `TextField` or
/// `"textarea"` (#372, extended by #581 review round 4), mirroring
/// `mikui_graphics::app::WgpuApp::handle_text_field_focus_click`'s native
/// behavior: `clicked` is whatever node a pointer release's hit-test
/// resolved to (`None` on a miss). Focuses `clicked` if it names a live,
/// enabled `TextField` or `"textarea"`; otherwise blurs whichever field
/// (if any) was focused, matching a real `<input>`/`<textarea>` losing
/// focus to a click anywhere else on the page. Returns whether the tree's focus state
/// actually changed. Split out from [`CanvasApp::handle_text_field_focus_click`]
/// so the decision itself is testable against a plain [`AppTree`], with no
/// `HtmlCanvasElement` to construct.
fn focus_or_blur_text_field(tree: &mut AppTree, clicked: Option<NodeId>) -> bool {
    let focusable = clicked.filter(|id| {
        tree.get(*id).is_some_and(|node| {
            matches!(&node.kind, NodeKind::TextField(f) if !f.disabled && f.kind != mikui_runtime::TextFieldKind::File)
                || matches!(&node.kind, NodeKind::Custom { type_name, props }
                    if type_name == "textarea"
                        && !props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false))
        })
    });
    match focusable {
        Some(id) => tree.focus_text_field(id),
        None => tree.blur_text_field(),
    }
}

/// #574: the pure half of [`CanvasApp::text_field_click_count`] — split
/// out, same rationale as [`caret_blink_phase_at`]'s own doc, so the
/// click-count decision is testable without a real `CanvasApp` (needs a
/// live `wgpu::Device`/`HtmlCanvasElement`, unavailable in this module's
/// own test suite — see its header comment). `last_press` is
/// [`CanvasApp::last_text_field_press`]'s own value at call time;
/// `interval_ms`/`radius` are [`CanvasApp::DOUBLE_CLICK_INTERVAL_MS`]/
/// [`CanvasApp::DOUBLE_CLICK_RADIUS`], threaded through as plain
/// parameters rather than read as associated consts so a test can vary
/// them independently of the method's own hard-coded values. `now_ms <
/// last_time_ms` (clock skew, or a caller passing a stale press) clamps
/// elapsed time to `0.0` rather than going negative — same `max(0.0)`
/// clamp [`caret_blink_phase_at`] already uses, standing in for
/// `std::time::Instant::saturating_duration_since`'s own non-negative
/// guarantee, which `now_ms`'s plain `f64` milliseconds has no built-in
/// equivalent of.
fn text_field_click_count_at(
    armed: Option<NodeId>,
    cursor: Point,
    now_ms: f64,
    last_press: Option<(NodeId, Point, f64, u8)>,
    interval_ms: f64,
    radius: f32,
) -> u8 {
    let Some(node) = armed else {
        return 1;
    };
    let Some((last_node, last_cursor, last_time_ms, last_count)) = last_press else {
        return 1;
    };
    let elapsed_ms = (now_ms - last_time_ms).max(0.0);
    let continues = node == last_node
        && elapsed_ms <= interval_ms
        && (cursor.x - last_cursor.x).abs() <= radius
        && (cursor.y - last_cursor.y).abs() <= radius;
    if continues {
        last_count.saturating_add(1).min(3)
    } else {
        1
    }
}

/// Resolve what [`CanvasApp::on_pointer_up`] should feed into both of its
/// focus decisions ([`focus_or_blur_text_field`] / [`clicked_keyboard_focus`])
/// for this release — `drag_node` is whichever `TextField` (if any) was
/// mid-drag-selection, or mid-word-/select-all-click (#574's
/// `text_field_click_gesture`, folded in by the caller before this is
/// called — see [`CanvasApp::on_pointer_up`]'s own call site), before this
/// release; `click` is whatever node the pointer's own hit-test resolved
/// the release to (`None` on a miss). Split out, same rationale as
/// [`focus_or_blur_text_field`] itself, so the #446 follow-up regression
/// below is testable without a `CanvasApp`/`HtmlCanvasElement`: a release
/// that completes a text-field drag can land outside that field's own
/// rect (dragging past its edge), where `click` is `None` — exactly the
/// shape of a miss on empty space — so always preferring `drag_node` is
/// what keeps that release from blurring the field it was still mid-drag
/// (or mid-word-/select-all-click) inside. `click` can never name a
/// *different* `TextField` than `drag_node` when both are `Some`: the
/// underlying `PointerState::on_release` only ever produces a hit when
/// the release lands back on the same node the press armed, which is the
/// same node `drag_node` was seeded from.
fn text_field_release_focus_target(
    drag_node: Option<NodeId>,
    click: Option<NodeId>,
) -> Option<NodeId> {
    drag_node.or(click)
}

/// Whether `pointer_id` may begin or steer a text-field drag right now
/// (#446 follow-up, codex review: multi-pointer isolation) — `true`
/// whenever no drag is in progress at all (`drag_pointer_id` is `None`,
/// so any pointer is free to start or extend one) or `pointer_id` is the
/// one that already owns it. `false` only for a second, different
/// pointer (multi-touch, pen+touch) trying to interact with a drag some
/// other pointer owns — split out, same rationale as
/// [`text_field_release_focus_target`], so this decision is testable
/// without a `CanvasApp`. Generic in its own two plain arguments despite
/// the name — [`CanvasApp::on_pointer_down`] reuses it unchanged for
/// [`CanvasApp::confirm_dialog_pointer_id`]'s own single-owner gating
/// too (review round 6, #385): "may this pointer drive the thing this
/// `Option<i32>` already tracks ownership of" is the same question
/// either way. [`admit_press`]/[`admit_release`] below (#454) reuse it a
/// third time for [`CanvasApp::armed_pointer_id`].
fn pointer_may_drive_the_drag(drag_pointer_id: Option<i32>, pointer_id: i32) -> bool {
    drag_pointer_id.is_none_or(|owner| owner == pointer_id)
}

/// Whether `pointer_id` is the one actually dragging right now (#446
/// follow-up, codex review: multi-pointer isolation). Unlike
/// [`pointer_may_drive_the_drag`], `false` both for a mismatched pointer
/// *and* for no drag in progress at all — only the pointer that began a
/// drag may end or cancel it; a second pointer's release/cancel must
/// resolve its own gesture without touching one it never owned.
fn pointer_owns_the_drag(drag_pointer_id: Option<i32>, pointer_id: i32) -> bool {
    drag_pointer_id == Some(pointer_id)
}

/// #454: [`CanvasApp::on_pointer_down`]'s own admission decision for
/// [`CanvasApp::armed_pointer_id`] — reuses [`pointer_may_drive_the_drag`]
/// for the gate (unchanged: still keyed on `drag_pointer_id`, "is a drag
/// currently active, and if so, whose") and, only when that gate passes,
/// writes `pointer_id` into `armed` and returns `true`. Split out, same
/// testability rationale as [`pointer_may_drive_the_drag`] itself — see
/// [`CanvasApp::armed_pointer_id`]'s own doc for why `armed` must be
/// written here regardless of whether this press goes on to begin a
/// drag at all, and this suite's own
/// `interleaved_release_ordering_still_rejects_the_foreign_pointers_delayed_release`
/// test below for the regression this closes.
fn admit_press(drag_pointer_id: Option<i32>, armed: &mut Option<i32>, pointer_id: i32) -> bool {
    if !pointer_may_drive_the_drag(drag_pointer_id, pointer_id) {
        return false;
    }
    *armed = Some(pointer_id);
    true
}

/// #454: [`CanvasApp::on_pointer_up`]'s own admission decision, the
/// [`admit_press`] counterpart — `armed` is
/// [`CanvasApp::armed_pointer_id`], never reset by a release (unlike
/// `drag_pointer_id`), so this still correctly rejects a foreign
/// pointer's delayed release even once the drag it was ignored for has
/// already ended. A thin, explicitly-named wrapper around
/// [`pointer_may_drive_the_drag`] rather than that function reused
/// directly at the call site, so `on_pointer_up`'s own gate reads as its
/// own decision rather than an unexplained reuse of `on_pointer_down`'s.
fn admit_release(armed: Option<i32>, pointer_id: i32) -> bool {
    pointer_may_drive_the_drag(armed, pointer_id)
}

/// The CSS `cursor` value [`CanvasApp::update_cursor_icon`] should write
/// for `desired`, or `None` to skip the `web_sys` call entirely (#445) —
/// split out so the decision is testable without a real `<canvas>`, same
/// rationale as [`pointer_may_drive_the_drag`] above.
///
/// Skips only when `prev` is *already* `Some(desired)` — a real repeat,
/// not merely "`desired` happens to be `PointerCursor::Default`". `prev`
/// being `None` (nothing written yet) always writes, even when `desired`
/// is `PointerCursor::Default`: see [`CanvasApp::current_cursor`]'s own
/// doc for why a bare `PointerCursor` field defaulting to `Default`
/// would wrongly treat that very first write as a no-op.
fn css_cursor_write(prev: Option<PointerCursor>, desired: PointerCursor) -> Option<&'static str> {
    if prev == Some(desired) {
        return None;
    }
    Some(match desired {
        PointerCursor::Default => "default",
        PointerCursor::Pointer => "pointer",
        PointerCursor::Text => "text",
    })
}

/// Translate a DOM `KeyboardEvent.key` string into the shared
/// [`mikui_core::input::Key`] (#372) — the UI Events spec's named-key
/// identifiers (`"ArrowLeft"`, `"Backspace"`, ...) are exactly the strings
/// [`Key::as_str`] already documents producing for each named variant, so
/// this is a direct round trip rather than a bespoke mapping table. A
/// single-char string (the common case for a printable key, already
/// shift/layout-resolved by the browser) becomes [`Key::Char`]; anything
/// else unrecognized — a modifier key's own name (`"Shift"`,
/// `"CapsLock"`, ...), a multi-char composed/IME string — becomes
/// [`Key::Other`], never actionable below.
fn key_from_dom_key_string(dom_key: &str) -> Key {
    match dom_key {
        "Enter" => Key::Enter,
        " " => Key::Space,
        "Tab" => Key::Tab,
        "Escape" => Key::Escape,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::Left,
        "ArrowRight" => Key::Right,
        "ArrowUp" => Key::Up,
        "ArrowDown" => Key::Down,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        _ => {
            let mut chars = dom_key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Key::Char(c),
                _ => Key::Other(dom_key.to_string()),
            }
        }
    }
}

fn button_activation_key(event: &web_sys::KeyboardEvent) -> Option<String> {
    let key = event.key();
    if !matches!(key.as_str(), "Enter" | " ") {
        return None;
    }
    let code = event.code();
    Some(if code.is_empty() { key } else { code })
}

/// Apply one key press to whichever node `tree.focused_text_field()` names
/// (#372), mirroring
/// `mikui_graphics::app::WgpuApp::apply_focused_text_field_key`'s native
/// editing behavior — built fresh each call from the node's current
/// `value`/`caret`/`anchor` (`TextEditState::from_parts`), same as that
/// method — just driven by the shared [`Key`] instead of a winit
/// `PhysicalKey` + composed text, since the DOM entry point
/// [`CanvasApp::on_key_down`] has no winit type to switch on. `shift`/
/// `ctrl`/`cmd` are this key event's own modifier flags.
///
/// One deliberate divergence from the native method: select-all accepts
/// `cmd` as well as `ctrl`. The native method only wires `ctrl_held` there
/// (`cmd_held` has no shortcut of its own yet, a documented native gap) —
/// but this is a *browser* entry point, where Cmd+A is the actual, expected
/// select-all chord on macOS, not a convention this path can defer.
///
/// Returns `false` (nothing applied) when nothing is focused, the focused
/// node is disabled or has gone stale, or `key` isn't one this path
/// handles — including every other Ctrl/Cmd-held key with no shortcut of
/// its own, which must stay a no-op rather than fall through to insertion
/// (same #329 guard the native method applies). This function itself has
/// no Ctrl/Cmd+C/X/V shortcut — a direct call with one of those three
/// falls into that same no-shortcut no-op guard and returns `false`, same
/// as e.g. Ctrl+Z. In real usage, [`CanvasApp::on_key_down`] intercepts
/// all three *before* ever calling this function (#447) — routing them
/// through [`copy_focused_text_field_selection`]/
/// [`delete_focused_text_field_selection`]/[`paste_into_focused_text_field`]
/// and `self.platform_host` instead — so this function's own guard is a
/// defense-in-depth backstop, not the real dispatch path for them. Keys of
/// an input method never get here: its composition happens in the focused
/// editor's native proxy, see `text_input`.
fn apply_focused_text_field_key(
    tree: &mut AppTree,
    key: &Key,
    shift: bool,
    ctrl: bool,
    cmd: bool,
) -> bool {
    let Some(id) = tree.focused_text_field() else {
        return false;
    };
    let Some((value, caret, anchor)) = (match tree.get(id).map(|n| &n.kind) {
        Some(NodeKind::TextField(f))
            if !f.disabled && f.kind != mikui_runtime::TextFieldKind::File =>
        {
            Some((f.value.clone(), f.caret, f.anchor))
        }
        _ => None,
    }) else {
        return false;
    };

    if !ctrl && !cmd {
        use mikui_core::components::view_input::{EditorInput, EditorProjection};
        let mut bytes = [0; 4];
        let input = match key {
            Key::Left | Key::Right => Some(EditorInput::Arrow {
                left: *key == Key::Left,
                extend: shift,
            }),
            Key::Char(c) => Some(EditorInput::Insert(c.encode_utf8(&mut bytes))),
            Key::Space => Some(EditorInput::Insert(" ")),
            _ => None,
        };
        if input.is_some_and(|input| EditorProjection::edit(tree, id, input)) {
            return true;
        }
    }
    let mut state = TextEditState::from_parts(value, caret, anchor);
    match key {
        Key::Left | Key::Right => {
            if mikui_graphics::arrow_moves_back(tree, id, *key == Key::Left, shift) {
                state.move_left(shift)
            } else {
                state.move_right(shift)
            }
        }
        Key::Home => state.move_home(shift),
        Key::End => state.move_end(shift),
        Key::Backspace => state.backspace(),
        Key::Delete => state.delete(),
        // Cmd+A (macOS) as well as Ctrl+A — see this function's own doc for
        // why this accepts `cmd` where the native method doesn't.
        Key::Char('a') | Key::Char('A') if ctrl || cmd => state.select_all(),
        // A Ctrl/Cmd-held key with no assigned shortcut above must be a
        // no-op, not fall through to insertion — same #329 guard the
        // native `apply_focused_text_field_key` applies.
        _ if ctrl || cmd => return false,
        Key::Char(c) => state.insert_char(*c),
        Key::Space => state.insert_char(' '),
        _ => return false,
    }

    tree.edit_text_field(id, state.text(), state.caret(), state.anchor());
    true
}

/// Fire the change handlers that user edits queued. They run under the app's
/// borrow, as a button's handler does here.
fn fire_action_reports(tree: &mut AppTree) {
    while let Some((action, value)) = tree.take_action_report() {
        if tree.fire_action_with(action, value).is_dirty() {
            tree.mark_dirty();
        }
    }
}

/// Apply one key press to the focused `"textarea"` node, if any (#581
/// review round 4) — the textarea counterpart of
/// [`apply_focused_text_field_key`], mirroring native `WgpuApp::
/// apply_focused_textarea_key`'s exact structure (same early-return
/// shape, same Ctrl/Cmd-held-with-no-shortcut no-op guard) over
/// [`TextareaEditState`] instead of [`TextEditState`]. Two differences
/// from [`apply_focused_text_field_key`]: `Up`/`Down` move between
/// explicit lines (`TextareaEditState::move_up`/`move_down`'s own
/// sticky-column behavior — this is why the write-back goes through
/// `mikui_core::components::textarea::edit`, which round-trips
/// `preferred_column`, not a hand-rolled direct prop write), and `Enter`
/// inserts a line break rather than falling through as an unhandled key.
///
/// Returns `false` (nothing applied) when nothing is focused, the
/// focused node isn't a live, enabled `"textarea"`, or `key` isn't one
/// this path handles — same no-op cases
/// [`apply_focused_text_field_key`] documents.
fn apply_focused_textarea_key(
    tree: &mut AppTree,
    key: &Key,
    shift: bool,
    ctrl: bool,
    cmd: bool,
) -> bool {
    let Some(id) = tree.focused_text_field() else {
        return false;
    };
    let Some((value, caret, anchor, preferred_column)) = (match tree.get(id).map(|n| &n.kind) {
        Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if disabled {
                return false;
            }
            let value = props
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let anchor = props
                .get("anchor")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let preferred_column = props
                .get("preferred_column")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            Some((value, caret, anchor, preferred_column))
        }
        _ => None,
    }) else {
        return false;
    };

    let mut state =
        TextareaEditState::from_parts(value, caret, anchor).with_preferred_column(preferred_column);
    match key {
        Key::Left | Key::Right => {
            if mikui_graphics::arrow_moves_back(tree, id, *key == Key::Left, shift) {
                state.move_left(shift)
            } else {
                state.move_right(shift)
            }
        }
        Key::Up => state.move_up(shift),
        Key::Down => state.move_down(shift),
        Key::Home => state.move_home(shift),
        Key::End => state.move_end(shift),
        Key::Backspace => state.backspace(),
        Key::Delete => state.delete(),
        Key::Enter => state.insert_newline(),
        // Cmd+A (macOS) as well as Ctrl+A — same divergence from the
        // native method [`apply_focused_text_field_key`]'s own doc
        // explains.
        Key::Char('a') | Key::Char('A') if ctrl || cmd => state.select_all(),
        _ if ctrl || cmd => return false,
        Key::Char(c) => state.insert_char(*c),
        Key::Space => state.insert_char(' '),
        _ => return false,
    }

    mikui_core::components::textarea::edit(tree, id, |s| {
        *s = state;
    });
    true
}

/// Closes a focused, open `"select"` `Custom` node without committing
/// its live highlight, via [`mikui_core::components::select::close`] —
/// canvas's own counterpart of `WgpuApp::close_focused_open_select`
/// (#581 review round 6: "WebGPU canvas Select cannot be dismissed with
/// Escape"). Split out of [`apply_focused_custom_control_key`] for the
/// same reason native's own doc gives: `CanvasApp::on_key_down`'s
/// `Escape` branch (which must call this) returns well before reaching
/// that function's own dispatch at all, and that function only ever
/// recognizes Space/Enter/Arrow for `"select"` regardless. Doesn't
/// touch the keyboard-focus ring — the trigger stays focused, only the
/// list closes, same as native leaves it.
///
/// Returns `false` (nothing applied) when `focused` is `None`, the
/// focused node isn't a `"select"`, or it isn't currently open —
/// `close`'s own unconditional dirty-marking (see
/// `select::activate_with`'s doc) only actually matters once this
/// confirms there's a real open select to close.
fn close_focused_open_select(tree: &mut AppTree, focused: Option<NodeId>) -> bool {
    let Some(focused) = focused else {
        return false;
    };
    let is_open_select = match tree.get(focused).map(|node| &node.kind) {
        Some(NodeKind::Custom { type_name, props }) if type_name == "select" => {
            !mikui_core::components::select::is_list(props)
                && props.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
        }
        _ => false,
    };
    if !is_open_select {
        return false;
    }
    let action_id = mikui_core::components::select::close(tree, focused);
    if let Some(action_id) = action_id {
        let mut ctx = tree.actions().fire(action_id);
        let _ = ctx.drain_emitted();
    }
    true
}

/// Pure logic behind [`CanvasApp::set_focused_node`] (#581 review round
/// 7: "WebGPU Select stays expanded when focus moves away"), extracted
/// as a free function so it's directly testable without a full
/// `CanvasApp` — same split [`close_focused_open_select`] above already
/// uses. Before overwriting `*focused_node`, closes the node focus is
/// leaving if it's an open `"select"`, via `close_focused_open_select`
/// — otherwise a second `Select`, opened and Tab-focused while a first
/// one was still open from an earlier Tab-away, left *both* expanded:
/// Escape only ever reaches whichever one `*focused_node` currently
/// points at, so the first one had no way to close at all. A no-op (no
/// close attempted) when `new_focus` is the same node already focused
/// — nothing actually left it.
///
/// Returns whether it actually closed an open select (#581 review
/// round 8: "Tabbing away from an open Select can leave the next
/// focused control offscreen"). Closing one changes its own measured
/// height, which can shift every later sibling's layout position —
/// [`CanvasApp::apply_tab_press`] (the one caller that immediately
/// scrolls `new_focus` into view afterward) must recompute layout
/// first when this returns `true`, or that scroll reads
/// `self.layouts` as it stood *while the list was still open*.
fn set_focused_node(
    tree: &mut AppTree,
    focused_node: &mut Option<NodeId>,
    new_focus: Option<NodeId>,
) -> bool {
    if new_focus == *focused_node {
        return false;
    }
    let mut popup_closed = close_focused_open_select(tree, *focused_node);
    if let Some(previous) = *focused_node {
        // A list closes when the focus leaves it, not as it moves inside.
        if mikui_core::components::select::list_trigger(tree, previous).is_some() {
            popup_closed |= mikui_graphics::select_host::focus_left(tree, previous, new_focus);
        } else if !popup_closed {
            mikui_core::components::select::clear_typeahead(tree, previous);
        }
        popup_closed |= mikui_core::components::close_context_menu(tree, previous);
    }
    *focused_node = new_focus;
    if let Some(thumb) = new_focus.filter(|&id| mikui_graphics::slider_input::is_thumb(tree, id)) {
        mikui_core::components::slider::focus_thumb(tree, thumb);
    }
    popup_closed
}

/// Routes the context menu's keys while its trigger holds canvas focus.
fn apply_context_menu_key(
    tree: &mut AppTree,
    trigger: NodeId,
    key: &str,
    shift: bool,
    repeat: bool,
) -> bool {
    use mikui_core::components::context_menu::{
        apply_trigger_key, close_context_menu, confirm_highlighted, is_context_menu_open,
        open_context_menu, ContextMenuKey,
    };

    let open = is_context_menu_open(tree, trigger);
    let operation = match key {
        "Enter" | "ContextMenu" => ContextMenuKey::Open,
        "F10" if shift => ContextMenuKey::Open,
        "ArrowDown" => ContextMenuKey::Open,
        "ArrowUp" if open => ContextMenuKey::Up,
        "Escape" if open => ContextMenuKey::Close,
        _ => return false,
    };
    if !matches!(
        tree.get(trigger).map(|node| &node.kind),
        Some(NodeKind::Custom { type_name, props })
            if type_name == "context_menu_trigger"
                && !props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false)
    ) || !mikui_core::components::alert_dialog::open_trigger_ids(tree).is_empty()
    {
        return false;
    }
    match key {
        "Enter" if !repeat && open => {
            if let Some(Some(action)) = confirm_highlighted(tree, trigger) {
                let mut ctx = tree.actions().fire(action);
                let _ = ctx.drain_emitted();
            }
            close_context_menu(tree, trigger);
        }
        "Enter" | "ContextMenu" | "F10" if !repeat => {
            open_context_menu(tree, trigger);
        }
        "Enter" | "ContextMenu" | "F10" => {}
        _ => {
            apply_trigger_key(tree, trigger, operation);
        }
    }
    true
}

/// Routes a real keyboard key to the keyboard-focused `checkbox`/
/// `radio_group`/`select` `Custom` node's own tree-level
/// write-back (#581 review round 5 — "WebGPU canvas omits keyboard
/// support for Checkbox, RadioGroup, Select, and Tabs"), the canvas
/// counterpart of the native `WgpuApp::apply_custom_control_key_down`:
/// the same functions a mouse click already dispatches through
/// (`dispatch_custom_click`'s own per-`type_name` arms), reused here so
/// Tab-focusing one of these controls and using the keyboard
/// actually works on this backend too, not only a mouse. Must be tried
/// in [`CanvasApp::on_key_down`] before [`CanvasApp::apply_key_to_scroll_area`],
/// the same ordering [`apply_focused_text_field_key`]/
/// [`apply_focused_textarea_key`] already sit at — an arrow/Home/End key
/// aimed at a focused control must reach it, not an enclosing/hovered
/// `ScrollArea` instead.
///
/// Key semantics mirror the native method's own doc exactly: `checkbox`
/// Space toggles; `radio_group` Arrow Right/Down and Left/Up cycle
/// next/previous (wrapping), with no Home/End, same as every other
/// backend; `select` Enter/Space confirms the highlight if open,
/// else opens, and Arrow Down/Up moves the highlight if open, else opens
/// (`select`'s own Escape-closes-if-open path is
/// [`close_focused_open_select`]'s, not this function's — #581 review
/// round 6 found this doc's own prior claim that Escape was already
/// handled elsewhere was wrong: `CanvasApp::on_key_down`'s `Escape`
/// branch returns before ever reaching this function at all). Native Select
/// also supports printable label prefixes and Home/End navigation.
///
/// `repeat` suppresses `checkbox` Space and `select` Enter/Space — a
/// held key auto-repeating would otherwise toggle/re-confirm on every OS
/// repeat tick, the same convention [`apply_focused_textarea_key`]'s own
/// caller restarts the caret blink around. Arrow/Home/End keys are
/// deliberately *not* repeat-gated: holding one to cycle through several
/// options is ordinary, expected navigation.
///
/// Every write-back call below already marks the tree dirty
/// unconditionally once its node is confirmed enabled, whether or not
/// the control's value actually changed, so once a key is recognized as
/// this control kind's own gesture, this always returns `true` —
/// mirrors `apply_custom_control_key_down`'s own identical rule.
///
/// Returns `false` (nothing applied) when nothing is focused, the
/// focused node isn't one of these three live `Custom` kinds, or `key`
/// isn't one this control kind handles.
fn apply_focused_custom_control_key(
    tree: &mut AppTree,
    focused: NodeId,
    key: &Key,
    repeat: bool,
) -> bool {
    let (type_name, is_open) = match tree.get(focused).map(|node| &node.kind) {
        Some(NodeKind::Custom { type_name, props })
            if matches!(type_name.as_str(), "checkbox" | "radio_group" | "select") =>
        {
            let is_open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
            (type_name.clone(), is_open)
        }
        _ => return false,
    };
    // A list has its keys from the overlay route.
    if matches!(tree.get(focused).map(|node| &node.kind),
        Some(NodeKind::Custom { props, .. }) if mikui_core::components::select::is_list(props))
    {
        return false;
    }
    let action_id = match type_name.as_str() {
        "checkbox" => match key {
            Key::Space if !repeat => mikui_core::components::checkbox::activate(tree, focused),
            _ => return false,
        },
        "radio_group" => match key {
            Key::Right | Key::Down => {
                mikui_core::components::radio_group::select_next(tree, focused)
            }
            Key::Left | Key::Up => {
                mikui_core::components::radio_group::select_previous(tree, focused)
            }
            _ => return false,
        },
        "select" => {
            use mikui_core::components::select;
            let character = match key {
                Key::Char(c) => Some(*c),
                Key::Space if !repeat => Some(' '),
                _ => None,
            };
            if let Some(action) =
                character.and_then(|c| select::typeahead(tree, focused, c, now_ms()))
            {
                action
            } else {
                match key {
                    Key::Space | Key::Enter if !repeat => {
                        if is_open {
                            select::confirm(tree, focused)
                        } else {
                            select::open(tree, focused)
                        }
                    }
                    Key::Down => select::highlight_next(tree, focused),
                    Key::Up => select::highlight_previous(tree, focused),
                    Key::Home | Key::End if select::supports_typeahead(tree, focused) => {
                        select::key_down(tree, focused, key.as_str().unwrap_or_default())
                    }
                    _ => return false,
                }
            }
        }
        _ => return false,
    };
    if let Some(action_id) = action_id {
        let mut ctx = tree.actions().fire(action_id);
        let _ = ctx.drain_emitted();
    }
    true
}

/// Snapshots the focused `TextField`'s `(id, value, caret, anchor)`
/// (#447 review follow-up), the read shared by
/// [`copy_focused_text_field_selection`] and the deferred-cut path
/// ([`CanvasApp::on_key_down`]'s Ctrl/Cmd+X arm,
/// [`delete_focused_text_field_selection_if_unchanged`]). Returns `None`
/// when nothing is focused or the focused node is disabled or has gone
/// stale.
fn focused_text_field_snapshot(tree: &AppTree) -> Option<FocusedTextFieldSnapshot> {
    let field = tree.focused_text_field()?;
    match tree.get(field).map(|n| &n.kind) {
        Some(NodeKind::TextField(f)) if !f.disabled => Some(FocusedTextFieldSnapshot {
            field,
            value: f.value.clone(),
            caret: f.caret,
            anchor: f.anchor,
        }),
        // #581 review round 4: a focused `"textarea"` node snapshots the
        // same shape — its own `(value, caret, anchor)` props, read the
        // same way [`apply_focused_textarea_key`] does.
        Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if disabled {
                return None;
            }
            let value = props
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let anchor = props
                .get("anchor")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            Some(FocusedTextFieldSnapshot {
                field,
                value,
                caret,
                anchor,
            })
        }
        _ => None,
    }
}

/// A read-only editor is copied from, never cut or pasted into.
fn focused_editor_is_read_only(tree: &AppTree) -> bool {
    tree.focused_text_field()
        .and_then(|id| mikui_core::text_access::editor_state(tree, id))
        .is_some_and(|editor| editor.read_only)
}

/// Ctrl/Cmd+C's and +X's shared read-only half (#447): extract the
/// focused `TextField`'s selection via `TextEditState::copy`, same
/// `from_parts`-on-the-node's-current-value shape as
/// [`apply_focused_text_field_key`]. Never mutates `tree` — Ctrl+C never
/// needs to; Ctrl+X's destructive half is the separate
/// [`delete_focused_text_field_selection`]/
/// [`delete_focused_text_field_selection_if_unchanged`], deliberately not
/// run here — see [`CanvasApp::on_key_down`]'s own doc for why the two
/// must be ordered around the real clipboard write rather than combined.
///
/// Returns `None` when nothing is focused, the focused node is disabled
/// or has gone stale, or there is no selection — same as a real OS text
/// field, where Ctrl+C/X with nothing selected is a no-op the OS
/// clipboard never even sees.
fn copy_focused_text_field_selection(tree: &AppTree) -> Option<String> {
    let snapshot = focused_text_field_snapshot(tree)?;
    if matches!(
        tree.get(snapshot.field).map(|node| &node.kind),
        Some(NodeKind::TextField(field)) if field.kind == mikui_runtime::TextFieldKind::Password
    ) {
        return None;
    }
    // #581 review round 4: must dispatch to the matching headless type
    // by the focused node's real kind, not always `TextEditState` —
    // `TextEditState::from_parts` strips line breaks (its own
    // single-line-field contract), which would silently join a
    // multi-line `"textarea"` value's lines together (and desync its
    // caret/anchor byte offsets against the now-shorter string) before
    // `copy()` ever extracts the selection.
    if is_focused_textarea(tree, snapshot.field) {
        TextareaEditState::from_parts(snapshot.value, snapshot.caret, snapshot.anchor).copy()
    } else {
        TextEditState::from_parts(snapshot.value, snapshot.caret, snapshot.anchor).copy()
    }
}

/// What a cut will remove, which can be more than what is selected.
fn cut_text(tree: &AppTree, snapshot: &FocusedTextFieldSnapshot) -> Option<String> {
    let (value, caret, anchor) = (snapshot.value.clone(), snapshot.caret, snapshot.anchor);
    if is_focused_textarea(tree, snapshot.field) {
        TextareaEditState::from_parts(value, caret, anchor).cut()
    } else {
        TextEditState::from_parts(value, caret, anchor).cut()
    }
}

/// Whether `field` (already known to be the tree's current text-editing
/// focus) is a `"textarea"` `Custom` node rather than a `TextField`
/// (#581 review round 4) — the dispatch [`copy_focused_text_field_selection`]/
/// [`delete_focused_text_field_selection`]/[`paste_into_focused_text_field`]
/// all need to pick `TextareaEditState` over `TextEditState` (see
/// [`copy_focused_text_field_selection`]'s own doc for why that choice
/// isn't cosmetic).
fn is_focused_textarea(tree: &AppTree, field: NodeId) -> bool {
    matches!(
        tree.get(field).map(|n| &n.kind),
        Some(NodeKind::Custom { type_name, .. }) if type_name == "textarea"
    )
}

/// Ctrl/Cmd+X's destructive half (#447): delete the focused `TextField`'s
/// current selection via `TextEditState::cut`, same `from_parts`/
/// `edit_text_field` shape as [`apply_focused_text_field_key`].
/// Separate from [`copy_focused_text_field_selection`] (which never
/// mutates) so a caller can order the real clipboard write *before* this
/// — see [`CanvasApp::on_key_down`]'s own doc for why that ordering
/// matters: deleting a selection the OS clipboard never actually received
/// would be silent data loss, a regression #447 must not introduce.
/// Returns `false` in the same cases [`copy_focused_text_field_selection`]
/// returns `None` in, and for a read-only editor.
fn delete_focused_text_field_selection(tree: &mut AppTree) -> bool {
    // Asked again: it can turn read-only while the clipboard is written.
    if focused_editor_is_read_only(tree) {
        return false;
    }
    let Some(id) = tree.focused_text_field() else {
        return false;
    };
    // #581 review round 4: a focused `"textarea"` node goes through
    // `TextareaEditState` instead — same reasoning
    // [`copy_focused_text_field_selection`]'s own doc gives, this time
    // for `cut()`/the write-back, not just the read.
    if is_focused_textarea(tree, id) {
        let Some((value, caret, anchor)) = (match tree.get(id).map(|n| &n.kind) {
            Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
                let disabled = props
                    .get("disabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if disabled {
                    return false;
                }
                let value = props
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let anchor = props
                    .get("anchor")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                Some((value, caret, anchor))
            }
            _ => None,
        }) else {
            return false;
        };
        let mut state = TextareaEditState::from_parts(value, caret, anchor);
        if state.cut().is_none() {
            return false;
        }
        return mikui_core::components::textarea::edit(tree, id, |s| {
            *s = state;
        });
    }
    let Some((value, caret, anchor)) = (match tree.get(id).map(|n| &n.kind) {
        Some(NodeKind::TextField(f)) if !f.disabled => Some((f.value.clone(), f.caret, f.anchor)),
        _ => None,
    }) else {
        return false;
    };
    let mut state = TextEditState::from_parts(value, caret, anchor);
    if state.cut().is_none() {
        return false;
    }
    tree.edit_text_field(id, state.text(), state.caret(), state.anchor());
    true
}

/// Ctrl/Cmd+X's *deferred* destructive half (#447 review follow-up),
/// used by [`spawn_clipboard_cut`] once its real OS clipboard write has
/// actually resolved rather than merely been dispatched (see that
/// function's own doc, and [`mikui_core::platform::PlatformHost::
/// copy_to_clipboard_then`]'s, for why the write can't be assumed done
/// by the time [`CanvasApp::on_key_down`] returns). By the time the
/// write resolves, the user may have blurred, retyped, or re-selected —
/// deleting "whatever is currently selected" at that point could delete
/// text the clipboard write was never actually about. This only deletes
/// when the focused field's current `(id, value, caret, anchor)` still
/// matches `snapshot` *exactly*; otherwise it's a no-op, same as
/// [`delete_focused_text_field_selection`]'s own no-op cases.
fn delete_focused_text_field_selection_if_unchanged(
    tree: &mut AppTree,
    snapshot: &FocusedTextFieldSnapshot,
) -> bool {
    if focused_text_field_snapshot(tree).as_ref() != Some(snapshot) {
        return false;
    }
    delete_focused_text_field_selection(tree)
}

/// Ctrl/Cmd+C's full dispatch (#447): read the focused `TextField`'s
/// selection and, if there is one, hand it to `attempt_copy` — which
/// stands in for `platform_host.copy_to_clipboard` (not reachable from a
/// pure `AppTree`-only function). Never mutates `tree`; `attempt_copy`'s
/// result is otherwise unused — split out of [`CanvasApp::on_key_down`]
/// purely so the "is there a selection at all" decision is unit-testable
/// without a real `CanvasApp`/GPU device, same reasoning
/// [`focus_or_blur_text_field`]'s own doc gives for an analogous split.
///
/// Ctrl/Cmd+X does **not** go through this — see
/// [`CanvasApp::on_key_down`]'s own doc for why its delete must be
/// deferred until the real clipboard write actually resolves
/// ([`spawn_clipboard_cut`]/[`delete_focused_text_field_selection_if_unchanged`]),
/// which this synchronous, no-mutation shape can't express.
fn apply_copy_shortcut(tree: &AppTree, attempt_copy: impl FnOnce(&str)) {
    if let Some(text) = copy_focused_text_field_selection(tree) {
        attempt_copy(&text);
    }
}

/// Ctrl/Cmd+V's post-callback half (#447): apply clipboard `text` at the
/// focused `TextField`'s caret via `TextEditState::paste`, same
/// `from_parts`/`edit_text_field` shape as
/// [`apply_focused_text_field_key`]. Takes `text` rather than reading the
/// real OS clipboard itself — [`PlatformHost::paste_from_clipboard`] is
/// callback-based (the web implementation's `navigator.clipboard.readText()`
/// is `Promise`-based), so [`spawn_clipboard_paste`] calls this only once
/// that callback fires, re-reading whatever is focused *now* rather than
/// trusting state captured when Ctrl/Cmd+V first fired — the user could
/// have blurred, or focused a different field, by the time it does.
///
/// Returns whether anything was applied — `false` (same cases as
/// [`copy_focused_text_field_selection`]) when nothing is focused or the
/// focused node is disabled, read-only or has gone stale; unlike that function,
/// there's no selection-less no-op case here, since pasting with no
/// selection is still a valid insertion at the caret. An **empty**
/// `text` is a no-op too (review follow-up on #447) — `navigator.
/// clipboard.readText()` resolves to `""` when the real clipboard holds
/// only an image or a file, not a data-loss signal the way an `Err`
/// from [`PlatformHost::paste_from_clipboard`] is; without this check,
/// Ctrl+V while such a clipboard is held would silently delete an
/// existing selection and insert nothing, unlike a native text field
/// (`arboard::Clipboard::get_text` already returns `Err` for non-text
/// content, so `mikui-graphics`'s native clipboard-shortcut dispatch never
/// hits this case).
///
/// [`PlatformHost::paste_from_clipboard`]: mikui_core::platform::PlatformHost::paste_from_clipboard
fn paste_into_focused_text_field(tree: &mut AppTree, text: &str) -> bool {
    if text.is_empty() || focused_editor_is_read_only(tree) {
        return false;
    }
    let Some(id) = tree.focused_text_field() else {
        return false;
    };
    // #581 review round 4: a focused `"textarea"` node pastes through
    // `TextareaEditState` instead — same reasoning
    // [`copy_focused_text_field_selection`]'s own doc gives. Unlike
    // `TextEditState::paste` (which strips line breaks out of the
    // pasted `text` itself, a single-line field's own contract),
    // `TextareaEditState::paste` keeps any newline `text` carries —
    // pasting a multi-line clipboard value into a `Textarea` must
    // actually create new lines, not flatten them away.
    if is_focused_textarea(tree, id) {
        let Some((value, caret, anchor)) = (match tree.get(id).map(|n| &n.kind) {
            Some(NodeKind::Custom { type_name, props }) if type_name == "textarea" => {
                let disabled = props
                    .get("disabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if disabled {
                    return false;
                }
                let value = props
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let anchor = props
                    .get("anchor")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as usize);
                Some((value, caret, anchor))
            }
            _ => None,
        }) else {
            return false;
        };
        let mut state = TextareaEditState::from_parts(value, caret, anchor);
        state.paste(text);
        return mikui_core::components::textarea::edit(tree, id, |s| {
            *s = state;
        });
    }
    let Some((value, caret, anchor)) = (match tree.get(id).map(|n| &n.kind) {
        Some(NodeKind::TextField(f)) if !f.disabled => Some((f.value.clone(), f.caret, f.anchor)),
        _ => None,
    }) else {
        return false;
    };
    use mikui_core::components::view_input::{EditorInput, EditorProjection};
    if EditorProjection::edit(tree, id, EditorInput::Insert(text)) {
        return true;
    }
    let mut state = TextEditState::from_parts(value, caret, anchor);
    state.paste(text);
    tree.edit_text_field(id, state.text(), state.caret(), state.anchor());
    true
}

/// Ctrl/Cmd+V's *deferred* post-callback half (#447 review follow-up),
/// used by [`spawn_clipboard_paste`] once its real OS clipboard read has
/// actually resolved. By the time it does, the user may have blurred,
/// refocused a different field, or retyped — applying the paste to
/// "whichever field is focused now" (what [`paste_into_focused_text_field`]
/// alone does) could land text read for one field into a completely
/// different one the user has since clicked into. This only pastes when
/// the focused field's current `(id, value, caret, anchor)` still
/// matches `snapshot` *exactly* — same contract as
/// [`delete_focused_text_field_selection_if_unchanged`]; otherwise it's a
/// no-op, same as [`paste_into_focused_text_field`]'s own no-op cases.
fn paste_into_focused_text_field_if_unchanged(
    tree: &mut AppTree,
    snapshot: &FocusedTextFieldSnapshot,
    text: &str,
) -> bool {
    if focused_text_field_snapshot(tree).as_ref() != Some(snapshot) {
        return false;
    }
    paste_into_focused_text_field(tree, text)
}

/// Feature-detects `navigator.clipboard` (#447): `Navigator::clipboard()`
/// is a non-nullable Web IDL attribute, so `web_sys` always returns some
/// [`web_sys::Clipboard`] handle — but on a browser/context that doesn't
/// actually implement the Clipboard API (an insecure, non-HTTPS origin;
/// an older browser), the underlying JS property is `undefined`, and that
/// handle just wraps it. Reading a possibly-absent JS property never
/// throws, so this check is always safe; only *calling a method* on an
/// `undefined` handle would throw, which is exactly what every
/// [`WebClipboardHost`] method uses this to avoid. `None` is this
/// module's documented graceful fallback for that case.
fn navigator_clipboard() -> Option<web_sys::Clipboard> {
    let clipboard = web_sys::window()?.navigator().clipboard();
    let value: &JsValue = clipboard.as_ref();
    if value.is_undefined() || value.is_null() {
        None
    } else {
        Some(clipboard)
    }
}

/// [`mikui_core::platform::PlatformHost`] implementation for the WebGPU
/// canvas (#447, architecture-corrected from this issue's original
/// framing): `navigator.clipboard`, routed through the shared
/// `PlatformHost` seam (`crates/core/src/platform.rs`, closed #206)
/// instead of [`CanvasApp::on_key_down`] calling a browser clipboard API
/// inline — that seam exists specifically so neither backend touches an
/// OS/browser clipboard API directly, which matters once a deployment
/// target is sandboxed (#173). Zero new dependency: `web_sys::Clipboard`
/// is already this crate's own browser-facing surface, the same
/// `web-sys` dependency the rest of this module already has.
struct WebClipboardHost;

impl mikui_core::platform::PlatformHost for WebClipboardHost {
    /// Fire-and-forget: `navigator.clipboard.writeText` is
    /// `Promise`-based, so this can't block on (or report) the real OS
    /// write — `Ok(())` means only "a real clipboard exists and the
    /// write was *requested*", not "the write succeeded". That weaker
    /// guarantee is exactly what [`CanvasApp::on_key_down`]'s pure
    /// Ctrl/Cmd+C path needs (nothing mutates either way, so there is
    /// nothing for a rejected write to endanger); Ctrl/Cmd+X instead goes
    /// through [`copy_to_clipboard_then`](Self::copy_to_clipboard_then),
    /// whose stronger, callback-reported guarantee its destructive delete
    /// actually depends on — see that method's own doc, and
    /// [`spawn_clipboard_cut`]'s. A *rejected* write `Promise` here (e.g.
    /// denied permission) can't flow back through this already-`Ok`
    /// return — it's logged to the console instead, the documented
    /// graceful fallback for the plain Ctrl+C case.
    fn copy_to_clipboard(&self, text: &str) -> Result<(), mikui_core::error::MikuiError> {
        let Some(clipboard) = navigator_clipboard() else {
            return Err(mikui_core::error::MikuiError::generic(
                "WebClipboardHost::copy_to_clipboard: navigator.clipboard is unavailable",
            ));
        };
        // `write_text` itself (which creates the `Promise` and starts the
        // real OS-level write attempt) runs synchronously, in the same
        // call stack as the user gesture that triggered this — some
        // browsers (Safari in particular) only allow a clipboard write to
        // start within that synchronous window; only the `.await` below
        // needs `spawn_local`.
        let promise = clipboard.write_text(text);
        wasm_bindgen_futures::spawn_local(async move {
            if let Err(err) = wasm_bindgen_futures::JsFuture::from(promise).await {
                web_sys::console::warn_2(
                    &JsValue::from_str("mikui: navigator.clipboard.writeText rejected"),
                    &err,
                );
            }
        });
        Ok(())
    }

    /// The async-correct counterpart to [`copy_to_clipboard`](Self::copy_to_clipboard)
    /// (review follow-up on #447): `callback` fires only once the real
    /// `navigator.clipboard.writeText()` `Promise` actually settles,
    /// reporting whether the write succeeded or was rejected — unlike
    /// `copy_to_clipboard`'s `Ok`, which means only "a real clipboard
    /// exists and the write was requested". [`spawn_clipboard_cut`] is
    /// this method's one caller: Ctrl+X's delete must wait for this, not
    /// `copy_to_clipboard`'s weaker guarantee, or a rejected write
    /// (denied permission, document not focused, an iframe's permissions
    /// policy) would delete a selection the clipboard never actually
    /// received.
    fn copy_to_clipboard_then(
        &self,
        text: &str,
        callback: Box<dyn FnOnce(Result<(), mikui_core::error::MikuiError>)>,
    ) {
        let Some(clipboard) = navigator_clipboard() else {
            callback(Err(mikui_core::error::MikuiError::generic(
                "WebClipboardHost::copy_to_clipboard_then: navigator.clipboard is unavailable",
            )));
            return;
        };
        // Same Safari-gesture-window reasoning as `copy_to_clipboard`:
        // `write_text` creates the `Promise` synchronously, before
        // `spawn_local` defers only the `.await`.
        let promise = clipboard.write_text(text);
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(_) => callback(Ok(())),
                Err(err) => {
                    web_sys::console::warn_2(
                        &JsValue::from_str("mikui: navigator.clipboard.writeText rejected"),
                        &err,
                    );
                    callback(Err(mikui_core::error::MikuiError::generic(
                        "WebClipboardHost::copy_to_clipboard_then: writeText rejected (denied permission?)",
                    )));
                }
            }
        });
    }

    /// Not part of #447's scope — this host exists for the canvas
    /// `TextField` clipboard seam only, no share-sheet UI exists for the
    /// WebGPU canvas today.
    fn share(
        &self,
        _request: mikui_core::platform::ShareRequest,
    ) -> Result<(), mikui_core::error::MikuiError> {
        Err(mikui_core::error::MikuiError::generic(
            "WebClipboardHost::share: not implemented (#447 is clipboard-only scope)",
        ))
    }

    /// Reads `navigator.clipboard.readText()`, a `Promise`, hence the
    /// callback rather than a direct return — see
    /// [`mikui_core::platform::PlatformHost::paste_from_clipboard`]'s own
    /// doc for the contract. Calls `callback` synchronously (before this
    /// method returns) only in the no-clipboard case; otherwise it fires
    /// later, once the `Promise` settles, from inside a
    /// `wasm_bindgen_futures::spawn_local` task.
    fn paste_from_clipboard(
        &self,
        callback: Box<dyn FnOnce(Result<String, mikui_core::error::MikuiError>)>,
    ) {
        let Some(clipboard) = navigator_clipboard() else {
            callback(Err(mikui_core::error::MikuiError::generic(
                "WebClipboardHost::paste_from_clipboard: navigator.clipboard is unavailable",
            )));
            return;
        };
        // Same Safari-gesture-window reasoning as `copy_to_clipboard`:
        // `read_text` creates the `Promise` synchronously, before
        // `spawn_local` defers only the `.await`.
        let promise = clipboard.read_text();
        wasm_bindgen_futures::spawn_local(async move {
            match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(value) => match value.as_string() {
                    Some(text) => callback(Ok(text)),
                    None => callback(Err(mikui_core::error::MikuiError::generic(
                        "WebClipboardHost::paste_from_clipboard: readText resolved to a non-string value",
                    ))),
                },
                Err(err) => {
                    web_sys::console::warn_2(
                        &JsValue::from_str("mikui: navigator.clipboard.readText rejected"),
                        &err,
                    );
                    callback(Err(mikui_core::error::MikuiError::generic(
                        "WebClipboardHost::paste_from_clipboard: readText rejected (denied permission?)",
                    )));
                }
            }
        });
    }
}

/// Drives Ctrl/Cmd+V's async half (#447): calls `app`'s current
/// `platform_host.paste_from_clipboard`, applying whatever text comes
/// back only if the focused field still matches `snapshot` — via
/// [`paste_into_focused_text_field_if_unchanged`] — and redrawing only if
/// that actually changed something (review follow-up: previously this
/// applied to "whichever field is focused when the read resolves" with
/// no check at all, so Ctrl/Cmd+V in one field followed by a click into
/// another before the read settled would overwrite the second field's
/// selection with the first field's paste). The callback closes over a
/// cloned `Rc<RefCell<CanvasApp>>`, never `self`/`app` itself borrowed
/// across the call — same reason [`CanvasApp::on_canvas_focus`]'s own
/// doc gives for a `try_borrow`-shaped reentrancy concern elsewhere
/// in this module: whatever fires this callback must not assume `app` is
/// unborrowed at the moment it does.
fn spawn_clipboard_paste(app: Rc<RefCell<CanvasApp>>, snapshot: FocusedTextFieldSnapshot) {
    let host = Rc::clone(&app.borrow().platform_host);
    host.paste_from_clipboard(Box::new(move |result| match result {
        Ok(text) => CanvasApp::update(&app, |app| {
            if paste_into_focused_text_field_if_unchanged(app.core.tree_mut(), &snapshot, &text) {
                fire_action_reports(app.core.tree_mut());
                // #459: this is the real "after the async callback
                // confirms" case the native backend's own #459 fix can
                // only approximate (every native `PlatformHost` this
                // crate ships fires synchronously) — the paste only
                // actually applies once `navigator.clipboard.readText()`'s
                // `Promise` resolves, which is exactly when this runs.
                app.restart_caret_blink();
                app.rebuild_and_render();
                if let Some(id) = app.core.tree().focused_text_field() {
                    app.caret_moved(id);
                }
            }
        }),
        Err(err) => {
            web_sys::console::warn_1(&JsValue::from_str(&format!(
                "mikui: clipboard paste declined: {err}"
            )));
        }
    }));
}

/// Drives Ctrl/Cmd+X's deferred destructive half (#447 review follow-up,
/// the fix for the regression `apply_copy_shortcut`'s sibling used to
/// carry): calls `app`'s current `platform_host.copy_to_clipboard_then`
/// with `text`, and only deletes the selection — via
/// [`delete_focused_text_field_selection_if_unchanged`], re-checked
/// against `snapshot` — once that callback reports the write actually
/// succeeded. A write that's merely *dispatched* (what
/// `copy_to_clipboard`'s `Ok` used to mean on [`WebClipboardHost`], and
/// still does for the plain Ctrl+C path) is not enough here: a rejected
/// `navigator.clipboard.writeText()` `Promise` (denied permission,
/// document not focused, an iframe's permissions policy — exactly the
/// "handle permission-denied/unavailable gracefully" cases #447 names)
/// must now leave the field untouched instead of deleting into a
/// clipboard that never actually received the text.
///
/// Same reentrancy shape as [`spawn_clipboard_paste`]: the callback
/// closes over a cloned `Rc<RefCell<CanvasApp>>`, never borrows `app`
/// across the call that schedules it.
fn spawn_clipboard_cut(
    app: Rc<RefCell<CanvasApp>>,
    snapshot: FocusedTextFieldSnapshot,
    text: String,
) {
    let host = Rc::clone(&app.borrow().platform_host);
    host.copy_to_clipboard_then(
        &text,
        Box::new(move |result| {
            if let Err(err) = result {
                web_sys::console::warn_1(&JsValue::from_str(&format!(
                    "mikui: clipboard cut declined, field left untouched: {err}"
                )));
                return;
            }
            CanvasApp::update(&app, |app| {
                if delete_focused_text_field_selection_if_unchanged(app.core.tree_mut(), &snapshot)
                {
                    fire_action_reports(app.core.tree_mut());
                    // #459: same reasoning as `spawn_clipboard_paste` above —
                    // the delete only actually applies once
                    // `copy_to_clipboard_then`'s callback confirms the write,
                    // which is exactly when this runs.
                    app.restart_caret_blink();
                    app.rebuild_and_render();
                    if let Some(id) = app.core.tree().focused_text_field() {
                        app.caret_moved(id);
                    }
                }
            });
        }),
    );
}

/// Live handle to a mounted canvas app (#277). Cheap to clone (an `Rc`
/// underneath) — a caller's own theme-toggle listener holds a clone and
/// calls [`CanvasHandle::set_theme`].
#[derive(Clone)]
pub struct CanvasHandle {
    inner: Rc<RefCell<CanvasApp>>,
}

impl CanvasHandle {
    /// Attach a floating menu to a live, actionable Button in this mount.
    pub fn attach_dropdown(&self, menu: CanvasDropdown) -> Result<(), CanvasError> {
        CanvasApp::update(&self.inner, |app| {
            let button = app.core.tree().get(menu.trigger()).map(|node| &node.kind);
            if !matches!(button, Some(NodeKind::Button(props)) if props.on_press.is_some()) {
                return Err(CanvasError(
                    "a canvas dropdown needs a live, actionable Button trigger".into(),
                ));
            }
            app.dropdowns.register(menu);
            Ok(())
        })
    }

    /// Run the view of one mounted [`Combobox`] again: `next` is what it
    /// returns now. The canvas runs no views by itself. `id` is its node in
    /// the tree given to [`mount`].
    ///
    /// The tree is compared as a view run compares it, so the text field with
    /// its focus, text and selection, the choice and an open list stay, and
    /// the handlers are those of `next`. A press that began on a Combobox that
    /// this changes chooses nothing. A disabled or hidden one closes its list and
    /// gives up the focus.
    ///
    /// It is an error if `id` is no live Combobox, or while the canvas is
    /// busy, as in a handler that it calls: update after the handler returns.
    ///
    /// [`Combobox`]: mikui_core::components::Combobox
    pub fn update_combobox(
        &self,
        id: NodeId,
        next: mikui_core::components::Combobox,
    ) -> Result<(), CanvasError> {
        if self.inner.try_borrow_mut().is_err() {
            return Err(CanvasError("the canvas is busy".into()));
        }
        // Both outlive the borrow: they own what the view captured.
        let mut spare = combobox::lower(next);
        CanvasApp::update(&self.inner, |app| {
            combobox::run_again(app.core.tree_mut(), id, &mut spare, &mut app.retired)
                .map_err(CanvasError)?;
            app.rebuild_and_render();
            Ok(())
        })
    }

    /// Change [`Select::align_item_with_trigger`] of one mounted Select, which
    /// keeps its choice. The next time its list opens it is placed accordingly.
    ///
    /// It is an error if `id` is no live Select with a list of its own, or
    /// while the canvas is busy, as in a handler that it calls: call it after
    /// the handler returns.
    ///
    /// [`Select::align_item_with_trigger`]: mikui_core::components::Select::align_item_with_trigger
    pub fn set_select_align_item(&self, id: NodeId, align: bool) -> Result<(), CanvasError> {
        if self.inner.try_borrow_mut().is_err() {
            return Err(CanvasError("the canvas is busy".into()));
        }
        CanvasApp::update(&self.inner, |app| {
            mikui_core::components::select::set_align_item_with_trigger(
                app.core.tree_mut(),
                id,
                align,
            )
            .ok_or_else(|| CanvasError(format!("{id:?} is no live Select of this canvas")))?;
            app.rebuild_and_render();
            Ok(())
        })
    }

    /// Test/debug: whether the canvas is configured so that the browser mixes
    /// a scrim's colour with what shows through it.
    pub fn debug_scrim_in_alpha(&self) -> bool {
        self.inner.borrow().config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied
    }

    /// The visible viewport [x, y, width, height] in canvas-local CSS pixels.
    pub fn debug_overlay_viewport(&self) -> [f32; 4] {
        let rect = self.inner.borrow().visible_viewport();
        [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ]
    }

    /// Test/debug state for the mounted automatic tooltip and popover.
    pub fn debug_overlay(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let tooltip = app
            .automatic_tooltip_trigger()
            .and_then(|id| mikui_core::components::tooltip::for_trigger(tree, id))
            .map(mikui_core::components::tooltip::content);
        let popover = app.popovers.top().and_then(|parts| {
            let layout = app
                .layouts
                .iter()
                .find(|layout| layout.node == parts.body)?;
            let rect = layout.rect;
            let NodeKind::Custom { props, .. } = &tree.get(parts.panel)?.kind else {
                return None;
            };
            Some(
                serde_json::json!({"label": props["label"], "x": rect.origin.x, "y": rect.origin.y,
                "width": rect.size.width, "height": rect.size.height}),
            )
        });
        serde_json::json!({"tooltip": tooltip,"popover": popover}).to_string()
    }

    /// Test/debug data and pointer geometry for the live combobox controls.
    pub fn debug_comboboxes(&self) -> String {
        let app = self.inner.borrow();
        app.comboboxes.debug(app.core.tree(), &app.layouts)
    }

    /// Test/debug chart data and input geometry from the live projection.
    pub fn debug_charts(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let rect = |rect: Rect| serde_json::json!({"x": rect.origin.x, "y": rect.origin.y, "width": rect.size.width, "height": rect.size.height});
        let charts: Vec<_> = app.layouts.iter().filter_map(|layout| {
            let NodeKind::Custom { type_name, props } = &tree.get(layout.node)?.kind else { return None; };
            if type_name != "chart" { return None; }
            let chart = mikui_core::components::chart::model(props)?;
            let plot = app.hit_tests.iter().find(|hit| hit.node == layout.node && hit.value_rect.is_none())?;
            let picker = app.hit_tests.iter().find(|hit| hit.node == layout.node && hit.value_rect.is_some()).map(|hit| rect(hit.rect));
            Some(serde_json::json!({"plot": rect(plot.rect), "picker": picker, "selected": chart.selected,
                "activeSeries": chart.active_series, "row": chart.data.categories()[chart.selected],
                "first": chart.data.categories()[0], "rtl": tree.direction(layout.node) == mikui_runtime::Direction::Rtl,
                "tooltip": props["tooltip_dismissed"] != true && chart.display.as_ref().is_some_and(|display| display.tooltip),
            }))
        }).collect();
        serde_json::to_string(&charts).unwrap_or_default()
    }

    /// Test/debug coordinates for the mounted canvas dropdown and submenu.
    pub fn debug_dropdown(&self) -> String {
        let app = self.inner.borrow();
        app.dropdowns.debug(&app.layouts)
    }

    /// Test/debug coordinates and live state of retained disclosure triggers.
    pub fn debug_disclosures(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let disclosures: Vec<_> = app
            .layouts
            .iter()
            .filter_map(|layout| {
                let NodeKind::Custom { type_name, props } = &tree.get(layout.node)?.kind else {
                    return None;
                };
                if type_name != "disclosure_trigger"
                    || (props["accordion"] != true && props["composed"] != true)
                {
                    return None;
                }
                let button = mikui_core::components::disclosure::button_presentation(props);
                let label = button
                    .as_ref()
                    .map(|button| {
                        button
                            .details
                            .as_ref()
                            .and_then(|details| details.accessible_name.as_deref())
                            .unwrap_or(&button.label)
                    })
                    .or_else(|| props["label"].as_str());
                Some(serde_json::json!({
                    "x": layout.rect.origin.x,
                    "y": layout.rect.origin.y,
                    "width": layout.rect.size.width,
                    "height": layout.rect.size.height,
                    "label": label,
                    "open": props["open"],
                    "disabled": props["disabled"],
                    "focused": app.interaction.focused_node == Some(layout.node),
                }))
            })
            .collect();
        serde_json::Value::Array(disclosures).to_string()
    }

    /// Test/debug geometry and state of live retained generic dialogs.
    pub fn debug_dialogs(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        use mikui_core::components::{alert_dialog, dialog};
        let bounds = |id| {
            app.layouts.iter().find(|layout| layout.node == id).map(|layout| {
            let rect = layout.rect;
            serde_json::json!({"x":rect.origin.x,"y":rect.origin.y,"width":rect.size.width,"height":rect.size.height})
        })
        };
        let dialogs: Vec<_> = app.layouts.iter().filter_map(|layout| {
            let id = layout.node;
            let panel = dialog::panel(tree, id)?;
            let NodeKind::Custom { props, .. } = &tree.get(id)?.kind else { return None; };
            let mut fields = Vec::new();
            let mut buttons = Vec::new();
            let mut scroll = None;
            for item in &app.layouts {
                if item.node == id || alert_dialog::trigger_for(tree, item.node) != Some(id) { continue; }
                match &tree.get(item.node)?.kind {
                    NodeKind::TextField(field) => fields.push(dialog_field_json(field, tree.focused_text_field() == Some(item.node), bounds(item.node))),
                    NodeKind::Button(button) => buttons.push(serde_json::json!({"label":button.label,"focused":app.interaction.focused_node == Some(item.node), "bounds":bounds(item.node)})),
                    NodeKind::ScrollArea(_) => scroll = Some(serde_json::json!({"bounds":bounds(item.node),"offset": app.interaction.scroll_offsets.get(&item.node).copied().unwrap_or_default()})),
                    _ => {}
                }
            }
            // The panel's own parts, in the order core builds them.
            let children = tree.get(panel).map_or(&[][..], |node| &node.children);
            let part = |index: usize| children.get(index).copied();
            let close = children.get(4).copied();
            Some(serde_json::json!({"title":props["title"],"trigger":bounds(id),"panel":bounds(panel),"open":props["open"],"closeButton":props["close_button"],"scroll":scroll,"buttons":buttons,"fields":fields,"triggerFocused":app.interaction.focused_node==Some(id),"rtl":tree.direction(id)==mikui_runtime::Direction::Rtl,
                "parts":{"title":part(0).and_then(bounds),"description":part(1).and_then(bounds),"body":part(2).and_then(bounds),"footer":part(3).and_then(bounds),"close":close.and_then(bounds)},
                "titleLines":painted_lines(&app, part(0)),"lines":painted_lines(&app, part(1)),
                "closeFocused":close.is_some() && app.interaction.focused_node==close,
                "radius":painted_radius(&app, panel),"closeRadius":close.and_then(|id| painted_radius(&app, id))}))
        }).collect();
        serde_json::to_string(&dialogs).unwrap_or_default()
    }

    /// Every text a frame paints, for browser checks: its box, its lines, and
    /// its lines when no width limits it.
    #[doc(hidden)]
    pub fn debug_texts(&self) -> String {
        self.inner.borrow_mut().keep_paint = true;
        CanvasApp::update(&self.inner, CanvasApp::rebuild_and_render);
        self.inner.borrow_mut().keep_paint = false;
        let app = self.inner.borrow();
        let fonts = [
            app.slug_font_id,
            app.slug_font_id_bold,
            app.slug_font_id_medium,
        ];
        let lines = |text: &mikui_graphics::Text| {
            mikui_graphics::debug_text_lines(text, app.text_system.as_ref(), fonts)
                .into_iter()
                .map(|(line, left, right)| serde_json::json!([line, left, right]))
                .collect::<Vec<_>>()
        };
        // The boxes that clip the current primitive, innermost last.
        let mut clips: Vec<Rect> = Vec::new();
        let mut transforms = vec![ActiveTransform::IDENTITY];
        let mut layers: Vec<f32> = Vec::new();
        let texts: Vec<_> = app
            .modal_paint
            .iter()
            .filter_map(|primitive| match primitive {
                Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                    clips.push(*rect);
                    None
                }
                Primitive::PopClip => {
                    clips.pop();
                    None
                }
                Primitive::PushTransform(local) => {
                    let active = transforms[transforms.len() - 1];
                    transforms.push(active.compose_local(*local));
                    None
                }
                Primitive::PopTransform => {
                    transforms.pop();
                    None
                }
                Primitive::PushLayer(layer) => {
                    layers.push(layer.opacity);
                    None
                }
                Primitive::PopLayer => {
                    layers.pop();
                    None
                }
                Primitive::Text(text) => {
                    let (at, size) = (text.rect.origin, text.rect.size);
                    let visible = text.style.color.a > 0.0
                        && clips.iter().all(|clip| {
                            at.x < clip.origin.x + clip.size.width
                                && at.x + size.width > clip.origin.x
                                && at.y < clip.origin.y + clip.size.height
                                && at.y + size.height > clip.origin.y
                        });
                    let mut unlimited = text.clone();
                    unlimited.rect.size.width = 1.0e5;
                    visible.then(|| {
                        let color = text.style.color;
                        let group: f32 = layers.iter().product();
                        serde_json::json!({"text":text.content,
                        "color":[color.r, color.g, color.b, color.a],
                        "opacity":transforms[transforms.len() - 1].opacity * group,
                        "size":text.style.font_size_px,
                        "weight":match text.style.weight {
                            mikui_graphics::FontWeight::Regular => 400,
                            mikui_graphics::FontWeight::Medium => 500,
                            mikui_graphics::FontWeight::Bold => 700,
                        },
                        "x":text.rect.origin.x,"y":text.rect.origin.y,
                        "width":text.rect.size.width,"height":text.rect.size.height,
                        "lines":lines(text),"unlimited":lines(&unlimited)})
                    })
                }
                _ => None,
            })
            .collect();
        serde_json::to_string(&texts).unwrap_or_default()
    }

    /// The lines and corner radius the last frame painted for a node of an
    /// open Drawer or Alert Dialog, for browser checks.
    #[doc(hidden)]
    pub fn debug_painted(&self, id: NodeId) -> String {
        let app = self.inner.borrow();
        serde_json::json!({
            "lines": painted_lines(&app, Some(id)),
            "radius": painted_radius(&app, id),
        })
        .to_string()
    }

    /// Test/debug: what the painter was given for each custom node, in layout
    /// order, as the quads inside its box after the transforms around them.
    /// The flag says whether they are blended in linear light.
    pub fn debug_painted_nodes(&self) -> (bool, Vec<(NodeId, Vec<serde_json::Value>)>) {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, mode)) = app.rebuild_scene() else {
                return (false, Vec::new());
            };
            let linear = mode == CanvasRenderMode::ReadableSrgb
                || matches!(app.renderer.color_space(), EmbeddedColorSpace::Linear);
            let nodes = app
                .layouts
                .iter()
                .filter(|layout| {
                    let node = app.core.tree().get(layout.node);
                    node.is_some_and(|node| matches!(node.kind, NodeKind::Custom { .. }))
                })
                .map(|layout| (layout.node, painted_quads(&scene.primitives, layout.rect)))
                .collect();
            (linear, nodes)
        })
    }

    /// Test/debug: each turning transform the painter was given, in paint
    /// order: its pivot and angle after the transforms around it, the middle
    /// and side lengths of what it turns and the colour of its first path.
    #[doc(hidden)]
    pub fn debug_painted_turns(&self) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            app.registry.debug_record_turns();
            let scene = app.rebuild_scene();
            let turns = app.registry.debug_take_turns();
            scene.map_or_else(Vec::new, |(scene, _)| {
                painted_turns(&scene.primitives, &turns)
            })
        })
    }

    /// Test/debug: what each text editor, and each character of a one-time
    /// code, was painted with. Colours are sRGB with linear alpha.
    #[doc(hidden)]
    pub fn debug_field_paint(&self) -> Vec<(NodeId, serde_json::Value)> {
        CanvasApp::update(&self.inner, |app| {
            app.registry.debug_record_field_paint();
            let _ = app.rebuild_scene();
            let rect = |r: Rect| [r.origin.x, r.origin.y, r.size.width, r.size.height];
            let style = |s: mikui_graphics::TextStyle| {
                serde_json::json!({
                    "size": s.font_size_px,
                    "line": s.line_height_px,
                    "weight": match s.weight {
                        mikui_graphics::FontWeight::Regular => 400,
                        mikui_graphics::FontWeight::Medium => 500,
                        mikui_graphics::FontWeight::Bold => 700,
                    },
                    "color": [s.color.r, s.color.g, s.color.b, s.color.a],
                })
            };
            let mut painted = app.registry.debug_take_field_paint();
            // Text painted over a covered field is what shows.
            for &(node, stand_in) in app.comboboxes.painted() {
                painted.retain(|&(covered, _)| covered != node);
                painted.push((node, stand_in));
            }
            painted
                .into_iter()
                .map(|(node, paint)| {
                    let caret = paint.caret;
                    let mut value = style(paint.text);
                    value["caret"] = serde_json::json!([caret.r, caret.g, caret.b, caret.a]);
                    value["placeholder"] = paint.placeholder.map(style).into();
                    value["textRect"] = serde_json::json!(rect(paint.text_rect));
                    value["caretX"] = paint.caret_rect.map(|r| r.origin.x).into();
                    (node, value)
                })
                .collect()
        })
    }

    /// Test/debug: for each custom node in layout order, its box, its hit
    /// rects, whether it has the focus, and every shape painted on or around
    /// it, with the transforms and layers in effect.
    pub fn debug_painted_shapes(&self) -> Vec<(NodeId, serde_json::Value)> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            let json = |rect: Rect| {
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ]
            };
            app.layouts
                .iter()
                .filter(|layout| {
                    let node = app.core.tree().get(layout.node);
                    node.is_some_and(|node| matches!(node.kind, NodeKind::Custom { .. }))
                })
                .map(|layout| {
                    let hits: Vec<_> = app
                        .hit_tests
                        .iter()
                        .filter(|hit| hit.node == layout.node)
                        .map(|hit| json(hit.rect))
                        .collect();
                    let value = serde_json::json!({
                        "box": json(layout.rect),
                        "hits": hits,
                        "focused": app.interaction.focused_node == Some(layout.node),
                        "shapes": painted_shapes(&scene.primitives, layout.rect, false),
                    });
                    (layout.node, value)
                })
                .collect()
        })
    }

    /// Test/debug: for each node with the class token `class`, in layout order,
    /// its box, the shapes painted on or around it, and the first custom node
    /// inside it with that node's hit rects and focus.
    pub fn debug_painted_views(&self, class: &str) -> Vec<(NodeId, serde_json::Value)> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            let tree = app.core.tree();
            let json = |rect: Rect| {
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ]
            };
            app.layouts
                .iter()
                .filter_map(|layout| {
                    let node = tree.get(layout.node)?;
                    let mut tokens = node.class.raw().split_whitespace();
                    tokens.any(|token| token == class).then_some(())?;
                    let mut pending = vec![layout.node];
                    let control = std::iter::from_fn(|| {
                        let id = pending.pop()?;
                        pending.extend(tree.get(id)?.children.iter().rev().copied());
                        Some(id)
                    })
                    .find_map(|id| match &tree.get(id)?.kind {
                        NodeKind::Custom { props, .. } => Some((id, props.clone())),
                        _ => None,
                    })?;
                    let hits: Vec<_> = app
                        .hit_tests
                        .iter()
                        .filter(|hit| hit.node == control.0)
                        .map(|hit| json(hit.rect))
                        .collect();
                    let value = serde_json::json!({
                        "box": json(layout.rect),
                        "props": control.1,
                        "hits": hits,
                        "focused": app.interaction.focused_node == Some(control.0),
                        "shapes": painted_shapes(&scene.primitives, layout.rect, false),
                    });
                    Some((layout.node, value))
                })
                .collect()
        })
    }

    /// Test/debug: for each Tabs, the boxes of its parts and everything painted
    /// around it, in paint order.
    pub fn debug_painted_tabs(&self) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, mode)) = app.rebuild_scene() else {
                return Vec::new();
            };
            let linear = mode == CanvasRenderMode::ReadableSrgb
                || matches!(app.renderer.color_space(), EmbeddedColorSpace::Linear);
            tabs_report::report(app, &scene.primitives, linear)
        })
    }

    /// Test/debug: each Button in the tree's order, with its box, its hit rects,
    /// whether it is disabled or has the focus, and every shape painted on or
    /// around it.
    pub fn debug_painted_buttons(&self) -> Vec<serde_json::Value> {
        self.debug_painted_controls(|kind| match kind {
            NodeKind::Button(button) => Some(button.disabled),
            _ => None,
        })
    }

    /// Test/debug: each Badge, as [`Self::debug_painted_buttons`] reports a
    /// Button.
    #[doc(hidden)]
    pub fn debug_painted_badges(&self) -> Vec<serde_json::Value> {
        self.debug_painted_controls(|kind| match kind {
            NodeKind::Custom { type_name, .. } if type_name == "badge" => Some(false),
            _ => None,
        })
    }

    /// Each node `disabled` answers for, which says whether it is disabled.
    fn debug_painted_controls(
        &self,
        disabled: impl Fn(&NodeKind) -> Option<bool>,
    ) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            let json = |rect: Rect| {
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ]
            };
            // In the tree's order: the layouts follow the painting, which
            // draws a focused segment last.
            let tree = app.core.tree();
            tree.nodes()
                .filter_map(|node| {
                    let layout = app.layouts.iter().find(|layout| layout.node == node.id)?;
                    let disabled = disabled(&node.kind)?;
                    let hits: Vec<_> = app
                        .hit_tests
                        .iter()
                        .filter(|hit| hit.node == layout.node)
                        .map(|hit| json(hit.rect))
                        .collect();
                    Some(serde_json::json!({
                        "box": json(layout.rect),
                        "hits": hits,
                        "disabled": disabled,
                        "focused": app.interaction.focused_node == Some(layout.node),
                        "shapes": painted_shapes(&scene.primitives, layout.rect, true),
                    }))
                })
                .collect()
        })
    }

    /// Test/debug: for each Slider, its parts, each with its box, its hit
    /// rects, whether it has the focus and every shape painted on or around it.
    pub fn debug_painted_sliders(&self) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            let tree = app.core.tree();
            let slot = |id| view_input::attribute_ref(tree, id, "data-slot");
            let children = |id| tree.get(id).map_or(&[][..], |node| &node.children);
            let json = |rect: Rect| {
                [
                    rect.origin.x,
                    rect.origin.y,
                    rect.size.width,
                    rect.size.height,
                ]
            };
            let part = |id: NodeId| {
                let layout = app.layouts.iter().find(|layout| layout.node == id)?;
                let hits: Vec<_> = app
                    .hit_tests
                    .iter()
                    .filter(|hit| hit.node == id)
                    .map(|hit| json(hit.rect))
                    .collect();
                Some(serde_json::json!({
                    "box": json(layout.rect),
                    "hits": hits,
                    "focused": app.interaction.focused_node == Some(id),
                    "shapes": painted_shapes(&scene.primitives, layout.rect, false),
                }))
            };
            app.layouts
                .iter()
                .filter(|layout| slot(layout.node) == Some("slider"))
                .filter_map(|layout| {
                    let control = *children(layout.node).first()?;
                    let of = |id, name| {
                        children(id)
                            .iter()
                            .copied()
                            .filter(move |&child| slot(child) == Some(name))
                    };
                    let track = of(control, "slider-track").next()?;
                    let thumbs: Vec<_> = of(control, "slider-thumb").collect();
                    // For each thumb, the thumb a pointer meets at its middle.
                    let top: Vec<_> = thumbs
                        .iter()
                        .map(|&id| {
                            let rect = app.layouts.iter().find(|layout| layout.node == id)?.rect;
                            let at = rect.center();
                            let found =
                                hit_test(&app.hit_tests, at)
                                    .map(|hit| hit.node)
                                    .or_else(|| {
                                        mikui_graphics::slider_input::disabled_thumb_at(
                                            tree,
                                            &app.hit_tests,
                                            at,
                                        )
                                    })?;
                            thumbs.iter().position(|&thumb| thumb == found)
                        })
                        .collect();
                    Some(serde_json::json!({
                        "top": top,
                        "label": view_input::attribute_ref(tree, *thumbs.first()?, "aria-label"),
                        "root": part(layout.node)?,
                        "control": part(control)?,
                        "track": part(track)?,
                        "range": part(of(track, "slider-range").next()?)?,
                        "thumbs": thumbs.iter().filter_map(|&id| part(id)).collect::<Vec<_>>(),
                    }))
                })
                .collect()
        })
    }

    /// Test/debug: for each Card, its box, the boxes of its parts and every
    /// shape painted for it, with the clips in effect.
    pub fn debug_painted_cards(&self) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            card_report::painted_cards(app.core.tree(), &app.layouts, &scene.primitives)
        })
    }

    /// Test/debug: for each Table, the boxes of its parts and every shape
    /// painted for it, with the clips in effect.
    #[doc(hidden)]
    pub fn debug_painted_tables(&self) -> Vec<serde_json::Value> {
        CanvasApp::update(&self.inner, |app| {
            let Some((scene, _)) = app.rebuild_scene() else {
                return Vec::new();
            };
            table_report::painted_tables(app.core.tree(), &app.layouts, &scene.primitives)
        })
    }

    /// Test/debug coordinates for live Alert Dialog triggers, panels and controls.
    pub fn debug_alert_dialogs(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let rect = |id| {
            app.layouts.iter().find(|layout| layout.node == id).map(|layout| {
            let rect = layout.rect;
            serde_json::json!({"x": rect.origin.x, "y": rect.origin.y, "width": rect.size.width, "height": rect.size.height})
        })
        };
        let entries: Vec<_> = app
            .layouts
            .iter()
            .filter_map(|layout| {
                let trigger = tree.get(layout.node)?;
                let NodeKind::Custom { type_name, props } = &trigger.kind else {
                    return None;
                };
                if type_name != "alert_dialog_trigger" {
                    return None;
                }
                use mikui_core::components::alert_dialog;
                let wrapper = tree.get(trigger.parent?)?;
                let panel = *wrapper.children.get(1)?;
                let focused = app.interaction.focused_node;
                let focus = [
                    ("trigger", Some(layout.node)),
                    ("cancel", alert_dialog::cancel_button_id(tree, layout.node)),
                    ("action", alert_dialog::action_button_id(tree, layout.node)),
                    ("link", alert_dialog::description_link_id(tree, layout.node)),
                ]
                .into_iter()
                .find(|&(_, id)| id.is_some() && id == focused)
                .map(|(name, _)| name);
                // What the last frame painted: the lines of each text, and
                // the footer's top edge.
                let lines = |id: Option<NodeId>| painted_lines(&app, id);
                let children = tree.get(panel).map_or(&[][..], |node| &node.children);
                let media = children.iter().copied().skip(4).find(|&id| {
                    tree.get(id)
                        .is_some_and(|node| matches!(node.kind, NodeKind::View(_)))
                });
                let icon = media.and_then(|id| tree.get(id)?.children.first().copied());
                let footer = app
                    .layouts
                    .iter()
                    .find(|layout| layout.node == panel)
                    .and_then(|layout| {
                        app.modal_paint
                            .iter()
                            .find_map(|primitive| match primitive {
                                Primitive::Quad(quad)
                                    if quad.rect.origin.x == layout.rect.origin.x
                                        && quad.rect.size.width == layout.rect.size.width
                                        && quad.corner_radii.top_left == 0.0
                                        && quad.corner_radii.bottom_left > 0.0 =>
                                {
                                    Some(quad.rect.origin.y)
                                }
                                _ => None,
                            })
                    });
                Some(serde_json::json!({
                    "title": children.first().copied().and_then(rect),
                    "titleLines": lines(children.first().copied()),
                    "description": children.get(1).copied().and_then(rect),
                    "lines": lines(children.get(1).copied()),
                    "media": media.and_then(rect),
                    "icon": icon.and_then(rect),
                    "footer": footer,
                    "focus": focus,
                    "trigger": rect(layout.node),
                    "panel": rect(panel),
                    "cancel": alert_dialog::cancel_button_id(tree, layout.node).and_then(rect),
                    "action": alert_dialog::action_button_id(tree, layout.node).and_then(rect),
                    "link": alert_dialog::description_link_id(tree, layout.node).and_then(rect),
                    "label": props["label"],
                    "open": props["open"],
                }))
            })
            .collect();
        serde_json::Value::Array(entries).to_string()
    }

    /// Storage mode used by the most recently presented frame.
    pub fn active_render_mode(&self) -> CanvasRenderMode {
        self.inner.borrow().active_render_mode
    }

    /// Test/debug: show transitions at `milliseconds` of a clock the test
    /// moves, or at the browser's time again.
    pub fn debug_set_motion_time(&self, milliseconds: Option<f64>) {
        CanvasApp::update(&self.inner, |app| {
            app.motion_time_ms = milliseconds.filter(|time| time.is_finite());
            app.rebuild_and_render();
        });
    }

    /// Test/debug: whether a transition asks for another frame.
    pub fn debug_motion_running(&self) -> bool {
        self.inner.borrow().registry.motion_running()
    }

    /// Advance animated paint, or restore a static frame for reduced motion.
    pub fn set_animation_time(&self, seconds: Option<f32>) {
        CanvasApp::update(&self.inner, |app| {
            app.registry.set_animation_time(seconds);
            app.rebuild_and_render();
        });
    }

    /// Draw built-in spinners at the host animation clock's current angle.
    /// Hosts should pause frame requests for hidden or reduced-motion views.
    pub fn set_spinner_rotation(&self, radians: f32) {
        CanvasApp::update(&self.inner, |app| {
            app.registry.set_spinner_rotation(radians);
            app.rebuild_and_render();
        });
    }

    /// Swap the active [`WgpuTheme`] and redraw. `mikui-graphics` has no
    /// built-in light/dark pair — the caller supplies whichever
    /// [`WgpuTheme`] its own UI toggle selected.
    pub fn set_theme(&self, theme: WgpuTheme) {
        CanvasApp::update(&self.inner, |app| app.set_theme(theme));
    }

    /// Test/debug introspection only — whether a node is currently
    /// pressed, awaiting pointer or keyboard release. Exists so a browser smoke
    /// test can assert pointer-input edge cases (a tap with no preceding
    /// `pointermove`, a non-primary-button press that must *not* arm
    /// anything) deterministically, without reading back WebGPU canvas
    /// pixels — unreliable even for a visibly-rendered frame (see
    /// `examples/shadcn-parity/webgpu-smoke.mjs`'s own note on this). Not
    /// part of this module's actual rendering/input contract.
    pub fn debug_is_armed(&self) -> bool {
        let app = self.inner.borrow();
        app.pointer.armed().is_some()
            || app.links.armed().is_some()
            || app.key_pressed_button.is_some()
    }

    /// Test/debug introspection only — sum of every tracked `ScrollArea`'s
    /// current offset. A caller with more than one live `ScrollArea` that
    /// needs to tell them apart reads `WalkOutput::scroll_offsets`
    /// (host-side) by node id instead. Exists for the same reason
    /// [`Self::debug_is_armed`] does: a WebGPU canvas's pixels aren't a
    /// reliable thing to read back from outside the page to assert a
    /// wheel-scroll regression against.
    pub fn debug_scroll_offset_sum(&self) -> f32 {
        self.inner
            .borrow()
            .interaction
            .scroll_offsets
            .values()
            .sum()
    }

    /// Clamped offset of one scrollable element in the last frame.
    pub fn debug_scroll_offset(&self, id: NodeId) -> f32 {
        self.inner
            .borrow()
            .interaction
            .scroll_offsets
            .get(&id)
            .copied()
            .unwrap_or_default()
    }

    /// Test/debug: the horizontal offset of a scroll area, from its inline start.
    #[doc(hidden)]
    pub fn debug_scroll_offset_x(&self, id: NodeId) -> f32 {
        self.inner
            .borrow()
            .interaction
            .scroll_offsets_x
            .get(&id)
            .copied()
            .unwrap_or_default()
    }

    /// Test/debug introspection only — whether a Slug font is currently
    /// selected (#374): `true` once [`mount`]'s caller passed a registered
    /// `FontId`, meaning component text routes through real SFNT glyphs
    /// instead of `BitmapTextSystem`'s 5×7 bitmap cells. Exists for the
    /// same reason [`Self::debug_is_armed`] does — this is cheap,
    /// synchronous, deterministic state, unlike a WebGPU canvas's actual
    /// pixels.
    pub fn debug_has_slug_font(&self) -> bool {
        self.inner.borrow().slug_font_id.is_some()
    }

    /// Test/debug: the scrollbars of one more frame, as the painter drew them:
    /// for each scroll area the box it scrolls, its track and its thumb.
    #[doc(hidden)]
    pub fn debug_scrollbars(&self) -> String {
        CanvasApp::update(&self.inner, |app| {
            let painted = mikui_graphics::components::painted_scroll_bars(|| {
                app.rebuild_scene();
            });
            let json = |rect: Rect| {
                serde_json::json!({
                    "x": rect.origin.x, "y": rect.origin.y,
                    "width": rect.size.width, "height": rect.size.height,
                })
            };
            let bars: Vec<_> = painted
                .iter()
                .map(|(_, bar)| {
                    serde_json::json!({
                        "box": json(bar.viewport_rect),
                        "track": json(bar.track_rect),
                        "thumb": json(bar.thumb_rect),
                    })
                })
                .collect();
            serde_json::Value::from(bars).to_string()
        })
    }

    /// Debug counter for Slug GPU buffer bytes allocated by the last submitted
    /// frame, via [`mikui_graphics::EmbeddedRenderer::last_frame_slug_bytes`].
    /// Component paths and glyphs both contribute, so this counter can be
    /// nonzero when [`Self::debug_has_slug_font`] is false.
    pub fn debug_last_frame_slug_bytes(&self) -> usize {
        let app = self.inner.borrow();
        match (&app.readable, app.active_render_mode) {
            (Some(readable), CanvasRenderMode::ReadableSrgb) => &readable.renderer,
            _ => &app.renderer,
        }
        .last_frame_slug_bytes()
    }

    /// Test/debug introspection only — whether the keyboard Tab-focus
    /// cycle (#391) currently sits on a node, i.e.
    /// [`CanvasApp::focused_node`] is `Some`. Exists for the same reason
    /// [`Self::debug_is_armed`] does: a real end-to-end smoke test can
    /// drive a `keydown` Tab event and assert this flipped `true` with no
    /// unreliable WebGPU pixel readback involved — confirming the
    /// internal `focus_ring_color` rendering (#388) actually has a live
    /// `focused_node` reaching it, independent of whether the ring is
    /// visually correct on screen.
    pub fn debug_focused_node_is_some(&self) -> bool {
        self.inner.borrow().interaction.focused_node.is_some()
    }

    /// Test/debug identity of the control reached by keyboard focus.
    pub fn debug_focused_control(&self) -> String {
        let app = self.inner.borrow();
        let Some(node) = app
            .interaction
            .focused_node
            .and_then(|id| app.core.tree().get(id))
        else {
            return String::new();
        };
        match &node.kind {
            NodeKind::Button(button) => {
                let label = button
                    .details
                    .as_ref()
                    .and_then(|d| d.accessible_name.as_deref())
                    .unwrap_or(&button.label);
                if view_input::attribute_ref(app.core.tree(), node.id, "aria-invalid")
                    == Some("true")
                {
                    format!("Invalid Button: {label}")
                } else {
                    format!("Button: {label}")
                }
            }
            NodeKind::TextField(field) if field.invalid => {
                format!("Invalid TextField: {}", field.placeholder)
            }
            NodeKind::TextField(field) => format!("TextField: {}", field.placeholder),
            NodeKind::ScrollArea(_) => "ScrollArea".into(),
            NodeKind::View(_)
                if mikui_core::components::tabs::part(app.core.tree(), node.id).is_some() =>
            {
                let tree = app.core.tree();
                let role = view_input::attribute_ref(tree, node.id, "role").unwrap_or("View");
                let said = mikui_runtime::tree_access_semantics(tree, node);
                let name = mikui_runtime::declared_access_semantics(tree, node, said)
                    .and_then(|said| said.name)
                    .unwrap_or_default();
                format!("{role}: {name}")
            }
            NodeKind::View(_) if view_input::may_hold_focus(app.core.tree(), node.id) => {
                let tree = app.core.tree();
                let role = view_input::attribute_ref(tree, node.id, "role").unwrap_or("View");
                let label = view_input::attribute_ref(tree, node.id, "aria-label").unwrap_or("");
                format!("{role}: {label}")
            }
            NodeKind::View(_) if node.class.scrolls_horizontally() => "Horizontal scroll".into(),
            NodeKind::Custom { type_name, props } => match type_name.as_str() {
                "command_query" => {
                    format!("Command: {}", props["query"].as_str().unwrap_or_default())
                }
                "toggle_button" => format!(
                    "ToggleButton: {}",
                    props["label"].as_str().unwrap_or_default()
                ),
                "toggle" if props["checked"].as_bool() == Some(true) => "Toggle: checked".into(),
                "toggle" => "Toggle: unchecked".into(),
                "checkbox" if props["indeterminate"].as_bool() == Some(true) => {
                    "Checkbox: indeterminate".into()
                }
                "checkbox" if props["checked"].as_bool() == Some(true) => {
                    "Checkbox: checked".into()
                }
                "checkbox" => "Checkbox: unchecked".into(),
                "radio_group" => "RadioGroup".into(),
                "textarea"
                    if props["value"]
                        .as_str()
                        .is_some_and(|value| !value.is_empty()) =>
                {
                    "Textarea: filled".into()
                }
                "textarea" => "Textarea: empty".into(),
                "select" => "Select".into(),
                "disclosure_trigger" | "context_menu_trigger" | "alert_dialog_trigger" => {
                    let control = match type_name.as_str() {
                        "disclosure_trigger" => "Disclosure",
                        "context_menu_trigger" => "Context Menu",
                        _ => "Alert Dialog",
                    };
                    format!(
                        "{control}: {}",
                        mikui_core::components::disclosure::active_label(props)
                    )
                }
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    /// Bounds of the last matching painted value area in logical pixels.
    pub fn debug_value_bounds(&self, id: NodeId) -> Option<[f32; 4]> {
        let app = self.inner.borrow();
        let rect = app
            .hit_tests
            .iter()
            .rev()
            .find(|hit| hit.node == id)?
            .value_rect?;
        Some([
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ])
    }

    /// Test/debug layout center of the focused control in canvas CSS pixels.
    pub fn debug_focused_control_center(&self) -> Option<[f32; 2]> {
        let app = self.inner.borrow();
        let id = app.interaction.focused_node?;
        let rect = app.layouts.iter().find(|layout| layout.node == id)?.rect;
        Some([
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        ])
    }

    /// Test/debug: the focused node, and the node that shows the focus ring.
    #[doc(hidden)]
    pub fn debug_focus(&self) -> (Option<NodeId>, Option<NodeId>) {
        let app = self.inner.borrow();
        let ring = app.interaction.ring_focus(app.core.tree());
        (app.interaction.focused_node, ring)
    }

    /// Smoke-test snapshot of the first hit-testable context menu trigger.
    pub fn debug_context_menu(&self) -> String {
        let app = self.inner.borrow();
        let tree = app.core.tree();
        let rich: Vec<_> = app.layouts.iter().filter_map(|layout| {
            let NodeKind::Custom { type_name, props } = &tree.get(layout.node)?.kind else { return None };
            if type_name != mikui_core::components::context_menu::RICH_CONTEXT_TRIGGER { return None; }
            let rect = layout.rect;
            Some(serde_json::json!({"label":props["label"],"x":rect.origin.x,"y":rect.origin.y,
                "width":rect.size.width,"height":rect.size.height,"focused": app.interaction.focused_node == Some(layout.node),
                "open": app.dropdowns.is_open_on(layout.node)}))
        }).collect();
        if !rich.is_empty() {
            return serde_json::json!({"contexts":rich}).to_string();
        }
        app.hit_tests
            .iter()
            .find(|hit| {
                matches!(
                    tree.get(hit.node).map(|node| &node.kind),
                    Some(NodeKind::Custom { type_name, .. }) if type_name == "context_menu_trigger"
                )
            })
            .map_or_else(
                || "null".into(),
                |hit| {
                    let center = hit.rect.center();
                    serde_json::json!({
                        "x": center.x,
                        "y": center.y,
                        "focused": app.interaction.focused_node == Some(hit.node),
                        "open": mikui_core::components::is_context_menu_open(tree, hit.node),
                    })
                    .to_string()
                },
            )
    }

    /// Test/debug introspection only (#484 review round 3) — the active
    /// theme's own canvas-background clear color, as `"r,g,b,a"` (each an
    /// `f32` in `0.0..=1.0`; see [`CanvasApp::render`]'s own
    /// `self.theme.tokens.surface` read). A WebGPU canvas's actual
    /// *pixels* aren't reliably readable from outside the page (same
    /// rationale as [`Self::debug_is_armed`]'s own doc) — this is the
    /// theme state that clear color is painted from, readable
    /// synchronously instead, so a smoke test can confirm the canvas's
    /// own active theme (not just the DOM's `.dark` class) actually
    /// followed a theme-toggle postMessage end-to-end.
    pub fn debug_background_color(&self) -> String {
        let c = self.inner.borrow().theme.tokens.surface;
        format!("{},{},{},{}", c.r, c.g, c.b, c.a)
    }

    /// Test/debug + fixture trigger (#385) — opens
    /// `CanvasApp::confirm_dialog` with `message`, centered in this
    /// canvas's currently *visible* region (review round 11: not the
    /// full logical size — see `CanvasApp::visible_viewport`'s own
    /// doc for why). Not part of this module's own production input
    /// contract (nothing else in this crate ever calls
    /// [`mikui_graphics::confirm_dialog::ConfirmDialogController::open`] on
    /// its own behalf — see that field's own doc) — this, and the
    /// `shadcn-parity` fixture's `?testConfirmDialog=1` scenario that
    /// calls it, are this PR's own proof that the wiring underneath
    /// actually fires for real DOM events once a dialog is open.
    ///
    /// Review round 14, #385: also moves real DOM keyboard focus onto the
    /// canvas, same as `CanvasApp::handle_text_field_focus_click`'s own
    /// `.focus()` call. A browser never routes `keydown`/`keyup` to a
    /// `<canvas>` that isn't the active element — whatever else on the
    /// page happened to be focused when this opened would otherwise go on
    /// receiving them instead, with the now-visible modal unable to react
    /// to Escape/Tab/Enter at all. `.focus()` runs *after* `app`'s own
    /// borrow is dropped, not inside the block above: it fires the
    /// canvas's own DOM `focus` event (so `CanvasApp::on_canvas_focus`)
    /// synchronously, and that listener's own closure re-borrows this same
    /// `Rc<RefCell<CanvasApp>>` — calling it while still holding `app`
    /// here would be the exact reentrant-double-borrow hazard
    /// `handle_text_field_focus_click`'s own doc describes, just with no
    /// matching guard on this call path to decline it.
    pub fn debug_open_confirm_dialog(&self, message: &str) {
        let canvas = CanvasApp::update(&self.inner, |app| {
            let viewport = app.visible_viewport();
            app.key_pressed_button = None;
            app.confirm_dialog.open(message, viewport);
            app.rebuild_and_render();
            app.canvas.clone()
        });
        let _ = canvas.focus();
    }

    /// Test/debug introspection only — mirrors [`Self::debug_is_armed`]'s
    /// own rationale: whether `CanvasApp::confirm_dialog` is currently
    /// open, readable synchronously instead of off a WebGPU canvas's own
    /// unreliable pixels.
    pub fn debug_confirm_dialog_is_open(&self) -> bool {
        self.inner.borrow().confirm_dialog.is_open()
    }

    /// Test/debug introspection only — `"ok"`/`"cancel"`/`""` for
    /// whichever control `CanvasApp::confirm_dialog`'s own Tab-focus
    /// trap currently sits on (or no dialog open / nothing focused yet).
    /// A JSON/boolean-only return would need a second call to tell
    /// "closed" apart from "open but unfocused" — a single sentinel
    /// string keeps a smoke test's `webgpu-smoke.mjs` assertion to one
    /// read.
    pub fn debug_confirm_dialog_trapped_focus(&self) -> String {
        self.inner
            .borrow()
            .confirm_dialog
            .debug_trapped_focus_label()
    }

    /// Test/debug introspection only — `"ok"`/`"cancel"`/`""` for
    /// `CanvasApp::confirm_dialog`'s own
    /// [`mikui_graphics::confirm_dialog::ConfirmDialogController::
    /// debug_result_label`]; see that method's own doc for why this
    /// reads rather than drains.
    pub fn debug_confirm_dialog_result(&self) -> String {
        self.inner.borrow().confirm_dialog.debug_result_label()
    }

    /// Test/debug introspection only (#385 review round 3) — whether
    /// `confirm_dialog` is stuck believing it still owns an in-flight
    /// pointer gesture even though it's already closed; see
    /// `mikui_graphics::confirm_dialog::ConfirmDialogController::
    /// debug_gesture_owned_after_close`'s own doc. `on_pointer_move`'s own
    /// recovery (a move reporting no buttons held) is what's supposed to
    /// clear this back to `false` without this method's help — it exists
    /// purely so a test can observe the stuck state directly rather than
    /// inferring it indirectly from whether some *other* input got
    /// swallowed.
    pub fn debug_confirm_dialog_gesture_owned_after_close(&self) -> bool {
        self.inner
            .borrow()
            .confirm_dialog
            .debug_gesture_owned_after_close()
    }

    /// Test/debug introspection only (#385 review round 6) — see
    /// `mikui_graphics::confirm_dialog::ConfirmDialogController::
    /// debug_ok_rect_csv`'s own doc. Empty string (rather than a panic)
    /// before `canvas_start` has mounted, same convention as
    /// `debug_is_armed`.
    pub fn debug_confirm_dialog_ok_rect(&self) -> String {
        self.inner.borrow().confirm_dialog.debug_ok_rect_csv()
    }
}

/// Mount a WebGPU canvas app (#277): negotiate a WebGPU adapter/device
/// against `canvas`, wire resize/device-pixel-ratio tracking and
/// pointer/wheel input, and render `core` through `mikui-graphics`'s
/// `EmbeddedRenderer` pipeline. `registry` is the same
/// `WgpuRendererRegistry` a native `WgpuApp::with_app_tree` caller would
/// pass — custom components dispatch identically on both paths.
///
/// **Behavior note (#374 review round 5):** every render may write a
/// taller inline CSS `height` onto `canvas` — see
/// [`CanvasApp::rebuild_and_render`]'s doc comment — whenever `core`'s
/// mounted content needs more room than `canvas`'s current layout box
/// gives it, so the element grows to fit instead of clipping or needing
/// its own scroll chrome. This write only overrides the caller's own
/// stylesheet `height`, not `min-height` (which keeps applying as a
/// floor on top of it) — the caller's CSS should pair a definite
/// `height` (never `auto`, never `min-height` alone with nothing else —
/// see `rebuild_and_render`'s doc comment for why) with a `min-height`
/// of the same value, matching
/// `examples/shadcn-parity/webgpu.html`'s own `#mikui-canvas` rule, so
/// the canvas both avoids that method's auto-height loop on the very
/// first render *and* still grows back toward a taller viewport on a
/// later resize even after this grow-only write has pinned its `height`
/// below that.
///
/// `text_system`/`slug_font_id` (#374) are the same pair the native
/// `WgpuApp::with_app_tree_and_text_system` + `set_slug_font_id` take: pass
/// [`mikui_text::BitmapTextSystem::new()`] and `None` for the pre-#374
/// bitmap-only default, or a [`mikui_text::CompositeTextSystem`] with a
/// registered SFNT face + that face's `FontId` to route component text
/// through the Slug lane instead (see `examples/shadcn-parity`'s
/// `canvas_demo` module). `slug_font_id` must already be registered on
/// `text_system` — this function does not validate that pairing itself,
/// same contract as `WgpuApp::set_slug_font_id`'s own doc.
///
/// `slug_font_id_bold` (#434) is the optional bold-weight counterpart:
/// `Some(bold_id)` routes any component text whose class resolved to
/// `font-semibold`/`font-bold` through that registered face instead of
/// `slug_font_id`'s own (regular) one; `None` keeps every weight on the
/// regular face (the pre-#434 behavior). Same already-registered-on-
/// `text_system` contract as `slug_font_id`.
///
/// `slug_font_id_medium` (#434) is the same optional counterpart for
/// `FontWeight::Medium` — the weight a themed `Button` label always
/// resolves to (shadcn renders Button labels at `font-weight: 500`
/// unconditionally, not via a class). `Some(medium_id)` routes Button
/// labels through that registered face; `None` falls back to
/// `slug_font_id`'s own (regular) face.
///
/// A canvas whose device the browser takes away asks for a new one and draws
/// again with its state kept. When none can be had, it dispatches a
/// cancellable, bubbling `mikui-graphics-lost` event, with the reason as
/// `detail`, and shows a plain message unless the event was cancelled. An
/// adapter that refuses a device at mount is asked again before this returns.
///
/// Returns [`CanvasError`] when no WebGPU adapter/device is available —
/// the Rust-side half of ADR 0013's unsupported-WebGPU contract. The
/// caller is expected to have already checked `navigator.gpu` in JS before
/// invoking this at all (see `examples/shadcn-parity/webgpu.html`); this
/// covers the case where `navigator.gpu` exists but no real adapter does
/// (a blocklisted GPU, a headless browser).
#[allow(clippy::too_many_arguments)] // #434 added `slug_font_id_medium`; every argument is load-bearing mount state, same escape hatch as `walker::render_view`/`components::button`.
pub async fn mount(
    canvas: HtmlCanvasElement,
    core: mikui_core::components::Mikui,
    registry: WgpuRendererRegistry,
    theme: WgpuTheme,
    text_system: Box<dyn TextSystem>,
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
) -> Result<CanvasHandle, CanvasError> {
    mount_with_render_mode(
        canvas,
        core,
        registry,
        theme,
        text_system,
        slug_font_id,
        slug_font_id_bold,
        slug_font_id_medium,
        CanvasRenderMode::Direct,
    )
    .await
}

/// Mounts a canvas as in [`mount`] with an explicit color storage policy.
///
/// [`CanvasRenderMode::ReadableSrgb`] uses single-sample sRGB storage for the
/// whole frame. Shaders output linear color and blending happens in linear
/// light. The present shader samples the decoded texture and encodes RGB once
/// for the canvas's plain UNORM SDR sRGB surface.
///
/// An unsupported surface or attachment falls back to [`CanvasRenderMode::Direct`].
/// A non-opaque theme surface or a scene requiring explicit opacity layers
/// also uses direct rendering for that frame. Set an opaque theme's surface
/// with `theme.tokens.surface = theme.tokens.surface.with_alpha(1.0)` to use
/// the built-in dark palette on this path. Theme changes can restore sRGB
/// rendering. The canvas keeps its existing alpha configuration and backdrop
/// policy, including skipping backdrop blur. Use
/// [`CanvasHandle::active_render_mode`] to see which path was used.
#[allow(clippy::too_many_arguments)] // The mount arguments plus the storage policy.
pub async fn mount_with_render_mode(
    canvas: HtmlCanvasElement,
    core: mikui_core::components::Mikui,
    registry: WgpuRendererRegistry,
    theme: WgpuTheme,
    text_system: Box<dyn TextSystem>,
    slug_font_id: Option<FontId>,
    slug_font_id_bold: Option<FontId>,
    slug_font_id_medium: Option<FontId>,
    render_mode: CanvasRenderMode,
) -> Result<CanvasHandle, CanvasError> {
    // Said once for each script, and only by a development build.
    text_system.set_missing_glyph_hook(std::sync::Arc::new(|missing| {
        let message = crate::font_notice::missing_font_message(missing.script);
        web_sys::console::warn_1(&message.into());
    }));
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|err| CanvasError(format!("creating the WebGPU surface failed: {err}")))?;
    let source = device::Source {
        instance,
        surface: Rc::new(surface),
        canvas: canvas.clone(),
        mode: render_mode,
        fonts: [slug_font_id, slug_font_id_bold, slug_font_id_medium],
    };
    let graphics = device::Graphics::new(&source);
    let surface = source.surface.clone();
    let device::Built {
        device,
        queue,
        config,
        renderer,
        readable,
        scrim_target_supported,
    } = device::first(source)
        .await
        .map_err(|failure| CanvasError(failure.to_string()))?;

    let rect = canvas.get_bounding_client_rect();
    let device_pixel_ratio = web_sys::window()
        .map(|w| w.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(0.0001);
    let css_width = rect.width().max(1.0);
    let css_height = rect.height().max(1.0);
    // Clamped to the device's limits, as `CanvasApp::resize` does later.
    let (physical_width, physical_height) = (config.width, config.height);
    surface.configure(&device, &config);

    canvas.set_width(physical_width);
    canvas.set_height(physical_height);
    // #372: a plain `<canvas>` is never keyboard-focusable on its own — a
    // nonnegative `tabIndex` is what makes it a valid target for the
    // `keydown` listener `wire_listeners` attaches below, and for the
    // `.focus()` call `CanvasApp::handle_text_field_focus_click` makes once
    // a click actually focuses a `TextField`.
    canvas.set_tab_index(0);

    let app = CanvasApp {
        canvas: canvas.clone(),
        inputs: text_input::CanvasTextInputs::default(),
        surface,
        graphics,
        device,
        queue,
        config,
        renderer,
        readable,
        scrim_present: None,
        scrim_target_supported,
        scrim_backdrop: None,
        active_render_mode: CanvasRenderMode::Direct,
        core,
        retired: Retired::default(),
        registry,
        text_system,
        text_owner: Default::default(),
        slug_font_id,
        slug_font_id_bold,
        slug_font_id_medium,
        theme,
        pointer: PointerState::new(),
        overlay: overlay::Input::default(),
        lists: Default::default(),
        current_cursor: None,
        modal_paint: Vec::new(),
        keep_paint: false,
        hit_tests: Vec::new(),
        links: links::CanvasLinks::default(),
        sliders: sliders::CanvasSliders::default(),
        files: file_input::CanvasFiles::default(),
        interaction: InteractionState::default(),
        scroll_areas: Vec::new(),
        scroll_content_lens: HashMap::new(),
        scroll_content_widths: HashMap::new(),
        held_bar: None,
        finger_pan: None,
        scroll_viewports: HashMap::new(),
        layouts: Vec::new(),
        key_pressed_button: None,
        pointer_press_active: false,
        reveal: Default::default(),
        last_text_field_press: None,
        slider_drag: None,
        drag_pointer_id: None,
        armed_pointer_id: None,
        logical_size: (css_width as f32, css_height as f32),
        device_pixel_ratio,
        platform_host: Rc::new(WebClipboardHost),
        // #425 review follow-up: must be a real timestamp from construction,
        // not a "nothing focused yet" sentinel — see the field's own doc for
        // the regression this fixes (a tree handed to `mount` with a
        // `TextField` already focused, via `AppTree::focus_text_field`
        // before `mount` ever runs, got no focus-transition event to set an
        // anchor and so never blinked at all).
        caret_blink_anchor_ms: now_ms(),
        caret_blink_last_visible: None,
        // #457: `None`, not `Some(now_ms())` — a tree handed to `mount`
        // with a `TextField` already focused should render that field's
        // already-focused chrome immediately (`focus_ring_fade_delta`
        // defaults to `1.0` when this is `None`), not play a fade it has
        // no "gained focus just now" event to anchor.
        focus_ring_fade_anchor_ms: None,
        // Nothing is anchored yet, so there's nothing to poll for yet
        // either — `arm_focus_ring_fade_frame` only ever runs from a real
        // focus transition after this point.
        focus_ring_fade_raf_handle: None,
        motion_time_ms: None,
        frame_time: std::time::Duration::ZERO,
        // `Weak::new()` here always upgrades to `None`, a harmless no-op
        // anywhere it's read — real below, once this `CanvasApp` actually
        // has an `Rc<RefCell<_>>` of its own to point back to.
        self_weak: Weak::new(),
        confirm_dialog: ConfirmDialogController::new(),
        confirm_dialog_pointer_id: None,
        dropdowns: dropdowns::Dropdowns::default(),
        row_areas: Vec::new(),
        hovered_rows: Vec::new(),
        context_long_press: None,
        context_touch_pointer: None,
        comboboxes: combobox::Comboboxes::default(),
        composing: None,
        caret_rect: None,
        caret_line: None,
        popovers: mikui_core::components::popover::Popovers::default(),
        dismissed_tooltip: None,
        input_views: Vec::new(),
        input_intervals: Vec::new(),
        live_views: Vec::new(),
        view_notifications: Vec::new(),
        member_press: None,
        tab_place: None,
        swipe_start: None,
        view_drag: None,
        cancelled_view_pointer: None,
        disabled_press: false,
        browser_dialogs: HashMap::new(),
        browser_date_pickers: HashMap::new(),
    };
    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().self_weak = Rc::downgrade(&app);
    app.borrow_mut().watch_device();
    CanvasApp::update(&app, CanvasApp::rebuild_and_render);

    // #423 review round 6: two invisible, keyboard-focusable sentinel
    // elements flanking the canvas in the DOM — see the module doc's
    // "Known gaps" section for the full "why" (replaces rounds 4-5's
    // `window.top`/sibling-iframe keydown-listener approach entirely).
    // Each is inserted as a direct sibling so `node_follows` sees it on
    // the correct side of the canvas once its own `focus` listener
    // (`wire_sentinel_listeners`) redirects real DOM focus onto the
    // canvas.
    let document = canvas
        .owner_document()
        .ok_or_else(|| CanvasError("canvas has no owner document".into()))?;
    // Transitions stop when the user asks for less motion.
    crate::renderer::connect_reduced_motion(&document);
    let parent = canvas.parent_node().ok_or_else(|| {
        CanvasError("canvas has no parent element to insert focus sentinels into".into())
    })?;
    let sentinel_before = make_focus_sentinel(&document, "before")?;
    let sentinel_after = make_focus_sentinel(&document, "after")?;
    parent
        .insert_before(&sentinel_before, Some(&canvas))
        .map_err(|err| {
            CanvasError(format!(
                "inserting the before-focus sentinel failed: {err:?}"
            ))
        })?;
    parent
        .insert_before(&sentinel_after, canvas.next_sibling().as_ref())
        .map_err(|err| {
            CanvasError(format!(
                "inserting the after-focus sentinel failed: {err:?}"
            ))
        })?;

    let sentinels = [sentinel_before.clone(), sentinel_after.clone()];
    reveal::raise(&sentinels);
    let _ = app.borrow().inputs.sentinels.set(sentinels);
    wire_listeners(&canvas, &sentinel_before, &sentinel_after, &app);
    let read = Rc::downgrade(&app);
    let write = read.clone();
    let long_press = crate::long_press::LongPress::new(
        canvas.clone().into(),
        move |x, y| {
            let Some(app) = read.upgrade() else {
                return false;
            };
            let app = app.borrow();
            let origin = app.canvas.get_bounding_client_rect();
            hit_test(
                &app.hit_tests,
                Point::new((x - origin.left()) as f32, (y - origin.top()) as f32),
            )
            .is_some_and(|hit| {
                app.dropdowns.is_context(hit.node)
                    && app
                        .bar_under(Point::new(
                            (x - origin.left()) as f32,
                            (y - origin.top()) as f32,
                        ))
                        .is_none()
            })
        },
        move |x, y, pointer_id| {
            let Some(app) = write.upgrade() else { return };
            CanvasApp::update(&app, |app| {
                let origin = app.canvas.get_bounding_client_rect();
                let cursor = Point::new((x - origin.left()) as f32, (y - origin.top()) as f32);
                app.pointer.cancel();
                app.pointer_press_active = false;
                app.armed_pointer_id = None;
                if app.on_context_menu(cursor) {
                    app.context_touch_pointer = Some(pointer_id);
                    // The hold is the menu's now.
                    app.finger_pan = None;
                }
            });
        },
    )
    .map_err(|error| CanvasError(format!("context menu touch listener failed: {error:?}")))?;
    app.borrow_mut().context_long_press = Some(long_press);

    Ok(CanvasHandle { inner: app })
}

/// Current `(left, top, device_pixel_ratio)` of `app`'s canvas — pointer
/// events carry viewport-relative `clientX`/`clientY`, so every pointer
/// listener below re-derives the canvas's current on-screen origin rather
/// than caching a stale one from mount time (the canvas's own layout box
/// can move, e.g. page scroll, independent of a `resize` event firing).
fn canvas_origin(app: &Rc<RefCell<CanvasApp>>) -> (f64, f64, f64) {
    let app = app.borrow();
    let rect = app.canvas.get_bounding_client_rect();
    (rect.left(), rect.top(), app.device_pixel_ratio)
}

/// Whether `other` sits after `reference` in document order (#423 review
/// round 2: [`CanvasApp::on_canvas_focus`]'s own direction check), via
/// `Node::compare_document_position`'s `DOCUMENT_POSITION_FOLLOWING` bit —
/// the standard DOM way to answer "is A before or after B", with no
/// traversal of our own needed.
fn node_follows(reference: &web_sys::Node, other: &web_sys::Node) -> bool {
    let relation = reference.compare_document_position(other);
    relation & web_sys::Node::DOCUMENT_POSITION_FOLLOWING != 0
}

/// Builds one of [`mount`]'s two focus-trap sentinel elements (#423 review
/// round 6) — an invisible but keyboard-focusable `<div>` (`tabindex="0"`),
/// tagged `data-mikui-focus-sentinel="before"`/`"after"` so
/// `webgpu-smoke.mjs` can find it by attribute. Hidden via `position:
/// fixed` plus zero size/opacity and `pointer-events: none` — never
/// `display: none`/`visibility: hidden`, either of which also makes an
/// element unfocusable, defeating the entire mechanism this exists for.
fn make_focus_sentinel(
    document: &web_sys::Document,
    which: &str,
) -> Result<web_sys::HtmlElement, CanvasError> {
    let element = document
        .create_element("div")
        .map_err(|err| CanvasError(format!("creating a focus sentinel failed: {err:?}")))?
        .dyn_into::<web_sys::HtmlElement>()
        .map_err(|_| CanvasError("focus sentinel element was not an HtmlElement".into()))?;
    element.set_tab_index(0);
    let _ = element.set_attribute("data-mikui-focus-sentinel", which);
    let _ = element.set_attribute(
        "style",
        "display: block; position: fixed; inset: auto; top: 0; left: 0; width: 1px; height: 1px; margin: 0; padding: 0; border: 0; opacity: 0; overflow: hidden; pointer-events: none;",
    );
    reveal::dress_sentinel(document, &element)
        .map_err(|err| CanvasError(format!("preparing a focus sentinel failed: {err:?}")))?;
    Ok(element)
}

/// Whether an input method takes this key: during a composition, and the Enter
/// with which Safari confirms one, sent after `compositionend`.
fn belongs_to_input_method(event: &web_sys::KeyboardEvent) -> bool {
    event.is_composing() || event.key_code() == 229
}

/// A `keydown` on the canvas or on one of its text proxies.
fn key_down(app: &Rc<RefCell<CanvasApp>>, event: &web_sys::KeyboardEvent) {
    match CanvasApp::update(app, |app| app.on_key_down(event)) {
        Some(PendingKeyOp::Tab) => {
            let (current, trapped) = {
                let app = app.borrow();
                (app.interaction.focused_node, app.overlay_modal_open())
            };
            let reverse = event.shift_key();
            let resumed = app.borrow().resumed_tab(reverse);
            let target = match resumed {
                // With no stop that way, the browser leaves the canvas.
                Some(found) if found.is_some() || !trapped => found,
                _ => CanvasApp::tab_target(app, current, reverse),
            };
            let moved = target.is_some_and(|target| CanvasApp::tab_to(app, target));
            if moved || trapped {
                event.prevent_default();
            }
        }
        Some(PendingKeyOp::Paste { snapshot }) => spawn_clipboard_paste(Rc::clone(app), snapshot),
        Some(PendingKeyOp::Cut { snapshot, text }) => {
            spawn_clipboard_cut(Rc::clone(app), snapshot, text)
        }
        None => {}
    }
}

/// Register the DOM listeners `mount` needs: pointer move/down/up/leave,
/// keydown and blur (#372, canvas text editing — keydown only reaches this
/// listener while the canvas itself holds DOM focus, see `mount`'s
/// `set_tab_index` call; blur clears a focused `TextField` the moment that
/// DOM focus is lost by any means, not just the click-elsewhere/Escape
/// paths `CanvasApp` itself also handles), wheel, and window resize (for
/// device-pixel-ratio and layout-driven size changes, e.g. the host page
/// shrinking this canvas's `<iframe>`), plus (#423 review round 6) the
/// focus-trap sentinel wiring split out as [`wire_sentinel_listeners`].
/// Each closure clones `app` and is intentionally leaked (`Closure::forget`)
/// — same convention as `crate::render`'s DOM component listeners — since
/// the app is meant to live for the page's lifetime.
fn wire_listeners(
    canvas: &HtmlCanvasElement,
    sentinel_before: &web_sys::HtmlElement,
    sentinel_after: &web_sys::HtmlElement,
    app: &Rc<RefCell<CanvasApp>>,
) {
    {
        // Pointerdown identifies the touched list before touchstart. Only
        // claim that gesture, leaving page pans elsewhere to the browser.
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::Event| {
            let owns = {
                let app = app.borrow();
                app.overlay.scrolling_choices()
                    || app.lists.touching
                    || app.held_bar.is_some()
                    || app
                        .view_drag
                        .is_some_and(|drag| drag.is_slider(app.core.tree()))
            };
            if owns {
                event.prevent_default();
            }
        }) as Box<dyn FnMut(web_sys::Event)>);
        let _ =
            canvas.add_event_listener_with_callback("touchstart", closure.as_ref().unchecked_ref());
        closure.forget();
    }
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::Event| {
            scroll_input::claim_pan(&app, &event);
        }) as Box<dyn FnMut(web_sys::Event)>);
        let options = web_sys::AddEventListenerOptions::new();
        options.set_passive(false);
        let _ = canvas.add_event_listener_with_callback_and_add_event_listener_options(
            "touchmove",
            closure.as_ref().unchecked_ref(),
            &options,
        );
        closure.forget();
    }
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            let (left, top, dpr) = canvas_origin(&app);
            let (client_x, client_y) = crate::utils::client_position(&event);
            let x = (client_x - left) * dpr;
            let y = (client_y - top) * dpr;
            CanvasApp::update(&app, |app| {
                app.on_pointer_move(x, y, event.pointer_id(), event.buttons())
            });
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointermove", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            // Primary button only (`button() == 0`) — same convention
            // `crate::pointer::left_button_state` enforces natively: a
            // right/middle-click must never arm (and, on release, fire) a
            // canvas button.
            if event.button() != 0 {
                // Before the press moves the focus: it scrolls nothing.
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.reveal.hold();
                }
                if event.button() == 2 && event.pointer_type() == "mouse" {
                    let (left, top, _) = canvas_origin(&app);
                    let (client_x, client_y) = crate::utils::client_position(&event);
                    let at = Point::new((client_x - left) as f32, (client_y - top) as f32);
                    if CanvasApp::update(&app, |app| app.right_press_member(at)) {
                        event.prevent_default();
                    }
                }
                return;
            }
            let (left, top, dpr) = canvas_origin(&app);
            let (client_x, client_y) = crate::utils::client_position(&event);
            let x = (client_x - left) * dpr;
            let y = (client_y - top) * dpr;
            let at = Point::new((x / dpr) as f32, (y / dpr) as f32);
            // A press on a bar does not end a composition.
            let on_bar = app.borrow().bar_under(at).is_some();
            if !on_bar {
                CanvasApp::end_compositions(&app);
            }
            let held = CanvasApp::update(&app, |app| {
                app.on_pointer_down(x, y, event.pointer_id(), event.pointer_type() == "touch");
                app.held_bar
                    .as_ref()
                    .is_some_and(|held| held.pointer == event.pointer_id())
                    || app.member_press.is_some_and(|press| {
                        press.pointer == event.pointer_id()
                            && app.pressed_disabled_member(press.member)
                    })
            });
            // The browser would move its focus and selection.
            if held {
                event.prevent_default();
            }
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointerdown", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::MouseEvent| {
            if event.button() == 2 {
                let (left, top, _) = canvas_origin(&app);
                let cursor = Point::new(
                    (f64::from(event.client_x()) - left) as f32,
                    (f64::from(event.client_y()) - top) as f32,
                );
                if CanvasApp::update(&app, |app| {
                    app.reveal.pointer();
                    app.reveal.let_go();
                    app.on_context_menu(cursor)
                }) {
                    event.prevent_default();
                }
            }
        }) as Box<dyn FnMut(web_sys::MouseEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("contextmenu", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            if event.button() != 0 {
                if let Ok(mut app) = app.try_borrow_mut() {
                    app.reveal.let_go();
                }
                return;
            }
            let (left, top, dpr) = canvas_origin(&app);
            let (client_x, client_y) = crate::utils::client_position(&event);
            let x = (client_x - left) * dpr;
            let y = (client_y - top) * dpr;
            let file = CanvasApp::update(&app, |app| app.on_pointer_up(x, y, event.pointer_id()));
            if let Some(input) = file {
                // The native focus event can synchronously re-enter the app.
                let _ = input.focus_with_options(&crate::render::in_place());
            }
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ =
            canvas.add_event_listener_with_callback("pointerup", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    // On Linux the browser pastes the selected text as the middle button is
    // let go: into the element that has the focus, wherever the pointer is, and
    // scrolls the page to it. Only a press on that editor asks for it.
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::MouseEvent| {
            if event.button() != 1 {
                return;
            }
            let (left, top, _) = canvas_origin(&app);
            let cursor = Point::new(
                (f64::from(event.client_x()) - left) as f32,
                (f64::from(event.client_y()) - top) as f32,
            );
            if !app.borrow().on_focused_editor(cursor) {
                event.prevent_default();
            }
        }) as Box<dyn FnMut(web_sys::MouseEvent)>);
        let _ =
            canvas.add_event_listener_with_callback("mouseup", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            CanvasApp::update(&app, |app| app.on_pointer_leave(event.pointer_id()));
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointerleave", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    // #446 follow-up (codex review): `lostpointercapture` fires after
    // *every* capture release — both the ordinary kind this app performs
    // itself and a browser-initiated `pointercancel`, which the spec
    // guarantees also releases capture — so one listener here covers
    // both; see `CanvasApp::on_lost_pointer_capture`'s own doc.
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            CanvasApp::update(&app, |app| app.on_lost_pointer_capture(event.pointer_id()));
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas.add_event_listener_with_callback(
            "lostpointercapture",
            closure.as_ref().unchecked_ref(),
        );
        closure.forget();
    }

    // Review round 7, #385: `pointercancel` fires regardless of capture
    // — `confirm_dialog`'s own press never captures its pointer at all
    // (unlike a text-field drag), so `lostpointercapture` above never
    // observes its cancellation; see `CanvasApp::on_pointer_cancel`'s
    // own doc.
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::PointerEvent| {
            CanvasApp::update(&app, |app| {
                app.reveal.let_go();
                app.on_pointer_cancel(event.pointer_id());
            });
        }) as Box<dyn FnMut(web_sys::PointerEvent)>);
        let _ = canvas
            .add_event_listener_with_callback("pointercancel", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            key_down(&app, &event);
        }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
        let _ =
            canvas.add_event_listener_with_callback("keydown", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    // Review round 2, #385: `confirm_dialog`'s own Enter/Space activation
    // needs the matching release — see `CanvasApp::on_key_up`'s own doc.
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            CanvasApp::update(&app, |app| app.on_key_up(&event));
        }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
        let _ = canvas.add_event_listener_with_callback("keyup", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::FocusEvent| {
            if event
                .related_target()
                .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|target| {
                    target.has_attribute("data-mikui-canvas-link")
                        || target.has_attribute("data-mikui-canvas-file-input")
                        || sliders::is_proxy(&target)
                })
                || event.related_target().is_some_and(|target| {
                    app.try_borrow().is_ok_and(|app| app.inputs.owns(&target))
                })
            {
                return;
            }
            CanvasApp::update(&app, |app| app.on_canvas_blur());
        }) as Box<dyn FnMut(web_sys::FocusEvent)>);
        let _ = canvas.add_event_listener_with_callback("blur", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::FocusEvent| {
            // Pointer-driven focus can synchronously re-enter this listener.
            // That path owns the clicked target and already holds a mutable borrow.
            let reverse = {
                let Ok(state) = app.try_borrow() else { return };
                if state.inputs.is_moving_focus() {
                    return;
                }
                // Focus that comes back from a proxy is no Tab into the canvas.
                if state.pointer_press_active
                    || state.interaction.focused_node.is_some()
                    || event
                        .related_target()
                        .is_some_and(|target| state.inputs.owns(&target))
                {
                    drop(state);
                    CanvasApp::follow_focus(&app);
                    return;
                }
                event
                    .related_target()
                    .and_then(|target| target.dyn_into::<web_sys::Node>().ok())
                    .is_some_and(|related| node_follows(state.canvas.unchecked_ref(), &related))
            };
            if let Some(entry) = CanvasApp::tab_target(&app, None, reverse) {
                if app.borrow().links.anchor(entry).is_some()
                    || app.borrow().sliders.element(entry).is_some()
                    || app
                        .borrow()
                        .core
                        .tree()
                        .get(entry)
                        .and_then(file_input::props)
                        .is_some()
                {
                    CanvasApp::hand_focus_on(&app, entry);
                } else {
                    // Focus reached the canvas without a press: by Tab.
                    CanvasApp::update(&app, |app| {
                        app.interaction.keyboard_input();
                        app.reveal.keyboard();
                        app.on_canvas_focus(entry);
                    });
                }
            }
        }) as Box<dyn FnMut(web_sys::FocusEvent)>);
        let _ = canvas.add_event_listener_with_callback("focus", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    wire_sentinel_listeners(canvas, sentinel_before, sentinel_after);

    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |event: web_sys::WheelEvent| {
            let consumed = attachment::wheel_event(&app, &event);
            // #374 review round 5: only claim this wheel event when a
            // `ScrollArea`'s own offset actually moved — this element now
            // covers the whole page (`rebuild_and_render` grows it to its
            // content's natural height), so a wheel event with no
            // `ScrollArea` under the cursor, or one already at its real
            // scroll limit, must fall through to the browser's own native
            // page scroll instead of being silently swallowed here.
            if consumed {
                event.prevent_default();
            }
        }) as Box<dyn FnMut(web_sys::WheelEvent)>);
        let _ = canvas.add_event_listener_with_callback("wheel", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    if let Some(window) = web_sys::window() {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(move |_event: web_sys::Event| {
            CanvasApp::update(&app, |app| {
                app.list_resized();
                app.rebuild_and_render();
            });
            resize_from_current_layout(&app);
        }) as Box<dyn FnMut(web_sys::Event)>);
        let _ = window.add_event_listener_with_callback("resize", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    if let Some(document) = canvas.owner_document() {
        let windows = document.default_view().into_iter().chain(
            crate::render::embedding_frames(&document)
                .filter_map(|(_, outer)| outer.default_view()),
        );
        for window in windows {
            let app = Rc::clone(app);
            let closure = Closure::wrap(Box::new(move |_event: web_sys::Event| {
                recenter_overlays_on_scroll(&app);
            }) as Box<dyn FnMut(web_sys::Event)>);
            let _ = window.add_event_listener_with_callback_and_bool(
                "scroll",
                closure.as_ref().unchecked_ref(),
                true,
            );
            closure.forget();
        }
    }

    // `window`'s own `resize` event (above) fires only when the *browser
    // viewport* changes — not when this canvas's own layout box changes for
    // some other reason (a CSS/flex/grid reflow, or — the exact
    // `shadcn-parity` scenario this module's own `mount` is built for — an
    // `<iframe>` whose `width` attribute a host page toggles without the
    // iframe's own outer window ever resizing). A `ResizeObserver` on the
    // canvas element itself catches both cases; kept alongside the window
    // listener (harmless, idempotent overlap) rather than replacing it, in
    // case a host's layout changes without `ResizeObserver` ever firing for
    // some reason.
    {
        let app = Rc::clone(app);
        let closure = Closure::wrap(Box::new(
            move |_entries: js_sys::Array, _observer: web_sys::ResizeObserver| {
                resize_from_current_layout(&app);
            },
        )
            as Box<dyn FnMut(js_sys::Array, web_sys::ResizeObserver)>);
        match web_sys::ResizeObserver::new(closure.as_ref().unchecked_ref()) {
            Ok(observer) => {
                observer.observe(canvas);
                // Leaked deliberately, same as every other listener here:
                // both the closure and the observer itself must outlive
                // this function, and this canvas is meant to stay observed
                // for the page's lifetime.
                closure.forget();
                std::mem::forget(observer);
            }
            Err(err) => {
                web_sys::console::warn_1(
                    &format!("mikui-web canvas: ResizeObserver unavailable: {err:?}").into(),
                );
            }
        }
    }

    let live_views = {
        let host = app.borrow();
        let tree = host.core.tree();
        tree.nodes()
            .filter(|n| {
                tree.binding::<mikui_core::components::ViewUpdate>(n.id)
                    .is_some()
                    || tree
                        .binding::<mikui_core::components::scroll_projection::ScrollProjection>(
                            n.id,
                        )
                        .is_some()
            })
            .map(|n| n.id)
            .collect()
    };
    app.borrow_mut().live_views = live_views;
    view_input::start(app);
    overlay::start_clock(app);
    start_caret_blink_timer(app);
    // #457 review follow-up: no always-on timer for the focus-ring fade —
    // `CanvasApp::arm_focus_ring_fade_frame` schedules its own
    // `requestAnimationFrame` loop only once a fade actually begins (see
    // `focus_ring_fade_poll_decision`'s own doc).
}

/// Wires the #423 review round 6 focus-trap sentinel mechanism (see
/// [`mount`]'s own doc for why): each sentinel's own `focus` listener
/// redirects straight onto the canvas, and the canvas's own `focus`/`blur`
/// listeners toggle both sentinels' `tabIndex` between `0` (focusable,
/// ready to catch the next Tab/Shift+Tab-in) and `-1` (skipped by Tab
/// navigation, so escaping the canvas's own internal cycle at a boundary
/// doesn't immediately re-enter via the very sentinel it just passed).
///
/// Deliberately **two separate, app-independent listeners** on the canvas
/// itself for the tabindex toggle — not folded into
/// [`CanvasApp::on_canvas_focus`]/[`CanvasApp::on_canvas_blur`], which both
/// decline to run in cases this toggle must not skip: `on_canvas_focus`
/// returns early while [`CanvasApp::pointer_press_active`] is set, and its
/// own listener's `try_borrow` silently declines the reentrant call
/// [`CanvasApp::handle_text_field_focus_click`] makes (`CanvasApp` already
/// borrowed mutably) — a click that focuses a `TextField` must still flip
/// both sentinels to `-1`, or a subsequent forward Tab escaping the cycle
/// would immediately re-enter through the still-`0` after-sentinel instead
/// of truly leaving, reintroducing the exact WCAG 2.1.2 keyboard trap
/// #423 was originally filed over. These two listeners run unconditionally
/// on every real canvas `focus`/`blur`, independent of `CanvasApp`'s own
/// borrow state or any of its fields.
fn wire_sentinel_listeners(
    canvas: &HtmlCanvasElement,
    sentinel_before: &web_sys::HtmlElement,
    sentinel_after: &web_sys::HtmlElement,
) {
    for sentinel in [sentinel_before, sentinel_after] {
        let canvas = canvas.clone();
        let closure = Closure::wrap(Box::new(move |_event: web_sys::FocusEvent| {
            let _ = canvas.focus_with_options(&crate::render::in_place());
        }) as Box<dyn FnMut(web_sys::FocusEvent)>);
        let _ =
            sentinel.add_event_listener_with_callback("focus", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let before = sentinel_before.clone();
        let after = sentinel_after.clone();
        let closure = Closure::wrap(Box::new(move |_event: web_sys::FocusEvent| {
            before.set_tab_index(-1);
            after.set_tab_index(-1);
        }) as Box<dyn FnMut(web_sys::FocusEvent)>);
        let _ = canvas.add_event_listener_with_callback("focus", closure.as_ref().unchecked_ref());
        closure.forget();
    }

    {
        let before = sentinel_before.clone();
        let after = sentinel_after.clone();
        let closure = Closure::wrap(Box::new(move |_event: web_sys::FocusEvent| {
            before.set_tab_index(0);
            after.set_tab_index(0);
        }) as Box<dyn FnMut(web_sys::FocusEvent)>);
        let _ = canvas.add_event_listener_with_callback("blur", closure.as_ref().unchecked_ref());
        closure.forget();
    }
}

/// Shared by the `window` `resize` listener and the canvas's own
/// `ResizeObserver` — re-reads the canvas's current layout box +
/// `devicePixelRatio` and reconfigures the surface to match.
fn resize_from_current_layout(app: &Rc<RefCell<CanvasApp>>) {
    let rect = app.borrow().canvas.get_bounding_client_rect();
    let dpr = web_sys::window()
        .map(|w| w.device_pixel_ratio())
        .unwrap_or(1.0)
        .max(0.0001);
    CanvasApp::update(app, |app| {
        // Also a canvas that is attached, or attached again, after its mount.
        if let Some(sentinels) = app.inputs.sentinels.get() {
            reveal::raise(sentinels);
        }
        app.resize(rect.width().max(1.0), rect.height().max(1.0), dpr);
        // A moved canvas of the same size does not draw again.
        app.follow_browser_date_pickers();
    });
}

/// Page scroll changes the canvas-local viewport without resizing its surface.
fn recenter_overlays_on_scroll(app: &Rc<RefCell<CanvasApp>>) {
    CanvasApp::update(app, |app| {
        // Whoever scrolls the page, it stays where they put it.
        app.reveal.pointer();
        app.place_graphics_message();
        app.follow_browser_date_pickers();
        if !app.confirm_dialog.is_open() && app.overlay.top().is_none() && !app.has_raised_focus() {
            return;
        }
        let viewport = app.visible_viewport();
        app.confirm_dialog.resize(viewport);
        app.rebuild_and_render();
    });
}

/// Current time in milliseconds from the browser's monotonic clock (#425)
/// — `Performance::now()`, the `wasm32-unknown-unknown`-safe stand-in for
/// native's `std::time::Instant` (which panics on this target). `0.0` if
/// no `window`/`Performance` is reachable at all (never expected in a real
/// browser; this canvas has no other use for either), which just means a
/// freshly-focused field's blink anchor starts at an arbitrary but
/// internally-consistent zero point rather than panicking.
fn now_ms() -> f64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| performance.now())
        .unwrap_or(0.0)
}

/// The pure half of [`CanvasApp::caret_blink_phase`] (#425 review
/// follow-up) — split out so the phase math is unit-testable without a
/// real `Performance` clock or a constructed `CanvasApp` (which needs a
/// live `wgpu::Device`/`HtmlCanvasElement`, unavailable in this module's
/// own `wasm-pack test --node` suite). `anchor_ms` and `now_ms` are both
/// plain `Performance.now()`-shaped milliseconds; `now_ms < anchor_ms`
/// (clock skew, or a caller passing a stale anchor) clamps to elapsed
/// `0.0` rather than going negative.
fn caret_blink_phase_at(anchor_ms: f64, now_ms: f64) -> bool {
    let elapsed_ms = (now_ms - anchor_ms).max(0.0);
    mikui_runtime::animation::caret_visible(std::time::Duration::from_secs_f64(elapsed_ms / 1000.0))
}

/// The pure half of [`CanvasApp::tick_focus_ring_fade`]/`rebuild_and_render`'s
/// `focus_ring_fade_delta` computation (#457) — same "unit-testable without
/// a real `Performance` clock" split [`caret_blink_phase_at`] already
/// establishes. `anchor_ms` and `now_ms` are both plain
/// `Performance.now()`-shaped milliseconds; `now_ms < anchor_ms` clamps to
/// elapsed `0.0`, same as `caret_blink_phase_at`.
fn focus_ring_fade_progress_at(anchor_ms: f64, now_ms: f64) -> (f32, bool) {
    let elapsed_ms = (now_ms - anchor_ms).max(0.0);
    mikui_runtime::animation::focus_ring_fade_progress(std::time::Duration::from_secs_f64(
        elapsed_ms / 1000.0,
    ))
}

/// Poll interval, in milliseconds, for the caret blink's wasm-side timer
/// (#425/#444) — the browser counterpart to native's exact `WaitUntil`
/// wake-on-next-transition arming (`WgpuApp::on_about_to_wait_tick`),
/// which has no equivalent here: a `<canvas>` with no continuous render
/// loop has no "wake me at this exact future instant" browser primitive
/// short of a recursive `setTimeout` chain. A plain `setInterval`,
/// deliberately coarser than an exact wake, is far simpler to get right
/// and ticks much more often than
/// [`mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS`] (500ms), so no
/// on/off transition is ever missed by more than this many milliseconds —
/// imperceptible — while costing nothing but a cheap "is anything focused"
/// check on every tick while no field is focused.
const CARET_BLINK_POLL_MS: i32 = 100;

/// Starts the `setInterval` that drives the canvas caret's blink (#425,
/// closing #444 — `mikui-web` had no blink timer at all before this).
/// Left running for the canvas's whole lifetime, same `Closure::forget`
/// leak convention [`wire_listeners`] uses for every other DOM listener —
/// see [`CARET_BLINK_POLL_MS`]'s own doc for why a plain interval, not a
/// precisely-armed `setTimeout`, is enough here. Only actually redraws on
/// a genuine on/off transition ([`CanvasApp::tick_caret_blink`]'s own
/// contract), mirroring native `WgpuApp::on_about_to_wait_tick`'s
/// redraw-only-on-change behavior exactly.
fn start_caret_blink_timer(app: &Rc<RefCell<CanvasApp>>) {
    let app = Rc::clone(app);
    let closure = Closure::wrap(Box::new(move || {
        let should_redraw = app.borrow_mut().tick_caret_blink();
        if should_redraw {
            CanvasApp::update(&app, CanvasApp::rebuild_and_render);
        }
    }) as Box<dyn FnMut()>);
    let armed = web_sys::window().and_then(|window| {
        window
            .set_interval_with_callback_and_timeout_and_arguments_0(
                closure.as_ref().unchecked_ref(),
                CARET_BLINK_POLL_MS,
            )
            .ok()
    });
    if armed.is_none() {
        web_sys::console::warn_1(
            &"mikui-web canvas: failed to arm the caret blink timer — focused TextFields will \
              show a steady (non-blinking) caret"
                .into(),
        );
    }
    closure.forget();
}

/// The decision [`CanvasApp::sync_focus_ring_fade_anchor`] (and
/// `rebuild_and_render`'s own settle-on-`done` clear) makes about the
/// focus-ring fade's `requestAnimationFrame` poll loop, as a pure function
/// of the anchor's before/after state across one transition (#457 review
/// follow-up).
///
/// **The bug this replaced:** the first shipped version of this fade
/// armed a 16ms `setInterval` once in [`mount`] and never cleared it —
/// every mounted canvas woke ~62 times a second for its entire lifetime,
/// even with nothing ever focused and no fade ever in flight (`tick_focus_
/// ring_fade` just returned `false`, a no-op, on every one of those
/// ticks). The fade only ever runs for 150ms at a time; polling for the
/// canvas's whole lifetime is a true always-on cost for what should be a
/// rare, bounded burst.
///
/// This function is deliberately a pure, DOM-free decision — `(None,
/// Some(_))` means `Start`, `(Some(_), None)` means `Stop`, anything else
/// (including `Some(_) -> Some(_)`, which never actually happens here:
/// every anchored-to-anchored transition goes through a `None` first,
/// since blur always runs before the next focus) is `NoOp` — so it can be
/// tested directly without a real `CanvasApp`, `window`, or `document`
/// (this module's own test suite can construct none of the three; see
/// the module header comment). The actual DOM scheduling this decision
/// drives (`CanvasApp::arm_focus_ring_fade_frame`/
/// `disarm_focus_ring_fade_frame`, and the `requestAnimationFrame` loop
/// `focus_ring_fade_frame_tick` runs) is mechanical glue with no further
/// decision logic of its own — this is the thing actually worth
/// regression-testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FocusRingFadePoll {
    Start,
    Stop,
    NoOp,
}

fn focus_ring_fade_poll_decision(
    anchor_before: Option<f64>,
    anchor_after: Option<f64>,
) -> FocusRingFadePoll {
    match (anchor_before.is_some(), anchor_after.is_some()) {
        (false, true) => FocusRingFadePoll::Start,
        (true, false) => FocusRingFadePoll::Stop,
        _ => FocusRingFadePoll::NoOp,
    }
}

/// One `requestAnimationFrame` tick of the focus-ring fade's poll loop
/// (#457 review follow-up), armed by
/// [`CanvasApp::arm_focus_ring_fade_frame`] and self-rescheduling via
/// `cell` for as long as [`CanvasApp::tick_focus_ring_fade`] keeps
/// reporting a fade still anchored — the standard `Rc<RefCell<Option<
/// Closure>>>` self-referencing idiom for a recursive `requestAnimationFrame`
/// loop (see the Rust-and-WebAssembly book's own "requestAnimationFrame"
/// example): `cell` holds the very `Closure` this function's caller is
/// running from, so re-registering it (the `Some` branch) keeps it alive
/// for the next tick, and dropping it via `.take()` (every `None`/`Stop`
/// branch) is what actually frees it once there's nothing left to
/// reschedule — without that `.take()`, `cell` would keep itself alive
/// forever via its own stored closure's capture of `cell` itself, a
/// genuine `Rc` cycle leak.
///
/// Checks `tick_focus_ring_fade()` *twice*: once before rebuilding (a
/// fade canceled synchronously between this tick being scheduled and it
/// actually firing — e.g. a blur in between — has nothing left to redraw
/// for), and once after (`rebuild_and_render`'s own settle-on-`done` may
/// have just cleared the anchor and disarmed this very loop from inside
/// that call; rescheduling anyway here would re-arm a loop that call just
/// stopped).
fn focus_ring_fade_frame_tick(app: &Rc<RefCell<CanvasApp>>, cell: &AnimationFrameClosureCell) {
    let stop = || {
        let _ = cell.borrow_mut().take();
        app.borrow_mut().focus_ring_fade_raf_handle = None;
    };
    if !app.borrow().tick_focus_ring_fade() {
        stop();
        return;
    }
    CanvasApp::update(app, CanvasApp::rebuild_and_render);
    if !app.borrow().tick_focus_ring_fade() {
        stop();
        return;
    }
    let next_handle = web_sys::window().and_then(|window| {
        window
            .request_animation_frame(cell.borrow().as_ref().unwrap().as_ref().unchecked_ref())
            .ok()
    });
    if next_handle.is_none() {
        let _ = cell.borrow_mut().take();
    }
    app.borrow_mut().focus_ring_fade_raf_handle = next_handle;
}

/// The lines the last frame painted for a modal's text node: each with its
/// words and the left and right edges of its ink.
fn painted_lines(app: &CanvasApp, id: Option<NodeId>) -> Option<Vec<serde_json::Value>> {
    let id = id?;
    let NodeKind::Text(node) = &app.core.tree().get(id)?.kind else {
        return None;
    };
    let bounds = app.layouts.iter().find(|layout| layout.node == id)?.rect;
    let text = app
        .modal_paint
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Text(text)
                if text.content == node.content && rect_contains(bounds, text.rect.center()) =>
            {
                Some(text)
            }
            _ => None,
        })?;
    let fonts = [
        app.slug_font_id,
        app.slug_font_id_bold,
        app.slug_font_id_medium,
    ];
    Some(
        mikui_graphics::debug_text_lines(text, app.text_system.as_ref(), fonts)
            .into_iter()
            .map(|(line, left, right)| serde_json::json!([line, left, right]))
            .collect(),
    )
}

/// The corner radius of what the last frame painted over a modal node's box. A
/// button's fill stops inside its transparent border, 1 px in from the box.
fn painted_radius(app: &CanvasApp, id: NodeId) -> Option<f32> {
    let rect = app.layouts.iter().find(|layout| layout.node == id)?.rect;
    app.modal_paint
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Quad(quad) => [0.0, 1.0].into_iter().find_map(|border: f32| {
                let rect = rect.expand(-border);
                ((quad.rect.origin.y - rect.origin.y).abs() < 1.5
                    && (quad.rect.origin.x - rect.origin.x).abs() < 0.5
                    && (quad.rect.size.width - rect.size.width).abs() < 0.5
                    && (quad.rect.size.height - rect.size.height).abs() < 0.5)
                    .then_some(quad.corner_radii.top_left + border)
            }),
            _ => None,
        })
}

/// One field of [`debug_dialogs`](CanvasHandle::debug_dialogs).
fn dialog_field_json(
    field: &mikui_runtime::TextFieldProps,
    focused: bool,
    bounds: Option<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({"value": field.display_value(), "focused": focused, "bounds": bounds})
}

#[cfg(test)]
#[path = "canvas_menu_list_tests.rs"]
mod menu_list_tests;

#[cfg(test)]
#[path = "canvas_interaction_tests.rs"]
mod interaction_tests;

#[cfg(test)]
#[path = "canvas_table_hover_tests.rs"]
mod table_hover_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_graphics::BlendSpace;

    // `wasm_bindgen_test` is required (not plain `#[test]`) because this
    // whole crate target is `wasm32-unknown-unknown` when `webgpu` is
    // enabled — the Rust native test harness doesn't run there at all.
    // No CI job test-compiles `mikui-web --features webgpu` for wasm32
    // today (#391 review: checked the actual `ci.yml` — its wasm32+webgpu
    // leg only `cargo build`s, never `cargo test`s; the separate
    // `--no-run` "Compile mikui-web tests" step doesn't pass `--features
    // webgpu` at all, so it never touches this module either), so this
    // suite isn't even compile-checked by CI, let alone executed.
    // `cargo test -p mikui-web --target wasm32-unknown-unknown --features
    // webgpu --no-run --locked` is the local compile check. This module
    // has no `wasm_bindgen_test_configure!(run_in_browser)` (unlike
    // `crates/web/tests/dispatch_scope.rs`/`text_field_attrs.rs`, which
    // do), so `wasm-pack test --headless --chrome` skips it outright
    // ("only configured to run in node.js") — every test below is a pure
    // function with no real `web_sys`/DOM/GPU call, so `wasm-pack test
    // --node crates/web --features webgpu` is what actually runs them
    // (confirmed empirically, #391 review).

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_dialog_debug_dump_masks_a_password_and_keeps_a_plain_value() {
        let mut field = mikui_runtime::TextFieldProps::new("pä日ss-Zq9");
        let plain = dialog_field_json(&field, true, None);
        assert_eq!(plain["value"], "pä日ss-Zq9");
        assert_eq!(plain["focused"], true);
        field.kind = mikui_runtime::TextFieldKind::Password;
        let password = dialog_field_json(&field, false, None);
        assert_eq!(password["value"], "•".repeat(9));
        assert!(!password.to_string().contains("Zq9"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_target_a_scrim_samples_is_cleared_opaque_under_a_translucent_surface() {
        let surface = mikui_graphics::Color::rgba(1.0, 0.5, 0.25, 0.5);
        for mode in [CanvasRenderMode::Direct, CanvasRenderMode::ReadableSrgb] {
            let sampled = clear_color(surface, mode, true);
            let unsampled = clear_color(surface, mode, false);
            assert_eq!(sampled[3], 1.0, "{mode:?}");
            assert_eq!(unsampled[3], 0.5, "{mode:?}");
            assert_eq!(sampled[..3], unsampled[..3], "{mode:?}");
        }
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn readable_srgb_requires_an_opaque_sdr_surface_and_readable_blendable_storage() {
        use wgpu::{
            CompositeAlphaMode, SurfaceColorSpace, TextureFormat, TextureFormatFeatureFlags,
        };
        let mut config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: TextureFormat::Bgra8Unorm,
            color_space: SurfaceColorSpace::Auto,
            width: 192,
            height: 128,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        let features =
            TextureFormat::Rgba8UnormSrgb.guaranteed_format_features(wgpu::Features::empty());
        assert!(supports_readable_srgb(&config, features));
        config.format = TextureFormat::Rgba8Unorm;
        assert!(supports_readable_srgb(&config, features));
        config.alpha_mode = CompositeAlphaMode::PreMultiplied;
        assert!(!supports_readable_srgb(&config, features));
        config.alpha_mode = CompositeAlphaMode::Opaque;
        config.color_space = SurfaceColorSpace::DisplayP3;
        assert!(!supports_readable_srgb(&config, features));
        config.color_space = SurfaceColorSpace::Srgb;
        config.format = TextureFormat::Rgba16Float;
        assert!(!supports_readable_srgb(&config, features));
        config.format = TextureFormat::Rgba8Unorm;
        assert!(!supports_readable_srgb(
            &config,
            wgpu::TextureFormatFeatures {
                allowed_usages: wgpu::TextureUsages::RENDER_ATTACHMENT,
                ..features
            }
        ));
        assert!(!supports_readable_srgb(
            &config,
            wgpu::TextureFormatFeatures {
                flags: TextureFormatFeatureFlags::FILTERABLE,
                ..features
            }
        ));
    }

    // `clamped_physical_size`/`growth_target`'s own regression coverage
    // (#374 review follow-up to round 5's content-driven canvas growth)
    // lives in `mikui-graphics` as plain `#[test]`s — both are pure functions
    // with no `wgpu::Device`/`HtmlCanvasElement` to construct, so they
    // need neither this crate's wasm32 target nor a browser to test, and
    // `mikui-graphics`'s own CI legs actually execute them (unlike this
    // module's own `#[wasm_bindgen_test]`s, compiled but never run here —
    // see the comment above).

    // ---- #425 review follow-up: caret blink must never read as permanently
    // visible regardless of when its anchor was set ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn caret_blink_phase_blinks_from_any_valid_anchor_not_just_a_freshly_reset_one() {
        // Regression: `caret_blink_anchor_ms` was previously `Option<f64>`,
        // defaulting to "always visible" while `None`. A tree handed to
        // `mount` with a `TextField` already focused (reachable via
        // `AppTree::focus_text_field` before `mount` ever runs — e.g. an
        // autofocus host) got no focus-transition event of its own to set
        // the anchor, so it read `None` forever: a permanently steady,
        // never-blinking caret, un-fixable even by later interaction, since
        // re-clicking an *already*-focused field fires no `focus_changed`
        // either (`CanvasApp::restart_caret_blink_if_newly_focused` only
        // ever runs on an actual focus transition). The fix removed the
        // `Option` entirely — `caret_blink_anchor_ms` is now always a real
        // timestamp from construction (`mount` seeds it with `now_ms()`)
        // — so there is no longer any anchor value this function can see
        // that reads as "forever visible, don't bother checking the clock".
        // Asserting a full blink cycle from an arbitrary, never-reset
        // anchor is exactly the "pre-focused at mount" scenario in math
        // form — `caret_blink_phase_at` takes no `CanvasApp` (and so no
        // `wgpu::Device`/`HtmlCanvasElement`) to construct, which this
        // module's own test suite has no way to do at all (see this
        // module's header comment).
        let anchor = 12_345.0;
        assert!(
            caret_blink_phase_at(anchor, anchor),
            "visible right at the anchor"
        );
        assert!(
            caret_blink_phase_at(anchor, anchor + 499.0),
            "still visible just before the first half-period boundary"
        );
        assert!(
            !caret_blink_phase_at(anchor, anchor + 500.0),
            "must actually flip off at the half-period boundary — a stuck \
             anchor would stay visible here"
        );
        assert!(
            !caret_blink_phase_at(anchor, anchor + 999.0),
            "still hidden just before the second boundary"
        );
        assert!(
            caret_blink_phase_at(anchor, anchor + 1000.0),
            "and back on a full period later"
        );
    }

    // ---- #457: focus-ring fade progress (second real `Animation` consumer) ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_ring_fade_progress_at_ramps_linearly_then_settles_done() {
        let anchor = 12_345.0;
        let (delta, done) = focus_ring_fade_progress_at(anchor, anchor);
        assert_eq!(delta, 0.0, "right at the anchor, the fade hasn't started");
        assert!(!done);

        let half = mikui_runtime::animation::FOCUS_RING_FADE_DURATION_MS as f64 / 2.0;
        let (delta, done) = focus_ring_fade_progress_at(anchor, anchor + half);
        assert_eq!(delta, 0.5, "halfway through the fade is an even mix");
        assert!(!done);

        let full = mikui_runtime::animation::FOCUS_RING_FADE_DURATION_MS as f64;
        let (delta, done) = focus_ring_fade_progress_at(anchor, anchor + full);
        assert_eq!(delta, 1.0, "fully elapsed lands exactly on focused chrome");
        assert!(done);

        let (delta, done) = focus_ring_fade_progress_at(anchor, anchor - 5.0);
        assert_eq!(
            delta, 0.0,
            "now_ms before anchor_ms (clock skew) clamps to elapsed 0.0, same as caret_blink_phase_at"
        );
        assert!(!done);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_ring_fade_progress_at_is_not_done_until_the_duration_fully_elapses() {
        let full = mikui_runtime::animation::FOCUS_RING_FADE_DURATION_MS as f64;
        assert!(
            !focus_ring_fade_progress_at(0.0, 0.0).1,
            "a fresh anchor is not yet done"
        );
        assert!(
            !focus_ring_fade_progress_at(0.0, full - 1.0).1,
            "still not done one millisecond short of the fade's own duration"
        );
        assert!(
            focus_ring_fade_progress_at(0.0, full).1,
            "once elapsed reaches the fade's own duration, it reports done — \
             `CanvasApp::tick_focus_ring_fade` stops requesting redraws from \
             exactly this transition"
        );
    }

    // ---- #457 review follow-up: focus-ring fade poll loop start/stop ----
    //
    // Regression coverage for the resource-waste bug `focus_ring_fade_poll_
    // decision`'s own doc describes: a prior implementation armed a 16ms
    // `setInterval` once at `mount` and never cleared it, polling every
    // mounted canvas forever even with nothing ever focused. This module's
    // test suite can construct neither a real `CanvasApp` nor a `window`
    // (see the module header comment), so these test the pure decision
    // function directly — the actual `requestAnimationFrame`/
    // `cancelAnimationFrame` calls it drives are mechanical DOM glue with
    // no decision logic of their own.

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn nothing_focused_means_no_poll_loop_ever_starts() {
        assert_eq!(
            focus_ring_fade_poll_decision(None, None),
            FocusRingFadePoll::NoOp,
            "staying unfocused across a transition (e.g. clicking empty \
             space with nothing focused already) must never start polling"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_fresh_focus_starts_the_poll_loop_and_losing_focus_stops_it() {
        assert_eq!(
            focus_ring_fade_poll_decision(None, Some(1_000.0)),
            FocusRingFadePoll::Start,
            "gaining focus (anchor None -> Some) must start the poll loop"
        );
        assert_eq!(
            focus_ring_fade_poll_decision(Some(1_000.0), None),
            FocusRingFadePoll::Stop,
            "losing focus (anchor Some -> None) must stop it again — \
             covers both an explicit blur and `rebuild_and_render`'s own \
             settle-on-`done` clearing the anchor once the fade finishes"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn staying_focused_on_the_same_anchor_is_a_no_op() {
        assert_eq!(
            focus_ring_fade_poll_decision(Some(1_000.0), Some(1_000.0)),
            FocusRingFadePoll::NoOp,
            "an unchanged anchor must neither re-start nor stop an \
             already-running (or already-stopped) poll loop"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn restarting_the_blink_anchor_during_the_hidden_phase_makes_the_caret_visible_again() {
        // Regression (#458 review): native's `apply_focused_text_field_key`
        // restarts the blink anchor on every applied edit, so typing (or an
        // arrow key, Backspace, …) during the hidden half-period doesn't
        // leave the caret invisible until the next natural transition, and
        // continuous editing keeps it visible throughout rather than
        // blinking on an unrelated cadence. `CanvasApp::on_key_down` ported
        // this by resetting `caret_blink_anchor_ms` to `now_ms()` whenever
        // the free-function `apply_focused_text_field_key` just above
        // reports `handled == true` (that function only has `&mut AppTree`,
        // not `&mut CanvasApp`, so the reset can't live there the way
        // native's does). No `CanvasApp`/DOM `KeyboardEvent` to construct
        // in this module's test harness (see its header comment) — this
        // proves the restart's actual effect in math form instead: setting
        // the anchor to the current instant must read as visible
        // immediately, even though the *previous* anchor was well into its
        // hidden half-period at that same instant.
        let half_period_ms = mikui_runtime::animation::CARET_BLINK_HALF_PERIOD_MS as f64;
        let stale_anchor = 0.0;
        let edit_instant = half_period_ms + 10.0;
        assert!(
            !caret_blink_phase_at(stale_anchor, edit_instant),
            "sanity: the un-reset anchor must actually be in the hidden \
             phase at the moment of the edit"
        );

        // `on_key_down`'s own reset: `self.caret_blink_anchor_ms =
        // now_ms()` — the new anchor *is* the edit instant.
        let reset_anchor = edit_instant;
        assert!(
            caret_blink_phase_at(reset_anchor, edit_instant),
            "restarting the anchor at the moment of the edit must read as \
             visible immediately, not silently inherit the stale hidden phase"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn page_mode_zero_delta_scrolls_nothing() {
        // Regression: `f64::signum()` returns `1.0` (never `0.0`) for a
        // `0.0` input, so a prior version of `wheel_delta` that rounded up
        // to `.max(1.0)` whole pages always produced a full-page scroll
        // here instead of none — a horizontal-only page-mode wheel event
        // (deltaY == 0.0) must not move a vertical ScrollArea at all.
        assert_eq!(
            CanvasApp::wheel_delta(0.0, 2, 180.0),
            WheelDelta::Pixels(0.0)
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn page_mode_fractional_delta_scrolls_proportionally() {
        // Regression: the same prior version's `.max(1.0)` rounded *every*
        // nonzero delta up to a full page, losing all granularity — a
        // quarter-page notch must scroll a quarter of the viewport, not the
        // whole 180px.
        assert_eq!(
            CanvasApp::wheel_delta(0.25, 2, 180.0),
            WheelDelta::Pixels(45.0)
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn page_mode_whole_delta_scrolls_one_full_viewport() {
        assert_eq!(
            CanvasApp::wheel_delta(1.0, 2, 180.0),
            WheelDelta::Pixels(180.0)
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn line_mode_passes_the_raw_delta_through_as_lines() {
        assert_eq!(
            CanvasApp::wheel_delta(3.0, 1, 180.0),
            WheelDelta::Lines(3.0)
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pixel_mode_passes_the_raw_delta_through_as_pixels() {
        assert_eq!(
            CanvasApp::wheel_delta(42.0, 0, 180.0),
            WheelDelta::Pixels(42.0)
        );
    }

    // ---- #445: `css_cursor_write` ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn first_write_is_never_skipped_even_when_default() {
        // The regression this split-out function exists for: a fresh
        // `<canvas>` can inherit a non-`default` CSS `cursor` from the
        // surrounding page, so the very first resolved
        // `PointerCursor::Default` must still be written — `prev: None`
        // (nothing written yet), not `prev: Some(PointerCursor::Default)`,
        // is what distinguishes "never written" from "already default".
        assert_eq!(
            css_cursor_write(None, PointerCursor::Default),
            Some("default")
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_real_repeat_is_skipped() {
        assert_eq!(
            css_cursor_write(Some(PointerCursor::Default), PointerCursor::Default),
            None
        );
        assert_eq!(
            css_cursor_write(Some(PointerCursor::Text), PointerCursor::Text),
            None
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn an_actual_change_writes_the_matching_css_value() {
        assert_eq!(
            css_cursor_write(Some(PointerCursor::Default), PointerCursor::Text),
            Some("text")
        );
        assert_eq!(
            css_cursor_write(Some(PointerCursor::Text), PointerCursor::Pointer),
            Some("pointer")
        );
        assert_eq!(
            css_cursor_write(Some(PointerCursor::Pointer), PointerCursor::Default),
            Some("default")
        );
    }

    // ---- #372: DOM keydown -> `Key` translation ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn named_dom_keys_translate_to_their_key_variant() {
        assert_eq!(key_from_dom_key_string("ArrowLeft"), Key::Left);
        assert_eq!(key_from_dom_key_string("ArrowRight"), Key::Right);
        assert_eq!(key_from_dom_key_string("Home"), Key::Home);
        assert_eq!(key_from_dom_key_string("End"), Key::End);
        assert_eq!(key_from_dom_key_string("Backspace"), Key::Backspace);
        assert_eq!(key_from_dom_key_string("Delete"), Key::Delete);
        assert_eq!(key_from_dom_key_string("Escape"), Key::Escape);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_single_char_dom_key_becomes_key_char() {
        // `KeyboardEvent.key` is already shift/layout-resolved by the
        // browser — "A" (Shift held) and "a" (bare) are both single-char
        // strings and must round-trip to the matching `Key::Char`.
        assert_eq!(key_from_dom_key_string("a"), Key::Char('a'));
        assert_eq!(key_from_dom_key_string("A"), Key::Char('A'));
        assert_eq!(key_from_dom_key_string("é"), Key::Char('é'));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn an_unrecognized_multi_char_dom_key_becomes_key_other() {
        // A modifier key's own name ("Shift") is multi-char and unnamed
        // above — it must not collapse into some arbitrary `Key::Char`.
        assert_eq!(
            key_from_dom_key_string("Shift"),
            Key::Other("Shift".to_string())
        );
    }

    // ---- #372: canvas `TextField` click-to-focus ----

    fn text_field_app() -> (mikui_core::components::Mikui, NodeId) {
        let app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field = root.children[0];
        (app, field)
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_an_enabled_text_field_focuses_it() {
        let (mut app, field) = text_field_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));
        assert_eq!(app.tree().focused_text_field(), Some(field));
        // Focusing the already-focused field again is a no-op.
        assert!(!focus_or_blur_text_field(app.tree_mut(), Some(field)));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_a_disabled_text_field_does_not_focus_it() {
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi").disabled(true));
        let field = app.tree().get(app.tree().root()).unwrap().children[0];
        assert!(!focus_or_blur_text_field(app.tree_mut(), Some(field)));
        assert_eq!(app.tree().focused_text_field(), None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_elsewhere_blurs_a_focused_text_field() {
        let (mut app, field) = text_field_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));
        // A miss (empty space, or a hit on some other node) blurs it.
        assert!(focus_or_blur_text_field(app.tree_mut(), None));
        assert_eq!(app.tree().focused_text_field(), None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn releasing_a_drag_outside_the_field_keeps_it_focused_instead_of_blurring() {
        // #446 follow-up regression (post-merge codex review):
        // `on_pointer_up` used to feed `focus_or_blur_text_field` straight
        // from `click` (the pointer release's own hit-test), so a release
        // past the dragged field's own edge — where `click` is `None`,
        // the same shape as a miss on empty space — blurred the field it
        // was still mid-drag-selecting inside. `text_field_release_focus_target`
        // always prefers the in-progress drag's own node over that miss.
        let (mut app, field) = text_field_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));
        assert_eq!(app.tree().focused_text_field(), Some(field));

        let focus_target = text_field_release_focus_target(Some(field), None);
        assert!(!focus_or_blur_text_field(app.tree_mut(), focus_target));
        assert_eq!(
            app.tree().focused_text_field(),
            Some(field),
            "a release that completes a text-field drag must not blur it"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_genuine_miss_with_no_drag_in_progress_still_blurs() {
        let (mut app, field) = text_field_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));

        let focus_target = text_field_release_focus_target(None, None);
        assert!(focus_or_blur_text_field(app.tree_mut(), focus_target));
        assert_eq!(app.tree().focused_text_field(), None);
    }

    // ---- #581 review round 4: canvas `Textarea` focus/caret/keyboard/
    // clipboard — the review's own canvas finding: `CanvasApp`'s focus,
    // keyboard-editing, and clipboard paths all only ever recognized
    // `NodeKind::TextField`, leaving a canvas-mounted `Textarea` able to
    // render but never receive focus or edits at all. ----

    fn textarea_app() -> (mikui_core::components::Mikui, NodeId) {
        let app =
            mikui_core::components::Mikui::new().child(mikui_core::components::Textarea::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field = root.children[0];
        (app, field)
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_an_enabled_textarea_focuses_it() {
        let (mut app, field) = textarea_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));
        assert_eq!(app.tree().focused_text_field(), Some(field));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_a_disabled_textarea_does_not_focus_it() {
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").disabled(true));
        let field = app.tree().get(app.tree().root()).unwrap().children[0];
        assert!(!focus_or_blur_text_field(app.tree_mut(), Some(field)));
        assert_eq!(app.tree().focused_text_field(), None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_click_on_a_textarea_also_sets_the_keyboard_focus_ring() {
        // `clicked_keyboard_focus` is `focused_node`'s own half of a
        // click's consequence, independent of `focus_or_blur_text_field`
        // — see that function's own doc for why a `Textarea` needs this
        // too (the next Tab press must resume from it, not restart).
        let (app, field) = textarea_app();
        assert_eq!(clicked_keyboard_focus(app.tree(), Some(field)), Some(field));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_lands_on_an_enabled_textarea_and_focuses_it_for_typing() {
        // The review's own literal repro: Tab must be able to reach a
        // canvas `Textarea` at all. `focus_order` is the Custom-node
        // hit-test-fallback fix (#581 review round 4, mirroring native
        // `WgpuApp::focus_order`'s own round-3 fix) — without it this
        // assertion fails with an empty order, since `NodeKind::Custom`
        // records no `layouts` entry of its own.
        let (app, field) = textarea_app();
        let output = walk_output_for(&app, &HashMap::new());
        let order = focus_order(app.tree(), &output.layouts);
        assert_eq!(order, vec![field], "an enabled textarea must be a Tab stop");

        let mut app = app;
        assert!(sync_text_field_focus_for_tab(app.tree_mut(), field));
        assert_eq!(app.tree().focused_text_field(), Some(field));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_excludes_a_disabled_textarea() {
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").disabled(true));
        let output = walk_output_for(&app, &HashMap::new());
        let order = focus_order(app.tree_mut(), &output.layouts);
        assert!(
            order.is_empty(),
            "a disabled textarea must never be a Tab stop"
        );
    }

    // ---- #581 review round 5: canvas keyboard parity for checkbox/
    // radio_group/select/tabs ----

    /// #581 review round 5 (literal review finding): "WebGPU canvas
    /// omits keyboard support for Checkbox, RadioGroup, Select, and
    /// Tabs." [`focus_order`] must include an enabled one of each,
    /// alongside a `Button`, in document order — mirrors the native
    /// `focus_order_includes_enabled_new_controls_and_excludes_disabled_ones`
    /// test exactly, and must exclude a disabled one of each too.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_includes_enabled_checkbox_radio_group_select_and_tabs_and_excludes_disabled_ones(
    ) {
        use mikui_core::components::{
            Button, Checkbox, Mikui as CoreMikui, RadioGroup, Select, Tabs,
        };

        let core = CoreMikui::new()
            .child(Button::new("A").on_press(|| {}))
            .child(Checkbox::new())
            .child(Checkbox::new().disabled(true))
            .child(RadioGroup::new().option("x").option("y"))
            .child(RadioGroup::new().option("x").disabled(true))
            .child(Select::new().option("x").option("y"))
            .child(Select::new().option("x").disabled(true))
            .child(Tabs::new().tab("A", mikui_core::components::View::new()))
            .child(
                Tabs::new()
                    .tab("A", mikui_core::components::View::new())
                    .disabled(true),
            );

        // An enabled `Tabs` stops on its selected tab and on the panel, a
        // disabled one on its panel.
        let (tab, panel, disabled_panel) = {
            let tree = core.tree();
            let top = &tree.get(tree.root()).unwrap().children;
            let read = |at: usize| mikui_core::components::tabs::read(tree, top[at]).unwrap();
            let (enabled, disabled) = (read(7), read(8));
            (
                enabled.triggers[0],
                enabled.panels[0].unwrap(),
                disabled.panels[0].unwrap(),
            )
        };
        let node_kinds = |tree: &AppTree, ids: &[NodeId]| -> Vec<String> {
            ids.iter()
                .map(|&id| match &tree.get(id).unwrap().kind {
                    _ if id == tab => "tab".to_string(),
                    _ if id == panel => "panel".to_string(),
                    _ if id == disabled_panel => "disabled panel".to_string(),
                    NodeKind::Button(_) => "button".to_string(),
                    NodeKind::Custom { type_name, .. } => type_name.clone(),
                    other => format!("{other:?}"),
                })
                .collect()
        };

        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            node_kinds(core.tree(), &order),
            vec![
                "button",
                "checkbox",
                "radio_group",
                "select",
                "tab",
                "panel",
                "disabled panel"
            ],
            "every enabled control must be a Tab stop, in document order, \
             and every disabled one must be skipped: {order:?}"
        );
    }

    /// #581 review round 5: a click on an enabled `checkbox`/
    /// `radio_group`/`select` must also set [`CanvasApp::
    /// focused_node`] via [`clicked_keyboard_focus`] (round 4 only
    /// widened this for `"textarea"`) — otherwise an arrow/Space key
    /// right after clicking one of these three does nothing, and the
    /// next Tab press restarts the cycle instead of advancing from it,
    /// the exact regression the native round-3 fix's own doc describes.
    /// A disabled one of each must still decline, same as a disabled
    /// `TextField` already does.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicked_keyboard_focus_also_tracks_the_three_newly_keyboard_operable_custom_controls() {
        use mikui_core::components::{Checkbox, Mikui as CoreMikui, RadioGroup, Select};

        let core = CoreMikui::new()
            .child(Checkbox::new())
            .child(Checkbox::new().disabled(true))
            .child(RadioGroup::new().option("x").option("y"))
            .child(Select::new().option("x").option("y"));
        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order.len(),
            3,
            "fixture precondition: checkbox, radio_group, select: {order:?}"
        );
        let (checkbox, radio_group, select) = (order[0], order[1], order[2]);
        let disabled_checkbox = core
            .tree()
            .nodes()
            .find(|n| {
                matches!(&n.kind, NodeKind::Custom { type_name, props }
                    if type_name == "checkbox"
                        && props.get("disabled").and_then(|v| v.as_bool()).unwrap_or(false))
            })
            .expect("fixture must contain a disabled checkbox")
            .id;

        for &id in &[checkbox, radio_group, select] {
            assert_eq!(
                clicked_keyboard_focus(core.tree(), Some(id)),
                Some(id),
                "clicking an enabled {id:?} must set focused_node to it"
            );
        }
        assert_eq!(
            clicked_keyboard_focus(core.tree(), Some(disabled_checkbox)),
            None,
            "clicking a disabled checkbox must not set focused_node"
        );
    }

    /// #581 review round 5: Space toggles a Tab-focused `checkbox` via
    /// [`apply_focused_custom_control_key`], the same tree-level
    /// write-back a mouse click already dispatches through. A repeat
    /// `KeyDown` (held key) must not toggle it a second time — mirrors
    /// the native `space_key_toggles_a_focused_checkbox_and_ignores_repeats`
    /// test exactly.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_focused_custom_control_key_toggles_a_focused_checkbox_and_ignores_repeats() {
        use mikui_core::components::{Checkbox, Mikui as CoreMikui};

        let mut app = CoreMikui::new().child(Checkbox::new());
        let checkbox_id = app.tree().get(app.tree().root()).unwrap().children[0];

        let is_checked = |app: &mikui_core::components::Mikui| -> bool {
            match &app.tree().get(checkbox_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props
                    .get("checked")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                _ => panic!("expected a Custom checkbox node"),
            }
        };
        assert!(!is_checked(&app));

        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            checkbox_id,
            &Key::Space,
            false
        ));
        assert!(is_checked(&app), "Space must toggle the focused checkbox");

        assert!(
            !apply_focused_custom_control_key(app.tree_mut(), checkbox_id, &Key::Space, true),
            "a repeat KeyDown must be ignored outright, not dispatched"
        );
        assert!(
            is_checked(&app),
            "a repeat KeyDown (held Space) must not toggle it again"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn checkbox_space_repeat_ownership_requires_an_enabled_visible_checkbox() {
        use mikui_core::components::{Checkbox, Mikui as CoreMikui, TextField, View};

        let app = CoreMikui::new()
            .child(Checkbox::new())
            .child(Checkbox::new().disabled(true))
            .child(TextField::new(""))
            .child(Checkbox::new().class("hidden"))
            .child(View::new().class("hidden sm:block").child(Checkbox::new()));
        let tree = app.tree();
        let ids = &tree.get(tree.root()).unwrap().children;
        assert!(is_enabled_visible_checkbox(tree, ids[0], 800.0));
        for &id in &ids[1..4] {
            assert!(!is_enabled_visible_checkbox(tree, id, 800.0));
        }
        let nested = tree.get(ids[4]).unwrap().children[0];
        assert!(is_enabled_visible_checkbox(tree, nested, 800.0));
        assert!(!is_enabled_visible_checkbox(tree, nested, 400.0));
    }

    /// #581 review round 5: ArrowRight/ArrowLeft on a Tab-focused
    /// `radio_group` must cycle its selection via
    /// [`apply_focused_custom_control_key`], wrapping at both ends —
    /// mirrors the native `arrow_keys_cycle_a_focused_radio_group_wrapping_at_both_ends`
    /// test exactly.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_focused_custom_control_key_cycles_a_focused_radio_group_wrapping_at_both_ends() {
        use mikui_core::components::{Mikui as CoreMikui, RadioGroup};

        let mut app = CoreMikui::new().child(RadioGroup::new().option("x").option("y").option("z"));
        let radio_id = app.tree().get(app.tree().root()).unwrap().children[0];

        let selected = |app: &mikui_core::components::Mikui| -> Option<u64> {
            match &app.tree().get(radio_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.get("selected").and_then(|v| v.as_u64()),
                _ => panic!("expected a Custom radio_group node"),
            }
        };
        assert_eq!(selected(&app), None);

        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            radio_id,
            &Key::Right,
            false
        ));
        assert_eq!(selected(&app), Some(0));
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            radio_id,
            &Key::Left,
            false
        ));
        assert_eq!(
            selected(&app),
            Some(2),
            "ArrowLeft from the first option must wrap to the last"
        );
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            radio_id,
            &Key::Right,
            false
        ));
        assert_eq!(selected(&app), Some(0));
    }

    /// #581 review round 5: a focused, closed `select` opens on
    /// ArrowDown (highlighting, not confirming); a focused, open one
    /// commits the live highlight on Enter — mirrors the native
    /// `select_keyboard_dispatch_opens_highlights_confirms_and_escape_closes`
    /// test's own open/highlight/confirm portion (Escape-closes stays a
    /// `CanvasApp`-level concern, already covered by
    /// `blur_focused_text_field`'s own tests, and unaffected by this
    /// round's change either way since `select` never drives
    /// `focused_text_field`).
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_focused_custom_control_key_opens_highlights_and_confirms_a_select() {
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut app =
            CoreMikui::new().child(Select::native("Fruit").option("x").option("y").option("z"));
        let select_id = app.tree().get(app.tree().root()).unwrap().children[0];

        let props_of = |app: &mikui_core::components::Mikui| -> serde_json::Value {
            match &app.tree().get(select_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        assert!(!is_open(&props_of(&app)));
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert!(
            is_open(&props_of(&app)),
            "ArrowDown on a closed, focused select must open it"
        );
        let highlighted = props_of(&app).get("highlighted").and_then(|v| v.as_u64());

        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert_eq!(
            props_of(&app).get("highlighted").and_then(|v| v.as_u64()),
            highlighted.map(|h| h + 1),
            "ArrowDown on an already-open select must move the highlight, not reopen it"
        );

        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Enter,
            false
        ));
        let committed_selected = props_of(&app).get("selected").and_then(|v| v.as_u64());
        assert_eq!(
            committed_selected,
            props_of(&app).get("highlighted").and_then(|v| v.as_u64()),
            "Enter while open must commit the live highlight"
        );
        assert!(
            !is_open(&props_of(&app)),
            "Enter must close the list once it confirms"
        );
    }

    /// #581 review round 5: [`apply_focused_custom_control_key`] must
    /// decline (return `false`, no write-back) when nothing is focused,
    /// when the focused node isn't one of these four kinds, and when the
    /// key isn't one the focused kind recognizes at all — so the caller
    /// (`CanvasApp::on_key_down`) correctly falls through to
    /// `apply_key_to_scroll_area` instead of swallowing the event.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_focused_custom_control_key_declines_an_unrelated_node_and_an_unrecognized_key() {
        use mikui_core::components::{Checkbox, Mikui as CoreMikui, TextField};

        let mut app = CoreMikui::new()
            .child(Checkbox::new())
            .child(TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let (checkbox_id, text_field_id) = (root.children[0], root.children[1]);

        assert!(
            !apply_focused_custom_control_key(app.tree_mut(), text_field_id, &Key::Space, false),
            "a TextField is not one of these three Custom kinds"
        );
        assert!(
            !apply_focused_custom_control_key(app.tree_mut(), checkbox_id, &Key::Left, false),
            "Left/Right/Up/Down are not checkbox gestures -- only Space is"
        );
    }

    /// #581 review round 6: "WebGPU canvas Select cannot be dismissed
    /// with Escape." [`close_focused_open_select`] is the function
    /// `CanvasApp::on_key_down`'s `Escape` branch calls (added this
    /// round) to actually close it — exercised directly here the same
    /// way the surrounding `Escape`-branch tests already simulate that
    /// branch's other constituent calls (see
    /// `escape_clears_a_pending_text_field_drag_so_a_later_release_does_not_resurrect_it`
    /// just above) rather than through a full `CanvasApp`/`KeyboardEvent`.
    /// Mirrors native's own `select_keyboard_dispatch_opens_highlights_
    /// confirms_and_escape_closes` test's own Escape half.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn close_focused_open_select_closes_an_open_select_without_changing_its_selection() {
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut app =
            CoreMikui::new().child(Select::native("Fruit").option("x").option("y").option("z"));
        let select_id = app.tree().get(app.tree().root()).unwrap().children[0];

        let props_of = |app: &mikui_core::components::Mikui| -> serde_json::Value {
            match &app.tree().get(select_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        assert!(
            !close_focused_open_select(app.tree_mut(), Some(select_id)),
            "a closed select has nothing to close"
        );
        // The first ArrowDown only opens the list (highlight starts at
        // the current selection, 0); a second one is what actually
        // moves the highlight -- mirrors native's own
        // `select_keyboard_dispatch_opens_highlights_confirms_and_
        // escape_closes` test, which reads the two ArrowDowns apart for
        // the same reason.
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert!(is_open(&props_of(&app)), "fixture precondition: now open");
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        let highlighted_before = props_of(&app).get("highlighted").and_then(|v| v.as_u64());
        let selected_before = props_of(&app).get("selected").and_then(|v| v.as_u64());
        assert_ne!(
            highlighted_before, selected_before,
            "sanity: the second ArrowDown must have actually moved the highlight away from the selection"
        );

        assert!(close_focused_open_select(app.tree_mut(), Some(select_id)));
        assert!(
            !is_open(&props_of(&app)),
            "Escape must close an open select"
        );
        assert_eq!(
            props_of(&app).get("selected").and_then(|v| v.as_u64()),
            selected_before,
            "Escape must not commit the live highlight"
        );

        assert!(
            !close_focused_open_select(app.tree_mut(), Some(select_id)),
            "already closed -- nothing left to do"
        );
        assert!(
            !close_focused_open_select(app.tree_mut(), None),
            "no focused node at all"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn native_select_typeahead_clears_when_keyboard_focus_leaves() {
        use mikui_core::components::{select, Button, Mikui as CoreMikui, Select};

        let mut app = CoreMikui::new()
            .child(Select::native("Status").option("Choose").option("Todo"))
            .child(Button::new("Next").on_press(|| {}));
        let tree = app.tree_mut();
        let [id, next] = tree.get(tree.root()).unwrap().children[..] else {
            panic!("expected a select and a button")
        };
        let mut focused = Some(id);
        for leave_canvas in [false, true] {
            assert_eq!(select::typeahead(tree, id, 't', 0.), Some(None));
            assert!(!set_focused_node(tree, &mut focused, Some(id)));
            assert_eq!(select::typeahead(tree, id, ' ', 1.), Some(None));
            if leave_canvas {
                assert!(clear_focus_on_canvas_blur(tree, &mut focused));
            } else {
                assert!(!set_focused_node(tree, &mut focused, Some(next)));
            }
            assert_ne!(focused, Some(id));
            assert!(!set_focused_node(tree, &mut focused, Some(id)));
            // Supply a time within the same prefix window so a timeout
            // cannot hide a missing focus reset.
            assert_eq!(select::typeahead(tree, id, ' ', 2.), None);
            assert!(apply_focused_custom_control_key(
                tree,
                id,
                &Key::Space,
                false
            ));
            let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                panic!("expected a select")
            };
            assert_eq!(props["open"], true);
            assert_eq!(select::trigger_label(props), "Todo");
            assert!(close_focused_open_select(tree, Some(id)));
        }
    }

    /// #581 review round 7: "WebGPU Select stays expanded when focus
    /// moves away. Open the first of two Selects, press Tab, then open
    /// the second. Both lists remain expanded, and Escape closes only
    /// the second because dismissal uses the current focus." Exercises
    /// the free [`set_focused_node`] function directly — the same way
    /// the round 6 test just above exercises `close_focused_open_select`
    /// directly — rather than through a full `CanvasApp`, which needs a
    /// live WebGPU device/surface this plain `#[wasm_bindgen_test]`
    /// (run via `wasm-pack test --node`) doesn't have. Mirrors native's
    /// own `tabbing_away_from_an_open_select_closes_it_without_
    /// committing_its_highlight` test.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn set_focused_node_closes_the_select_focus_is_leaving_without_committing_its_highlight() {
        use mikui_core::components::{Mikui as CoreMikui, Select};

        let mut app = CoreMikui::new()
            .child(Select::native("Fruit").option("x").option("y").option("z"))
            .child(Select::native("Fruit").option("p").option("q").option("r"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let (first_id, second_id) = (root.children[0], root.children[1]);

        let props_of = |app: &mikui_core::components::Mikui, id: NodeId| -> serde_json::Value {
            match &app.tree().get(id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        let mut focused_node = None;
        assert!(
            !set_focused_node(app.tree_mut(), &mut focused_node, Some(first_id)),
            "nothing was focused before -- there was no open select to close"
        );
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            first_id,
            &Key::Down,
            false
        ));
        assert!(
            is_open(&props_of(&app, first_id)),
            "fixture precondition: the first select is open"
        );
        // A second ArrowDown actually moves the highlight away from the
        // selection, same reason the round 6 test above needs one too.
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            first_id,
            &Key::Down,
            false
        ));
        let first_selected_before = props_of(&app, first_id)
            .get("selected")
            .and_then(|v| v.as_u64());
        let first_highlighted_before = props_of(&app, first_id)
            .get("highlighted")
            .and_then(|v| v.as_u64());
        assert_ne!(
            first_highlighted_before, first_selected_before,
            "sanity: the second ArrowDown must have moved the highlight"
        );

        assert!(
            set_focused_node(app.tree_mut(), &mut focused_node, Some(second_id)),
            "#581 review round 8: this return value is what \
             CanvasApp::apply_tab_press now reads to decide whether it must \
             rebuild layout before scrolling the new focus target into view \
             -- it must report true exactly when it actually closed one"
        );
        assert_eq!(focused_node, Some(second_id));
        assert!(
            !is_open(&props_of(&app, first_id)),
            "leaving the first select via set_focused_node must close it, \
             the same way Escape would"
        );
        assert_eq!(
            props_of(&app, first_id)
                .get("selected")
                .and_then(|v| v.as_u64()),
            first_selected_before,
            "closing it on focus-away must not commit its live highlight"
        );

        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            second_id,
            &Key::Down,
            false
        ));
        assert!(
            is_open(&props_of(&app, second_id)),
            "the second select must still open normally once focused"
        );
        assert!(
            !is_open(&props_of(&app, first_id)),
            "opening the second select must not reopen the first"
        );
    }

    /// #581 review round 8: "Canvas controls can keep receiving
    /// keystrokes after a resize hides them... A Select inside a `hidden
    /// sm:block` View can therefore stay open and accept a selection
    /// after the View disappears. Clear hidden keyboard focus through
    /// the same setter that dismisses the Select on Tab."
    /// [`clear_focused_node_if_hidden_at_viewport`] is the function
    /// `CanvasApp::rebuild_and_render` now calls on every rebuild
    /// (including the one `CanvasApp::resize` triggers) to enforce
    /// exactly that; this drives it directly, the same level this
    /// module's test suite can actually reach without a `CanvasApp`/GPU
    /// device (see this module's own repeated doc note on that
    /// limitation).
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clearing_hidden_focus_closes_an_open_select_the_same_way_tab_away_does() {
        use mikui_core::components::{Mikui as CoreMikui, Select, View};

        let mut app = CoreMikui::new().child(
            View::new()
                .class("hidden sm:block")
                .child(Select::native("Fruit").option("x").option("y").option("z")),
        );
        let view_id = app.tree().get(app.tree().root()).unwrap().children[0];
        let select_id = app.tree().get(view_id).unwrap().children[0];

        let props_of = |app: &mikui_core::components::Mikui| -> serde_json::Value {
            match &app.tree().get(select_id).unwrap().kind {
                NodeKind::Custom { props, .. } => props.clone(),
                _ => panic!("expected a Custom select node"),
            }
        };
        let is_open =
            |p: &serde_json::Value| p.get("open").and_then(|v| v.as_bool()).unwrap_or(false);

        let mut focused_node = Some(select_id);
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert!(
            is_open(&props_of(&app)),
            "fixture precondition: the select is open and focused"
        );

        // #sm: (640px) -- still visible above it, so a rebuild at this
        // width must leave the open, focused select alone.
        assert!(
            !clear_focused_node_if_hidden_at_viewport(app.tree_mut(), &mut focused_node, 800.0),
            "the select is visible at 800px -- nothing to clear"
        );
        assert_eq!(focused_node, Some(select_id));
        assert!(
            is_open(&props_of(&app)),
            "the select must still be open at a width where it's visible"
        );

        // A resize crosses the `sm:` breakpoint down to 600px -- the
        // `hidden sm:block` wrapper now hides the select (and, with it,
        // the keyboard focus that was sitting on it).
        assert!(
            clear_focused_node_if_hidden_at_viewport(app.tree_mut(), &mut focused_node, 600.0),
            "the select is hidden below the sm: breakpoint -- its focus must clear"
        );
        assert_eq!(
            focused_node, None,
            "the hidden select must no longer be the keyboard-focused node, or a \
             later ArrowDown/Enter key dispatch would still reach it"
        );
        assert!(
            !is_open(&props_of(&app)),
            "clearing hidden focus must close the select through set_focused_node, \
             the same way Tabbing away from it does -- not leave it open and \
             invisible, ready to reappear expanded the instant it's shown again"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn typing_into_a_focused_textarea_inserts_at_the_caret() {
        let (mut app, field) = textarea_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_textarea_key(
            app.tree_mut(),
            &Key::Char('!'),
            false,
            false,
            false
        ));
        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.get("value").and_then(|v| v.as_str()), Some("hi!"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn enter_inserts_a_newline_instead_of_being_declined() {
        // The review's own second canvas concern folded into this
        // round's broader fix: `Enter` must create a new line, not fall
        // through as an unhandled key the way it would for a single-line
        // `TextField`.
        let (mut app, field) = textarea_app();
        mikui_core::components::textarea::edit(app.tree_mut(), field, |s| {
            *s = TextareaEditState::from_parts("hi", 1, None);
        });
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_textarea_key(
            app.tree_mut(),
            &Key::Enter,
            false,
            false,
            false
        ));
        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.get("value").and_then(|v| v.as_str()), Some("h\ni"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn arrow_up_and_down_move_the_caret_between_lines() {
        let (mut app, field) = textarea_app();
        mikui_core::components::textarea::edit(app.tree_mut(), field, |s| {
            *s = TextareaEditState::from_parts("ab\ncd", 1, None);
        });
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_textarea_key(
            app.tree_mut(),
            &Key::Down,
            false,
            false,
            false
        ));
        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(
            props.get("caret").and_then(|v| v.as_u64()),
            Some(4),
            "Down from column 1 of \"ab\" must land on column 1 of \"cd\" \
             (byte offset 4), not fall through as an unhandled key"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_disabled_textarea_declines_every_key() {
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Textarea::new("hi").disabled(true));
        let field = app.tree().get(app.tree().root()).unwrap().children[0];
        app.tree_mut().focus_text_field(field);
        assert!(!apply_focused_textarea_key(
            app.tree_mut(),
            &Key::Char('x'),
            false,
            false,
            false
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copying_a_multiline_textarea_selection_preserves_its_newlines() {
        // #581 review round 4 regression: `copy_focused_text_field_selection`
        // must dispatch to `TextareaEditState`, not always `TextEditState`
        // — `TextEditState::from_parts` strips line breaks (its own
        // single-line contract), which would silently join "ab\ncd"'s two
        // lines into "abcd" before ever extracting the selection.
        let (mut app, field) = textarea_app();
        mikui_core::components::textarea::edit(app.tree_mut(), field, |s| {
            *s = TextareaEditState::from_parts("ab\ncd", 5, Some(0));
        });
        app.tree_mut().focus_text_field(field);
        assert_eq!(
            copy_focused_text_field_selection(app.tree()),
            Some("ab\ncd".to_string()),
            "the selection's own newline must survive the copy"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn deleting_a_textarea_selection_removes_it() {
        let (mut app, field) = textarea_app();
        mikui_core::components::textarea::edit(app.tree_mut(), field, |s| {
            *s = TextareaEditState::from_parts("ab\ncd", 5, Some(0));
        });
        app.tree_mut().focus_text_field(field);
        assert!(delete_focused_text_field_selection(app.tree_mut()));
        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.get("value").and_then(|v| v.as_str()), Some(""));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pasting_multiline_text_into_a_textarea_creates_new_lines() {
        // #581 review round 4 regression: `paste_into_focused_text_field`
        // must also dispatch to `TextareaEditState` — `TextEditState::
        // paste` strips line breaks out of the pasted text itself, which
        // would flatten a multi-line clipboard value into one line
        // instead of actually creating new lines in the `Textarea`.
        let (mut app, field) = textarea_app();
        app.tree_mut().focus_text_field(field);
        // `textarea_app`'s caret defaults to the end of "hi" (byte 2).
        assert!(paste_into_focused_text_field(app.tree_mut(), "x\ny"));
        let NodeKind::Custom { props, .. } = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.get("value").and_then(|v| v.as_str()), Some("hix\ny"));
    }

    // ---- #446 follow-up: multi-pointer isolation (codex review) ----
    //
    // `on_pointer_down`/`on_pointer_move`/`on_pointer_up`/
    // `on_lost_pointer_capture` each gate on one of these two pure
    // decisions before touching `text_field_drag`/`drag_pointer_id` — a
    // true end-to-end regression (two concurrent `pointer_id`s actually
    // racing through the DOM) needs a multi-pointer dispatch harness
    // this crate's test module doesn't have (no `CanvasApp` is ever
    // constructed here at all — see this module's own top comment), so
    // this is the decision itself, exhaustively.

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn no_drag_in_progress_lets_any_pointer_begin_or_steer_one() {
        assert!(pointer_may_drive_the_drag(None, 1));
        assert!(pointer_may_drive_the_drag(None, 2));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn the_owning_pointer_may_keep_driving_its_own_drag() {
        assert!(pointer_may_drive_the_drag(Some(1), 1));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_second_pointer_may_not_steer_a_drag_it_does_not_own() {
        // #446 follow-up regression (codex review): a second
        // simultaneous pointer (multi-touch, pen+touch) must not hijack
        // or steer a drag some other pointer already owns.
        assert!(!pointer_may_drive_the_drag(Some(1), 2));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn only_the_owning_pointer_can_end_or_cancel_its_own_drag() {
        assert!(pointer_owns_the_drag(Some(1), 1));
        assert!(!pointer_owns_the_drag(Some(1), 2));
        // Unlike `pointer_may_drive_the_drag`, no drag in progress at
        // all is also "doesn't own it" — there's nothing to end/cancel.
        assert!(!pointer_owns_the_drag(None, 1));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_foreign_pointers_release_must_be_ignored_as_completely_as_its_press_was() {
        // #446 follow-up regression (codex review): `on_pointer_down`
        // early-returns entirely (touching nothing, not even
        // `self.pointer`) for a pointer that doesn't own an in-progress
        // drag — pointer A drags, pointer B taps elsewhere, B's press is
        // ignored outright. `on_pointer_up` used to guard only the
        // drag-node-specific cleanup, so B's *release* still ran
        // `self.pointer.on_release` unconditionally — consuming
        // whatever A's own press had armed and potentially blurring A's
        // actively-dragged field. The fix mirrors `on_pointer_down`'s
        // own early-return shape: B's release must be a complete no-op,
        // gated (#454 update: via `admit_release`/`armed_pointer_id` now,
        // not `drag_pointer_id` directly — see that function's own doc)
        // by the exact same `pointer_may_drive_the_drag` decision
        // `on_pointer_down` already uses and this suite already proves
        // correct above. A true press(A)/press-ignored(B)/release(B)
        // sequence needs a live `CanvasApp` (a real GPU device + DOM
        // canvas) this crate's test harness can't construct — see this
        // module's own top comment — so this pins the underlying
        // decision `on_pointer_up`'s guard is built on, which is what
        // makes that real sequence safe.
        let a_is_dragging = Some(1);
        let bs_press_and_release = 2;
        assert!(!pointer_may_drive_the_drag(
            a_is_dragging,
            bs_press_and_release
        ));
        // A's own release, by contrast, must still go through.
        assert!(pointer_may_drive_the_drag(a_is_dragging, 1));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn interleaved_release_ordering_still_rejects_the_foreign_pointers_delayed_release() {
        // #454 repro, driven through real mutable state (not just the
        // pure decision functions in isolation, unlike the test above) —
        // `drag_pointer_id`/`armed` here model `CanvasApp`'s own
        // same-named fields exactly, mutated the same way
        // `on_pointer_down`/`on_pointer_up` mutate them via
        // `admit_press`/`admit_release`.
        let mut armed: Option<i32> = None;
        let mut drag_pointer_id: Option<i32> = None;

        // Pointer A presses a `TextField` and begins dragging.
        assert!(admit_press(drag_pointer_id, &mut armed, 1));
        drag_pointer_id = Some(1);

        // Pointer B presses elsewhere while A's drag is active — ignored
        // outright, `armed` untouched.
        assert!(!admit_press(drag_pointer_id, &mut armed, 2));
        assert_eq!(armed, Some(1));

        // A releases, completing its drag — `on_pointer_up` resets
        // `drag_pointer_id` back to `None`, same as `settle_interrupted_
        // drag`'s own `self.drag_pointer_id = None`. `armed` is a
        // separate field and is *not* reset here.
        assert!(admit_release(armed, 1));
        drag_pointer_id = None;

        // B *then* releases. The bug this closes: a check against
        // `drag_pointer_id` alone reads its now-stale `None` as "no drag
        // to protect" and wrongly admits B here.
        assert!(pointer_may_drive_the_drag(drag_pointer_id, 2));
        // `armed` still holds `Some(1)` — B's own press never touched it
        // — so the real guard (`admit_release`, gating on `armed`, not
        // `drag_pointer_id`) still correctly rejects B's release.
        assert!(!admit_release(armed, 2));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_foreign_pointers_release_is_rejected_even_when_it_arrives_before_the_owning_pointers_own_release(
    ) {
        // #454: the opposite interleaving from the test above — B's
        // (still-foreign) release arrives *before* A's own. Both
        // `drag_pointer_id` and `armed` still name A at that point, so
        // this case was never the gap; pinned alongside the delayed-
        // release case so a future change can't fix one ordering by
        // breaking the other.
        let mut armed: Option<i32> = None;
        let drag_pointer_id = {
            assert!(admit_press(None, &mut armed, 1));
            Some(1)
        };
        assert!(!admit_press(drag_pointer_id, &mut armed, 2));

        assert!(!admit_release(armed, 2));
        // A's own release must still go through afterward.
        assert!(admit_release(armed, 1));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn armed_pointer_id_still_hands_off_cleanly_to_a_fresh_pointer_once_the_drag_has_ended() {
        // #454 regression guard: `armed_pointer_id` must not permanently
        // stick to whichever pointer last dragged. Once A's drag has
        // ended (`drag_pointer_id` back to `None`), an entirely new
        // pointer C's own press/release cycle — unrelated to A or B —
        // must be admitted normally, proving `admit_press` overwrites
        // `armed` on every admitted press rather than only on a press
        // that begins a drag.
        let mut armed: Option<i32> = None;
        assert!(admit_press(None, &mut armed, 1));
        assert!(admit_release(armed, 1));
        let drag_pointer_id_after_as_release: Option<i32> = None;

        assert!(admit_press(drag_pointer_id_after_as_release, &mut armed, 3));
        assert_eq!(armed, Some(3));
        assert!(admit_release(armed, 3));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn escape_clears_a_pending_text_field_drag_so_a_later_release_does_not_resurrect_it() {
        // #446 follow-up regression (codex review): `on_key_down`'s
        // Escape branch used to blur the focused field but never clear
        // `text_field_drag`, so a stray release after Escape — landing
        // outside every hit-test entry, the same shape as a drag
        // release past the field's own edge — still resolved via
        // `text_field_release_focus_target` to the very field Escape
        // just blurred.
        let (mut app, field) = text_field_app();
        assert!(focus_or_blur_text_field(app.tree_mut(), Some(field)));
        let mut focused_node = Some(field);

        // Simulate `on_key_down`'s Escape branch: the fix drops the drag
        // state (`self.text_field_drag.take()`) alongside the blur, not
        // just the blur alone.
        let drag_node: Option<NodeId> = None;
        assert!(blur_focused_text_field(app.tree_mut(), &mut focused_node));
        assert_eq!(app.tree().focused_text_field(), None);

        // A later release lands outside every hit-test entry.
        let focus_target = text_field_release_focus_target(drag_node, None);
        assert_eq!(focus_target, None);
        assert!(!focus_or_blur_text_field(app.tree_mut(), focus_target));
        assert_eq!(
            app.tree().focused_text_field(),
            None,
            "Escape must prevent a later release from resurrecting the field it just blurred"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn external_dom_blur_clears_the_focused_field_independent_of_click_or_escape() {
        // #372 regression: `CanvasApp::on_canvas_blur` (wired to the
        // canvas's own DOM `blur` event — Tab-away, or a click landing on
        // some other real DOM element entirely) must clear
        // `focused_text_field` too, not just the click-elsewhere
        // (`focus_or_blur_text_field`) and Escape (`on_key_down`) paths.
        // Exercised directly against `AppTree::blur_text_field` — the same
        // primitive `on_canvas_blur` calls — with no click/hit-test or key
        // event involved at all.
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert_eq!(app.tree().focused_text_field(), Some(field));
        assert!(app.tree_mut().blur_text_field());
        assert_eq!(app.tree().focused_text_field(), None);
    }

    // ---- #446: canvas `TextField` click-to-caret / drag-select hit-test ----
    //
    // The hit-test's own exhaustive coverage (clamping, disabled fields,
    // missing hit-test rects, …) lives in `mikui_graphics::pointer`'s test
    // suite, against the one shared `text_field_caret_hit` both this
    // crate's `CanvasApp` and the native `WgpuApp` call — see that
    // function's own doc for why it's shared rather than reimplemented per
    // backend. This single test is this crate's own regression: that the
    // import wires up correctly end-to-end against this crate's actual
    // `AppTree`/`HitTestEntry` values, the way [`CanvasApp::begin_text_field_drag`]/
    // [`CanvasApp::extend_text_field_drag_selection`] call it for real.

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_caret_hit_resolves_a_click_through_the_canvas_crates_own_types() {
        let (app, field) = text_field_app();
        let rect = Rect::new(
            mikui_graphics::Point::new(10.0, 10.0),
            Size::new(200.0, 20.0),
        );
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: mikui_graphics::CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let text_rect = rect.inset(theme.input(true).padding);

        let (hit_node, value, caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            text_rect.origin.x,
        )
        .expect("click on an enabled TextField resolves");
        assert_eq!(hit_node, field);
        assert_eq!(value, "hi");
        assert_eq!(caret, 0);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_drag_survives_the_cursor_leaving_and_returning_to_the_canvas() {
        // #446 follow-up regression (codex review): `on_pointer_leave`
        // used to discard `text_field_drag` outright, so moving back in
        // and releasing over the dragged field failed to extend or
        // complete the selection — a real text-selection drag should
        // survive moving briefly outside the canvas while the button is
        // held. Drives the same `text_field_caret_hit` +
        // `AppTree::set_text_field_value` pair
        // [`CanvasApp::begin_text_field_drag`]/
        // [`CanvasApp::extend_text_field_drag_selection`] call for real,
        // against this crate's own `AppTree`/`HitTestEntry` types (same
        // rationale as the integration test just above).
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello world"));
        let field = app.tree().get(app.tree().root()).unwrap().children[0];
        let rect = Rect::new(
            mikui_graphics::Point::new(10.0, 10.0),
            Size::new(200.0, 20.0),
        );
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: mikui_graphics::CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let text_rect = rect.inset(theme.input(true).padding);

        // Press: begins the drag at the start of the text.
        let (node_id, value, caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            text_rect.origin.x,
        )
        .expect("the press lands on the field");
        app.tree_mut()
            .set_text_field_value(node_id, &value, caret, None);
        let drag_node = (node_id, caret);

        // Cursor leaves the canvas mid-drag — `on_pointer_leave` no
        // longer touches `text_field_drag`, so it's still here.
        assert_eq!(drag_node, (field, 0));

        // Cursor returns and keeps extending the same selection to the
        // end of the text.
        let (node_id, anchor) = drag_node;
        let (node_id, value, caret) = text_field_caret_hit(
            app.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(node_id),
            text_rect.origin.x + text_rect.size.width + 100.0,
        )
        .expect("the release lands back on the same field");
        app.tree_mut()
            .set_text_field_value(node_id, &value, caret, Some(anchor));

        let NodeKind::TextField(f) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(f.value, "hello world");
        assert_eq!(f.caret, "hello world".len());
        assert_eq!(f.anchor, Some(0));
    }

    // ---- #574: double-click to select word / triple-click to select all ----
    //
    // `text_field_click_count_at` is the pure half of `CanvasApp::
    // text_field_click_count` (same split-for-testability rationale as
    // `caret_blink_phase_at`), so the click-count decision itself is
    // covered directly, without a real `CanvasApp`. The shared
    // `text_field_word_click_hit`/`word_range_at` hit-test's own
    // exhaustive coverage (clamping, disabled fields, the glyph-midpoint
    // regression, …) lives in `mikui-graphics`'s own test suite — this
    // crate's own regression (mirroring the #446 `text_field_caret_hit`
    // test above) is just that the import wires up correctly end-to-end
    // against this crate's actual `AppTree`/`HitTestEntry` values, the
    // way [`CanvasApp::select_word_at_text_field_click`] calls it for
    // real.

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_continues_within_the_interval_and_radius() {
        let (_app, field) = text_field_app();
        let press = mikui_graphics::Point::new(10.0, 10.0);
        let last_press = Some((field, press, 0.0, 1));
        assert_eq!(
            text_field_click_count_at(Some(field), press, 50.0, last_press, 500.0, 4.0),
            2,
            "a second click on the same spot within the interval/radius advances the count"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_resets_outside_the_interval() {
        let (_app, field) = text_field_app();
        let press = mikui_graphics::Point::new(10.0, 10.0);
        let last_press = Some((field, press, 0.0, 1));
        assert_eq!(
            text_field_click_count_at(Some(field), press, 500.1, last_press, 500.0, 4.0),
            1,
            "a second click just past the double-click interval resets to a plain click"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_resets_outside_the_radius() {
        let (_app, field) = text_field_app();
        let first_press = mikui_graphics::Point::new(10.0, 10.0);
        let last_press = Some((field, first_press, 0.0, 1));
        let far_press = mikui_graphics::Point::new(first_press.x + 4.1, first_press.y);
        assert_eq!(
            text_field_click_count_at(Some(field), far_press, 0.0, last_press, 500.0, 4.0),
            1,
            "a second click just past the double-click radius resets to a plain click"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_resets_on_a_different_field() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hello"))
            .child(mikui_core::components::TextField::new("world"));
        let root = core.tree().get(core.tree().root()).unwrap();
        let field = root.children[0];
        let other_field = root.children[1];
        let press = mikui_graphics::Point::new(0.0, 0.0);
        let last_press = Some((field, press, 0.0, 1));
        assert_eq!(
            text_field_click_count_at(Some(other_field), press, 0.0, last_press, 500.0, 4.0),
            1,
            "a click on a different field never continues the other field's click chain"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_misses_reset_to_a_plain_click() {
        let (_app, field) = text_field_app();
        let press = mikui_graphics::Point::new(0.0, 0.0);
        let last_press = Some((field, press, 0.0, 1));
        assert_eq!(
            text_field_click_count_at(None, press, 0.0, last_press, 500.0, 4.0),
            1,
            "a press missing every TextField can't continue any click chain"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_click_count_at_caps_at_three_rather_than_cycling_back() {
        let (_app, field) = text_field_app();
        let press = mikui_graphics::Point::new(0.0, 0.0);
        let last_press = Some((field, press, 0.0, 3));
        assert_eq!(
            text_field_click_count_at(Some(field), press, 0.0, last_press, 500.0, 4.0),
            3,
            "a fourth click stays at select-all rather than cycling back to a plain click"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn text_field_word_click_hit_resolves_a_click_through_the_canvas_crates_own_types() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let field = core.tree().get(core.tree().root()).unwrap().children[0];
        let rect = Rect::new(
            mikui_graphics::Point::new(10.0, 10.0),
            Size::new(200.0, 20.0),
        );
        let hit_tests = vec![HitTestEntry {
            rect,
            node: field,
            action: None,
            disabled: false,
            corner_radii: mikui_graphics::CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        }];
        let text_system = mikui_text::BitmapTextSystem::new();
        let theme = WgpuTheme::default();
        let text_rect = rect.inset(theme.input(true).padding);
        // Comfortably inside "email" (bytes 7..12 of "not-an-email") —
        // same spot the native `WgpuApp`'s own #571 test suite uses.
        let advance = mikui_text::GLYPH_ADVANCE_PX
            * mikui_text::bitmap_scale(theme.input(true).text_style.font_size_px);
        let x = text_rect.origin.x + 9.5 * advance;

        let (hit_node, value, at) = text_field_word_click_hit(
            core.tree(),
            &hit_tests,
            &text_system,
            FontId::BITMAP,
            &theme,
            800.0,
            Some(field),
            x,
        )
        .expect("a double-click on an enabled TextField resolves");
        assert_eq!(hit_node, field);
        let (start, end) = word_range_at(&value, at);
        assert_eq!(&value[start..end], "email");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn select_all_at_text_field_click_selects_the_entire_value() {
        // Drives the same `AppTree::get`/`set_text_field_value` pair
        // [`CanvasApp::select_all_at_text_field_click`] calls for real,
        // against this crate's own `AppTree` (same rationale as the
        // #446 drag tests above) — a triple-click needs no hit-test at
        // all, only the armed node and the tree itself.
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("not-an-email"));
        let field = core.tree().get(core.tree().root()).unwrap().children[0];

        let value = match core.tree().get(field).map(|node| &node.kind) {
            Some(NodeKind::TextField(f)) if !f.disabled => f.value.clone(),
            _ => unreachable!(),
        };
        core.tree_mut()
            .set_text_field_value(field, &value, value.len(), Some(0));

        let NodeKind::TextField(f) = &core.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(f.anchor, Some(0));
        assert_eq!(f.caret, "not-an-email".len());
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_word_select_release_outside_the_field_still_keeps_it_focused() {
        // #574 follow-up regression (mirrors the native `WgpuApp`'s own
        // #571 follow-up): a word-/select-all-click never sets
        // `text_field_drag`, so `on_pointer_up` must fall back to
        // `text_field_click_gesture` (captured by the press, taken by the
        // release) to decide the release's focus target — otherwise a
        // release landing outside the field (a miss, or a hit on some
        // other node) wrongly blurs the field and drops the selection the
        // double-/triple-click had just made. Exercises
        // `text_field_release_focus_target` directly with the same
        // `gesture_node.or(drag_node)` combination
        // [`CanvasApp::on_pointer_up`] feeds it.
        let (_app, field) = text_field_app();
        let gesture_node = Some(field);
        let drag_node = None; // a word-/select-all-click never sets this.
        let click_on_a_miss = None; // the release landed on empty space.

        let focus_target =
            text_field_release_focus_target(gesture_node.or(drag_node), click_on_a_miss);
        assert_eq!(
            focus_target,
            Some(field),
            "the gesture token must keep the field as the release's focus target"
        );
    }

    // ---- #372: canvas `TextField` keyboard editing ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn key_edits_cut_and_paste_report_the_text_and_caret_keys_do_not() {
        let (mut app, field) = text_field_app();
        let seen: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        let tree = app.tree_mut();
        let action = tree.actions_mut().register_local(move |ctx| {
            if let Some(mikui_runtime::ActionValue::Text(text)) = ctx.take_value() {
                log.borrow_mut().push(text);
            }
        });
        tree.set_text_change_action(field, action);
        tree.focus_text_field(field);
        for (key, ctrl) in [
            (Key::Char('!'), false),
            (Key::Left, false),
            (Key::End, false),
            (Key::Backspace, false),
        ] {
            apply_focused_text_field_key(tree, &key, false, ctrl, false);
            fire_action_reports(tree);
        }
        assert_eq!(*seen.borrow(), ["hi!", "hi"]);
        apply_focused_text_field_key(tree, &Key::Char('a'), false, true, false);
        assert!(delete_focused_text_field_selection(tree));
        fire_action_reports(tree);
        assert!(paste_into_focused_text_field(tree, "bye"));
        fire_action_reports(tree);
        assert_eq!(*seen.borrow(), ["hi!", "hi", "", "bye"]);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn typing_a_char_inserts_it_at_the_caret_of_the_focused_field() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('!'),
            false,
            false,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi!");
        assert_eq!(props.caret, 3);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn backspace_deletes_the_char_before_the_caret() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Backspace,
            false,
            false,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "h");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn shift_left_extends_the_selection_instead_of_just_moving() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Left,
            true,
            false,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.caret, 1);
        assert_eq!(props.anchor, Some(2));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ctrl_a_selects_all() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('a'),
            false,
            true,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.caret, 2);
        assert_eq!(props.anchor, Some(0));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn cmd_a_selects_all_too() {
        // #372 fix: unlike the native `WgpuApp` (which only wires
        // `ctrl_held` for select-all — `cmd_held` has no shortcut there
        // yet, a documented native gap), this browser entry point must
        // also accept Cmd+A, the actual macOS select-all chord — otherwise
        // it falls into the Ctrl/Cmd-held-with-no-shortcut no-op guard and
        // a subsequent keystroke appends instead of replacing the
        // selection.
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('a'),
            false,
            false,
            true
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.caret, 2);
        assert_eq!(props.anchor, Some(0));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn resizing_below_an_sm_breakpoint_blurs_a_focused_field_that_becomes_hidden() {
        // #473 review follow-up: canvas-pane mirror of the native
        // `WgpuApp`'s own regression test. `rebuild_and_render`'s
        // `CanvasApp`-level wiring can't be exercised end-to-end here —
        // unlike that native test, nothing in this module constructs a
        // real `CanvasApp` (it needs a live `HtmlCanvasElement`; every
        // other test here, like `text_field_app` above, works against a
        // bare `Mikui`/`AppTree` instead) — so this instead proves the
        // same two pieces `rebuild_and_render` composes behave correctly
        // together: `AppTree::is_hidden_at_viewport` agrees a `hidden
        // sm:block` field crosses from visible to hidden at the `sm:`
        // breakpoint, and this module's own `blur_focused_text_field`
        // (reused, not reinvented) actually clears it, with keystrokes
        // rejected afterward exactly like the reviewer's repro.
        let (mut app, field) = text_field_app();
        app.tree_mut().set_class(field, "hidden sm:block").unwrap();
        app.tree_mut().focus_text_field(field);
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('c'),
            false,
            false,
            false
        ));
        {
            let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
                unreachable!()
            };
            assert_eq!(props.value, "hic");
        }

        // Visible at 1280px (>= sm:'s 640px) — not yet hidden.
        assert!(!app.tree().is_hidden_at_viewport(field, 1280.0));
        // Resize below `sm:` — the field's `hidden` base utility wins
        // again, so `rebuild_and_render` must blur it on this same frame.
        assert!(app.tree().is_hidden_at_viewport(field, 600.0));
        let mut focused_node = Some(field);
        assert!(blur_focused_text_field(app.tree_mut(), &mut focused_node));
        assert_eq!(app.tree().focused_text_field(), None);
        assert_eq!(focused_node, None);

        assert!(!apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('d'),
            false,
            false,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(
            props.value, "hic",
            "a keystroke after the hiding resize must not reach the field"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn an_unassigned_ctrl_held_key_does_not_insert() {
        // #329 parity, still true post-#447: `apply_focused_text_field_key`
        // itself has no Ctrl+C shortcut — that's handled a level up, in
        // `on_key_down`, before this function is ever called for it in
        // real usage (see this function's own doc) — so called directly
        // with Ctrl+C, it must still stay a no-op rather than insert the
        // literal "c".
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(!apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('c'),
            false,
            true,
            false
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn no_focused_field_means_nothing_is_applied() {
        let (mut app, _field) = text_field_app();
        assert!(!apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('x'),
            false,
            false,
            false
        ));
    }

    // ---- #447: real OS clipboard — synchronous copy/cut/paste halves ----

    fn select_all(app: &mut mikui_core::components::Mikui) {
        assert!(apply_focused_text_field_key(
            app.tree_mut(),
            &Key::Char('a'),
            false,
            true,
            false
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copying_a_selection_returns_it_without_mutating_the_field() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        assert_eq!(
            copy_focused_text_field_selection(app.tree()),
            Some("hi".to_string())
        );
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn deleting_a_selection_removes_it_from_the_field() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        assert!(delete_focused_text_field_selection(app.tree_mut()));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copying_with_no_selection_is_a_no_op() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert_eq!(copy_focused_text_field_selection(app.tree()), None);
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        // A no-selection copy must never mutate the field.
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn deleting_with_no_selection_is_a_no_op() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(!delete_focused_text_field_selection(app.tree_mut()));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn copy_or_delete_with_nothing_focused_is_a_no_op() {
        let (mut app, _field) = text_field_app();
        assert_eq!(copy_focused_text_field_selection(app.tree()), None);
        assert!(!delete_focused_text_field_selection(app.tree_mut()));
    }

    // ---- #447: Ctrl/Cmd+C's dispatch, and Ctrl/Cmd+X's deferred delete ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ctrl_c_copies_without_mutating_and_calls_the_host_exactly_once() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        let calls = RefCell::new(Vec::new());
        apply_copy_shortcut(app.tree(), |text| calls.borrow_mut().push(text.to_string()));
        assert_eq!(*calls.borrow(), vec!["hi".to_string()]);
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ctrl_c_with_no_selection_never_calls_the_host() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        let called = RefCell::new(false);
        apply_copy_shortcut(app.tree(), |_text| *called.borrow_mut() = true);
        assert!(!*called.borrow());
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ctrl_x_deletes_once_the_write_resolves_and_the_selection_is_unchanged() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        let snapshot = focused_text_field_snapshot(app.tree()).expect("field is focused");

        assert!(delete_focused_text_field_selection_if_unchanged(
            app.tree_mut(),
            &snapshot
        ));

        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ctrl_x_leaves_the_field_untouched_if_the_selection_changed_before_the_write_resolved() {
        // #447 review regression: a snapshot taken when Ctrl+X first
        // fired must not authorize deleting *whatever is selected* once
        // the async clipboard write later resolves — only the exact
        // selection it was taken for. Simulates the user re-selecting
        // (or retyping) while `WebClipboardHost::copy_to_clipboard_then`'s
        // `navigator.clipboard.writeText()` call was still in flight.
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        let stale_snapshot = focused_text_field_snapshot(app.tree()).expect("field is focused");

        app.tree_mut()
            .set_text_field_value(field, "bye", 3, Some(0));

        assert!(!delete_focused_text_field_selection_if_unchanged(
            app.tree_mut(),
            &stale_snapshot
        ));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "bye");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn delete_if_unchanged_with_nothing_currently_focused_is_a_no_op() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        let snapshot = focused_text_field_snapshot(app.tree()).expect("field is focused");
        blur_focused_text_field(app.tree_mut(), &mut None);

        assert!(!delete_focused_text_field_selection_if_unchanged(
            app.tree_mut(),
            &snapshot
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pasting_replaces_the_selection_with_the_given_text() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        assert!(paste_into_focused_text_field(app.tree_mut(), "bye"));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "bye");
        assert_eq!(props.caret, 3);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pasting_with_no_selection_inserts_at_the_caret() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        assert!(paste_into_focused_text_field(app.tree_mut(), "!"));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        // `text_field_app`'s field starts with the caret at the end of "hi".
        assert_eq!(props.value, "hi!");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn paste_with_nothing_focused_is_a_no_op() {
        let (mut app, _field) = text_field_app();
        assert!(!paste_into_focused_text_field(app.tree_mut(), "bye"));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pasting_an_empty_clipboard_leaves_a_selection_untouched() {
        // #447 review regression: `navigator.clipboard.readText()`
        // resolves to "" when the real clipboard holds only an image or
        // a file — that must not delete an existing selection the way a
        // real (non-empty) paste would.
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        assert!(!paste_into_focused_text_field(app.tree_mut(), ""));
        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "hi");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn paste_if_unchanged_applies_once_the_read_resolves_and_the_field_is_unchanged() {
        let (mut app, field) = text_field_app();
        app.tree_mut().focus_text_field(field);
        select_all(&mut app);
        let snapshot = focused_text_field_snapshot(app.tree()).expect("field is focused");

        assert!(paste_into_focused_text_field_if_unchanged(
            app.tree_mut(),
            &snapshot,
            "bye"
        ));

        let NodeKind::TextField(props) = &app.tree().get(field).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props.value, "bye");
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn paste_leaves_the_field_untouched_if_focus_moved_to_a_different_field_before_the_read_resolved(
    ) {
        // #447 review regression: a snapshot taken when Ctrl+V first
        // fired in field A must not authorize pasting into whichever
        // field happens to be focused once the async clipboard read
        // later resolves — only field A, and only if it's still exactly
        // as it was. Simulates clicking into a second field B before
        // `WebClipboardHost::paste_from_clipboard`'s
        // `navigator.clipboard.readText()` call settles; previously
        // `spawn_clipboard_paste` applied to "whichever field is focused
        // now" with no check at all, so B's content would be overwritten
        // with text that was never copied from or meant for it.
        let mut app = mikui_core::components::Mikui::new()
            .child(mikui_core::components::TextField::new("hi"))
            .child(mikui_core::components::TextField::new("yo"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let field_a = root.children[0];
        let field_b = root.children[1];

        app.tree_mut().focus_text_field(field_a);
        let snapshot_a = focused_text_field_snapshot(app.tree()).expect("field A is focused");

        // The user clicks into field B before the clipboard read resolves.
        app.tree_mut().focus_text_field(field_b);

        assert!(!paste_into_focused_text_field_if_unchanged(
            app.tree_mut(),
            &snapshot_a,
            "stolen"
        ));

        let NodeKind::TextField(props_a) = &app.tree().get(field_a).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props_a.value, "hi");
        let NodeKind::TextField(props_b) = &app.tree().get(field_b).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props_b.value, "yo");
    }

    // ---- #391: canvas Tab-focus traversal ----

    /// Real [`mikui_graphics::walk_app_tree`] output for `core`'s current tree — the same
    /// `layouts` source [`focus_order`] reads natively via `CanvasApp`,
    /// built here with no `CanvasApp`/GPU device at all (`walk_app_tree`
    /// itself is pure tree-walking, independent of the wgpu device/surface
    /// `CanvasApp` otherwise needs to actually draw).
    pub(super) fn layouts_for(core: &mikui_core::components::Mikui) -> Vec<NodeLayout> {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = mikui_text::BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(640.0, 480.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        mikui_graphics::walk_app_tree(core.tree(), &registry, &options)
            .expect("a plain View/Button/TextField tree must always walk")
            .layouts
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_resumes_from_a_programmatically_focused_questionnaire_group() {
        use mikui_core::components::{
            view_input::{ViewEvent, ViewInput, ViewResponse},
            Button, Mikui, Questionnaire,
        };
        use mikui_core::headless::questionnaire::{Choice, Item};

        let mut core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(Questionnaire::new(vec![
                Item::new("checks")
                    .required(true)
                    .choice(Choice::new("tests").default_checked(true)),
                Item::new("notes").input(""),
            ]))
            .child(Button::new("After").on_press(|| {}));
        let [before, form, after] = core.tree().get(core.tree().root()).unwrap().children[..]
        else {
            panic!("expected two buttons and one form");
        };
        let find_part = |tree: &AppTree, slot: &str| {
            tree.nodes()
                .find(|node| view_input::attribute_ref(tree, node.id, "data-slot") == Some(slot))
                .unwrap()
                .id
        };
        let next = find_part(core.tree(), "questionnaire-next");
        let editor = find_part(core.tree(), "questionnaire-input");
        assert!(ViewInput::dispatch(
            core.tree_mut(),
            form,
            ViewEvent::Activate(next),
            640.,
        ));
        let tree = core.tree();
        let notes = tree
            .binding::<ViewResponse>(form)
            .unwrap()
            .take_focus()
            .unwrap();
        let mut order = focus_order(tree, &layouts_for(&core));
        assert!(!order.contains(&notes));
        assert_eq!(order.first(), Some(&before));
        assert_eq!(order.last(), Some(&after));

        include_tab_position(tree, &mut order, notes, 640.);
        assert_eq!(next_tab_focus(&order, Some(notes), false), Some(editor));
        assert_eq!(next_tab_focus(&order, Some(notes), true), Some(before));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_order_uses_element_attributes_instead_of_command_classes() {
        use mikui_core::components::{Button, Mikui, ScrollArea, Text};
        use mikui_runtime::view_geometry::ElementAttributes;

        let mut core = Mikui::new()
            .child(
                Button::new("Custom class")
                    .class("command-option")
                    .on_press(|| {}),
            )
            .child(Button::new("Virtual option").on_press(|| {}))
            .child(
                ScrollArea::new()
                    .class("command-list h-16")
                    .child(Text::new("Content")),
            )
            .child(ScrollArea::new().class("h-16").child(Text::new("Options")));
        let [button, option, scroll, list] =
            core.tree().get(core.tree().root()).unwrap().children[..]
        else {
            panic!("expected two buttons and two scroll areas");
        };
        for (id, role) in [(option, "option"), (list, "listbox")] {
            core.tree_mut().set_presentation(
                id,
                ElementAttributes(vec![("role", role.into()), ("tabindex", "-1".into())]),
            );
        }
        assert_eq!(
            focus_order(core.tree(), &layouts_for(&core)),
            [button, scroll]
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn toggle_keyboard_focus_includes_handlerless_and_skips_disabled_and_hidden() {
        use mikui_core::components::{Button, Mikui, Toggle};
        let core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(Toggle::new())
            .child(Toggle::new().disabled(true))
            .child(Toggle::new().class("hidden"))
            .child(Button::new("After").on_press(|| {}));
        let children = &core.tree().get(core.tree().root()).unwrap().children;
        assert_eq!(
            focus_order(core.tree(), &layouts_for(&core)),
            vec![children[0], children[1], children[4]]
        );
        assert_eq!(
            clicked_keyboard_focus(core.tree(), Some(children[1])),
            Some(children[1])
        );
        assert_eq!(clicked_keyboard_focus(core.tree(), Some(children[2])), None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn toggle_keyboard_release_uses_live_props_and_mutates_without_a_handler() {
        use mikui_core::components::{Mikui, Toggle};
        use mikui_graphics::pointer::KeyboardActivation;
        let mut core = Mikui::new().child(Toggle::new());
        let id = core.tree().get(core.tree().root()).unwrap().children[0];
        let press = KeyboardActivation::new(core.tree(), id, 800.0, " ").unwrap();
        core.tree_mut()
            .set_custom_props(id, &serde_json::json!({"checked": true}));
        assert!(press.is_valid(core.tree(), id, Some(id), 800.0));
        assert_eq!(
            press.release(core.tree_mut(), id, Some(id), 800.0, " "),
            Some(None)
        );
        let NodeKind::Custom { props, .. } = &core.tree().get(id).unwrap().kind else {
            unreachable!()
        };
        assert_eq!(props["checked"], false);

        let press = KeyboardActivation::new(core.tree(), id, 800.0, "Enter").unwrap();
        core.tree_mut()
            .set_custom_props(id, &serde_json::json!({"checked": false, "disabled": true}));
        assert!(!press.is_valid(core.tree(), id, Some(id), 800.0));
        assert_eq!(
            press.release(core.tree_mut(), id, Some(id), 800.0, "Enter"),
            None
        );
    }

    /// #391: [`focus_order`] must include only enabled, actionable
    /// `Button`s and enabled `TextField`s, in document order — same bar
    /// as `WgpuApp::focus_order`'s own regression coverage — skipping a
    /// disabled button, a button with no `on_press` handler at all, and a
    /// disabled `TextField`.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_lists_enabled_actionable_buttons_and_enabled_text_fields() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let core = CoreMikui::new()
            .child(Button::new("Save").on_press(|| {}))
            .child(Button::new("Disabled").on_press(|| {}).disabled(true))
            .child(Button::new("Decorative"))
            .child(TextField::new("hi"))
            .child(TextField::new("bye").disabled(true));

        let node_for_label = |label: &str| -> NodeId {
            core.tree()
                .nodes()
                .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == label))
                .expect("fixture must contain this button")
                .id
        };
        let save_id = node_for_label("Save");
        let disabled_id = node_for_label("Disabled");
        let decorative_id = node_for_label("Decorative");

        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order.len(),
            2,
            "only the enabled, actionable button and the enabled text field \
             belong in the Tab order: {order:?}"
        );
        assert_eq!(order[0], save_id, "document order: the button comes first");
        assert!(
            !order.contains(&disabled_id),
            "a disabled button must never be a Tab stop"
        );
        assert!(
            !order.contains(&decorative_id),
            "a button with no action has nothing for Tab/Enter to fire, so it's not a Tab stop"
        );
    }

    /// #495: a non-empty `ScrollArea` is itself a Tab stop now, positioned
    /// *before* its own children in document order — the `<div
    /// tabindex="0">` convention, not the order `layouts` itself would
    /// give (`render_scroll_area` pushes a container's own `NodeLayout`
    /// entry only after walking its children) — an empty `ScrollArea` (no
    /// children at all) is skipped, same as a disabled `Button`/
    /// `TextField`. Mirrors the native
    /// `focus_order_lists_a_non_empty_scroll_area_before_its_children_and_skips_an_empty_one`
    /// test exactly.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_lists_a_non_empty_scroll_area_before_its_children_and_skips_an_empty_one() {
        use mikui_core::components::{Button, Mikui as CoreMikui, ScrollArea, TextField};

        let core = CoreMikui::new()
            .child(
                ScrollArea::new()
                    .class("h-16")
                    .child(Button::new("Inside").on_press(|| {}))
                    .child(TextField::new("hi")),
            )
            .child(ScrollArea::new().class("h-16"));

        let scroll_area_ids: Vec<NodeId> = core
            .tree()
            .nodes()
            .filter(|n| matches!(&n.kind, NodeKind::ScrollArea(_)))
            .map(|n| n.id)
            .collect();
        assert_eq!(
            scroll_area_ids.len(),
            2,
            "fixture must produce two ScrollAreas"
        );
        let non_empty_id = scroll_area_ids[0];
        let empty_id = scroll_area_ids[1];

        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order.len(),
            3,
            "the non-empty ScrollArea plus its button and text field; the \
             empty ScrollArea contributes nothing: {order:?}"
        );
        assert_eq!(
            order[0], non_empty_id,
            "the non-empty ScrollArea must come before its own children"
        );
        assert!(
            !order.contains(&empty_id),
            "a ScrollArea with no children is not a Tab stop"
        );
    }

    /// #495 review: [`scroll_area_for_key`] must resolve `focused_node`
    /// itself as the key target whenever Tab last landed directly on a
    /// `ScrollArea` (#390/#495's own Tab-stop rule) — its highest-priority
    /// match, ahead of the focused-`TextField`-ancestor and cursor-hover
    /// fallbacks (mirroring `WgpuApp::scroll_area_for_key`'s exact
    /// precedence). With no `focused_node` and no focused `TextField` at
    /// all, and `cursor: None`, it must resolve nothing.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_area_for_key_prefers_the_focused_scroll_area_itself() {
        let (core, _button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, rect) = scroll_areas[0];

        let resolved = scroll_area_for_key(core.tree(), &scroll_areas, Some(scroll_id), None);
        assert_eq!(
            resolved,
            Some((scroll_id, rect)),
            "a ScrollArea that is itself the focused node must resolve as the key target"
        );

        assert_eq!(
            scroll_area_for_key(core.tree(), &scroll_areas, None, None),
            None,
            "with nothing focused, no focused TextField, and no cursor, there is no target"
        );
    }

    /// #335 (ported to web by #495 review): with no `ScrollArea` directly
    /// focused, [`scroll_area_for_key`] must still find the nearest
    /// `ScrollArea` ancestor of the currently-focused `TextField` — so
    /// paging a long form scrolls it the same way a native page would —
    /// mirroring `WgpuApp::scroll_area_for_key`'s own second-priority
    /// match.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_area_for_key_falls_back_to_the_focused_text_fields_scroll_area_ancestor() {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, TextField};

        let mut core =
            CoreMikui::new().child(ScrollArea::new().class("h-16").child(TextField::new("hi")));
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, rect) = scroll_areas[0];

        let field_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::TextField(_)))
            .expect("fixture must contain the TextField")
            .id;
        core.tree_mut().focus_text_field(field_id);

        let resolved = scroll_area_for_key(core.tree(), &scroll_areas, None, None);
        assert_eq!(
            resolved,
            Some((scroll_id, rect)),
            "the focused TextField's enclosing ScrollArea must resolve as the key target"
        );
    }

    /// #335 (ported to web by #495 review): [`apply_key_to_scroll_area`]
    /// must page the resolved `ScrollArea` exactly like
    /// `WgpuApp::apply_key_to_scroll_area`'s own step sizes — ArrowDown/
    /// ArrowUp by one wheel-line notch, PageDown/PageUp by one whole
    /// viewport, Home/End straight to either end — and decline (return
    /// `false`, leaving the offset untouched) once an end is already
    /// reached or for a key it doesn't handle at all. This is the
    /// regression #495 review actually asked for: before this, Tab could
    /// land on a `ScrollArea` (#390/#495) and paint its focus ring, but
    /// none of these keys did anything, so the event fell through
    /// unconsumed to the browser's own native page scroll instead of
    /// paging the box — [`CanvasApp::on_key_down`] is what gives the
    /// caller (`event.prevent_default()`) the signal this return value
    /// drives.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_key_to_scroll_area_pages_through_every_key_and_declines_an_unhandled_one() {
        let (core, _button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, rect) = scroll_areas[0];
        let mut scroll_offsets: HashMap<NodeId, f32> = HashMap::new();

        assert!(
            apply_key_to_scroll_area(
                &Key::Down,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "ArrowDown must scroll the ScrollArea"
        );
        let after_down = scroll_offsets[&scroll_id];
        assert!(after_down > 0.0);

        assert!(
            apply_key_to_scroll_area(
                &Key::PageDown,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "PageDown must scroll further than ArrowDown alone"
        );
        let after_page_down = scroll_offsets[&scroll_id];
        assert!(after_page_down > after_down);

        assert!(
            apply_key_to_scroll_area(
                &Key::Up,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "ArrowUp must scroll back up by one line"
        );
        let after_up = scroll_offsets[&scroll_id];
        assert!(after_up < after_page_down);

        assert!(
            apply_key_to_scroll_area(
                &Key::PageUp,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "PageUp must scroll back up further than ArrowUp alone"
        );
        assert!(scroll_offsets[&scroll_id] < after_up);

        assert!(
            apply_key_to_scroll_area(
                &Key::End,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "End must jump to the max offset"
        );
        let max_offset = scroll_offsets[&scroll_id];
        assert!(max_offset > 0.0);

        assert!(
            apply_key_to_scroll_area(
                &Key::Home,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "Home must jump back to zero"
        );
        assert_eq!(scroll_offsets[&scroll_id], 0.0);

        assert!(
            !apply_key_to_scroll_area(
                &Key::Home,
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "Home again, already at the start, must decline — nothing to consume"
        );
        assert!(
            !apply_key_to_scroll_area(
                &Key::Char('a'),
                scroll_id,
                rect,
                &output.scroll_content_lens,
                &mut scroll_offsets,
            ),
            "a key this function doesn't handle must decline, not panic or no-op-consume"
        );
    }

    /// #479: regression lock-in, not a bug fix — this exact scenario was
    /// reported as "repeated forward Tab presses get stuck oscillating
    /// between 2 of 3 enabled `TextField`s, never reaching the button row
    /// or the `ScrollArea`'s list" against `examples/shadcn-parity/
    /// webgpu.html`'s real fixture shape (a `View` of decorative buttons —
    /// every one here has no `on_press`, so none is a Tab stop by design,
    /// matching that example's own `buttons()` doc — then a `View` of
    /// `TextField`s: enabled "Email", disabled "disabled@example.com",
    /// enabled "not-an-email" (itself carrying the *same* "Email"
    /// placeholder as the first field — the detail that actually explains
    /// the report, see below), enabled "Keyboard focus").
    ///
    /// A real-browser repro (`canvas.focus()` + repeated synthetic
    /// `KeyboardEvent('keydown', { key: 'Tab' })`, matching the issue's own
    /// described mechanism, both with and without a real ~600ms gap
    /// between presses for every RAF/timer callback — caret blink #425/
    /// #444, focus-ring fade #457/#462 — to run in between, and both
    /// entering via `canvas.focus()` and via a real synthetic click)
    /// against this exact unmodified fixture found **no oscillation**.
    /// A placeholder-only readout of that correct cycle prints `["Email",
    /// "Email", "Keyboard focus"]` — because the invalid "not-an-email"
    /// field reuses the *same* "Email" placeholder as the first field —
    /// which is exactly "2 of 3" if misread by value/placeholder instead
    /// of node identity. That misreading, not a real defect in
    /// `focus_order`/`next_tab_focus`/`at_tab_cycle_boundary`, is what this
    /// test rules out going forward.
    ///
    /// Review round 2's own finding on a prior version of this test: a
    /// version that computed `order` once and then only looped
    /// [`next_tab_focus`] over that same static list could never catch a
    /// bug where [`focus_order`]'s *result* changes between presses —
    /// e.g. because [`sync_text_field_focus_for_tab`]'s real tree
    /// mutation, or some other between-presses side effect, changes which
    /// nodes are enabled/visible/included the next time `focus_order` is
    /// recomputed. This version closes that gap: each loop iteration
    /// re-walks the tree fresh (mirroring `CanvasApp::rebuild_and_render`,
    /// including threading the real, just-updated `focused_node` through
    /// `WalkOptions` the same way) and recomputes `focus_order` fresh from
    /// that new walk — never reusing a prior iteration's `order` — then
    /// actually mutates the tree via `sync_text_field_focus_for_tab`
    /// before the next iteration, exactly the composition
    /// [`CanvasApp::apply_tab_press`] runs on every real keydown. This is
    /// the first version of this test that would fail if recomputing
    /// `focus_order` after a real mutation ever changed its result
    /// unexpectedly. (A real `CanvasApp` still can't be constructed here —
    /// no GPU device — see this module's own test-suite header comment
    /// and [`CanvasApp::scroll_into_view`]'s doc for that pre-existing,
    /// documented constraint; this drives every free function
    /// `apply_tab_press` itself calls, in the same order, instead.)
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn apply_tab_press_cycle_over_the_479_fixture_shape_recomputes_focus_order_fresh_after_each_real_tree_mutation(
    ) {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField, View};

        let mut core = CoreMikui::new()
            .child(
                View::new()
                    .child(Button::new("Default"))
                    .child(Button::new("Outline"))
                    .child(Button::new("Disabled").disabled(true))
                    .child(Button::new("Keyboard focus")),
            )
            .child(
                View::new()
                    .child(TextField::new("").placeholder("Email"))
                    .child(TextField::new("disabled@example.com").disabled(true))
                    .child(TextField::new("not-an-email").placeholder("Email"))
                    .child(TextField::new("").placeholder("Keyboard focus")),
            );
        let root = core.tree().get(core.tree().root()).unwrap();
        let inputs_row = core.tree().get(root.children[1]).unwrap();
        let email_id = inputs_row.children[0];
        let not_an_email_id = inputs_row.children[2];
        let keyboard_focus_id = inputs_row.children[3];

        let mut scroll_offsets: HashMap<NodeId, f32> = HashMap::new();
        let mut current: Option<NodeId> = None;
        let mut visited: Vec<NodeId> = Vec::new();

        // 6 iterations: comfortably more than the 3 real stops, so a
        // regression that fails to hit the boundary (an actual keyboard
        // trap, or an oscillation that never terminates) would still show
        // up in `visited` rather than silently looping forever.
        for _ in 0..6 {
            // (1) Fresh walk + fresh `focus_order`, from the tree's
            // *current* state — never reused from a prior iteration.
            let output = walk_output_for_with_focus(&core, &scroll_offsets, current);
            let order = focus_order(core.tree(), &output.layouts);
            // (2)
            if at_tab_cycle_boundary(&order, current, false) {
                break;
            }
            // (3)
            let Some(new_focus) = next_tab_focus(&order, current, false) else {
                break;
            };
            if Some(new_focus) == current {
                // The single-focusable-entry wrap-around no-op case
                // `CanvasApp::apply_tab_press`'s own doc describes — not
                // reachable with this fixture's 3 real stops, kept for
                // parity with that method's exact branching.
                continue;
            }
            current = Some(new_focus);
            visited.push(new_focus);

            let scroll_areas = scroll_areas_from(&core, &output.layouts);
            let areas = ancestor_scroll_areas(core.tree(), &scroll_areas, new_focus);
            let target_rect = output
                .layouts
                .iter()
                .find(|l| l.node == new_focus)
                .map(|l| l.rect)
                .expect("a freshly Tab-focused node must have a layout entry");
            scroll_areas_into_view(
                &areas,
                target_rect,
                &mut scroll_offsets,
                &output.scroll_content_lens,
            );
            // (4) The real mutation `apply_tab_press` performs between
            // presses — focuses/blurs the tree's own text-editing focus
            // exactly like a click would, same as a live keydown.
            sync_text_field_focus_for_tab(core.tree_mut(), new_focus);
        }

        // (5)
        assert_eq!(
            visited,
            vec![email_id, not_an_email_id, keyboard_focus_id],
            "a full forward Tab cycle, recomputing focus_order fresh from \
             the real, just-mutated tree before every press, must visit \
             \"Email\", then \"not-an-email\", then \"Keyboard focus\" — \
             exactly once each, never oscillating or getting skipped: \
             {visited:?}"
        );

        let output = walk_output_for_with_focus(&core, &scroll_offsets, current);
        let order = focus_order(core.tree(), &output.layouts);
        assert!(
            at_tab_cycle_boundary(&order, current, false),
            "the cycle must correctly decline to wrap past the last stop, \
             even recomputed fresh after every real mutation above"
        );
    }

    /// #391: Tab moves forward through [`next_tab_focus`]'s order one
    /// entry at a time, wrapping from the last entry back to the first;
    /// Shift+Tab reverses, wrapping from `None` to the last entry and
    /// from the first back to the last — ordinary browser Tab behavior,
    /// same contract as `WgpuApp::apply_tab_press`'s own wrap-around math.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn next_tab_focus_cycles_forward_shift_reverses_and_wraps_at_both_ends() {
        let a = NodeId::from_raw(1, 0);
        let b = NodeId::from_raw(2, 0);
        let c = NodeId::from_raw(3, 0);
        let order = [a, b, c];

        assert_eq!(next_tab_focus(&order, None, false), Some(a));
        assert_eq!(next_tab_focus(&order, Some(a), false), Some(b));
        assert_eq!(next_tab_focus(&order, Some(b), false), Some(c));
        assert_eq!(
            next_tab_focus(&order, Some(c), false),
            Some(a),
            "Tab from the last entry wraps back to the first"
        );

        assert_eq!(
            next_tab_focus(&order, None, true),
            Some(c),
            "Shift+Tab with nothing focused starts from the last entry"
        );
        assert_eq!(next_tab_focus(&order, Some(c), true), Some(b));
        assert_eq!(
            next_tab_focus(&order, Some(a), true),
            Some(c),
            "Shift+Tab from the first entry wraps back to the last"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn next_tab_focus_is_none_with_nothing_focusable() {
        assert_eq!(next_tab_focus(&[], None, false), None);
        assert_eq!(next_tab_focus(&[], None, true), None);
    }

    /// #423 review: a keyboard trap regression — with 2+ focusable nodes,
    /// Tab from the last entry (or Shift+Tab from the first) must be
    /// recognized as the cycle's boundary, not wrapped past, so
    /// `CanvasApp::apply_tab_press` can decline to consume the event and
    /// let the browser move real DOM focus off the canvas instead.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn at_tab_cycle_boundary_is_true_only_at_the_end_of_the_pressed_direction() {
        let a = NodeId::from_raw(1, 0);
        let b = NodeId::from_raw(2, 0);
        let c = NodeId::from_raw(3, 0);
        let order = [a, b, c];

        // Forward Tab: only the last entry is a boundary.
        assert!(!at_tab_cycle_boundary(&order, Some(a), false));
        assert!(!at_tab_cycle_boundary(&order, Some(b), false));
        assert!(at_tab_cycle_boundary(&order, Some(c), false));

        // Shift+Tab: only the first entry is a boundary.
        assert!(at_tab_cycle_boundary(&order, Some(a), true));
        assert!(!at_tab_cycle_boundary(&order, Some(b), true));
        assert!(!at_tab_cycle_boundary(&order, Some(c), true));

        // Nothing focused yet is never a boundary -- there's no cycle in
        // progress to escape, so `next_tab_focus` must still run and pick
        // the first (or last, for Shift+Tab) entry.
        assert!(!at_tab_cycle_boundary(&order, None, false));
        assert!(!at_tab_cycle_boundary(&order, None, true));

        // A stale/unknown current node (not present in `order` at all) is
        // likewise never a boundary, for the same reason.
        let stale = NodeId::from_raw(99, 0);
        assert!(!at_tab_cycle_boundary(&order, Some(stale), false));
        assert!(!at_tab_cycle_boundary(&order, Some(stale), true));
    }

    /// #423 review: with exactly one focusable entry, it's simultaneously
    /// the first and the last, so both Tab and Shift+Tab are boundaries —
    /// matching the pre-#423 behavior (the single-focusable-entry
    /// same-node check in `CanvasApp::apply_tab_press`) that already let
    /// Tab escape a lone focusable node rather than trap on it.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn at_tab_cycle_boundary_with_one_entry_is_a_boundary_both_directions() {
        let only = NodeId::from_raw(1, 0);
        let order = [only];
        assert!(at_tab_cycle_boundary(&order, Some(only), false));
        assert!(at_tab_cycle_boundary(&order, Some(only), true));
    }

    /// #423 review round 2: a forward Tab-in (nothing arrived from after
    /// the canvas) lands on the first entry, matching ordinary sequential
    /// Tab order; a backward Shift+Tab-in (the element that lost focus
    /// sits after the canvas) lands on the last entry instead, so the
    /// very next Shift+Tab doesn't immediately hit `at_tab_cycle_boundary`
    /// and exit again having only reached one stop.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_in_entry_picks_the_first_entry_forward_and_the_last_entry_backward() {
        let a = NodeId::from_raw(1, 0);
        let b = NodeId::from_raw(2, 0);
        let c = NodeId::from_raw(3, 0);
        let order = [a, b, c];

        assert_eq!(tab_in_entry(&order, false), Some(a));
        assert_eq!(tab_in_entry(&order, true), Some(c));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_in_entry_is_none_with_nothing_focusable() {
        assert_eq!(tab_in_entry(&[], false), None);
        assert_eq!(tab_in_entry(&[], true), None);
    }

    // ---- #416: scroll-into-view on Tab ----

    /// Real [`mikui_graphics::walk_app_tree`] output for `core`'s current tree, same
    /// pure-walk construction as [`layouts_for`] above but keeping the
    /// full [`mikui_graphics::WalkOutput`] rather than just `layouts` —
    /// [`scroll_areas_into_view`]'s own tests need `scroll_content_lens`
    /// too, and derive their `scroll_areas` fixture argument from the
    /// `layouts` the same way [`CanvasApp::rebuild_and_render`] does
    /// (every node whose `NodeKind` is `ScrollArea`).
    fn walk_output_for(
        core: &mikui_core::components::Mikui,
        scroll_offsets: &HashMap<NodeId, f32>,
    ) -> mikui_graphics::WalkOutput {
        walk_output_for_with_focus(core, scroll_offsets, None)
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_projected_ancestor_of_a_table_does_not_cover_its_rows() {
        use mikui_core::components::view_input::PreservePointerFocus;
        use mikui_core::components::{Mikui, Table, TableCell, TableRow, View};
        use mikui_runtime::view_geometry::ElementAttributes;

        let table = Table::new().row(TableRow::new().cell(TableCell::text("a")));
        let mut app = Mikui::new().child(View::new().child(table));
        let tree = app.tree_mut();
        let around = tree.get(tree.root()).unwrap().children[0];
        // A View that takes a hit entry after the walk.
        tree.set_presentation(around, PreservePointerFocus);
        tree.set_presentation(
            around,
            ElementAttributes(vec![("aria-disabled", "true".into())]),
        );
        let mut out = walk_output_for_with_focus(&app, &HashMap::new(), None);
        view_input::project_hits(
            app.tree(),
            &out.layouts,
            &mut out.hit_tests,
            &mut out.row_areas,
            &out.scroll_viewports,
            Rect::new(Point::new(0.0, 0.0), Size::new(800.0, 600.0)),
            &WgpuTheme::default(),
        );
        let row = out
            .layouts
            .iter()
            .find(|layout| {
                matches!(
                    app.tree().get(layout.node).unwrap().kind,
                    NodeKind::TableRow(_)
                )
            })
            .unwrap();
        assert!(out.hit_tests.iter().any(|hit| hit.node == around), "setup");
        let under = mikui_graphics::rows_under(
            app.tree(),
            &out.row_areas,
            &out.hit_tests,
            row.rect.center(),
        );
        assert_eq!(under, [row.node]);
    }

    /// Same as [`walk_output_for`], but also threading a real
    /// `focused_node` through to `WalkOptions` — the field
    /// [`CanvasApp::rebuild_and_render`] always fills from `self.focused_node`
    /// on every real rebuild (see that method's own doc). `walk_output_for`
    /// above hardcodes `None` there, which every one of its own existing
    /// call sites is fine with since none of them depend on focus-ring
    /// rendering affecting layout — but a test that simulates a real
    /// repeated-Tab-press sequence (#479 review round 2) needs each
    /// re-walk to see the actual current focus, the same way a real
    /// `on_key_down` -> `apply_tab_press` -> caller's own
    /// `rebuild_and_render` sequence would.
    fn walk_output_for_with_focus(
        core: &mikui_core::components::Mikui,
        scroll_offsets: &HashMap<NodeId, f32>,
        focused_node: Option<NodeId>,
    ) -> mikui_graphics::WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        let text_system = mikui_text::BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(640.0, 480.0),
            theme: WgpuTheme::default(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        mikui_graphics::walk_app_tree(core.tree(), &registry, &options)
            .expect("a plain View/ScrollArea/Button tree must always walk")
    }

    /// Same `ScrollArea`-entries-from-`layouts` derivation
    /// [`CanvasApp::rebuild_and_render`] does for `self.scroll_areas`.
    fn scroll_areas_from(
        core: &mikui_core::components::Mikui,
        layouts: &[NodeLayout],
    ) -> Vec<(NodeId, Rect)> {
        layouts
            .iter()
            .filter(|l| {
                matches!(
                    core.tree().get(l.node).map(|n| &n.kind),
                    Some(NodeKind::ScrollArea(_))
                )
            })
            .map(|l| (l.node, l.rect))
            .collect()
    }

    /// A `ScrollArea` (`h-16`, clipping to a short viewport) wrapping a
    /// tall `View` of several text lines plus a trailing, initially
    /// off-screen `Button` — the same fixture shape as the native
    /// `tab_reaches_and_scrolls_into_view_a_button_scrolled_out_of_its_scroll_area`
    /// test (mirrors `WgpuApp::scroll_into_view`'s own regression
    /// coverage). Returns the tree plus the button's `NodeId`.
    fn scroll_area_with_offscreen_button() -> (mikui_core::components::Mikui, NodeId) {
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("line one"))
                    .child(CoreText::new("line two"))
                    .child(CoreText::new("line three"))
                    .child(CoreText::new("line four"))
                    .child(Button::new("Scrolled").on_press(|| {})),
            ),
        );
        let button_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Scrolled"))
            .expect("fixture must contain the button")
            .id;
        (core, button_id)
    }

    /// #416: [`ancestor_scroll_areas`] must find the button's one
    /// `ScrollArea` ancestor, paired with that `ScrollArea`'s own
    /// viewport rect from the `scroll_areas` argument.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ancestor_scroll_areas_finds_the_one_enclosing_scroll_area() {
        let (core, button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        assert_eq!(scroll_areas.len(), 1, "fixture has exactly one ScrollArea");
        let (scroll_id, _) = scroll_areas[0];

        let areas = ancestor_scroll_areas(core.tree(), &scroll_areas, button_id);
        assert_eq!(areas.len(), 1);
        assert_eq!(areas[0].0, scroll_id);
    }

    /// #416: a button with no `ScrollArea` ancestor at all must report no
    /// ancestors — the no-op case [`CanvasApp::scroll_into_view`] relies
    /// on to skip straight to `false` with no further work.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn ancestor_scroll_areas_is_empty_with_no_enclosing_scroll_area() {
        use mikui_core::components::{Button, Mikui as CoreMikui};

        let core = CoreMikui::new().child(Button::new("Plain").on_press(|| {}));
        let button_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Plain"))
            .expect("fixture must contain the button")
            .id;
        assert!(ancestor_scroll_areas(core.tree(), &[], button_id).is_empty());
    }

    /// #416, #388 review follow-up parity: Tab landing on a control
    /// scrolled out of its `ScrollArea`'s own viewport must scroll that
    /// `ScrollArea` far enough to bring the control's whole rect back
    /// inside the viewport — the actual browser-Tab-into-a-scrolled-
    /// container behavior this issue ports onto the canvas pane.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_areas_into_view_scrolls_an_off_screen_target_fully_into_the_viewport() {
        let (core, button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, _) = scroll_areas[0];
        let viewport = output.scroll_viewports[&scroll_id].rect;
        let target_rect = output
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .expect("the button must still get a layout entry while scrolled out of view");
        assert!(
            target_rect.origin.y + target_rect.size.height
                > viewport.origin.y + viewport.size.height,
            "fixture precondition: the button must start below the ScrollArea's own viewport"
        );

        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &[(scroll_id, viewport)],
            target_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(changed, "an off-screen target must scroll its ScrollArea");
        let new_offset = scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(new_offset > 0.0);

        // Re-walk with the newly-applied offset and confirm the button's
        // rect really does land fully inside the viewport now — the same
        // rebuild-then-recheck pattern the native regression test uses.
        let rewalked = walk_output_for(&core, &scroll_offsets);
        let new_target_rect = rewalked
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .expect("the button must still have a layout entry");
        assert!(
            new_target_rect.origin.y >= viewport.origin.y - 0.01
                && new_target_rect.origin.y + new_target_rect.size.height
                    <= viewport.origin.y + viewport.size.height + 0.01,
            "the scrolled-to button must land fully inside the ScrollArea's own box: \
             {new_target_rect:?} vs viewport {viewport:?}"
        );
    }

    /// Add the popup inside the layout that Calendar's caption menus draw,
    /// which `Select` has no public builder for.
    fn push_inline_select(
        tree: &mut AppTree,
        parent: NodeId,
        options: &[&str],
        selected: Option<usize>,
    ) -> NodeId {
        let mut select = mikui_core::components::Select::new();
        for option in options {
            select = select.option(*option);
        }
        if let Some(selected) = selected {
            select = select.selected(selected);
        }
        let built = mikui_core::components::Mikui::new().child(select);
        let mut props = built
            .tree()
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::Custom { props, .. } => Some(props.clone()),
                _ => None,
            })
            .expect("a Select");
        props["kind"] = serde_json::Value::Null;
        tree.push_custom(parent, "select", props, "")
            .expect("a parent")
    }

    /// #581 review round 8: "Tabbing away from an open Select can leave
    /// the next focused control offscreen... Closing the first Select
    /// moves the second upward, but `scroll_into_view` uses the layout
    /// from before the list collapsed. The canvas uses the same
    /// ordering." Mirrors the native
    /// `tabbing_away_from_an_open_select_rescrolls_against_the_post_close_layout`
    /// test's own exact fixture (two `Select`s in a 128px `ScrollArea`),
    /// but at the level this module's test suite can actually drive
    /// without a `CanvasApp`/GPU device (see this module's own repeated
    /// doc note on that limitation): a real [`mikui_graphics::walk_app_tree`] pass
    /// (`walk_output_for`, no GPU involved) stands in for
    /// `CanvasApp::rebuild_and_render`'s own layout half. Proves the
    /// *stale* (pre-close) layout [`CanvasApp::apply_tab_press`] used to
    /// feed `scroll_areas_into_view` computes a materially wrong,
    /// over-scrolled offset, while the *fresh* (post-close) layout the
    /// round 8 fix rewalks for first correctly finds nothing to scroll
    /// at all.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn stale_pre_close_select_layout_would_over_scroll_but_a_fresh_post_close_walk_does_not() {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea};

        let mut core = CoreMikui::new().child(ScrollArea::new().class("h-32"));
        let scroll_area_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::ScrollArea(_)))
            .expect("fixture must contain the ScrollArea")
            .id;
        let select1_id =
            push_inline_select(core.tree_mut(), scroll_area_id, &["a", "b", "c"], None);
        let select2_id =
            push_inline_select(core.tree_mut(), scroll_area_id, &["x", "y", "z"], None);

        let closed_output = walk_output_for(&core, &HashMap::new());
        let closed_scroll_areas = scroll_areas_from(&core, &closed_output.layouts);
        let (_, closed_viewport) = closed_scroll_areas[0];
        let select2_closed_rect = closed_output
            .layouts
            .iter()
            .find(|l| l.node == select2_id)
            .map(|l| l.rect)
            .expect("the second select must have a layout entry");
        assert!(
            select2_closed_rect.origin.y + select2_closed_rect.size.height
                <= closed_viewport.origin.y + closed_viewport.size.height,
            "fixture precondition: both closed selects fit the 128px viewport without \
             scrolling: {select2_closed_rect:?} vs viewport {closed_viewport:?}"
        );

        // Open the first select (ArrowDown) -- same as Tab-focusing it
        // and pressing Down would. This pushes the second select's
        // layout position down past the viewport.
        assert!(apply_focused_custom_control_key(
            core.tree_mut(),
            select1_id,
            &Key::Down,
            false
        ));
        let open_output = walk_output_for(&core, &HashMap::new());
        let open_scroll_areas = scroll_areas_from(&core, &open_output.layouts);
        let stale_select2_rect = open_output
            .layouts
            .iter()
            .find(|l| l.node == select2_id)
            .map(|l| l.rect)
            .expect("the second select must still have a layout entry while the first is open");
        assert!(
            stale_select2_rect.origin.y + stale_select2_rect.size.height
                > open_scroll_areas[0].1.origin.y + open_scroll_areas[0].1.size.height,
            "fixture precondition: opening the first select pushes the second one below \
             the viewport: {stale_select2_rect:?} vs viewport {:?}",
            open_scroll_areas[0].1
        );

        // Close the first select the same way leaving it via Tab does
        // (`close_focused_open_select`) -- the tree now agrees the
        // second select's *real* position is back where it was, but
        // `open_output`'s layouts (captured above, before this close)
        // still describe the list as open.
        assert!(close_focused_open_select(core.tree_mut(), Some(select1_id)));

        // The bug: feeding the *stale* pre-close rect (and its matching
        // stale `scroll_areas`) into `scroll_areas_into_view` -- exactly
        // what running it before any rewalk would do -- computes a
        // real, nonzero scroll purely from geometry that no longer
        // describes the tree.
        let mut stale_scroll_offsets = HashMap::new();
        let stale_changed = scroll_areas_into_view(
            &open_scroll_areas,
            stale_select2_rect,
            &mut stale_scroll_offsets,
            &open_output.scroll_content_lens,
        );
        assert!(
            stale_changed,
            "scrolling against the stale, still-open layout must compute a scroll -- this \
             is the bug the round 8 fix's rewalk avoids"
        );
        assert!(stale_scroll_offsets.values().next().copied().unwrap_or(0.0) > 0.0);

        // The fix: rewalking first (what `CanvasApp::apply_tab_press`
        // now does via `rebuild_and_render` whenever
        // `CanvasApp::set_focused_node` reports it closed a select)
        // finds the second select already fits -- nothing to scroll.
        let fresh_output = walk_output_for(&core, &HashMap::new());
        let fresh_scroll_areas = scroll_areas_from(&core, &fresh_output.layouts);
        let fresh_select2_rect = fresh_output
            .layouts
            .iter()
            .find(|l| l.node == select2_id)
            .map(|l| l.rect)
            .expect("the second select must have a layout entry once the first is closed");
        assert_eq!(
            fresh_select2_rect, select2_closed_rect,
            "once the first select is closed again, the second select's real position must \
             match its original, both-closed position exactly"
        );
        let mut fresh_scroll_offsets = HashMap::new();
        let fresh_changed = scroll_areas_into_view(
            &fresh_scroll_areas,
            fresh_select2_rect,
            &mut fresh_scroll_offsets,
            &fresh_output.scroll_content_lens,
        );
        assert!(
            !fresh_changed,
            "the second select's real, post-close position already fits the viewport -- \
             scrolling against fresh geometry must be a no-op"
        );
    }

    /// #581 review round 9: "In a 128 px ScrollArea, opening a three-
    /// option Select and pressing Down twice moves the highlight to a
    /// row spanning 100-132 px even when the trigger starts at the top...
    /// The key handlers update the highlight and redraw without scrolling
    /// it into view." Mirrors the native
    /// `arrow_down_scrolls_the_newly_highlighted_select_option_row_into_view`
    /// test's own exact fixture and numbers, at the level this module's
    /// test suite can actually drive without a `CanvasApp`/GPU device: a
    /// real [`mikui_graphics::walk_app_tree`] pass (`walk_output_for`) for the select's
    /// own rect, [`open_select_highlighted_index`] for its highlighted
    /// index, [`select_highlighted_option_rect`] for the row's own rect,
    /// then [`scroll_areas_into_view`] -- together the exact same
    /// sequence `CanvasApp::scroll_select_highlight_into_view` drives.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn open_select_highlight_geometry_scrolls_the_highlighted_row_into_view() {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea};

        let mut app = CoreMikui::new().child(ScrollArea::new().class("h-32"));
        let area = app
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::ScrollArea(_)))
            .expect("fixture must contain the ScrollArea")
            .id;
        let select_id = push_inline_select(app.tree_mut(), area, &["a", "b", "c"], None);

        // Open the select (highlight defaults to selected, 0), then move
        // the highlight down twice -- 0 -> 1 -> 2, landing on row 2.
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Enter,
            false
        ));
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Down,
            false
        ));
        assert_eq!(
            open_select_highlighted_index(app.tree(), select_id),
            Some(2),
            "fixture precondition: two Downs after opening move the highlight to row 2"
        );

        let output = walk_output_for(&app, &HashMap::new());
        let select_rect = output
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
            .expect("the select must get a layout entry");
        let option_rect = select_highlighted_option_rect(select_rect, 2);
        assert!(
            (option_rect.origin.y - (select_rect.origin.y + 100.0)).abs() < 0.01,
            "row 2 must start 100px into the select's own box (36px trigger + 2*32px \
                 rows), matching the review's own numbers exactly: {option_rect:?}"
        );

        let scroll_areas = scroll_areas_from(&app, &output.layouts);
        let (scroll_id, _viewport) = scroll_areas[0];
        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &scroll_areas,
            option_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(
            changed,
            "row 2 (100..132) overruns the 128px viewport -- the highlighted row must \
             scroll into view, not just whatever already fits"
        );
        assert!(
            scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0,
            "the ScrollArea must have actually scrolled down toward the highlighted row"
        );
    }

    /// #581 review round 10: "Select can open with its highlighted option
    /// clipped... Arrow Up and Arrow Down attempt to scroll before the
    /// layout rebuild, so the closed list's content height still caps the
    /// scroll offset. Recompute the layout before scrolling to the
    /// highlighted option on open." This module's test suite still can't
    /// drive a real `CanvasApp`/GPU device (same limitation the test
    /// above documents), so it can't exercise `CanvasApp::on_key_down`'s
    /// own rebuild-then-scroll ordering directly — instead, this proves
    /// *why* that ordering matters at the pure-function level: scrolling
    /// against a `walk_output_for` snapshot taken *before* the select
    /// opens (the closed list's own short content height, exactly what
    /// `CanvasApp::scroll_select_highlight_into_view` would have read had
    /// round 10's fix not rebuilt first) clamps the highlighted row's
    /// scroll short of the review's own 6px target, while a fresh
    /// snapshot taken *after* opening reaches it in full -- the same 6px
    /// the sibling `arrow_down_scrolls_the_newly_highlighted_select_
    /// option_row_into_view` native test and the
    /// `open_select_highlight_geometry_scrolls_the_highlighted_row_into_view`
    /// test above both already expect for the identical row.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scrolling_a_select_highlight_against_stale_closed_list_geometry_falls_short() {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea};

        let mut app = CoreMikui::new().child(ScrollArea::new().class("h-32"));
        let area = app
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::ScrollArea(_)))
            .expect("fixture must contain the ScrollArea")
            .id;
        let select_id = push_inline_select(app.tree_mut(), area, &["a", "b", "c"], Some(2));

        // Snapshot the tree's layout *before* the select ever opens --
        // what `self.layouts`/`self.scroll_content_lens` would still hold
        // if a caller scrolled before rebuilding, the exact gap round 10
        // reports.
        let stale_output = walk_output_for(&app, &HashMap::new());
        let stale_select_rect = stale_output
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
            .expect("the closed select must still have a layout entry");
        let stale_scroll_areas = scroll_areas_from(&app, &stale_output.layouts);

        // Space on a closed select opens it, defaulting the highlight to
        // the already-selected option (2, "c").
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Space,
            false
        ));
        assert_eq!(
            open_select_highlighted_index(app.tree(), select_id),
            Some(2),
            "fixture precondition: opening seeds the highlight at the selected option"
        );

        let stale_option_rect = select_highlighted_option_rect(stale_select_rect, 2);
        let (stale_scroll_id, _) = stale_scroll_areas[0];
        let mut stale_offsets = HashMap::new();
        scroll_areas_into_view(
            &stale_scroll_areas,
            stale_option_rect,
            &mut stale_offsets,
            &stale_output.scroll_content_lens,
        );
        let stale_reached = stale_offsets.get(&stale_scroll_id).copied().unwrap_or(0.0);
        assert!(
            stale_reached < 4.0,
            "scrolling against the still-closed list's own shorter content height must \
             fall short of the 4px the real, open list needs -- otherwise this test \
             isn't actually exercising the stale-geometry gap round 10 reports: got \
             {stale_reached}"
        );

        // A fresh walk, taken *after* the select has opened -- what
        // round 10's fix (rebuild before scroll) now reads instead.
        let fresh_output = walk_output_for(&app, &HashMap::new());
        let fresh_select_rect = fresh_output
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
            .expect("the open select must have a layout entry");
        let fresh_scroll_areas = scroll_areas_from(&app, &fresh_output.layouts);
        let fresh_option_rect = select_highlighted_option_rect(fresh_select_rect, 2);
        let (fresh_scroll_id, _) = fresh_scroll_areas[0];
        let mut fresh_offsets = HashMap::new();
        scroll_areas_into_view(
            &fresh_scroll_areas,
            fresh_option_rect,
            &mut fresh_offsets,
            &fresh_output.scroll_content_lens,
        );
        assert_eq!(
            fresh_offsets.get(&fresh_scroll_id).copied().unwrap_or(0.0),
            4.0,
            "scrolling against the real, freshly-opened list's geometry must reach the \
             full 4px -- row 2 (100..132) fully inside the 128px viewport (the canvas \
             backend's own border-inset arithmetic differs slightly from native's \
             identical 6px fixture, see the sibling native test's own comment on that \
             discrepancy)"
        );
    }

    /// #581 review round 11: "Closing a keyboard-opened Select can leave
    /// its focused trigger entirely offscreen... an eight-option Select
    /// at the top of an h-32 ScrollArea and tall content below it.
    /// Opening the last option scrolls the list into view, but...
    /// Escape leave[s] the trigger above the viewport." This module's
    /// test suite still can't drive a real `CanvasApp`/GPU device (same
    /// limitation the sibling tests above document), so this proves the
    /// underlying geometry at the pure-function level instead: opening
    /// the select (scrolling deep into the list toward its last option,
    /// via the round 10 sequence) leaves `scroll_offsets` holding a
    /// large offset; [`close_focused_open_select`] then closes it
    /// without touching that offset at all; a *fresh* walk afterward
    /// shows the now-collapsed trigger back at content y 1..37 — and
    /// scrolling *that* rect into view against the walker's own
    /// re-clamped offset (`rebuild_and_render` always writes `self.
    /// scroll_offsets = output.scroll_offsets` straight back from every
    /// walk — mirrored here — so the still-large, pre-close 165 never
    /// survives to this step either) must bring it almost all the way
    /// back to the top, the same correction `CanvasApp::on_key_down`'s
    /// own round 11 fix now performs for both the Escape and the
    /// Enter/Space-confirm
    /// paths.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn closing_a_select_scrolled_deep_into_a_long_list_must_scroll_its_trigger_back_to_the_top() {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, Text as CoreText, View};

        let mut app = CoreMikui::new().child(
            ScrollArea::new().class("h-32").child(
                View::new()
                    .child(View::new().class("select-holder"))
                    .child(CoreText::new("line 1"))
                    .child(CoreText::new("line 2"))
                    .child(CoreText::new("line 3"))
                    .child(CoreText::new("line 4"))
                    .child(CoreText::new("line 5"))
                    .child(CoreText::new("line 6"))
                    .child(CoreText::new("line 7"))
                    .child(CoreText::new("line 8")),
            ),
        );
        let holder = app
            .tree()
            .nodes()
            .find(|n| n.class.raw() == "select-holder")
            .expect("fixture must contain the holder")
            .id;
        let letters = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let select_id = push_inline_select(app.tree_mut(), holder, &letters, Some(7));

        // Open it -- highlight seeds at the pre-selected last option.
        assert!(apply_focused_custom_control_key(
            app.tree_mut(),
            select_id,
            &Key::Space,
            false
        ));
        let open_output = walk_output_for(&app, &HashMap::new());
        let open_select_rect = open_output
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
            .expect("the open select must have a layout entry");
        let open_scroll_areas = scroll_areas_from(&app, &open_output.layouts);
        let highlighted = open_select_highlighted_index(app.tree(), select_id)
            .expect("fixture precondition: the select must be open with a highlight");
        let open_option_rect = select_highlighted_option_rect(open_select_rect, highlighted);
        let (scroll_id, _) = open_scroll_areas[0];
        let mut scroll_offsets = HashMap::new();
        scroll_areas_into_view(
            &open_scroll_areas,
            open_option_rect,
            &mut scroll_offsets,
            &open_output.scroll_content_lens,
        );
        let opened_offset = scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0);
        assert!(
            opened_offset > 100.0,
            "fixture precondition: opening on the last of 8 options must scroll deep \
             into the list: {opened_offset}"
        );

        // Close it -- `close_focused_open_select` itself never touches
        // `scroll_offsets`, same as the real `on_key_down` call sites
        // before their own round 11 fix.
        assert!(close_focused_open_select(app.tree_mut(), Some(select_id)));

        // A fresh walk, taken *after* the select has closed -- what the
        // real fix's own rebuild-before-scroll now reads. Walked with
        // the still-large, not-yet-corrected `scroll_offsets` (matching
        // `CanvasApp::rebuild_and_render`'s own `WalkOptions::
        // scroll_offsets: &self.scroll_offsets` -- every walk bakes the
        // *current* offset into each descendant's screen-space rect),
        // not an empty map -- otherwise the trigger's rect would come
        // back as if already scrolled to the top, and the scroll
        // correction below would wrongly look like a no-op.
        let closed_output = walk_output_for(&app, &scroll_offsets);
        let closed_select_rect = closed_output
            .layouts
            .iter()
            .find(|l| l.node == select_id)
            .map(|l| l.rect)
            .expect("the closed select must still have a layout entry");
        let closed_scroll_areas = scroll_areas_from(&app, &closed_output.layouts);
        // `rebuild_and_render` always writes `self.scroll_offsets =
        // output.scroll_offsets` right after a walk (`walk_app_tree`'s
        // own `apply_scroll_offsets` clamps the raw, still-165 offset
        // down to this content's real `196 - 128 = 68px` ceiling before
        // ever using it to position anything) -- mirrored here, or the
        // scroll correction below would compute against the stale, raw
        // 165 as its own "current" baseline instead of the walk's own,
        // already-clamped one.
        scroll_offsets = closed_output.scroll_offsets.clone();
        let changed = scroll_areas_into_view(
            &closed_scroll_areas,
            closed_select_rect,
            &mut scroll_offsets,
            &closed_output.scroll_content_lens,
        );
        assert!(
            changed,
            "the collapsed trigger (content y 1..37) must need a scroll correction \
             against the still-large, pre-close offset"
        );
        assert_eq!(
            scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0),
            1.0,
            "closing must scroll the now-collapsed trigger back to (within the \
             ScrollArea's own 1px border inset of) the very top of its viewport -- \
             content y 1..37, same inset the fixture's own closed_select_rect already \
             carries"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_areas_into_view_keeps_a_target_that_covers_the_view() {
        let area = mikui_runtime::AppTree::new().root();
        let view = Rect::new(Point::new(0., 100.), Size::new(100., 50.));
        let lens = HashMap::from([(area, 1000.)]);
        let mut offsets = HashMap::from([(area, 200.)]);
        let mut show = |y: f32| {
            let target = Rect::new(Point::new(0., y), Size::new(100., 80.));
            scroll_areas_into_view(&[(area, view)], target, &mut offsets, &lens)
                .then(|| offsets[&area])
        };
        assert_eq!(show(90.), None, "covers the view");
        // Taller than the view and past one edge: the other edges meet.
        assert_eq!(show(40.), Some(170.), "bottoms");
        assert_eq!(show(130.), Some(200.), "tops");
    }

    /// #416: once a target is already fully visible, scrolling toward it
    /// again must be a no-op — no offset change, and `false` reported so
    /// a caller like [`CanvasApp::apply_tab_press`] knows not to redraw.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_areas_into_view_is_a_no_op_once_already_visible() {
        let (core, button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let target_rect = output
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .unwrap();

        let mut scroll_offsets = HashMap::new();
        assert!(scroll_areas_into_view(
            &scroll_areas,
            target_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        ));

        // Re-walk with the now-applied offset so `target_rect` reflects
        // the control's real, scrolled-into-view position, then try
        // again — nothing left to do.
        let rewalked = walk_output_for(&core, &scroll_offsets);
        let target_rect = rewalked
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .unwrap();
        let before = scroll_offsets.clone();
        let changed = scroll_areas_into_view(
            &scroll_areas,
            target_rect,
            &mut scroll_offsets,
            &rewalked.scroll_content_lens,
        );
        assert!(!changed, "an already-visible target must not be rescrolled");
        assert_eq!(scroll_offsets, before);
    }

    /// #416, mirrors the native `tab_scrolls_every_ancestor_scroll_area_
    /// for_a_doubly_nested_button` regression: a control nested two
    /// `ScrollArea`s deep must have *both* ancestors scrolled toward it,
    /// innermost first, not just the innermost one — otherwise the inner
    /// `ScrollArea`'s own box (itself still scrolled out of the outer
    /// one's viewport) would never come on screen for the newly revealed
    /// button inside it to be visible.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn scroll_areas_into_view_scrolls_every_ancestor_for_a_doubly_nested_target() {
        use mikui_core::components::{
            Button, Mikui as CoreMikui, ScrollArea, Text as CoreText, View,
        };

        let inner = ScrollArea::new().class("h-16").child(
            View::new()
                .child(CoreText::new("inner line one"))
                .child(CoreText::new("inner line two"))
                .child(CoreText::new("inner line three"))
                .child(CoreText::new("inner line four"))
                .child(Button::new("Nested").on_press(|| {})),
        );
        let core = CoreMikui::new().child(
            ScrollArea::new().class("h-16").child(
                View::new()
                    .child(CoreText::new("outer line one"))
                    .child(CoreText::new("outer line two"))
                    .child(CoreText::new("outer line three"))
                    .child(CoreText::new("outer line four"))
                    .child(inner),
            ),
        );
        let button_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Nested"))
            .expect("fixture must contain the nested button")
            .id;

        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        assert_eq!(
            scroll_areas.len(),
            2,
            "fixture must produce two nested ScrollAreas"
        );

        let areas = ancestor_scroll_areas(core.tree(), &scroll_areas, button_id);
        assert_eq!(areas.len(), 2, "button must have two ScrollArea ancestors");
        let (inner_id, _) = areas[0];
        let (outer_id, outer_viewport) = areas[1];

        let target_rect = output
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .expect("the doubly-nested button must still get a layout entry");

        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &areas,
            target_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(changed);
        assert!(
            scroll_offsets.get(&inner_id).copied().unwrap_or(0.0) > 0.0,
            "the inner ScrollArea must scroll toward the button"
        );
        assert!(
            scroll_offsets.get(&outer_id).copied().unwrap_or(0.0) > 0.0,
            "the outer ScrollArea must also scroll, to bring the inner \
             ScrollArea's own box on screen in the first place"
        );

        let rewalked = walk_output_for(&core, &scroll_offsets);
        let new_target_rect = rewalked
            .layouts
            .iter()
            .find(|l| l.node == button_id)
            .map(|l| l.rect)
            .expect("the doubly-nested button must still have a layout entry");
        assert!(
            new_target_rect.origin.y >= outer_viewport.origin.y - 0.01
                && new_target_rect.origin.y + new_target_rect.size.height
                    <= outer_viewport.origin.y + outer_viewport.size.height + 0.01,
            "the Tab-focused button must land fully inside the outer ScrollArea's \
             own box: {new_target_rect:?} vs box {outer_viewport:?}"
        );
    }

    /// #416 review follow-up: [`CanvasApp::on_canvas_focus`] — a Tab/
    /// Shift+Tab *into* the canvas from elsewhere on the page — must
    /// scroll-into-view the entry it lands on, exactly like
    /// [`CanvasApp::apply_tab_press`]'s own within-canvas Tab path
    /// already does for every subsequent Tab press. Before this fix,
    /// `on_canvas_focus` only set `focused_node`, never calling
    /// `scroll_into_view`: Tab-ing onto the canvas when the very first
    /// focusable control sat off-screen inside a `ScrollArea` left it
    /// focused but invisible, and — with only the one control, as here —
    /// the very next Tab press would then just exit the canvas again
    /// (`at_tab_cycle_boundary` with a single entry always matches)
    /// having never revealed it at all.
    ///
    /// This exercises the exact composition `on_canvas_focus` runs —
    /// [`focus_order`] → [`tab_in_entry`] → [`ancestor_scroll_areas`] →
    /// [`scroll_areas_into_view`] — the same testability split as every
    /// other `CanvasApp`-method test in this module (see this module's
    /// test-suite header comment for why no real `CanvasApp` can be
    /// built here).
    ///
    /// #495 update: `scroll_area_with_offscreen_button`'s `ScrollArea` is
    /// now a Tab stop in its own right (ahead of its button in document
    /// order, same as the native `tab_reaches_and_scrolls_into_view_a_
    /// button_scrolled_out_of_its_scroll_area` test this mirrors), so a
    /// forward Tab-in (nothing arrived from after the canvas, so
    /// [`tab_in_entry`] lands on the *first* entry) now lands on the
    /// `ScrollArea` itself — already fully on screen, nothing to scroll
    /// toward — not the button. The off-screen-scroll assertion this test
    /// originally covered now exercises the *second* stop instead, via a
    /// plain [`next_tab_focus`] forward step from the `ScrollArea`,
    /// mirroring an ordinary in-canvas Tab press after Tab-in landed on
    /// the container.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_in_forward_scrolls_the_first_off_screen_entry_into_view() {
        let (core, button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, _) = scroll_areas[0];
        let viewport = output.scroll_viewports[&scroll_id].rect;

        let order = focus_order(core.tree(), &output.layouts);
        let entry = tab_in_entry(&order, false).expect("fixture has focusable entries");
        assert_eq!(
            entry, scroll_id,
            "the ScrollArea itself is now the first Tab stop, ahead of its button"
        );

        // The container is its own first ancestor. Its outer top lies
        // above the inset viewport, so revealing it requests
        // an upward shift that clamps to the current zero offset.
        let areas = ancestor_scroll_areas(core.tree(), &scroll_areas, entry);
        let own_rect = output
            .layouts
            .iter()
            .find(|l| l.node == entry)
            .map(|l| l.rect)
            .expect("the ScrollArea must have its own layout entry");
        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &areas,
            own_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(
            !changed,
            "Tab-in onto the already-on-screen ScrollArea itself must not scroll anything"
        );

        // An ordinary in-canvas forward Tab press from here reaches the
        // button next — the entry the original off-screen-scroll
        // assertion below covers.
        let entry = next_tab_focus(&order, Some(entry), false)
            .expect("fixture has a second focusable entry");
        assert_eq!(entry, button_id, "the button is the second Tab stop");

        let target_rect = output
            .layouts
            .iter()
            .find(|l| l.node == entry)
            .map(|l| l.rect)
            .expect("the button must still get a layout entry while scrolled out of view");

        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &[(scroll_id, viewport)],
            target_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(
            changed,
            "Tab landing on an off-screen entry must scroll it into view"
        );
        assert!(scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0);

        let rewalked = walk_output_for(&core, &scroll_offsets);
        let new_target_rect = rewalked
            .layouts
            .iter()
            .find(|l| l.node == entry)
            .map(|l| l.rect)
            .unwrap();
        assert!(
            new_target_rect.origin.y >= viewport.origin.y - 0.01
                && new_target_rect.origin.y + new_target_rect.size.height
                    <= viewport.origin.y + viewport.size.height + 0.01,
            "the Tab-in entry must land fully inside the ScrollArea's own box: \
             {new_target_rect:?} vs viewport {viewport:?}"
        );
    }

    /// #416 review follow-up, same regression as the forward case above
    /// but for the backward direction: a Shift+Tab-in (the element that
    /// lost focus sits *after* the canvas) has [`tab_in_entry`] land on
    /// the *last* entry instead — in this single-entry fixture, the same
    /// off-screen button, exactly the reviewer's own repro shape ("with
    /// only one control, the next Tab just exits the canvas without ever
    /// revealing it").
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_in_backward_scrolls_the_last_off_screen_entry_into_view() {
        let (core, button_id) = scroll_area_with_offscreen_button();
        let output = walk_output_for(&core, &HashMap::new());
        let scroll_areas = scroll_areas_from(&core, &output.layouts);
        let (scroll_id, _) = scroll_areas[0];
        let viewport = output.scroll_viewports[&scroll_id].rect;

        let order = focus_order(core.tree(), &output.layouts);
        let entry = tab_in_entry(&order, true).expect("fixture has one focusable entry");
        assert_eq!(entry, button_id, "the lone entry is the off-screen button");

        let target_rect = output
            .layouts
            .iter()
            .find(|l| l.node == entry)
            .map(|l| l.rect)
            .expect("the button must still get a layout entry while scrolled out of view");

        let mut scroll_offsets = HashMap::new();
        let changed = scroll_areas_into_view(
            &[(scroll_id, viewport)],
            target_rect,
            &mut scroll_offsets,
            &output.scroll_content_lens,
        );
        assert!(
            changed,
            "a backward Shift+Tab-in landing on an off-screen entry must scroll it into view"
        );
        assert!(scroll_offsets.get(&scroll_id).copied().unwrap_or(0.0) > 0.0);

        let rewalked = walk_output_for(&core, &scroll_offsets);
        let new_target_rect = rewalked
            .layouts
            .iter()
            .find(|l| l.node == entry)
            .map(|l| l.rect)
            .unwrap();
        assert!(
            new_target_rect.origin.y >= viewport.origin.y - 0.01
                && new_target_rect.origin.y + new_target_rect.size.height
                    <= viewport.origin.y + viewport.size.height + 0.01,
            "the Tab-in entry must land fully inside the ScrollArea's own box: \
             {new_target_rect:?} vs viewport {viewport:?}"
        );
    }

    async fn scroll_area_canvas() -> (HtmlCanvasElement, CanvasHandle, NodeId) {
        use mikui_core::components::{Mikui as CoreMikui, ScrollArea, View};

        let canvas: HtmlCanvasElement = crate::utils::document()
            .create_element("canvas")
            .unwrap()
            .unchecked_into();
        canvas
            .style()
            .set_css_text("position:fixed;top:0;left:0;width:400px;height:400px");
        crate::utils::document()
            .body()
            .unwrap()
            .append_child(&canvas)
            .unwrap();
        let area = ScrollArea::new()
            .class("w-48 h-72")
            .horizontal_scrollbar()
            .child(View::new().class("w-125 h-150 shrink-0"));
        let handle = mount(
            canvas.clone(),
            CoreMikui::new().child(area),
            WgpuRendererRegistry::with_defaults(),
            WgpuTheme::default(),
            Box::new(mikui_text::BitmapTextSystem::new()),
            None,
            None,
            None,
        )
        .await
        .unwrap();
        let id = handle.inner.borrow().scroll_areas[0].0;
        (canvas, handle, id)
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn a_built_in_panels_area_keeps_its_wheel_and_takes_no_bar() {
        let (canvas, handle, id) = scroll_area_canvas().await;
        let mut app = handle.inner.borrow_mut();
        let point = Point::new(186.0, 140.0);
        assert!(app.bar_under(point).is_some());
        app.core
            .tree_mut()
            .set_presentation(id, mikui_runtime::view_geometry::Frameless);
        app.rebuild_and_render();
        assert!(app.bar_under(point).is_none());
        assert!(app.wheel_areas(point, (30.0, 20.0), 0, true));
        assert_eq!(app.interaction.scroll_offsets.get(&id), Some(&20.0));
        assert_eq!(app.interaction.scroll_offsets_x.get(&id), Some(&0.0));
        canvas.remove();
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn a_held_bar_is_let_go_by_each_end_of_its_pointer() {
        let (canvas, handle, _) = scroll_area_canvas().await;
        let mut app = handle.inner.borrow_mut();
        let dpr = app.device_pixel_ratio;
        let (x, y) = (186.0 * dpr, 140.0 * dpr);
        type End = fn(&mut CanvasApp, f64, f64);
        let ends: [End; 5] = [
            |app, x, y| {
                app.on_pointer_up(x, y, 1);
            },
            |app, _, _| app.on_pointer_cancel(1),
            |app, _, _| app.on_lost_pointer_capture(1),
            |app, x, y| app.on_pointer_move(x, y, 1, 0),
            |app, _, _| app.on_canvas_blur(),
        ];
        for end in ends {
            app.on_pointer_down(x, y, 1, false);
            assert!(app.held_bar.is_some() && app.over_bar());
            // Another pointer changes nothing.
            app.on_pointer_cancel(2);
            app.on_lost_pointer_capture(2);
            app.on_pointer_leave(1);
            assert!(app.held_bar.is_some());
            end(&mut app, x, y);
            assert!(app.held_bar.is_none());
        }
        canvas.remove();
    }

    /// #391: landing Tab on an enabled `TextField` must focus it for
    /// typing, the same way clicking it would
    /// ([`focus_or_blur_text_field`]'s own rule); landing on a `Button`
    /// instead must blur whichever field was previously focused, so a
    /// stale field doesn't keep looking focused once Tab has moved on.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn sync_text_field_focus_for_tab_focuses_and_blurs_text_fields_like_a_click_would() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let mut app = CoreMikui::new()
            .child(Button::new("Save").on_press(|| {}))
            .child(TextField::new("hi"));
        let root = app.tree().get(app.tree().root()).unwrap();
        let button = root.children[0];
        let field = root.children[1];

        assert!(sync_text_field_focus_for_tab(app.tree_mut(), field));
        assert_eq!(app.tree().focused_text_field(), Some(field));

        assert!(sync_text_field_focus_for_tab(app.tree_mut(), button));
        assert_eq!(
            app.tree().focused_text_field(),
            None,
            "Tab landing on a plain Button must blur the previously-focused field"
        );
    }

    /// #391: [`clicked_keyboard_focus`] must set `focused_node` for a
    /// click on an enabled `TextField`, and clear it for every other
    /// outcome (a miss, a `Button`, a disabled `TextField`) — mirroring
    /// `WgpuApp::sync_focused_node_on_click`'s exact rule, so a stale
    /// Tab-focused `Button`'s ring can never outlive a later click. The
    /// five `Custom` controls this function also now tracks (#581 review
    /// round 5) get their own, separate coverage:
    /// `clicked_keyboard_focus_also_tracks_the_four_newly_keyboard_operable_custom_controls`.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicked_keyboard_focus_tracks_text_field_clicks_and_declines_a_button() {
        use mikui_core::components::{Button, Mikui as CoreMikui, TextField};

        let app = CoreMikui::new()
            .child(Button::new("Save").on_press(|| {}))
            .child(TextField::new("hi"))
            .child(TextField::new("bye").disabled(true));
        let root = app.tree().get(app.tree().root()).unwrap();
        let button = root.children[0];
        let field = root.children[1];
        let disabled_field = root.children[2];

        assert_eq!(
            clicked_keyboard_focus(app.tree(), Some(field)),
            Some(field),
            "clicking an enabled TextField must set focused_node to it"
        );
        assert_eq!(
            clicked_keyboard_focus(app.tree(), Some(button)),
            None,
            "clicking a Button must clear focused_node, not set it to the Button"
        );
        assert_eq!(
            clicked_keyboard_focus(app.tree(), Some(disabled_field)),
            None,
            "clicking a disabled TextField must not set focused_node"
        );
        assert_eq!(
            clicked_keyboard_focus(app.tree(), None),
            None,
            "a miss must clear focused_node"
        );
    }

    /// #391 review: mirrors the native `WgpuApp`'s own
    /// `tab_then_escape_then_tab_refocuses_a_lone_text_field` regression
    /// exactly, driving the same free functions
    /// [`CanvasApp::apply_tab_press`]/[`CanvasApp::on_key_down`]'s Escape
    /// branch call. Without [`blur_focused_text_field`] also clearing
    /// `focused_node`, the second Tab below would see the lone `TextField`
    /// already equal to the stale `focused_node` and refuse to re-focus
    /// it — the exact #388-review bug this ports.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_then_escape_then_tab_refocuses_a_lone_text_field() {
        let (mut app, field) = text_field_app();
        let layouts = layouts_for(&app);
        let mut focused_node: Option<NodeId> = None;

        let order = focus_order(app.tree(), &layouts);
        assert_eq!(order, vec![field], "fixture must have exactly one Tab stop");

        focused_node = next_tab_focus(&order, focused_node, false);
        assert_eq!(focused_node, Some(field));
        sync_text_field_focus_for_tab(app.tree_mut(), field);
        assert_eq!(app.tree().focused_text_field(), Some(field));

        assert!(
            blur_focused_text_field(app.tree_mut(), &mut focused_node),
            "Escape must blur the focused field"
        );
        assert_eq!(
            focused_node, None,
            "Escape must also clear the stale Tab position so a later Tab can refocus"
        );
        assert_eq!(app.tree().focused_text_field(), None);

        focused_node = next_tab_focus(&order, focused_node, false);
        assert_eq!(
            focused_node,
            Some(field),
            "the next Tab must be able to refocus the same lone field"
        );
        sync_text_field_focus_for_tab(app.tree_mut(), field);
        assert_eq!(
            app.tree().focused_text_field(),
            Some(field),
            "Tab must actually refocus it for typing, not just move focused_node"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clear_focus_on_canvas_blur_clears_a_tab_focused_button_with_no_text_field_focus_to_blur() {
        use mikui_core::components::{Button, Mikui as CoreMikui};

        // A Tab-focused `Button` has no tree-level text-editing focus for
        // `tree.blur_text_field()` to report a change on — unlike Escape
        // (`blur_focused_text_field`), this must still clear `focused_node`
        // unconditionally, or a Button's ring would outlive the canvas
        // losing real DOM keyboard focus entirely (#391 review).
        let mut core = CoreMikui::new().child(Button::new("Save").on_press(|| {}));
        let save_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Save"))
            .expect("fixture must contain this button")
            .id;

        let mut focused_node = Some(save_id);
        assert!(
            clear_focus_on_canvas_blur(core.tree_mut(), &mut focused_node),
            "must report a change even though no text field was ever focused"
        );
        assert_eq!(focused_node, None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clear_focus_on_canvas_blur_is_a_no_op_with_nothing_focused() {
        let mut core = mikui_core::components::Mikui::new();
        let mut focused_node: Option<NodeId> = None;
        assert!(!clear_focus_on_canvas_blur(
            core.tree_mut(),
            &mut focused_node
        ));
        assert_eq!(focused_node, None);
    }

    // ---- #672 round 3 review: `AlertDialog` click handling in the
    // WebGPU canvas pane (this module had none at all before this —
    // `shadcn-parity`'s "Delete account" row, mounted here via
    // `canvas_root()` same as every other backend, did nothing when
    // clicked). Exercised against the three free functions `CanvasApp`'s
    // own `on_pointer_down`/`on_pointer_up` call, since this module's
    // test suite can't construct a real `CanvasApp` at all (see this
    // mod's own doc comment) — same split-for-testability rationale as
    // `focus_order`/`blur_focused_text_field` above.

    use std::cell::Cell;

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn context_menu_uses_one_tab_stop_and_requires_a_fresh_enter_to_select() {
        use mikui_core::components::{
            alert_dialog::open_alert_dialog, is_context_menu_open, AlertDialog, Button,
            ContextMenu, Mikui,
        };
        let selected = Rc::new(Cell::new(None));
        let selected_in = Rc::clone(&selected);
        let mut core = Mikui::new()
            .child(Button::new("Before").on_press(|| {}))
            .child(
                ContextMenu::new("Options")
                    .item("Copy")
                    .item("Paste")
                    .on_select(move |index| selected_in.set(Some(index))),
            )
            .child(ContextMenu::new("Disabled").item("Copy").disabled(true))
            .child(AlertDialog::new("After"));
        let trigger = core
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "context_menu_trigger"))
            .unwrap()
            .id;
        let dialog = alert_dialog_trigger_node(&core);
        let order = |core: &Mikui| {
            let output = walk_output_for_with_focus(core, &HashMap::new(), None);
            focus_order(core.tree(), &output.layouts)
        };
        let closed_order = order(&core);
        assert_eq!(closed_order.len(), 3);
        assert_eq!(&closed_order[1..], &[trigger, dialog]);

        assert!(apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "Enter",
            false,
            false
        ));
        assert!(apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "Enter",
            false,
            true
        ));
        assert_eq!(selected.get(), None);
        assert!(is_context_menu_open(core.tree(), trigger));
        assert_eq!(order(&core), closed_order);

        assert!(apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "ArrowDown",
            false,
            false
        ));
        assert!(apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "Enter",
            false,
            false
        ));
        assert_eq!(selected.get(), Some(1));
        assert!(!is_context_menu_open(core.tree(), trigger));

        assert!(apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "F10",
            true,
            false
        ));
        let mut focused = Some(trigger);
        assert!(set_focused_node(
            core.tree_mut(),
            &mut focused,
            Some(dialog)
        ));
        assert!(!is_context_menu_open(core.tree(), trigger));
        assert!(open_alert_dialog(core.tree_mut(), dialog));
        assert!(!apply_context_menu_key(
            core.tree_mut(),
            trigger,
            "ContextMenu",
            false,
            false
        ));
        assert!(!is_context_menu_open(core.tree(), trigger));
    }

    fn alert_dialog_trigger_node(core: &mikui_core::components::Mikui) -> NodeId {
        core.tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger"))
            .expect("fixture must contain the alert_dialog_trigger node")
            .id
    }

    fn center_of(hit_tests: &[HitTestEntry], node: NodeId) -> Point {
        let hit = hit_tests
            .iter()
            .find(|h| h.node == node)
            .expect("node must be hit-testable");
        Point::new(
            hit.rect.origin.x + hit.rect.size.width / 2.0,
            hit.rect.origin.y + hit.rect.size.height / 2.0,
        )
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_the_trigger_opens_the_dialog_and_focuses_cancel() {
        let mut core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete account")
                .title("Are you sure?")
                .description("This cannot be undone."),
        );
        let trigger_id = alert_dialog_trigger_node(&core);

        let mut focused_node: Option<NodeId> = None;
        assert!(open_alert_dialog_trigger(
            core.tree_mut(),
            &mut focused_node,
            trigger_id
        ));

        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));
        let cancel_id =
            mikui_core::components::alert_dialog::cancel_button_id(core.tree(), trigger_id);
        assert_eq!(
            focused_node, cancel_id,
            "opening must move keyboard focus to Cancel, same Radix convention \
             the native WgpuApp's own open_alert_dialog_if_trigger follows"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn an_open_dialog_keeps_keys_from_the_tabs_behind_it() {
        use mikui_core::components::{tabs, Dialog, Mikui as CoreMikui, Tabs, Text};

        let tabs_of = || {
            Tabs::new()
                .tab("A", Text::new("a"))
                .tab("B", Text::new("b"))
        };
        let mut core = CoreMikui::new()
            .child(tabs_of())
            .child(Dialog::new("Edit", "Title").child(tabs_of()));
        let trigger = alert_dialog_trigger_node(&core);
        let stops: Vec<_> = core
            .tree()
            .nodes()
            .filter(|node| tabs::part(core.tree(), node.id) == Some(tabs::TabsPart::Trigger))
            .map(|node| node.id)
            .collect();
        let inside = |tree: &AppTree, id| {
            mikui_core::components::alert_dialog::trigger_for(tree, id) == Some(trigger)
        };
        assert_eq!(stops.len(), 4);
        for &id in &stops {
            assert!(open_dialog_allows(core.tree(), id), "nothing is open");
        }
        assert!(open_alert_dialog_trigger(
            core.tree_mut(),
            &mut None,
            trigger
        ));
        let allowed: Vec<_> = stops
            .iter()
            .filter(|&&id| open_dialog_allows(core.tree(), id))
            .collect();
        assert_eq!(allowed.len(), 2);
        assert!(allowed.iter().all(|&&id| inside(core.tree(), id)));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_a_non_trigger_node_opens_nothing() {
        use mikui_core::components::{Button as CoreButton, Mikui as CoreMikui};

        let mut core = CoreMikui::new().child(CoreButton::new("Elsewhere").on_press(|| {}));
        let elsewhere_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Elsewhere"))
            .expect("fixture must contain this button")
            .id;

        let mut focused_node: Option<NodeId> = None;
        assert!(!open_alert_dialog_trigger(
            core.tree_mut(),
            &mut focused_node,
            elsewhere_id
        ));
        assert_eq!(focused_node, None);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_action_fires_its_handler_and_closes_the_dialog_back_onto_the_trigger() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let mut core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete account")
                .on_action(move || fired_in.set(true)),
        );
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have an Action button");

        // Mirrors `CanvasApp::on_pointer_up`'s own call order: the
        // clicked button's action fires first (via `fire_action`, not
        // exercised directly here — see that method's own test
        // coverage elsewhere), *then* this dialog-close check runs.
        let mut ctx = core.tree().actions().fire(
            core.tree()
                .get(action_id)
                .and_then(|n| match &n.kind {
                    NodeKind::Button(b) => b.on_press,
                    _ => None,
                })
                .expect("Action must carry a real on_press"),
        );
        let _ = ctx.drain_emitted();
        assert!(fired.get());

        assert!(close_alert_dialog_trigger_button(
            core.tree_mut(),
            &mut focused_node,
            action_id
        ));
        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));
        assert_eq!(
            focused_node,
            Some(trigger_id),
            "closing must refocus the trigger"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_click_outside_the_open_dialogs_own_subtree_is_not_allowed() {
        use mikui_core::components::{Button as CoreButton, Mikui as CoreMikui};

        let mut core = CoreMikui::new()
            .child(CoreButton::new("Elsewhere").on_press(|| {}))
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let elsewhere_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Elsewhere"))
            .expect("fixture must contain this button")
            .id;

        // Nothing open yet: every press is allowed.
        let hit_tests = walk_output_for_with_focus(&core, &HashMap::new(), None).hit_tests;
        let elsewhere_cursor = center_of(&hit_tests, elsewhere_id);
        assert!(mouse_input_allowed_given_open_alert_dialog(
            core.tree(),
            &hit_tests,
            elsewhere_cursor
        ));

        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);

        // Re-walk: opening reveals the dialog's own content, changing
        // the frame's hit-test geometry (same reason every other test
        // in this module re-walks after a state-changing call).
        let hit_tests = walk_output_for_with_focus(&core, &HashMap::new(), None).hit_tests;
        let elsewhere_cursor = center_of(&hit_tests, elsewhere_id);
        assert!(
            !mouse_input_allowed_given_open_alert_dialog(core.tree(), &hit_tests, elsewhere_cursor),
            "a press outside the open dialog's own trigger-plus-content \
             subtree must be swallowed entirely, same modality the native \
             WgpuApp and the DOM backend both already enforce"
        );

        let cancel_id =
            mikui_core::components::alert_dialog::cancel_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have a Cancel button");
        let cancel_cursor = center_of(&hit_tests, cancel_id);
        assert!(
            mouse_input_allowed_given_open_alert_dialog(core.tree(), &hit_tests, cancel_cursor),
            "a press on the dialog's own Cancel button must still be allowed"
        );
    }

    /// Review (request-changes): pressing Action, dragging outside the
    /// dialog, and releasing there must not leave Action armed for a
    /// *later*, unrelated release to accidentally fire — same bug as
    /// the native `WgpuApp`'s own `handle_mouse_release` fix. Before
    /// `cancel_armed_press_if_alert_dialog_blocks_release` existed, the
    /// modal gate's own early return left `PointerState::armed` stale.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn a_drag_outside_release_cancels_the_stale_armed_press() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);

        let hit_tests = walk_output_for_with_focus(&core, &HashMap::new(), None).hit_tests;
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have an Action button");
        let action_cursor = center_of(&hit_tests, action_id);

        let mut pointer = PointerState::new();
        // Press Action inside the dialog — arms it.
        pointer.on_press(&hit_tests, action_cursor);
        assert_eq!(pointer.armed(), Some(action_id));

        // Drag outside the dialog's own subtree and release there — the
        // modal gate rejects this release.
        let outside_cursor = Point::new(-1000.0, -1000.0);
        assert!(cancel_armed_press_if_alert_dialog_blocks_release(
            core.tree(),
            &hit_tests,
            &mut pointer,
            outside_cursor,
        ));
        assert_eq!(
            pointer.armed(),
            None,
            "the stale press on Action must be cancelled, not left armed"
        );

        // A release landing back on Action, with no real press of its
        // own having happened since the drag began, must not read as
        // a completed press-release pair.
        let click = pointer.on_release(&hit_tests, action_cursor);
        assert_eq!(
            click.map(|c| c.node),
            None,
            "Action must not fire from a release that never had a matching press"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn escape_closes_the_dialog_and_refocuses_the_trigger() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);
        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));

        assert!(close_all_open_alert_dialogs(
            core.tree_mut(),
            &mut focused_node
        ));

        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));
        assert_eq!(
            focused_node,
            Some(trigger_id),
            "review (PR #672 round 3): CanvasApp::on_key_down's own Escape \
             branch had no AlertDialog awareness at all before this"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn escape_routes_to_the_alert_dialog_before_its_drawer() {
        use mikui_core::components::{overlay, AlertDialog, Button, Drawer, Mikui};

        let mut core = Mikui::new().child(
            Drawer::new(Button::new("Open drawer"), "Parent").child(AlertDialog::new("Confirm")),
        );
        let root = core.tree().get(core.tree().root()).unwrap().children[0];
        let (drawer, panel) = overlay::parts(core.tree(), root).unwrap();
        let viewport = overlay::Bounds {
            x: 0.,
            y: 0.,
            width: 640.,
            height: 480.,
        };
        assert!(overlay::activate(core.tree_mut(), drawer, viewport).is_some());
        assert!(core_overlay_may_handle_escape(core.tree()));
        let dialog = alert_dialog_trigger_node(&core);
        let mut focused = None;
        assert!(open_alert_dialog_trigger(
            core.tree_mut(),
            &mut focused,
            dialog
        ));
        assert!(!core_overlay_may_handle_escape(core.tree()));
        assert!(close_all_open_alert_dialogs(core.tree_mut(), &mut focused));
        assert_eq!(focused, Some(dialog));
        assert_eq!(overlay::modal_panel(core.tree()), Some(panel));
        assert!(core_overlay_may_handle_escape(core.tree()));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn escape_with_nothing_open_changes_nothing() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let mut focused_node: Option<NodeId> = None;
        assert!(!close_all_open_alert_dialogs(
            core.tree_mut(),
            &mut focused_node
        ));
        assert_eq!(focused_node, None);
    }

    // ---- #672 round 4 review: canvas-pane keyboard reachability/
    // activation for `AlertDialog` — Tab couldn't reach the trigger at
    // all, and once open, Tab escaped the modal into the rest of the
    // page instead of cycling Cancel/Action, and Enter/Space activated
    // nothing. ----

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_admits_an_enabled_closed_alert_dialog_trigger_and_skips_a_disabled_one() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account").disabled(false));
        let trigger_id = alert_dialog_trigger_node(&core);
        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order,
            vec![trigger_id],
            "a closed, enabled trigger must be a Tab stop now: {order:?}"
        );

        let disabled_core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account").disabled(true));
        let layouts = layouts_for(&disabled_core);
        let order = focus_order(disabled_core.tree(), &layouts);
        assert!(
            order.is_empty(),
            "a disabled trigger must never be a Tab stop: {order:?}"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_traps_to_cancel_and_action_while_the_dialog_is_open() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Button::new("Elsewhere").on_press(|| {}))
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);

        let cancel_id =
            mikui_core::components::alert_dialog::cancel_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have a Cancel button");
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have an Action button");

        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order,
            vec![cancel_id, action_id],
            "while modal, Tab order must be trapped to just the dialog's \
             own two buttons — the page's own \"Elsewhere\" button must \
             not be reachable: {order:?}"
        );

        // The real point of trapping `focus_order` to exactly these two
        // entries (rather than, say, a separate wrap-around helper):
        // `at_tab_cycle_boundary`/`next_tab_focus` already cycle
        // Cancel<->Action correctly over *this* two-entry order with no
        // further modal-specific logic of their own — `tab_escapes_
        // canvas`'s own modal bypass (see the test right below) only
        // has to skip the *escape-to-the-page* boundary check, not
        // reimplement the cycling itself.
        assert!(at_tab_cycle_boundary(&order, Some(action_id), false));
        assert_eq!(
            next_tab_focus(&order, Some(action_id), false),
            Some(cancel_id)
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_escapes_canvas_is_false_while_modal_even_at_the_cycle_boundary() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have an Action button");

        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert!(
            at_tab_cycle_boundary(&order, Some(action_id), false),
            "sanity: Action is the last (only other) entry, so the plain \
             boundary check alone would say yes"
        );
        assert!(
            !tab_escapes_canvas(core.tree(), &order, Some(action_id), false),
            "but while the dialog is open, Tab must never hand focus back \
             to the browser — it must keep cycling Cancel<->Action instead"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn tab_escapes_canvas_is_true_at_the_boundary_with_nothing_modal() {
        let a = NodeId::from_raw(1, 0);
        let b = NodeId::from_raw(2, 0);
        let order = [a, b];
        let core = mikui_core::components::Mikui::new();
        assert!(
            tab_escapes_canvas(core.tree(), &order, Some(b), false),
            "the ordinary non-modal case must keep its existing WCAG \
             2.1.2-avoiding escape-to-the-page behavior unchanged"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn activate_focused_trigger_opens_the_dialog() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::AlertDialog::new("Delete account"));
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node = Some(trigger_id);

        assert!(activate_alert_dialog_focused_node(
            core.tree_mut(),
            &mut focused_node
        ));
        assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));
        let cancel_id =
            mikui_core::components::alert_dialog::cancel_button_id(core.tree(), trigger_id);
        assert_eq!(
            focused_node, cancel_id,
            "Enter/Space on the trigger must move focus to Cancel, same \
             as a real click on it already does"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn activate_focused_action_fires_its_handler_and_closes_the_dialog() {
        let fired = Rc::new(Cell::new(false));
        let fired_in = Rc::clone(&fired);
        let mut core = mikui_core::components::Mikui::new().child(
            mikui_core::components::AlertDialog::new("Delete account")
                .on_action(move || fired_in.set(true)),
        );
        let trigger_id = alert_dialog_trigger_node(&core);
        let mut focused_node: Option<NodeId> = None;
        open_alert_dialog_trigger(core.tree_mut(), &mut focused_node, trigger_id);
        let action_id =
            mikui_core::components::alert_dialog::action_button_id(core.tree(), trigger_id)
                .expect("an open dialog must have an Action button");
        focused_node = Some(action_id);

        assert!(activate_alert_dialog_focused_node(
            core.tree_mut(),
            &mut focused_node
        ));
        assert!(fired.get(), "Enter/Space on Action must fire its handler");
        assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
            core.tree(),
            trigger_id
        ));
        assert_eq!(
            focused_node,
            Some(trigger_id),
            "closing must refocus the trigger, same as a real click does"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn activate_focused_node_not_related_to_any_alert_dialog_does_nothing() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Button::new("Elsewhere").on_press(|| {}));
        let elsewhere_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Elsewhere"))
            .expect("fixture must contain this button")
            .id;
        let mut focused_node = Some(elsewhere_id);
        assert!(!activate_alert_dialog_focused_node(
            core.tree_mut(),
            &mut focused_node
        ));
        assert_eq!(focused_node, Some(elsewhere_id));
    }

    // #582 round 4: canvas-pane keyboard reachability/activation for
    // `Collapsible`/`AccordionItem`'s shared trigger — same gap
    // `AlertDialog`'s own round-4 tests above cover: before this, the
    // trigger wasn't a Tab stop at all, and once focused, Enter/Space
    // toggled nothing.

    fn disclosure_trigger_nodes(core: &mikui_core::components::Mikui) -> Vec<NodeId> {
        core.tree()
            .nodes()
            .filter(|n| matches!(&n.kind, NodeKind::Custom { type_name, .. } if type_name == "disclosure_trigger"))
            .map(|n| n.id)
            .collect()
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn accordion_tab_sequence_includes_its_inactive_disabled_item() {
        use mikui_core::components::{Accordion, AccordionItem, Mikui};
        let mut core = Mikui::new().child(
            Accordion::new()
                .item(AccordionItem::new("First"))
                .item(AccordionItem::new("Disabled").disabled(true))
                .item(AccordionItem::new("Last")),
        );
        let triggers = disclosure_trigger_nodes(&core);
        assert_eq!(focus_order(core.tree(), &layouts_for(&core)), triggers);
        assert!(!toggle_disclosure_trigger(core.tree_mut(), triggers[1]));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn focus_order_admits_an_enabled_disclosure_trigger_and_skips_a_disabled_one() {
        let core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section").disabled(false));
        let trigger_id = disclosure_trigger_nodes(&core)[0];
        let layouts = layouts_for(&core);
        let order = focus_order(core.tree(), &layouts);
        assert_eq!(
            order,
            vec![trigger_id],
            "an enabled trigger must be a Tab stop now: {order:?}"
        );

        let disabled_core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section").disabled(true));
        let layouts = layouts_for(&disabled_core);
        let order = focus_order(disabled_core.tree(), &layouts);
        assert!(
            order.is_empty(),
            "a disabled trigger must never be a Tab stop: {order:?}"
        );
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn clicking_a_closed_trigger_opens_it_and_shows_its_content() {
        let mut core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Collapsible::new("Section")
                .child(mikui_core::components::Text::new("content")),
        );
        let trigger_id = disclosure_trigger_nodes(&core)[0];

        assert!(toggle_disclosure_trigger(core.tree_mut(), trigger_id));
        assert!(mikui_core::components::disclosure::is_disclosure_open(
            core.tree(),
            trigger_id
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn activate_focused_trigger_toggles_it() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Collapsible::new("Section"));
        let trigger_id = disclosure_trigger_nodes(&core)[0];

        assert!(toggle_disclosure_trigger(core.tree_mut(), trigger_id));
        assert!(mikui_core::components::disclosure::is_disclosure_open(
            core.tree(),
            trigger_id
        ));

        assert!(toggle_disclosure_trigger(core.tree_mut(), trigger_id));
        assert!(!mikui_core::components::disclosure::is_disclosure_open(
            core.tree(),
            trigger_id
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn toggling_the_second_accordion_item_in_single_mode_closes_the_first() {
        let mut core = mikui_core::components::Mikui::new().child(
            mikui_core::components::Accordion::new()
                .item(mikui_core::components::AccordionItem::new("One").default_open(true))
                .item(mikui_core::components::AccordionItem::new("Two")),
        );
        let triggers = disclosure_trigger_nodes(&core);
        let (trigger_one, trigger_two) = (triggers[0], triggers[1]);

        assert!(toggle_disclosure_trigger(core.tree_mut(), trigger_two));

        assert!(!mikui_core::components::disclosure::is_disclosure_open(
            core.tree(),
            trigger_one
        ));
        assert!(mikui_core::components::disclosure::is_disclosure_open(
            core.tree(),
            trigger_two
        ));
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn toggle_disclosure_trigger_on_an_unrelated_node_does_nothing() {
        let mut core = mikui_core::components::Mikui::new()
            .child(mikui_core::components::Button::new("Elsewhere").on_press(|| {}));
        let elsewhere_id = core
            .tree()
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::Button(b) if b.label == "Elsewhere"))
            .expect("fixture must contain this button")
            .id;
        assert!(!toggle_disclosure_trigger(core.tree_mut(), elsewhere_id));
    }
}
