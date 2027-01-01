//! `WgpuRenderable` trait + `WgpuRendererRegistry` — wgpu-side extension
//! point for [`mikui_runtime::NodeKind::Custom`] nodes.
//!
//! Built-in node kinds (`View` / `Text` / `Button`) render through the
//! fixed paths in [`crate::walker`]; only `Custom` dispatches through the
//! registry, keyed by `type_name`. The shape mirrors
//! `mikui_web::render::WebRendererRegistry` — backend-local trait
//! placement per ADR 0006 + Codex round-7 Q1 ratification (the wgpu
//! renderer trait stays in `mikui-graphics`, not in `mikui-runtime` or
//! `mikui-core`).
//!
//! ## Trait shape (Codex round-10 §"Concrete Shape")
//!
//! ```ignore
//! pub trait WgpuRenderable: 'static {
//!     fn type_name(&self) -> &str;
//!     fn render(
//!         &self,
//!         node: &mikui_runtime::Node,
//!         props: &serde_json::Value,
//!         ctx: &mut WgpuRenderCtx<'_>,
//!     ) -> Result<WgpuRenderOutcome, MikuiError>;
//! }
//! ```
//!
//! Returning `WgpuRenderOutcome::RecurseChildren` tells the walker to
//! continue into the node's children after the custom render returns
//! (the layout convention for transparent container-style extensions);
//! `WgpuRenderOutcome::ChildrenHandled` tells it to skip — the renderer
//! either consumed the children itself or chose not to walk them.

use std::collections::HashMap;

use mikui_core::error::MikuiError;
use mikui_runtime::{AppTree, Node, NodeId};
use mikui_text::TextSystem;

use crate::theme::WgpuTheme;
use crate::types::{Color, Insets, Scene, Size};
use crate::walker::HitTestEntry;

/// Per-render outcome returned by a [`WgpuRenderable`]. The walker uses
/// it to decide whether to recurse into the node's children after the
/// custom render returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WgpuRenderOutcome {
    /// The renderer emitted its own primitives; the walker should
    /// continue into the node's children to render them too. Use this
    /// for transparent containers (e.g. a `Card` extension that just
    /// adds a background quad) with [`WgpuRenderable::container_insets`].
    RecurseChildren,
    /// The renderer emitted everything it wanted from the node and its
    /// children. The walker skips children. Use this for atoms that
    /// have no children (Badge) or for extensions that walked
    /// their own children directly via [`WgpuRenderCtx::tree`].
    ChildrenHandled,
    /// The renderer appended a floating surface after its ordinary output.
    /// The walker can move that suffix outside an enclosing paint clip.
    Floating {
        primitives_from: usize,
        hits_from: usize,
    },
}

/// Backend-specific render trait for [`mikui_runtime::NodeKind::Custom`]
/// node types on the wgpu backend.
///
/// Built-in `View` / `Text` / `Button` rendering is hard-wired inside
/// [`crate::walker`]; only extension types go through this trait. The
/// callback receives a [`WgpuRenderCtx`] so the custom renderer can
/// push primitives + hit entries through the same buffers the built-ins
/// use (per ADR 0006 — no per-frame Vec allocations from extension
/// code).
pub trait WgpuRenderable: 'static {
    /// `type_name` the registry keys this renderer by. Must match the
    /// `type_name` field stored on the [`mikui_runtime::NodeKind::Custom`]
    /// nodes the binding produces.
    fn type_name(&self) -> &str;

    /// Opt this node into flex layout as a container and reserve space for
    /// renderer chrome. Return finite, nonnegative insets in logical pixels.
    /// The insets are added to the node's class padding on each edge. Use
    /// `Some(Insets::all(0.0))` to use class padding alone.
    ///
    /// Layout calls this before painting and may query it more than once.
    /// Keep the result stable for the same node within a frame. The default,
    /// `None`, keeps leaf sizing. Existing overlay types take precedence.
    fn container_insets(&self, _node: &Node, _props: &serde_json::Value) -> Option<Insets> {
        None
    }

    /// Render `node`'s `props` into `ctx`. The callback may consult the
    /// full `ctx.tree` for hierarchical lookups and the `ctx.registry`
    /// if it wants to recursively dispatch to other custom components.
    ///
    /// Return [`WgpuRenderOutcome::RecurseChildren`] to ask the walker
    /// to continue into the node's children afterwards. Declare their
    /// content area through [`Self::container_insets`] so they receive layout
    /// boxes. Return [`WgpuRenderOutcome::ChildrenHandled`] to skip them.
    fn render(
        &self,
        node: &Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError>;
}

/// Render context handed to a [`WgpuRenderable`]. Carries the buffers
/// the renderer mutates (`scene`, `hits`) plus the immutable read-only
/// state it consults (`tree`, `registry`, `theme`).
///
/// Layout-pass state (`cursor_y`, `content_x`, `viewport_width`) is
/// exposed so extension renderers can position primitives against the
/// walker's current flow. The round-10 §"Concrete Shape" sketch
/// specified the five core fields (`tree`, `registry`, `scene`, `theme`,
/// `hits`); the layout-state fields are documented walker extensions
/// the bridge needs for atoms that participate in vertical flow.
pub struct WgpuRenderCtx<'a> {
    pub tree: &'a AppTree,
    pub registry: &'a WgpuRendererRegistry,
    pub scene: &'a mut Scene,
    pub theme: &'a WgpuTheme,
    pub hits: &'a mut Vec<HitTestEntry>,
    /// Viewport width in logical pixels — extension renderers can use
    /// this to size full-width primitives.
    pub viewport_width: f32,
    /// This node's position, as [`crate::walker`] set it just before
    /// dispatching to the registry (#287): the node's own
    /// `mikui_layout::compute_layout`-computed rect origin when it has one,
    /// or a flow-position fallback (the containing `View`'s content edge /
    /// the previous in-flow sibling's bottom) for an overlay `Custom` node
    /// that `mikui_layout` dropped from layout entirely (see
    /// `crate::walker::WgpuLeafMeasure`'s `is_overlay` method). Pre-#287, a custom
    /// renderer could mutate this to push the *next* sibling's position;
    /// that write is now inert — every node's position comes from the
    /// precomputed layout (or the fallback above), not from whatever the
    /// previous renderer left behind. `BadgeRenderer`'s own non-overlay
    /// `cursor_y` advance (below) is kept only because standalone
    /// unit tests in this module construct a `WgpuRenderCtx` by hand and
    /// assert on it directly; going through the real walker, it has no
    /// effect.
    pub cursor_y: f32,
    /// This node's left position — see [`Self::cursor_y`]'s docs, which
    /// this field mirrors on the horizontal axis.
    pub content_x: f32,
    /// This node's own `mikui_layout::compute_layout`-computed size
    /// (#580/#598 review follow-up) — `None` under the exact same
    /// "overlay `Custom` node, no layout entry of its own" condition
    /// [`Self::cursor_y`]/[`Self::content_x`]'s own docs describe, since
    /// it comes from the very same per-node `rect` they derive their own
    /// fallback-vs-real split from. For a `Custom` leaf this `rect`'s
    /// size is exactly whatever `WgpuLeafMeasure::measure_custom` itself
    /// returned — e.g. its `"slider"` arm honoring a `w-*`/`h-*` class
    /// (`class("w-80")`) over its own prop/hardcoded-default width —
    /// since `mikui_layout`'s leaf-size arm takes that `Measured` as
    /// final with no separate override layered on top the way a
    /// container's own `explicit_width_px` read gets. A custom renderer
    /// that reads this field (rather than re-deriving its own size from
    /// `props`/a hardcoded default independently) paints and hit-tests
    /// at exactly what `measure_custom` already reserved, instead of
    /// risking the two drifting apart.
    pub resolved_size: Option<Size>,
    /// Text color inherited from the nearest ancestor `View` whose class
    /// set a `ResolvedStyle::foreground` role (`text-foreground`,
    /// `text-card-foreground`, …) — mirrors the CSS cascade `mikui-web`
    /// gets for free from the browser (issue #205). `render_text` uses
    /// this when the text node itself sets no foreground role.
    pub current_foreground: Color,
    /// The real ambient background color this node is painted on top of
    /// (#506 review round 5): the nearest ancestor `Card`'s own fill, or
    /// the nearest ancestor `View`'s `bg-*` class fill, or — with no such
    /// ancestor — the theme's own page background (the window's real
    /// root backdrop, #558). Mirrors `current_foreground`'s own cascade,
    /// but for what a disabled node's own group-opacity dimming blends
    /// toward, instead of what an unstyled `Text` node paints with: a
    /// disabled `Button` directly under the page and one inside a `Card`
    /// dim toward two different real backdrops, and a theme-level
    /// constant (this field's own pre-round-5 stand-in) gets either one
    /// wrong whenever the button isn't where that constant assumed.
    /// Every ancestor transition composites its own (possibly
    /// translucent) fill over the *inherited* value before storing it
    /// here, so a later reader never has to resolve a chain of
    /// translucent layers itself.
    ///
    /// **Not always fully opaque** (#558 vibrancy review round 6 —
    /// correcting this doc's own prior claim): the root of that cascade
    /// is `WalkOptions::root_backdrop`, which carries the real window
    /// clear color's own alpha, including the fully transparent (`0.0`)
    /// one a vibrancy window clears to. `composite_over`'s own
    /// Porter-Duff "over" math — not a hardcoded `a: 1.0` — is what
    /// keeps every stage of this cascade honest about that; see its own
    /// doc for why that's bit-identical to the old always-opaque
    /// behavior whenever the real backdrop genuinely is opaque.
    pub current_background: Color,
    /// Mirrors [`crate::walker::WalkOptions::blend_space`] (#506 review
    /// round 8) — which space a disabled node's dimming, and the
    /// ambient-backdrop cascade feeding `current_background` above, must
    /// blend in to match what this frame's real render pipeline actually
    /// does.
    pub blend_space: crate::components::BlendSpace,
    /// Whether `render_button` may push a
    /// `Primitive::PushLayer`/`PopLayer` span for a disabled node's own
    /// chrome instead of emitting pre-dimmed colors directly. `true` only
    /// when this frame's real render pipeline can act on those markers
    /// (today: only the native windowed [`crate::render::SurfaceRenderer`]).
    pub supports_disabled_layers: bool,
    /// The text system `render_text` measures wrapped line counts against
    /// (#179 review follow-up) — the same one the later render pass
    /// tessellates glyphs with, so a `Text` node's reserved rect height
    /// and the real wrap it eventually draws can never disagree. Exposed
    /// to custom renderers too, for the same reason `viewport_width` /
    /// `cursor_y` are: an extension that lays out wrapped text should be
    /// able to measure it the same way the built-in path does.
    pub text_system: &'a dyn TextSystem,
    /// Live scroll offset per `ScrollArea` node (#328), in logical pixels
    /// down from the top — host-side view state, not tree data (see
    /// [`mikui_runtime::NodeKind::ScrollArea`]'s doc comment for why). A
    /// node with no entry (the common case: nothing has scrolled it yet)
    /// is at offset `0.0`. Already clamped to `[0, max_offset]` by
    /// `walker::apply_scroll_offsets`, which both applies the matching
    /// rect translation (the step that actually moves painted content,
    /// run once upfront, before any node in this walk is visited) and
    /// populates this map — `render_scroll_area` reads the value here
    /// as-is rather than re-deriving it, since translating a rect loses
    /// the information needed to recompute the clamp from it directly.
    pub scroll_offsets: &'a HashMap<NodeId, f32>,
    /// Each `ScrollArea`'s real content length (#341 round 3), in logical
    /// pixels, as measured by `walker::apply_scroll_offsets` against the
    /// *untranslated* layout — before any `ScrollArea`'s offset (including
    /// a nested one, #341 round 2) shifted any rect. `render_scroll_area`
    /// reads this directly for its scrollbar sizing instead of re-deriving
    /// it from already-translated descendant rects, which — for a
    /// descendant nested behind more than one `ScrollArea` — would only be
    /// able to undo *this* `ScrollArea`'s own shift, not an inner one's,
    /// silently undercounting the outer `ScrollArea`'s real content.
    pub scroll_content_lens: &'a HashMap<NodeId, f32>,
    /// Each `ScrollArea`'s unified border-inset geometry (#513 review round
    /// 8), computed exactly once per walk by `walker::apply_scroll_offsets`
    /// (after every `ScrollArea`'s content shift has already been applied,
    /// so a nested one's position here is already final) — the single
    /// source `render_scroll_area`'s own content clip/divider-clearance/
    /// scrollbar/focus-ring, plus app.rs's drag/keyboard-paging/
    /// scroll-into-view, all read instead of each separately re-deriving
    /// "the rect" from `rect`, the container's corner radius, and the
    /// border width at its own call site — the bug pattern that recurred
    /// at a new call site every round from 3 through 8. See
    /// [`crate::components::ScrollAreaViewport`]'s own doc comment.
    pub scroll_viewports: &'a HashMap<NodeId, crate::components::ScrollAreaViewport>,
    /// The real pointer's currently-hovered `NodeId`, if any (#294) —
    /// threaded straight through from [`crate::walker::WalkOptions::hovered_node`],
    /// see that field's doc for the full contract. A built-in paint reads it for
    /// its own node or one inside it; see [`crate::walker::WalkCache`].
    /// Exposed to custom renderers too for the same reason `scroll_offsets`
    /// is.
    pub hovered_node: Option<NodeId>,
    /// The real pointer's currently-armed (pressed-and-awaiting-release)
    /// `NodeId`, if any (#366) — threaded straight through from
    /// [`crate::walker::WalkOptions::armed_node`], see that field's doc for
    /// the full contract. `render_button` reads this to paint the button's
    /// `active_*` style while it is being pressed.
    pub armed_node: Option<NodeId>,
    /// The button highlighted by the focused component, resolved from
    /// the focus and tree state by the walker.
    pub highlighted_node: Option<NodeId>,
    /// The `NodeId` the keyboard Tab-focus cycle currently sits on, if any
    /// (#388) — threaded straight through from
    /// [`crate::walker::WalkOptions::focused_node`], see that field's doc
    /// for the full contract. `render_button` reads this to paint
    /// `ButtonStyle::focus_ring_color` around the button, the same way
    /// `hovered_node`/`armed_node` drive their own paint decisions.
    /// `render_scroll_area` (#390) reads it the same way to ring a
    /// Tab-focused `ScrollArea`'s own box.
    pub focused_node: Option<NodeId>,
    /// Mirrors [`crate::walker::WalkOptions::slug_font_id`] (#351): the
    /// `FontId` real glyph measurement (caret/selection placement in
    /// `render_text_field`) must lay out against to match what the render
    /// pass's own Slug expansion (`crate::slug_text::expand_slug_text`)
    /// paints — `None` means the bitmap default, same as every other
    /// slug_font_id-shaped field in this crate.
    pub slug_font_id: Option<mikui_text::FontId>,
    /// Mirrors [`crate::walker::WalkOptions::caret_visible`] (#351) — see
    /// its doc comment.
    pub caret_visible: bool,
    /// Mirrors [`crate::walker::WalkOptions::focus_ring_fade_delta`]
    /// (#457) — see its doc comment.
    pub focus_ring_fade_delta: f32,
}

/// Registry of custom-component handlers keyed by `type_name`. Built-in
/// node kinds bypass this registry; only `NodeKind::Custom` nodes look
/// up their renderer here.
///
/// `custom` holds `Box<dyn WgpuRenderable>` per the round-10 sketch.
/// `fallback` is also a `Box<dyn WgpuRenderable>` — its `type_name`
/// return value is ignored when invoked as a fallback (the registry
/// dispatches the lookup-missed `type_name` to it directly).
pub struct WgpuRendererRegistry {
    /// The registered face of each weight, set for the length of a walk by
    /// [`Self::enter_text_faces`], for a built-in
    /// renderer that places a decoration under a label. Not in
    /// [`WgpuRenderCtx`], which code outside this crate can construct.
    pub(crate) text_faces: std::cell::Cell<crate::rich_text::TextFaces>,
    pub(crate) animation_seconds: Option<f32>,
    pub(crate) device_pixel_ratio: f32,
    /// The Slider thumb that a pointer holds, set by the host.
    pub(crate) held_thumb: std::cell::Cell<Option<NodeId>>,
    /// What moves from one scene to the next.
    pub(crate) transitions: std::cell::RefCell<crate::transitions::Transitions>,
    /// The Table rows under the pointer, for the walks of the host's frame.
    pub(crate) hovered_rows: std::cell::RefCell<Vec<NodeId>>,
    /// The trigger of a menu that the host holds open itself.
    pub(crate) host_expanded: std::cell::Cell<Option<NodeId>>,
    /// A test makes every plain Button ask for a transition value.
    #[cfg(test)]
    pub(crate) motion_probe: std::cell::RefCell<Option<crate::transitions_cache_tests::Probe>>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) spinner_rotation: f32,
    #[cfg(native_shell)]
    // Scene transform index and pixels per Spinner path unit, in paint order.
    pub(crate) animation_slots:
        std::cell::RefCell<Option<Vec<(usize, crate::app::animation::Motion)>>>,
    /// The tooltips the current walk painted.
    pub(crate) painted_tooltips: std::cell::RefCell<Vec<crate::walker::frames::PaintedTooltip>>,
    pub(crate) editor: std::cell::RefCell<crate::walker::EditorPaint>,
    /// Filled only between the two `debug_*_field_paint` calls.
    field_paint: std::cell::RefCell<Option<Vec<(NodeId, crate::walker::FieldPaint)>>>,
    #[cfg(native_shell)]
    pub(crate) resizable: crate::components::resizable::retained::MountedResizables,
    visible_viewport: Option<crate::types::Rect>,
    custom: HashMap<String, Box<dyn WgpuRenderable>>,
    fallback: Option<Box<dyn WgpuRenderable>>,
    pub(crate) combobox_geometry: bool,
    navigation_geometry: [bool; 2],
    pub(crate) checkbox_geometry: bool,
    pub(crate) textarea_geometry: bool,
    pub(crate) toggle_geometry: [bool; 2],
    pub(crate) slider_geometry: bool,
    pub(crate) progress_geometry: bool,
    pub(crate) chart_geometry: bool,
    pub(crate) spinner_geometry: bool,
    /// The built-in Badge renderer is the one registered.
    pub(crate) badge_replayed: bool,
    pub(crate) passive: std::cell::RefCell<crate::passive_hover::PassiveHover>,
    // The test-only #253 probe must not trust a replaceable type name.
    #[cfg(test)]
    probe_builtin_separator: bool,
}

/// Puts back the faces of the walk outside this one.
pub(crate) struct TextFacesScope<'a> {
    faces: &'a std::cell::Cell<crate::rich_text::TextFaces>,
    outer: crate::rich_text::TextFaces,
}

impl Drop for TextFacesScope<'_> {
    fn drop(&mut self) {
        self.faces.set(self.outer);
    }
}

impl WgpuRendererRegistry {
    /// Use `faces` until the returned scope ends.
    pub(crate) fn enter_text_faces(
        &self,
        faces: crate::rich_text::TextFaces,
    ) -> TextFacesScope<'_> {
        TextFacesScope {
            outer: self.text_faces.replace(faces),
            faces: &self.text_faces,
        }
    }

    /// Visible portion of a scrollable host surface in logical scene coordinates.
    /// Hosts rendering the full surface can leave this unset.
    pub fn set_visible_viewport(&mut self, viewport: Option<crate::types::Rect>) {
        self.visible_viewport = viewport;
    }

    /// Hover the box under `cursor` that takes no pointer, such as a `ghost`
    /// Badge that is no link: the hit list of the last walk does not hold it.
    /// `cursor` is `None` where nothing may be hovered, and `allowed` may
    /// refuse the box found. `true` when another one, or none, is hovered
    /// now: walk again.
    pub fn hover_passive(
        &self,
        tree: &mikui_runtime::AppTree,
        hits: &[crate::walker::HitTestEntry],
        cursor: Option<crate::types::Point>,
        allowed: impl Fn(mikui_runtime::NodeId) -> bool,
    ) -> bool {
        let mut passive = self.passive.borrow_mut();
        let next = cursor
            .and_then(|point| passive.under(tree, hits, point))
            .filter(|&id| allowed(id));
        std::mem::replace(&mut passive.hovered, next) != next
    }

    /// Set the physical pixels per logical one of the surface the next walks
    /// paint, which places underlines on its pixel rows. It is 1 until set.
    pub fn set_device_pixel_ratio(&mut self, ratio: f32) {
        if ratio.is_finite() && ratio > 0.0 {
            self.device_pixel_ratio = ratio;
        }
    }

    /// Say which Slider thumb a pointer holds, which shows its ring.
    pub fn set_held_thumb(&self, thumb: Option<NodeId>) {
        self.held_thumb.set(thumb);
    }

    /// Start a walk for the frame a host shows at `now`, on any clock of its
    /// own that does not go back. Without this every transition is at its end.
    pub fn begin_frame(&self, now: std::time::Duration) {
        self.transitions.borrow_mut().begin(now);
    }

    /// The last walk since [`Self::begin_frame`] is the one that shows.
    pub fn commit_frame(&self) {
        self.transitions.borrow_mut().commit();
    }

    /// Say which Table rows are under the pointer, as
    /// [`crate::rows_under`] found them.
    pub fn set_hovered_rows(&self, rows: Vec<NodeId>) {
        *self.hovered_rows.borrow_mut() = rows;
    }

    /// Say what a menu that the host holds is open on.
    pub fn set_host_expanded(&self, trigger: Option<NodeId>) {
        self.host_expanded.set(trigger);
    }

    /// Whether the last frame has to be followed by another.
    pub fn motion_running(&self) -> bool {
        self.transitions.borrow().running()
    }

    /// Show the next frame without moving to it, as after a change of theme.
    pub fn settle_motion(&self) {
        self.transitions.borrow_mut().clear();
    }

    /// Set the host clock for animated paint, or disable motion.
    pub fn set_animation_time(&mut self, seconds: Option<f32>) {
        self.animation_seconds = seconds.filter(|s| s.is_finite());
        #[cfg(target_arch = "wasm32")]
        // One turn a second.
        self.set_spinner_rotation(
            self.animation_seconds.unwrap_or_default().fract() * std::f32::consts::TAU,
        );
    }

    /// Browser hosts drive animation from their own frame clock. Native
    /// shells rotate the retained spinner transforms independently.
    #[cfg(target_arch = "wasm32")]
    pub fn set_spinner_rotation(&mut self, radians: f32) {
        if radians.is_finite() {
            self.spinner_rotation = radians;
        }
    }

    pub fn new() -> Self {
        Self {
            #[cfg(target_arch = "wasm32")]
            spinner_rotation: 0.0,
            text_faces: Default::default(),
            animation_seconds: None,
            device_pixel_ratio: 1.0,
            held_thumb: Default::default(),
            transitions: Default::default(),
            hovered_rows: Default::default(),
            host_expanded: Default::default(),
            #[cfg(test)]
            motion_probe: Default::default(),
            #[cfg(native_shell)]
            animation_slots: Default::default(),
            painted_tooltips: Default::default(),
            editor: Default::default(),
            field_paint: Default::default(),
            #[cfg(native_shell)]
            resizable: Default::default(),
            visible_viewport: None,
            custom: HashMap::new(),
            fallback: None,
            combobox_geometry: false,
            navigation_geometry: [false; 2],
            checkbox_geometry: false,
            textarea_geometry: false,
            toggle_geometry: [false; 2],
            slider_geometry: false,
            progress_geometry: false,
            chart_geometry: false,
            spinner_geometry: false,
            badge_replayed: false,
            passive: Default::default(),
            #[cfg(test)]
            probe_builtin_separator: false,
        }
    }

    /// Registry pre-populated with the wgpu-side built-in atoms (`Badge`,
    /// `Tooltip`). The built-in node kinds (`View` / `Text` /
    /// `Button`) render through fixed paths in [`crate::walker`]; this
    /// constructor adds the scene-primitive atoms the wgpu backend ships
    /// so downstream apps can drop them into the AppTree via
    /// `NodeKind::Custom` without registering a renderer first.
    ///
    /// Acceptance criterion #6: built-ins (Badge, View, Text,
    /// Button) register at app construction. `Tooltip` (#192) joined the
    /// same way.
    pub fn with_defaults() -> Self {
        let mut registry = Self::new();
        registry.register(builtins::BadgeRenderer);
        registry.register(crate::components::kbd::KbdRenderer("kbd"));
        registry.register(crate::components::kbd::KbdRenderer("kbd_group"));
        registry.register(builtins::TooltipRenderer);
        registry.register(builtins::ToggleRenderer);
        for kind in ["toggle_group", "toggle_button"] {
            registry.register(crate::components::toggle_group::ToggleRenderer(kind));
        }
        registry.register(builtins::MenuListRenderer);
        registry.register(builtins::CheckboxRenderer);
        registry.register(builtins::SegmentedSelectRenderer);
        registry.register(builtins::RadioGroupRenderer);
        registry.register(builtins::TabsRenderer);
        registry.register(builtins::SelectRenderer);
        #[cfg(any(native_shell, target_arch = "wasm32"))]
        registry.register(crate::components::combobox::Renderer);
        registry.register(builtins::SliderRenderer);
        registry.register(builtins::AlertRenderer);
        registry.register(crate::components::progress_bar::ProgressRenderer);
        registry.register(crate::components::chart::ChartRenderer);
        registry.register(crate::components::chart::ChartTooltipRenderer);
        registry.register(builtins::SkeletonRenderer);
        registry.register(crate::components::spinner::SpinnerRenderer);
        registry.register(builtins::BreadcrumbRenderer);
        registry.register(builtins::InputOtpRenderer);
        registry.register(builtins::CommandQueryRenderer);
        registry.register(builtins::ContextMenuTriggerRenderer);
        registry.register(builtins::HoverCardTriggerRenderer);
        registry.register(builtins::AlertDialogTriggerRenderer);
        registry.register(builtins::DisclosureTriggerRenderer);
        registry.register(builtins::SeparatorRenderer);
        registry.register(crate::components::navigation_menu::retained::MenuRenderer);
        registry.register(crate::components::navigation_menu::retained::ControlRenderer);
        registry.register(builtins::TextareaRenderer);
        registry
    }

    /// Register a custom renderable. Re-registering overwrites the
    /// previous entry for that `type_name`.
    pub fn register<T: WgpuRenderable>(&mut self, component: T) -> &mut Self {
        use crate::components::navigation_menu::retained::{
            ControlRenderer, MenuRenderer, CONTROL, MENU,
        };
        use std::any::TypeId;

        let type_name = component.type_name().to_string();
        match type_name.as_str() {
            "chart" => {
                self.chart_geometry =
                    TypeId::of::<T>() == TypeId::of::<crate::components::chart::ChartRenderer>()
            }
            "toggle_group" | "toggle_button" => {
                self.toggle_geometry[usize::from(type_name == "toggle_button")] = TypeId::of::<T>()
                    == TypeId::of::<crate::components::toggle_group::ToggleRenderer>();
            }
            "slider" => {
                self.slider_geometry = TypeId::of::<T>() == TypeId::of::<builtins::SliderRenderer>()
            }
            "badge" => {
                self.badge_replayed = TypeId::of::<T>() == TypeId::of::<builtins::BadgeRenderer>()
            }
            "progress" => {
                self.progress_geometry = TypeId::of::<T>()
                    == TypeId::of::<crate::components::progress_bar::ProgressRenderer>()
            }
            mikui_core::components::Spinner::TYPE_NAME => {
                self.spinner_geometry =
                    TypeId::of::<T>() == TypeId::of::<crate::components::spinner::SpinnerRenderer>()
            }
            "textarea" => {
                self.textarea_geometry =
                    TypeId::of::<T>() == TypeId::of::<builtins::TextareaRenderer>()
            }
            "checkbox" => {
                self.checkbox_geometry =
                    TypeId::of::<T>() == TypeId::of::<builtins::CheckboxRenderer>()
            }
            #[cfg(any(native_shell, target_arch = "wasm32"))]
            mikui_core::components::combobox::TYPE_NAME => {
                self.combobox_geometry =
                    TypeId::of::<T>() == TypeId::of::<crate::components::combobox::Renderer>()
            }
            MENU => self.navigation_geometry[0] = TypeId::of::<T>() == TypeId::of::<MenuRenderer>(),
            CONTROL => {
                self.navigation_geometry[1] = TypeId::of::<T>() == TypeId::of::<ControlRenderer>()
            }
            _ => {}
        }

        #[cfg(test)]
        if type_name == "separator" {
            self.probe_builtin_separator = std::any::TypeId::of::<T>()
                == std::any::TypeId::of::<builtins::SeparatorRenderer>();
        }
        self.custom.insert(type_name, Box::new(component));
        self
    }

    /// Install a deliberate fallback handler for `NodeKind::Custom` nodes
    /// whose `type_name` is not registered. The fallback's own
    /// `type_name` return value is ignored — the registry routes
    /// unknown lookups to it directly.
    pub fn set_fallback<T: WgpuRenderable>(&mut self, fallback: T) -> &mut Self {
        self.fallback = Some(Box::new(fallback));
        self
    }

    pub(crate) fn has_navigation_geometry(&self) -> bool {
        self.navigation_geometry == [true; 2]
    }

    /// Starts to record what the text editors are painted with.
    #[doc(hidden)]
    pub fn debug_record_field_paint(&self) {
        *self.field_paint.borrow_mut() = Some(Vec::new());
    }

    /// What was recorded, in paint order; recording stops.
    #[doc(hidden)]
    pub fn debug_take_field_paint(&self) -> Vec<(NodeId, crate::walker::FieldPaint)> {
        self.field_paint.borrow_mut().take().unwrap_or_default()
    }

    pub(crate) fn records_field_paint(&self) -> bool {
        self.field_paint.borrow().is_some()
    }

    pub(crate) fn note_field_paint(
        &self,
        node: NodeId,
        paint: impl FnOnce() -> crate::walker::FieldPaint,
    ) {
        if let Some(list) = self.field_paint.borrow_mut().as_mut() {
            list.push((node, paint()));
        }
    }

    pub fn has_renderer_for(&self, type_name: &str) -> bool {
        self.custom.contains_key(type_name)
    }

    pub fn has_fallback(&self) -> bool {
        self.fallback.is_some()
    }

    #[cfg(test)]
    pub(crate) fn probe_has_builtin_separator(&self) -> bool {
        self.probe_builtin_separator
    }

    pub(crate) fn renderer_for(&self, type_name: &str) -> Option<&dyn WgpuRenderable> {
        self.custom
            .get(type_name)
            .or(self.fallback.as_ref())
            .map(Box::as_ref)
    }

    /// Dispatch a `NodeKind::Custom` node to its registered renderer.
    /// Returns the renderer's outcome so the walker knows whether to
    /// recurse into children.
    ///
    /// If `type_name` is unregistered and no fallback is installed, the
    /// dispatch logs a `debug_assert!` and returns
    /// [`WgpuRenderOutcome::ChildrenHandled`] so the walker still
    /// terminates the subtree cleanly.
    pub(crate) fn render_custom_node(
        &self,
        type_name: &str,
        node: &Node,
        props: &serde_json::Value,
        ctx: &mut WgpuRenderCtx<'_>,
    ) -> Result<WgpuRenderOutcome, MikuiError> {
        if let Some(handler) = self.renderer_for(type_name) {
            return handler.render(node, props, ctx);
        }
        debug_assert!(
            false,
            "mikui-graphics: no renderer registered for custom node type {type_name:?}. \
             Register a WgpuRenderable via Mikui::register or install a fallback."
        );
        Ok(WgpuRenderOutcome::ChildrenHandled)
    }
}

impl Default for WgpuRendererRegistry {
    fn default() -> Self {
        Self::with_defaults()
    }
}

impl std::fmt::Debug for WgpuRendererRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WgpuRendererRegistry")
            .field("custom_count", &self.custom.len())
            .field("has_fallback", &self.fallback.is_some())
            .finish()
    }
}

/// The size a `"toggle"` node asks for.
pub(crate) fn switch_size(props: &serde_json::Value) -> mikui_core::components::SwitchSize {
    use mikui_core::components::SwitchSize;
    if props["size"] == "sm" {
        SwitchSize::Sm
    } else {
        SwitchSize::Default
    }
}

/// Built-in custom renderers shipped with [`WgpuRendererRegistry::with_defaults`].
///
/// `BadgeRenderer` and `TooltipRenderer` give the wgpu
/// backend access to the scene-primitive atoms it ships
/// ([`crate::components::badge`] / [`crate::components::tooltip`]) through the AppTree `NodeKind::Custom`
/// path. Props are JSON value bags; missing fields fall back to
/// documented defaults so an author can drop a
/// `tree.push_custom(parent, "badge", json!({...}), "")` in without a
/// schema lookup.
pub mod builtins {
    use mikui_core::error::MikuiError;
    use mikui_runtime::Node;

    use super::{WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable};
    use crate::components::{
        TooltipPlacement, DISABLED_ALPHA_FACTOR, FOCUS_RING_HALO_ALPHA, SEGMENTED_SELECT_HEIGHT_PX,
        SEGMENTED_SELECT_SEGMENT_WIDTH_PX, SLIDER_WIDTH_PX, TEXTAREA_WIDTH_PX, TOOLTIP_GAP_PX,
    };
    use crate::theme::{
        BadgeSize, BadgeVariant, ButtonSize, CheckboxStyle, InputStyle, RadioGroupStyle,
        SegmentedStyle, SliderStyle,
    };
    use crate::types::{CornerRadii, Insets, PanelLayout, Point, Quad, Rect, Size, Stroke};
    use crate::walker::HitTestEntry;
    use crate::widgets::emit_focus_ring;
    use mikui_runtime::ButtonVariant;

    /// Built-in `Badge` renderer. Props:
    ///
    /// - `label` (string, required) — chip label text
    /// - `variant` (string, default `"default"`) — one of
    ///   `default / destructive / outline / secondary / ghost / link`
    /// - `size` (string, default `"default"`) — `default / sm`
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — defaults to the badge's own
    ///   natural content box (#654): real-glyph-measured label width (via
    ///   `crate::components::measure_label_width`, against the same
    ///   `size`-resolved `crate::theme::WgpuTheme::badge_label_metrics`
    ///   label style/padding `walker::measure_custom`'s `"badge"` arm
    ///   reserves) plus horizontal padding for width, label line-height
    ///   plus vertical padding for height — not a flat `(80, 22)` every
    ///   badge used to get regardless of its label's actual length, which
    ///   both under-sized a short label's pill (wasted/inconsistent
    ///   spacing next to shadcn's own tightly-fit chips) and over-ran a
    ///   long one into the renderer's ellipsis-truncation fallback
    ///   (`examples/shadcn-parity`'s `badges()` fixture used to document
    ///   this as an accepted limitation).
    /// - `overlay` (bool, default `false`, #192) — when `true`, the
    ///   badge's own rect is excluded from the walker's vertical flow:
    ///   `cursor_y` is left exactly as it was before this node, instead
    ///   of advancing past `y + height`. Pass explicit `x`/`y` pinning
    ///   the badge to the anchor's corner — the default `(content_x,
    ///   cursor_y)` origin sits *below* the previous sibling, not on top
    ///   of it, so an overlay badge with no explicit `x`/`y` would float
    ///   in empty space rather than pin to anything. Note the walker
    ///   still inserts its usual fixed gap *before* this node (same as
    ///   before any non-first sibling, independent of `overlay`) — that
    ///   gap is a pre-existing, orthogonal walker behavior #192 does not
    ///   change. When `false` (the default, unchanged pre-#192
    ///   behavior), the badge participates in normal vertical flow and
    ///   advances `cursor_y` past itself, same as any other declarative
    ///   row.
    pub struct BadgeRenderer;

    impl WgpuRenderable for BadgeRenderer {
        fn type_name(&self) -> &str {
            "badge"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let label = props
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("badge");
            let variant = badge_variant(props.get("variant").and_then(|v| v.as_str()));
            if props["nova"] == true {
                use crate::components::badge_nova as badge;
                let recipe = mikui_style::badge::badge();
                let size = ctx.resolved_size.unwrap_or_else(|| {
                    let details = badge::details(props);
                    let width = crate::components::measure_label_width(
                        ctx.text_system,
                        // The face the label is painted in.
                        ctx.registry
                            .text_faces
                            .get()
                            .for_weight(crate::types::FontWeight::Medium)
                            .unwrap_or(mikui_text::FontId::BITMAP),
                        recipe.font_size as f32,
                        recipe.line_height as f32,
                        label,
                    );
                    // As the walk measures it: never narrower than the label.
                    Size::new(
                        mikui_text::layout_width_px(width) + badge::chrome_width(&details),
                        recipe.height as f32,
                    )
                });
                let rect = Rect::new(Point::new(ctx.content_x, ctx.cursor_y), size);
                badge::paint(ctx, node, props, rect, label);
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            }
            let size = badge_size(props.get("size").and_then(|v| v.as_str()));
            // #654: the natural content box — real-glyph-measured label
            // width/padding, against the same `size`-resolved metrics
            // `walker::measure_custom`'s `"badge"` arm reserves — not a
            // flat `(80, 22)` regardless of what `label` actually is. An
            // explicit `width`/`height` prop still overrides, same
            // precedence every other builtin here follows.
            //
            // Review finding: adding then subtracting `padding` across two
            // separate call sites (this one and `measure_custom`'s own
            // `"badge"` arm) loses a hair of float precision either way —
            // "Beta" measured 26.390001px but the box this formula once
            // produced rounded down to 26.39px, a box 0.000001px narrower
            // than the label it holds, which was enough for
            // `slug_text::expand_slug_text`'s own exact `>` comparison
            // (`walker.rs`'s doc above this arm) to call it overflow and
            // fall all the way back to an un-expanded "…" bitmap primitive.
            // `.ceil()` on the box (never on `label_width` itself, which
            // both call sites must keep feeding the identical real
            // measurement into) guarantees the box is never narrower than
            // what was actually measured, in either direction this same
            // sum/difference could round.
            let (_corner_radius, padding, label_style) = ctx.theme.badge_label_metrics(size);
            let label_width = crate::components::measure_label_width(
                ctx.text_system,
                ctx.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
                label_style.font_size_px,
                label_style.line_height_px,
                label,
            );
            let width = props
                .get("width")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or((padding.left + label_width + padding.right).ceil());
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or((label_style.line_height_px + padding.top + padding.bottom).ceil());
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let overlay = props
                .get("overlay")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));
            let from = ctx.scene.primitives.len();
            crate::components::badge(ctx.scene, rect, label, variant, size, ctx.theme);
            crate::theme::resolve_border_tokens(
                ctx.scene,
                from,
                ctx.theme,
                ctx.current_background,
                ctx.blend_space,
            );
            if !overlay {
                // Advance the walker cursor underneath the badge so
                // adjacent declarative children stack normally below it.
                ctx.cursor_y = (y + height).max(ctx.cursor_y);
            }
            // `overlay == true`: the badge sits on top of an
            // already-laid-out anchor and must not disturb its layout
            // (#192 acceptance criterion #2) — `cursor_y` is left as-is.
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Alert` renderer (#582). Props:
    ///
    /// - `title` (string, required)
    /// - `description` (string, default `""`)
    /// - `variant` (string, default `"default"`) — `default / destructive`
    /// - `x`, `y` (number, optional) — defaults to the walker's current
    ///   `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — defaults to `(320, 60)`
    pub struct AlertRenderer;

    impl WgpuRenderable for AlertRenderer {
        fn type_name(&self) -> &str {
            "alert"
        }

        fn container_insets(&self, node: &Node, _: &serde_json::Value) -> Option<Insets> {
            let recipe = mikui_style::alert::alert("default", false, None);
            let x = (recipe.padding_x + recipe.border) as f32;
            let y = (recipe.padding_y + recipe.border) as f32;
            (!node.children.is_empty()).then_some(Insets {
                left: x,
                right: x,
                top: y,
                bottom: y,
            })
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            if !node.children.is_empty() {
                crate::components::paint_alert_container(ctx, props);
                return Ok(WgpuRenderOutcome::RecurseChildren);
            }
            let title = props.get("title").and_then(|v| v.as_str()).unwrap_or("");
            let description = props
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let variant = alert_variant(props.get("variant").and_then(|v| v.as_str()));
            let width = props
                .get("width")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(320.0);
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(60.0);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));
            let from = ctx.scene.primitives.len();
            crate::components::alert(ctx.scene, rect, title, description, variant, ctx.theme);
            crate::theme::resolve_border_tokens(
                ctx.scene,
                from,
                ctx.theme,
                ctx.current_background,
                ctx.blend_space,
            );
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `InputOtp` renderer (#582). Props:
    ///
    /// - `value` (string) — the digits typed so far
    /// - `length` (number) — slot count, defaults to 6
    /// - `x`, `y` (number, optional) — defaults to the walker's current
    ///   `(content_x, cursor_y)`
    /// - `slot_size` (number, optional) — defaults to 40
    pub struct InputOtpRenderer;

    impl WgpuRenderable for InputOtpRenderer {
        fn type_name(&self) -> &str {
            "input_otp"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
            let length = props.get("length").and_then(|v| v.as_u64()).unwrap_or(6) as usize;
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let slot_size = props
                .get("slot_size")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(40.0);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let focused = ctx.focused_node == Some(node.id);
            let from = ctx.scene.primitives.len();
            let width = crate::components::input_otp_in(
                ctx.scene,
                Point::new(x, y),
                slot_size,
                value,
                length,
                focused,
                ctx.theme,
                ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl,
            );
            crate::theme::resolve_border_tokens(
                ctx.scene,
                from,
                ctx.theme,
                ctx.current_background,
                ctx.blend_space,
            );
            // #582: a click must be able to focus this control, the same
            // as a `TextField`'s own hit entry below lets a click land
            // on it — `action: None` since, like `"toggle"`/`"slider"`,
            // there's nothing to *fire* on a plain click, only a focus
            // to claim (`WgpuApp::sync_focused_node_on_click` is what
            // actually claims it, once that filter also admits this
            // type — see its own doc).
            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect: Rect::new(Point::new(x, y), Size::new(width, slot_size)),
                action: None,
                disabled,
                corner_radii: CornerRadii::all(6.0),
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + slot_size).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Command`'s query-box renderer (#582, `type_name =
    /// "command_query"`). Paints with the *exact* chrome/font a real
    /// `TextField` does — `resolve_text_field_style`/
    /// `text_field_editable` are the same calls `render_text_field`'s
    /// own built-in path makes, just fed this node's own `props` instead
    /// of a `TextFieldProps` — so a `Command`'s query box is
    /// indistinguishable from a real text field even though it's a
    /// `Custom` leaf underneath. Props:
    ///
    /// - `query` (string) — the text typed so far
    /// - `placeholder` (string, optional)
    /// - `disabled` (bool, optional)
    /// - `caret`/`anchor` — caret/selection byte offsets into `query`;
    ///   see [`mikui_core::components::command::apply_query_key`]'s own
    ///   doc for why only the native `mikui-graphics`/`mikui-console` paths
    ///   read these (a real `<input>`'s own caret is authoritative on
    ///   `mikui-web`).
    pub struct CommandQueryRenderer;

    impl WgpuRenderable for CommandQueryRenderer {
        fn type_name(&self) -> &str {
            "command_query"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let query = props.get("query").and_then(|v| v.as_str()).unwrap_or("");
            let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let anchor = props
                .get("anchor")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let width = ctx.resolved_size.map(|s| s.width).unwrap_or(240.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .unwrap_or(ctx.theme.tokens.spacing.input_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let focused = !disabled && ctx.focused_node == Some(node.id);
            let (style, base_style) = crate::walker::resolve_text_field_style(
                ctx.theme,
                crate::walker::TextFieldStyleInput {
                    resolved: &node.resolved,
                    invalid: false,
                    disabled,
                    focused,
                    viewport_width: ctx.viewport_width,
                    blend_space: ctx.blend_space,
                    backdrop: ctx.current_background,
                    inherited: None,
                },
            );
            let state = crate::text_edit::TextEditState::from_parts(query, caret, anchor);
            let show_caret = focused && (mikui_runtime::reduced_motion() || ctx.caret_visible);
            let use_layer =
                disabled && ctx.supports_disabled_layers && ctx.current_background.a < 1.0;
            if use_layer {
                ctx.scene
                    .push_layer_with_opacity(rect, crate::components::DISABLED_CSS_ALPHA_FACTOR);
            }
            let text_rect = crate::components::text_field_editable(
                ctx.scene,
                rect,
                &state,
                if use_layer { base_style } else { style },
                ctx.text_system,
                ctx.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
                show_caret,
            );
            if query.is_empty() {
                let placeholder = props
                    .get("placeholder")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !placeholder.is_empty() {
                    let (muted, base_muted) =
                        crate::walker::resolve_text_field_placeholder_color(ctx.theme, disabled);
                    crate::components::label(
                        ctx.scene,
                        text_rect,
                        placeholder,
                        crate::types::TextStyle {
                            align: crate::types::TextAlign::Start,
                            color: if use_layer { base_muted } else { muted },
                            ..style.text_style
                        },
                    );
                }
            }
            if use_layer {
                ctx.scene.pop_layer();
            }

            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(style.corner_radius),
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `ContextMenu`'s trigger renderer (#582, `type_name =
    /// "context_menu_trigger"`). Painted exactly like a `Ghost`-variant
    /// `Button` (same `resolve_button_colors` call `render_button` makes,
    /// just fed this node's own `highlighted`/`disabled` props instead of
    /// a `ButtonProps`) — it needs to look clickable the same way a real
    /// `Button` does, even though it's a `Custom` leaf underneath (see
    /// [`mikui_core::components::ContextMenu`]'s own doc for why: a
    /// plain `View`/`Text` can't register a hit entry, so hit-testing an
    /// arbitrary-content trigger isn't an option here). `action: None`
    /// on its own `HitTestEntry` — same convention `CommandQueryRenderer`
    /// uses above: a click/right-click resolves to this `node.id` and the
    /// *caller* (`WgpuApp`'s own press/release handling) decides whether
    /// that means focus, open, or close, never a fired action by itself.
    /// Props:
    ///
    /// - `label` (string)
    /// - `open` (bool)
    /// - `highlighted` (number) — only meaningful while `open`
    /// - `disabled` (bool, optional)
    pub struct ContextMenuTriggerRenderer;

    impl WgpuRenderable for ContextMenuTriggerRenderer {
        fn type_name(&self) -> &str {
            "context_menu_trigger"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let width = ctx.resolved_size.map(|s| s.width).unwrap_or(64.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .unwrap_or(ctx.theme.tokens.spacing.button_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let (style, fill, stroke_color, label_color, ..) = crate::walker::resolve_button_colors(
                ctx.theme,
                crate::walker::map_button_variant(ButtonVariant::Ghost),
                ButtonSize::Default,
                crate::walker::ButtonColorInput {
                    resolved: &node.resolved,
                    disabled,
                    hovered: !disabled && ctx.hovered_node == Some(node.id),
                    armed: !disabled && ctx.armed_node == Some(node.id),
                    highlighted: false,
                    backdrop: ctx.current_background,
                    blend_space: ctx.blend_space,
                },
            );
            let corner_radii = CornerRadii::all(style.corner_radius);
            ctx.scene.quad(Quad {
                rect,
                fill,
                corner_radii,
                stroke: Some(Stroke {
                    color: stroke_color,
                    width: style.stroke_width.max(1.0),
                }),
            });
            // Review (#672 round 4): same focus-ring fix as `AlertDialogTriggerRenderer`'s own, see its doc.
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.corner_radius,
                    crate::components::halo_color(
                        style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }
            let label_style = crate::types::TextStyle {
                color: label_color,
                align: crate::types::TextAlign::Center,
                ..style.label_style
            };
            let label_height = label_style.line_height_px;
            crate::components::label(
                ctx.scene,
                Rect::new(
                    Point::new(rect.origin.x, rect.origin.y + (height - label_height) * 0.5),
                    Size::new(width, label_height),
                ),
                label,
                label_style,
            );

            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect,
                action: None,
                disabled,
                corner_radii,
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `HoverCard`'s trigger renderer (#582, `type_name =
    /// "hover_card_trigger"`). The walker projects the preview after
    /// scrolling and clipping have resolved the actual trigger hit.
    /// Props:
    ///
    /// - `label` (string)
    /// - `open` (bool)
    /// - `disabled` (bool, optional)
    pub struct HoverCardTriggerRenderer;

    impl WgpuRenderable for HoverCardTriggerRenderer {
        fn type_name(&self) -> &str {
            "hover_card_trigger"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let width = ctx.resolved_size.map(|s| s.width).unwrap_or(64.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .unwrap_or(ctx.theme.tokens.spacing.button_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let (style, fill, stroke_color, label_color, ..) = crate::walker::resolve_button_colors(
                ctx.theme,
                crate::walker::map_button_variant(ButtonVariant::Ghost),
                ButtonSize::Default,
                crate::walker::ButtonColorInput {
                    resolved: &node.resolved,
                    disabled,
                    hovered: !disabled && ctx.hovered_node == Some(node.id),
                    armed: !disabled && ctx.armed_node == Some(node.id),
                    highlighted: false,
                    backdrop: ctx.current_background,
                    blend_space: ctx.blend_space,
                },
            );
            let corner_radii = CornerRadii::all(style.corner_radius);
            ctx.scene.quad(Quad {
                rect,
                fill,
                corner_radii,
                stroke: Some(Stroke {
                    color: stroke_color,
                    width: style.stroke_width.max(1.0),
                }),
            });
            // Review (#672 round 4): same focus-ring fix as `AlertDialogTriggerRenderer`'s own, see its doc.
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.corner_radius,
                    crate::components::halo_color(
                        style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }
            let label_style = crate::types::TextStyle {
                color: label_color,
                align: crate::types::TextAlign::Center,
                ..style.label_style
            };
            let label_height = label_style.line_height_px;
            crate::components::label(
                ctx.scene,
                Rect::new(
                    Point::new(rect.origin.x, rect.origin.y + (height - label_height) * 0.5),
                    Size::new(width, label_height),
                ),
                label,
                label_style,
            );

            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect,
                action: None,
                disabled,
                corner_radii,
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `AlertDialog`'s trigger renderer (#672 round 2, `type_name
    /// = "alert_dialog_trigger"`). Painted exactly like a `Ghost`-variant
    /// `Button`, same reasoning (and the same pre-existing `ctx.
    /// hovered_node == Some(node.id)` check) as [`ContextMenuTriggerRenderer`]/
    /// [`HoverCardTriggerRenderer`] above — see either's own doc for why
    /// a label-only `Custom` leaf, not arbitrary wrapped content.
    /// `WgpuApp`'s own left-click/Enter handling (not this renderer) is
    /// what actually opens the dialog, from this `HitTestEntry`'s `node.
    /// id` — unlike a `ContextMenu`, a left click (not just Enter while
    /// focused) opens it, matching `AlertDialogTrigger`'s own ordinary-
    /// button activation in Radix. Props:
    ///
    /// - `label` (string)
    /// - `open` (bool)
    /// - `disabled` (bool, optional)
    pub struct AlertDialogTriggerRenderer;

    impl WgpuRenderable for AlertDialogTriggerRenderer {
        fn type_name(&self) -> &str {
            "alert_dialog_trigger"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
            let variant =
                serde_json::from_value(props["variant"].clone()).unwrap_or(ButtonVariant::Ghost);
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let width = ctx.resolved_size.map(|s| s.width).unwrap_or(64.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .unwrap_or(ctx.theme.tokens.spacing.button_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let (mut style, fill, mut stroke_color, label_color, ..) = crate::walker::button_colors(
                ctx.theme,
                crate::walker::map_button_variant(variant),
                ButtonSize::Default,
                crate::walker::ButtonColorInput {
                    resolved: &node.resolved,
                    disabled,
                    hovered: !disabled && ctx.hovered_node == Some(node.id),
                    armed: !disabled && ctx.armed_node == Some(node.id),
                    highlighted: false,
                    backdrop: ctx.current_background,
                    blend_space: ctx.blend_space,
                },
                false,
                props["panel_size"]
                    .is_string()
                    .then_some((false, ctx.current_foreground)),
                crate::walker::button_open(ctx.tree, None, node.id),
                false,
            );
            // With no idle border, or with the focus one, the fill stops
            // inside it.
            let focused = !disabled && ctx.focused_node == Some(node.id);
            let clipped = props["panel_size"].is_string() && (stroke_color.a <= 0.0 || focused);
            if props["panel_size"].is_string() {
                style.corner_radius = ctx.theme.tokens.spacing.radius_relaxed;
                if focused {
                    stroke_color = style.focus_ring_color;
                }
            }
            let corner_radii = CornerRadii::all(style.corner_radius);
            let stroke = Stroke {
                color: stroke_color,
                width: style.stroke_width.max(1.0),
            };
            if clipped {
                crate::components::clipped_button_box(ctx.scene, rect, corner_radii, fill, stroke);
            } else {
                ctx.scene.quad(Quad {
                    rect,
                    fill,
                    corner_radii,
                    stroke: Some(stroke),
                });
            }
            // Review (#672 round 4): this `Custom` node can now hold
            // real keyboard focus (admitted into canvas's own
            // `focus_order`; already true on native via
            // `custom_is_focus_targetable`), but nothing ever painted a
            // ring for it — same halo `render_button`'s own `ctx.
            // focused_node` check already paints for a plain `Button`.
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.corner_radius,
                    crate::components::halo_color(
                        if props["panel_size"].is_string() {
                            crate::walker::sized_focus_ring(
                                ctx.theme,
                                variant.as_str(),
                                false,
                                false,
                            )
                        } else {
                            style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA)
                        },
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }
            let label_style = crate::types::TextStyle {
                color: label_color,
                align: crate::types::TextAlign::Center,
                ..style.label_style
            };
            let label_height = label_style.line_height_px;
            crate::components::label(
                ctx.scene,
                Rect::new(
                    Point::new(rect.origin.x, rect.origin.y + (height - label_height) * 0.5),
                    Size::new(width, label_height),
                ),
                label,
                label_style,
            );

            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect,
                action: None,
                disabled,
                corner_radii,
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Collapsible`/`AccordionItem` trigger renderer (#582 round
    /// 4, `type_name = "disclosure_trigger"`). Painted exactly like a
    /// `Ghost`-variant `Button`, same shape as [`AlertDialogTriggerRenderer`]
    /// above — the one difference is the `>`/`v` glyph, derived from the
    /// *live* `open` prop at paint time through
    /// `mikui_core::components::disclosure::disclosure_label` (never baked
    /// into the stored
    /// `label` itself, so a toggle that only rewrites `open` — no
    /// re-lowering — still repaints the correct glyph next frame).
    /// `WgpuApp`'s own left-click/Enter/Space handling (not this renderer)
    /// is what actually calls `mikui_core::components::disclosure::
    /// toggle_disclosure`. Props:
    ///
    /// - `label` (string)
    /// - `open` (bool)
    /// - `disabled` (bool, optional)
    pub struct DisclosureTriggerRenderer;

    impl WgpuRenderable for DisclosureTriggerRenderer {
        fn type_name(&self) -> &str {
            "disclosure_trigger"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let label = mikui_core::components::disclosure::active_label(props);
            let open = props.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
            if props["accordion"] == true {
                crate::components::accordion::trigger(ctx, node, props, label);
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            }
            let preview = props["preview"].is_object();
            let label = if preview {
                label.to_owned()
            } else {
                mikui_core::components::disclosure::disclosure_label(label, open)
            };
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let width = ctx.resolved_size.map(|s| s.width).unwrap_or(64.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .unwrap_or(ctx.theme.tokens.spacing.button_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let (style, fill, stroke_color, label_color, ..) = crate::walker::resolve_button_colors(
                ctx.theme,
                crate::walker::map_button_variant(ButtonVariant::Ghost),
                ButtonSize::Default,
                crate::walker::ButtonColorInput {
                    resolved: &node.resolved,
                    disabled,
                    hovered: !disabled && ctx.hovered_node == Some(node.id),
                    armed: !disabled && ctx.armed_node == Some(node.id),
                    highlighted: false,
                    backdrop: ctx.current_background,
                    blend_space: ctx.blend_space,
                },
            );
            let [mut fill, mut stroke_color, mut label_color] = [fill, stroke_color, label_color];
            if !disabled {
                crate::walker::shared_colors(
                    ctx,
                    node.id,
                    [&mut fill, &mut stroke_color, &mut label_color],
                    false,
                );
            }
            let corner_radii = CornerRadii::all(style.corner_radius);
            if !preview {
                ctx.scene.quad(Quad {
                    rect,
                    fill,
                    corner_radii,
                    stroke: Some(Stroke {
                        color: stroke_color,
                        width: style.stroke_width.max(1.0),
                    }),
                });
            }
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.corner_radius,
                    crate::components::halo_color(
                        style.focus_ring_color.multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }
            let label_style = if preview {
                crate::types::TextStyle {
                    color: ctx.theme.tokens.muted_foreground,
                    font_size_px: 14.0,
                    line_height_px: 20.0,
                    align: crate::types::TextAlign::Start,
                    ..ctx.theme.body_style()
                }
            } else {
                crate::types::TextStyle {
                    color: label_color,
                    align: crate::types::TextAlign::Center,
                    ..style.label_style
                }
            };
            let label_height = label_style.line_height_px;
            let underline =
                crate::components::underline::hovered(ctx.tree, ctx.hovered_node, node.id)
                    .filter(|_| !disabled);
            crate::components::underline::label(
                ctx,
                crate::types::Text {
                    rect: Rect::new(
                        Point::new(rect.origin.x, rect.origin.y + (height - label_height) * 0.5),
                        Size::new(
                            if preview {
                                (width - 20.0).max(0.0)
                            } else {
                                width
                            },
                            label_height,
                        ),
                    ),
                    content: label.clone(),
                    style: label_style,
                },
                underline,
            );

            if preview && width >= 20.0 {
                crate::components::accordion::paint_chevron(
                    ctx.scene,
                    Point::new(rect.origin.x + width - 8.0, rect.origin.y + height * 0.5),
                    open,
                    label_style.color,
                );
            }
            ctx.hits.push(HitTestEntry {
                node: node.id,
                rect,
                action: None,
                disabled,
                corner_radii,
                clip_rect: None,
                value_rect: None,
                transform: None,
                rounded_clip: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Skeleton` renderer (#582): the generated surface at the size
    /// layout gave the node, pulsing with the host's clock. Props:
    ///
    /// - `x`, `y` (number, optional) — defaults to the walker's current
    ///   `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — used when the node has no
    ///   layout size, defaults `(100, 16)`
    pub struct SkeletonRenderer;

    impl WgpuRenderable for SkeletonRenderer {
        fn type_name(&self) -> &str {
            "skeleton"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let prop = |name: &str| props.get(name).and_then(|v| v.as_f64()).map(|v| v as f32);
            let size = ctx.resolved_size.unwrap_or_else(|| {
                Size::new(
                    prop("width").unwrap_or(100.0),
                    prop("height").unwrap_or(16.0),
                )
            });
            let x = prop("x").unwrap_or(ctx.content_x);
            let y = prop("y").unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), size);
            let style = node.resolved.at_viewport(ctx.viewport_width);
            let radius = if style.rounded_full {
                Some(size.width.min(size.height) / 2.0)
            } else {
                style.rounded_lg.then(|| ctx.theme.card().corner_radius)
            };
            crate::components::skeleton::paint(ctx, rect, radius);
            ctx.cursor_y = (y + size.height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Breadcrumb` renderer (#582). Props:
    ///
    /// - `items` (array of string, required)
    /// - `current_index` (number, default: last item)
    /// - `x`, `y` (number, optional) — defaults to the walker's current
    ///   `(content_x, cursor_y)`
    /// - `height` (number, optional) — defaults to `20`
    pub struct BreadcrumbRenderer;

    impl WgpuRenderable for BreadcrumbRenderer {
        fn type_name(&self) -> &str {
            "breadcrumb"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let items: Vec<String> = props
                .get("items")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let current_index = props
                .get("current_index")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize)
                .unwrap_or_else(|| items.len().saturating_sub(1));
            let item_actions: Vec<Option<mikui_runtime::ActionId>> = props
                .get("item_actions")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(20.0);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let body_style = ctx.theme.body_style();
            let font_size = body_style.font_size_px;
            let line_height = body_style.line_height_px;
            let text_system = ctx.text_system;
            let font = ctx.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP);
            let (_, item_rects) = crate::components::breadcrumb(
                ctx.scene,
                Point::new(x, y),
                height,
                &items,
                current_index,
                ctx.theme,
                |s| {
                    crate::components::measure_label_width(
                        text_system,
                        font,
                        font_size,
                        line_height,
                        s,
                    )
                },
            );
            for (index, rect) in item_rects.into_iter().enumerate() {
                let Some(action) = item_actions.get(index).copied().flatten() else {
                    continue;
                };
                ctx.hits.push(HitTestEntry {
                    node: node.id,
                    rect,
                    action: Some(action),
                    disabled: false,
                    corner_radii: CornerRadii::all(0.0),
                    clip_rect: None,
                    value_rect: None,
                    transform: None,
                    rounded_clip: None,
                });
            }
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Separator` renderer (#581). Non-interactive — same
    /// leaf shape as [`BadgeRenderer`], no `HitTestEntry`. Props:
    ///
    /// - `orientation` (string, default `"horizontal"`) — `horizontal /
    ///   vertical`
    /// - `decorative` (bool, default `true`) — unused for painting (both
    ///   look identical); carried through only so a caller inspecting the
    ///   node's own props can read it back. The real `decorative`-vs-not
    ///   distinction is an accessibility concern (`role="none"` vs
    ///   `role="separator"`), which `mikui-graphics` has no ARIA surface to
    ///   express at all yet — same documented gap `mikui_runtime::
    ///   semantics` already carries for every other #580/#581 `Custom`
    ///   component (`"toggle"`/`"segmented_select"` get no `AccessRole`
    ///   either).
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — the node's own size. The
    ///   layout gives the box: without a size of its own, a horizontal line is
    ///   as wide as its parent and a vertical one as high as its row or
    ///   definite column. Only a call without a resolved size falls back to a
    ///   100px line.
    pub struct SeparatorRenderer;

    impl WgpuRenderable for SeparatorRenderer {
        fn type_name(&self) -> &str {
            "separator"
        }

        fn render(
            &self,
            _node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let vertical = props
                .get("orientation")
                .and_then(|v| v.as_str())
                .map(|s| s == "vertical")
                .unwrap_or(false);
            let (default_width, default_height) =
                if vertical { (1.0, 100.0) } else { (100.0, 1.0) };
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_width);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            ctx.scene.quad(crate::types::Quad {
                rect,
                // #1240: the translucent `--border`, solved for this target.
                fill: crate::theme::stroke_for_blend_space(
                    ctx.theme.tokens.border,
                    crate::types::Color::TRANSPARENT,
                    ctx.current_background,
                    ctx.blend_space,
                ),
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Tooltip` renderer (#192). Props:
    ///
    /// - `visible` (bool, default `false`) — the caller computes this
    ///   per-frame from [`crate::tooltip::TooltipState::is_visible`]
    ///   (hover OR keyboard/gamepad focus of the anchor); when `false`
    ///   nothing is emitted.
    /// - `content` (string, required) — tooltip text
    /// - `anchor_x`, `anchor_y`, `anchor_width`, `anchor_height` (number,
    ///   required) — the hovered/focused control's rect
    /// - `content_width`, `content_height` (number, optional) — the
    ///   bubble's size; defaults to `(80, 22)` (same default as `Badge`)
    /// - `placement` (string, default `"top"`) — `top / bottom / left / right`
    /// - `gap` (number, optional) — defaults to [`TOOLTIP_GAP_PX`]
    ///
    /// Emits nothing when `visible` is `false`, and never advances
    /// `ctx.cursor_y` — a tooltip floats over the layout, it never
    /// participates in it. Paint order in the `AppTree` path is tree
    /// order (the walker visits children in document order and the
    /// `Scene`'s primitive order is paint order), so this node must be
    /// placed as the **last** child under its anchor's common ancestor
    /// for the bubble to draw on top of everything else, matching
    /// [`crate::components::tooltip`]'s "call last in the frame"
    /// contract for direct scene callers.
    pub struct TooltipRenderer;

    impl WgpuRenderable for TooltipRenderer {
        fn type_name(&self) -> &str {
            "tooltip"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let visible = props
                .get("visible")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if !visible {
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            }

            let content = props.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let num = |key: &str, default: f32| -> f32 {
                props
                    .get(key)
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32)
                    .unwrap_or(default)
            };
            let anchor = Rect::new(
                Point::new(
                    num("anchor_x", ctx.content_x),
                    num("anchor_y", ctx.cursor_y),
                ),
                Size::new(num("anchor_width", 0.0), num("anchor_height", 0.0)),
            );
            let content_size = Size::new(num("content_width", 80.0), num("content_height", 22.0));
            let placement = tooltip_placement(props.get("placement").and_then(|v| v.as_str()));
            let gap = num("gap", TOOLTIP_GAP_PX);

            let rect = crate::components::tooltip_rect(
                anchor,
                content_size,
                placement,
                gap,
                ctx.scene.viewport,
            );
            let shown = shown_part(ctx.scene, rect);
            if shown.size.width > 0. && shown.size.height > 0. {
                ctx.registry.painted_tooltips.borrow_mut().push((
                    node.id,
                    shown,
                    ctx.scene.primitives.len(),
                ));
            }
            let from = ctx.scene.primitives.len();
            crate::components::tooltip(ctx.scene, rect, content, ctx.theme);
            crate::theme::resolve_border_tokens(
                ctx.scene,
                from,
                ctx.theme,
                ctx.current_background,
                ctx.blend_space,
            );
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// The part of `rect` the renderer shows if painted next: under the
    /// transforms open in `scene`, inside each open clip as it stood when
    /// pushed. A rotation gives the bounding box.
    fn shown_part(scene: &crate::types::Scene, rect: Rect) -> Rect {
        use crate::types::{ActiveTransform, Primitive};

        let viewport = Rect::new(Point::new(0., 0.), scene.viewport);
        let mut transforms = vec![ActiveTransform::IDENTITY];
        let mut clips = vec![viewport];
        for primitive in &scene.primitives {
            let active = transforms
                .last()
                .copied()
                .unwrap_or(ActiveTransform::IDENTITY);
            let clip = clips.last().copied().unwrap_or(viewport);
            match primitive {
                Primitive::PushTransform(local) => transforms.push(active.compose_local(*local)),
                Primitive::PopTransform => {
                    transforms.pop();
                }
                Primitive::PushClip(rect) | Primitive::PushClipRounded(rect, _) => {
                    clips.push(active.affine.transform_rect_bounds(*rect).intersect(clip));
                }
                Primitive::PushSelectionPass(..) => clips.push(clip),
                Primitive::PopClip => {
                    clips.pop();
                }
                _ => {}
            }
        }
        transforms
            .last()
            .map_or(rect, |active| active.affine.transform_rect_bounds(rect))
            .intersect(clips.last().copied().unwrap_or(viewport))
    }

    /// In-flow MenuList: one composite node, with separate row hit geometry.
    pub struct MenuListRenderer;

    impl WgpuRenderable for MenuListRenderer {
        fn type_name(&self) -> &str {
            "menu_list"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let menu = mikui_core::components::menu_list::model(props);
            let rect = Rect::new(
                Point::new(ctx.content_x, ctx.cursor_y),
                ctx.resolved_size.unwrap_or(Size::new(0.0, 0.0)),
            );
            let rows: Vec<_> = menu
                .items()
                .iter()
                .enumerate()
                .map(|(index, item)| crate::components::MenuRow {
                    label: item.label(),
                    disabled: item.is_disabled(),
                    highlighted: menu.is_selected(index),
                    committed: false,
                })
                .collect();
            let from = ctx.scene.primitives.len();
            let content = crate::components::menu_rows(ctx.scene, rect, None, &rows, ctx.theme);
            crate::theme::resolve_border_tokens(
                ctx.scene,
                from,
                ctx.theme,
                ctx.current_background,
                ctx.blend_space,
            );
            let row_height = ctx.theme.body_style().line_height_px + 8.0;
            for (index, item) in menu.items().iter().enumerate() {
                let row_rect = Rect::new(
                    Point::new(
                        content.origin.x,
                        content.origin.y + index as f32 * row_height,
                    ),
                    Size::new(content.size.width, row_height),
                );
                ctx.hits.push(HitTestEntry {
                    rect: row_rect,
                    node: node.id,
                    action: None,
                    disabled: item.is_disabled(),
                    corner_radii: CornerRadii::all(0.0),
                    clip_rect: None,
                    rounded_clip: None,
                    value_rect: Some(content),
                    transform: None,
                });
            }
            if menu.selected_index().is_some() && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    ctx.theme.panel_compact().corner_radius,
                    crate::components::halo_color(
                        ctx.theme
                            .tokens
                            .primary_ring
                            .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }
            ctx.cursor_y += rect.size.height;
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Toggle` renderer (#580). Unlike `Badge`/`Tooltip`,
    /// this one is interactive: it registers a [`HitTestEntry`] so a click
    /// can reach it, but — unlike every other interactive builtin — the
    /// entry's `action` is always `None`. The real action
    /// (`on_check_action` vs `on_uncheck_action`) depends on which way the
    /// toggle is about to flip, which isn't known until the click lands;
    /// `WgpuApp::fire_action` special-cases a `"toggle"` node and resolves
    /// it through [`mikui_core::components::toggle::activate`] instead of
    /// `click_hit.action` — the same core write-back helper
    /// `mikui-console`'s `activate_selected` and `mikui-web`'s `onchange`
    /// handler both call. Props:
    ///
    /// - `label` (string, optional) — painted to the right of the track via
    ///   [`crate::components::toggle_with_label`]'s placement, or before the
    ///   track from right to left; omitted or empty paints only the switch.
    /// - `checked` (bool, default `false`)
    /// - `size` (string) — `"sm"`, else the default size
    /// - `invalid` (bool, default `false`)
    /// - `disabled` (bool, default `false`) — the switch is drawn at its group
    ///   opacity and the hit entry is disabled
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — the track's, else the size's
    pub struct ToggleRenderer;

    impl WgpuRenderable for ToggleRenderer {
        fn type_name(&self) -> &str {
            "toggle"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let flag = |name: &str| props.get(name).and_then(|v| v.as_bool()).unwrap_or(false);
            let checked = flag("checked");
            let disabled = flag("disabled");
            let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");

            let style = ctx.theme.toggle_sized(super::switch_size(props));
            let metrics = crate::components::ToggleMetrics::new(
                props,
                &style,
                ctx.text_system,
                ctx.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
            );
            let size = metrics.size();
            let right_to_left = ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl;
            let given = |name: &str| props.get(name).and_then(|v| v.as_f64()).map(|v| v as f32);
            // From right to left a box wider than the switch is filled from its
            // right.
            let spare = ctx
                .resolved_size
                .filter(|_| right_to_left)
                .map_or(0.0, |resolved| (resolved.width - size.width).max(0.0));
            let x = given("x").unwrap_or(ctx.content_x + spare);
            let y = given("y").unwrap_or(ctx.cursor_y);
            let (rect, label_rect) = metrics.place(Point::new(x, y), right_to_left);

            let state = crate::components::ToggleState {
                checked,
                invalid: flag("invalid"),
                focused: !disabled && ctx.focused_node == Some(node.id),
                right_to_left,
            };
            let mut shown = style;
            let (on, ring) = {
                use crate::transitions::Channel;
                use mikui_style::measured::shadcn_nova::switch::{
                    ROOT_TRANSITION, THUMB_TRANSITION,
                };
                let mut motion = ctx.registry.transitions.borrow_mut();
                let channel = |part, property| Channel::new(ctx.tree, node.id, part, property);
                let at = if checked { 1. } else { 0. };
                let on = motion.number(channel("thumb", "translate"), at, &THUMB_TRANSITION);
                let (fill, thumb) = if checked {
                    (style.on_fill, style.on_thumb_fill)
                } else {
                    (style.off_fill, style.off_thumb_fill)
                };
                let fill =
                    motion.color(channel("track", "background-color"), fill, &ROOT_TRANSITION);
                let thumb = motion.color(
                    channel("thumb", "background-color"),
                    thumb,
                    &THUMB_TRANSITION,
                );
                let stroke = if state.invalid {
                    style.invalid_stroke
                } else if state.focused {
                    style.focus_stroke
                } else {
                    style.track_stroke
                };
                let stroke =
                    motion.color(channel("track", "border-color"), stroke, &ROOT_TRANSITION);
                let (ring_color, ring_width) = if state.invalid {
                    (style.invalid_ring, style.ring_width)
                } else if state.focused {
                    (style.focus_ring, style.ring_width)
                } else {
                    (crate::types::Color::TRANSPARENT, 0.)
                };
                let ring_color =
                    motion.color(channel("ring", "box-shadow"), ring_color, &ROOT_TRANSITION);
                let ring_width = motion.number(
                    channel("ring width", "box-shadow"),
                    ring_width,
                    &ROOT_TRANSITION,
                );
                let opacity = if disabled { style.disabled_opacity } else { 1. };
                shown.disabled_opacity =
                    motion.number(channel("group", "opacity"), opacity, &ROOT_TRANSITION);
                (shown.on_fill, shown.off_fill) = (fill, fill);
                (shown.on_thumb_fill, shown.off_thumb_fill) = (thumb, thumb);
                (shown.track_stroke, shown.focus_stroke) = (stroke, stroke);
                shown.invalid_stroke = stroke;
                (shown.focus_ring, shown.invalid_ring) = (ring_color, ring_color);
                shown.ring_width = ring_width;
                (on, ring_width > 0. && ring_color.a > 0.)
            };
            let faded = shown.disabled_opacity < 1.;

            // A layer gives the exact group opacity. Without one, the colours are
            // composited on the known backdrop.
            let use_layer = faded
                && ((ctx.supports_disabled_layers && ctx.current_background.a < 1.)
                    || ctx.blend_space == crate::components::BlendSpace::SrgbDirect);
            let painted = if faded && !use_layer {
                shown.dimmed(checked, ctx.current_background)
            } else {
                shown.painted(checked, ctx.current_background, ctx.blend_space)
            };
            if use_layer {
                // The ring is part of the group, and the layer is clipped to this.
                ctx.scene.push_layer_with_opacity(
                    rect.expand(style.ring_width + 1.0),
                    shown.disabled_opacity,
                );
            }
            let mut regions =
                crate::components::toggle::paint(ctx.scene, rect, state, &painted, on, ring);
            if use_layer {
                ctx.scene.pop_layer();
            }
            if let Some(label_rect) = label_rect {
                regions =
                    crate::components::toggle_label(ctx.scene, regions, label_rect, label, &style);
            }

            ctx.hits.push(HitTestEntry {
                rect: regions.hit_rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + size.height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `Checkbox` renderer (#581). Like [`ToggleRenderer`], the
    /// real action depends on which way the box is about to flip, so the
    /// pushed [`HitTestEntry`] always carries `action: None` — see
    /// `crate::pointer::is_dynamically_activated_custom`. Props:
    ///
    /// - `checked` (bool, default `false`)
    /// - `indeterminate` (bool, default `false`)
    /// - `disabled` (bool, default `false`) — dims the box by the same
    ///   fixed alpha factor [`ToggleRenderer`] uses, and omits the hit
    ///   entry's action
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width`, `height` (number, optional) — defaults to `(18, 18)`
    pub struct CheckboxRenderer;

    impl WgpuRenderable for CheckboxRenderer {
        fn type_name(&self) -> &str {
            "checkbox"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let checked = props
                .get("checked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let indeterminate = props
                .get("indeterminate")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            // Review follow-up (round 3): `ctx.resolved_size` — this
            // node's own `mikui_layout`-computed size, which already
            // reflects whatever `WgpuLeafMeasure::measure_custom`'s own
            // `"checkbox"` arm resolved a `w-*`/`h-*` class to — takes
            // priority over the `width`/`height` props below, same
            // reasoning and pattern as `SliderRenderer`/`TextareaRenderer`/
            // `SelectRenderer`/`RadioGroupRenderer`'s own fixes. Before
            // this fix, `Checkbox::new().class("w-12 h-12")` painted and
            // hit-tested at the hardcoded 18×18 default regardless of the
            // class.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(18.0);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(18.0);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let nova = props["nova"] == true;
            let invalid = props["invalid"] == true;
            let mut style = ctx.theme.checkbox();
            if nova {
                let input =
                    ctx.theme
                        .input_and_blend_space(false, ctx.blend_space, ctx.current_background);
                style.idle_fill = input.fill;
                style.border = if checked {
                    ctx.theme.tokens.primary
                } else {
                    input.stroke
                };
                style.checked_fill = ctx.theme.tokens.primary;
                style.indicator_fill = ctx.theme.tokens.primary_foreground;
                style.corner_radius = 4.0;
            }
            let focused = !disabled && ctx.focused_node == Some(node.id);
            // The focus border is the ring colour. A checked box keeps its
            // primary border and an invalid one its own colours.
            if focused && !(checked && !indeterminate) {
                style.border = ctx.theme.tokens.primary_ring;
            }
            if invalid && !checked {
                style.border = ctx.theme.tokens.destructive;
            }
            if disabled {
                style = dim_checkbox_style(style, DISABLED_ALPHA_FACTOR);
            }
            let regions = {
                #[cfg(feature = "slug")]
                {
                    if nova {
                        if checked {
                            style.idle_fill = style.checked_fill;
                        }
                        let result =
                            crate::components::checkbox(ctx.scene, rect, false, false, &style);
                        if checked || indeterminate {
                            let color = if checked {
                                style.indicator_fill
                            } else {
                                ctx.current_foreground
                            };
                            crate::components::checkbox_check_mark(ctx.scene, rect, color);
                        }
                        result
                    } else {
                        crate::components::checkbox(ctx.scene, rect, checked, indeterminate, &style)
                    }
                }
                #[cfg(not(feature = "slug"))]
                crate::components::checkbox(ctx.scene, rect, checked, indeterminate, &style)
            };

            // #581 review round 3: `WgpuApp::focus_order`/`apply_tab_press`
            // now include an enabled `"checkbox"` as a real Tab stop (see
            // their own doc) — paint the same keyboard-focus ring
            // `walker::render_button` does, via the identical
            // `ctx.focused_node` signal, so Tab-focusing one is actually
            // visible, not just functionally wired. `CheckboxStyle` has no
            // `focus_ring_color` field of its own (unlike `ButtonStyle`/
            // `InputStyle`) — `ctx.theme.tokens.primary_ring` is the same
            // underlying token every one of those resolves to.
            if focused {
                let tokens = &ctx.theme.tokens;
                let ring = if invalid && !checked {
                    tokens
                        .destructive
                        .multiply_alpha(tokens.input_invalid_focus_ring_alpha)
                } else {
                    tokens.primary_ring.multiply_alpha(FOCUS_RING_HALO_ALPHA)
                };
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.corner_radius,
                    crate::components::halo_color(ring, ctx.current_background, ctx.blend_space),
                );
            }

            ctx.hits.push(HitTestEntry {
                rect: regions.hit_rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(style.corner_radius),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Dim every color in a [`CheckboxStyle`] by `factor`, mirroring
    /// [`dim_toggle_style`]'s own per-field dim (geometry fields —
    /// `border_width`, `corner_radius`, `hit_padding` — untouched).
    fn dim_checkbox_style(style: CheckboxStyle, factor: f32) -> CheckboxStyle {
        CheckboxStyle {
            idle_fill: style.idle_fill.multiply_alpha(factor),
            checked_fill: style.checked_fill.multiply_alpha(factor),
            border: style.border.multiply_alpha(factor),
            indicator_fill: style.indicator_fill.multiply_alpha(factor),
            ..style
        }
    }

    /// Built-in `SegmentedSelect`/"Toggle Group" renderer (#580/#598).
    /// Like [`ToggleRenderer`], this is interactive: it registers one
    /// [`HitTestEntry`] covering the *whole* track rather than one per
    /// segment — multiple entries sharing this node's id would each
    /// resolve to the same `ClickHit::node` with no way to tell them
    /// apart, so `dispatch_custom_click`
    /// (`crate::pointer::dispatch_custom_click`) instead works out which
    /// segment the release landed on from the one entry's `rect` and the
    /// release cursor, exactly like `mikui_core::components::
    /// segmented_select::select`'s own index parameter expects. The
    /// entry's `action` is always `None` for the same reason `Toggle`'s
    /// is: the real action (if any `option_actions[i]` was registered)
    /// isn't known until the click lands. Props:
    ///
    /// - `options` (array of string, required) — segment labels
    /// - `selected` (number, default `0`)
    /// - `disabled` (bool, default `false`)
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width` (number, optional) — defaults to
    ///   `options.len() * SEGMENTED_SELECT_SEGMENT_WIDTH_PX`
    /// - `height` (number, optional) — defaults to
    ///   `SEGMENTED_SELECT_HEIGHT_PX`
    pub struct SegmentedSelectRenderer;

    impl WgpuRenderable for SegmentedSelectRenderer {
        fn type_name(&self) -> &str {
            "segmented_select"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let options: Vec<String> = props
                .get("options")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let default_width = options.len().max(1) as f32 * SEGMENTED_SELECT_SEGMENT_WIDTH_PX;
            let width = props
                .get("width")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(default_width);
            let height = props
                .get("height")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(SEGMENTED_SELECT_HEIGHT_PX);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let style = ctx.theme.segmented_select();
            let style = if disabled {
                dim_segmented_style(style, DISABLED_ALPHA_FACTOR)
            } else {
                style
            };

            let labels: Vec<&str> = options.iter().map(String::as_str).collect();
            // `PanelLayout<usize>` is a scratch value here, not this
            // module's own hit-testing mechanism — see this renderer's
            // own doc for why one whole-track `HitTestEntry` is what
            // actually gets pushed below instead.
            let mut scratch_layout: PanelLayout<usize> = PanelLayout::default();
            crate::components::segmented_select(
                ctx.scene,
                &mut scratch_layout,
                rect,
                &labels,
                selected,
                &style,
                |i| i,
            );

            ctx.hits.push(HitTestEntry {
                rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(style.track_corner_radius),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Built-in `RadioGroup` renderer (#581). Like [`SegmentedSelectRenderer`],
    /// the real action depends on which row the click landed on, so a
    /// single whole-group [`HitTestEntry`] is pushed with `action: None`
    /// — see `crate::pointer::is_dynamically_activated_custom` and its
    /// `row_index_at` helper, the vertical-stack counterpart to
    /// `segment_index_at`. Props:
    ///
    /// - `options` (array of string, required) — one label per row
    /// - `selected` (number or null, default `null`)
    /// - `disabled` (bool, default `false`)
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width` (number, optional) — defaults to `160.0`
    /// - `height` (number, optional) — defaults to
    ///   `options.len() * style.row_height`
    pub struct RadioGroupRenderer;

    impl WgpuRenderable for RadioGroupRenderer {
        fn type_name(&self) -> &str {
            "radio_group"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let options: Vec<String> = props
                .get("options")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected = props
                .get("selected")
                .and_then(|v| v.as_u64())
                .map(|v| v as usize);
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let style = ctx.theme.radio_group();
            let default_height = options.len() as f32 * style.row_height;
            // Review follow-up: `ctx.resolved_size` — this node's own
            // `mikui_layout`-computed size, which already reflects
            // whatever `WgpuLeafMeasure::measure_custom`'s own
            // `"radio_group"` arm resolved a `w-*`/`h-*` class to — takes
            // priority over the `width`/`height` props below, same
            // reasoning and pattern as `SliderRenderer`/`TextareaRenderer`/
            // `SelectRenderer`'s own fixes. `components::radio_group`'s own
            // fix divides this `height` evenly among `labels.len()` rows,
            // so an explicit `class("h-36")` now reaches both painting and
            // `row_index_at`'s hit-testing consistently, not just an
            // explicit `height` prop.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::RADIO_GROUP_WIDTH_PX);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let style = if disabled {
                dim_radio_group_style(style, DISABLED_ALPHA_FACTOR)
            } else {
                style
            };

            let labels: Vec<&str> = options.iter().map(String::as_str).collect();
            crate::components::radio_group(ctx.scene, rect, &labels, selected, &style);

            // #581 review round 3: same keyboard-focus ring
            // `CheckboxRenderer` paints, same `ctx.focused_node` signal —
            // see that renderer's own doc.
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    0.0,
                    crate::components::halo_color(
                        ctx.theme
                            .tokens
                            .primary_ring
                            .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }

            ctx.hits.push(HitTestEntry {
                rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Dim every color in a [`RadioGroupStyle`] by `factor`, mirroring
    /// [`dim_checkbox_style`]'s own per-field dim (geometry fields
    /// untouched).
    fn dim_radio_group_style(style: RadioGroupStyle, factor: f32) -> RadioGroupStyle {
        RadioGroupStyle {
            ring_fill: style.ring_fill.multiply_alpha(factor),
            border: style.border.multiply_alpha(factor),
            indicator_fill: style.indicator_fill.multiply_alpha(factor),
            ..style
        }
    }

    /// Built-in `Tabs` bar renderer (#581). Paints only the `"tabs-list"`
    /// bar itself — the panels `mikui_core::components::Tabs::
    /// lower_to_tree` lowers as this node's *siblings* (see that type's
    /// own doc for why: no backend's `Custom` node owns real children)
    /// are plain `View`s the walker already recurses into generically,
    /// toggled visible/hidden by the `"hidden"` class
    /// `mikui_core::components::tabs::activate_with` writes — nothing
    /// this renderer needs to touch. Reuses `crate::components::
    /// segmented_select`'s exact paint pass (same track-plus-sliding-
    /// highlight shape, see [`crate::theme::WgpuTheme::tabs_list`]'s own doc for the
    /// palette split) and, like [`SegmentedSelectRenderer`], pushes one
    /// whole-bar `HitTestEntry` with `action: None` — which tab was
    /// clicked is resolved from the release position at click time (see
    /// `crate::pointer::dispatch_custom_click`'s `"tabs"` arm), not
    /// stored on the hit entry. Props:
    ///
    /// - `labels` (array of string, required) — one per tab
    /// - `selected` (number, default `0`)
    /// - `disabled` (bool, default `false`)
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width` (number, optional) — defaults to
    ///   `labels.len() * SEGMENTED_SELECT_SEGMENT_WIDTH_PX` (the same
    ///   equal-width-segment simplification `SegmentedSelectRenderer`
    ///   uses — real shadcn `TabsTrigger` is fit-content-width, not
    ///   equal-width; left as a known, documented divergence rather than
    ///   a new measurement primitive)
    /// - `height` (number, optional) — defaults to
    ///   `SEGMENTED_SELECT_HEIGHT_PX`
    pub struct TabsRenderer;

    impl WgpuRenderable for TabsRenderer {
        fn type_name(&self) -> &str {
            "tabs"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let labels: Vec<String> = props
                .get("labels")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let selected = props.get("selected").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let default_width = labels.len().max(1) as f32 * SEGMENTED_SELECT_SEGMENT_WIDTH_PX;
            // Review follow-up (round 3): `ctx.resolved_size` — same
            // reasoning and pattern as `CheckboxRenderer`/`SelectRenderer`/
            // `RadioGroupRenderer`'s own fixes. Before this fix, a
            // `class("w-*"/"h-*")` on a `Tabs` silently did nothing.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_width);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(SEGMENTED_SELECT_HEIGHT_PX);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            let style = ctx.theme.tabs_list();
            let style = if disabled {
                dim_segmented_style(style, DISABLED_ALPHA_FACTOR)
            } else {
                style
            };

            let label_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let mut scratch_layout: PanelLayout<usize> = PanelLayout::default();
            crate::components::segmented_select_quads(
                ctx.scene,
                &mut scratch_layout,
                rect,
                &label_refs,
                selected,
                &style,
                |i| i,
            );

            // #581 review round 3: same keyboard-focus ring
            // `CheckboxRenderer` paints, same `ctx.focused_node` signal —
            // see that renderer's own doc.
            if !disabled && ctx.focused_node == Some(node.id) {
                emit_focus_ring(
                    ctx.scene,
                    rect,
                    style.track_corner_radius,
                    crate::components::halo_color(
                        ctx.theme
                            .tokens
                            .primary_ring
                            .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }

            ctx.hits.push(HitTestEntry {
                rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(style.track_corner_radius),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// The in-flow Select has a single hit region. A floating list has
    /// its own region above or below the trigger. Both regions point to
    /// the same control and carry the painted list bounds for option
    /// lookup in `crate::pointer::dispatch_custom_click`.
    ///
    /// Reuses [`InputStyle`] for the trigger, resolving the fill against
    /// the target's blend space and the ambient backdrop. The trigger
    /// uses idle input chrome and draws a keyboard-focus ring around
    /// `trigger_rect` when `ctx.focused_node` identifies the trigger.
    pub struct SelectRenderer;

    impl WgpuRenderable for SelectRenderer {
        fn type_name(&self) -> &str {
            "select"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            use mikui_core::components::select;
            let selected = select::selected_index(props);
            let open = props["open"] == true;
            let highlighted = props["highlighted"]
                .as_u64()
                .map(|v| v as usize)
                .or(selected)
                .unwrap_or_default();
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            // Review follow-up: `ctx.resolved_size` — this node's own
            // `mikui_layout`-computed size, which already reflects
            // whatever `WgpuLeafMeasure::measure_custom`'s own `"select"`
            // arm resolved a `w-*` class to — takes priority over the
            // `width` prop below, same reasoning and pattern as
            // `SliderRenderer`/`TextareaRenderer`'s own fixes. Before this
            // fix, a `Select::new().class("w-96")` painted and hit-tested
            // at `SELECT_WIDTH_PX` regardless of the class.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(crate::components::SELECT_WIDTH_PX);
            let mut recipe = ctx
                .tree
                .presentation::<mikui_style::element::ChoiceField>(node.id)
                .copied();
            // A Calendar's select keeps its label's sides from right to left:
            // 4 before the month and 6 after the arrow.
            if let Some(recipe) = recipe.as_mut().filter(|_| {
                mikui_core::components::calendar::is_picker(node)
                    && ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl
            }) {
                recipe.padding_start -= 2.;
                recipe.padding_end += 2.;
                recipe.icon_inset += 2.;
            }
            let trigger_height = recipe.map_or_else(
                || crate::components::select::trigger_height(props),
                |r| r.height,
            );
            let row_height = recipe.map_or(crate::components::SELECT_OPTION_ROW_HEIGHT_PX, |r| {
                r.row_height
            });
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let trigger_rect = Rect::new(Point::new(x, y), Size::new(width, trigger_height));
            let (mut top, mut bottom) = (0_f32, ctx.scene.viewport.height);
            if open && recipe.is_some() {
                if let Some(viewport) = ctx.registry.visible_viewport {
                    top = top.max(viewport.origin.y);
                    bottom = bottom.min(viewport.height_end());
                }
                let mut ancestor = node.parent;
                while let Some(id) = ancestor {
                    if let Some(viewport) = ctx.scroll_viewports.get(&id) {
                        top = top.max(viewport.rect.origin.y);
                        bottom = bottom.min(viewport.rect.height_end());
                    }
                    ancestor = ctx.tree.get(id).and_then(|n| n.parent);
                }
            }
            let available_above = y - top;
            let below = bottom - y - trigger_height;
            let capacity = recipe.map_or(usize::MAX, |_| {
                // In a very short viewport, allow one row to overlap the
                // trigger. It remains a full-size, scrollable hit target.
                ((available_above.max(below) / row_height).floor() as usize).max(1)
            });
            let anchor_visible =
                recipe.is_none() || (bottom > top && y < bottom && trigger_rect.height_end() > top);
            let rows: Vec<_> = if open && anchor_visible {
                select::popup_rows(ctx.tree, node.id, props, capacity).collect()
            } else {
                Vec::new()
            };
            let list_height = rows.len() as f32 * row_height;
            let above = recipe.is_some() && list_height > below && available_above > below;
            let list_top = if above {
                y - list_height
            } else {
                y + trigger_height
            };
            let list_top = if recipe.is_some() && !rows.is_empty() {
                list_top.clamp(top, (bottom - list_height).max(top))
            } else {
                list_top
            };
            // A trigger as narrow as its label still opens a readable list.
            let list_width = ctx
                .tree
                .presentation::<mikui_style::element::ListMinWidth>(node.id)
                .map_or(width, |min| width.max(min.0));
            let whole_top = y.min(list_top);
            let whole_rect = Rect::new(
                Point::new(x, whole_top),
                Size::new(
                    if open { list_width } else { width },
                    trigger_rect.height_end().max(list_top + list_height) - whole_top,
                ),
            );

            let trigger_style =
                ctx.theme
                    .input_and_blend_space(false, ctx.blend_space, ctx.current_background);
            let mut trigger_style = trigger_style;
            let mut icon = None;
            let focused = !disabled && ctx.focused_node == Some(node.id);
            if let Some(recipe) = recipe {
                let color = |value| crate::walker::preformatted::color(value, ctx.theme);
                let dark = ctx.theme.tokens.surface.r < ctx.theme.tokens.surface_foreground.r;
                trigger_style.fill = if dark {
                    color(if !disabled && ctx.hovered_node == Some(node.id) {
                        recipe.dark_hover_fill
                    } else {
                        recipe.dark_fill
                    })
                } else {
                    crate::types::Color::TRANSPARENT
                };
                trigger_style.corner_radius = recipe.radius;
                trigger_style.stroke_width = recipe.border_width;
                trigger_style.stroke = if focused && recipe.invalid_ring.is_none() {
                    ctx.theme.tokens.primary_ring
                } else {
                    color(recipe.border)
                };
                trigger_style.text_color = color(recipe.text);
                trigger_style.text_style.font_size_px = recipe.font_size;
                trigger_style.text_style.line_height_px = recipe.line_height;
                trigger_style.padding.left = recipe.padding_start + recipe.border_width;
                trigger_style.padding.right = recipe.padding_end + recipe.border_width;
                icon = Some((
                    recipe.icon_inset + recipe.icon_size / 2.,
                    recipe.icon_size,
                    color(recipe.icon).multiply_alpha(if disabled {
                        recipe.disabled_opacity
                    } else {
                        1.
                    }),
                ));
                let ring = recipe
                    .invalid_ring
                    .map(|ring| (ring.width, color(ring.color)))
                    .or_else(|| {
                        focused.then(|| {
                            (
                                recipe.focus_ring_width,
                                ctx.theme
                                    .tokens
                                    .primary_ring
                                    .multiply_alpha(recipe.focus_ring_opacity),
                            )
                        })
                    });
                if let Some((width, ink)) = ring {
                    ctx.scene.quad(crate::types::Quad {
                        rect: trigger_rect.expand(width),
                        fill: crate::types::Color::TRANSPARENT,
                        corner_radii: CornerRadii::all(recipe.radius + width),
                        stroke: Some(crate::types::Stroke {
                            color: crate::components::halo_color(
                                ink.multiply_alpha(if disabled {
                                    recipe.disabled_opacity
                                } else {
                                    1.
                                }),
                                ctx.current_background,
                                ctx.blend_space,
                            ),
                            width,
                        }),
                    });
                }
            }
            if mikui_core::components::calendar::is_picker(node) {
                trigger_style.text_style.weight = crate::types::FontWeight::Medium;
            }
            if disabled {
                trigger_style = dim_input_style(
                    trigger_style,
                    recipe.map_or(DISABLED_ALPHA_FACTOR, |r| r.disabled_opacity),
                );
            }
            if recipe.is_some() {
                // CSS blends translucent text and borders over the field's
                // own fill. A linear target needs the equivalent coverage.
                let ink = |value| {
                    crate::theme::stroke_for_blend_space(
                        value,
                        trigger_style.fill,
                        ctx.current_background,
                        ctx.blend_space,
                    )
                };
                trigger_style.stroke = ink(trigger_style.stroke);
                trigger_style.text_color = crate::theme::text_for_backdrop(
                    trigger_style.text_color,
                    crate::theme::srgb_over(trigger_style.fill, ctx.current_background),
                    ctx.blend_space,
                );
                icon = icon.map(|(inset, size, color)| (inset, size, ink(color)));
                trigger_style.fill = crate::theme::css_neutral_fill(
                    trigger_style.fill,
                    ctx.current_background,
                    ctx.blend_space,
                );
            }
            let list_style = ctx.theme.select_list();

            let (_, primitives_from) = crate::components::select::paint(
                ctx.scene,
                trigger_rect,
                select::trigger_label(props),
                open,
                &rows,
                highlighted,
                selected,
                &trigger_style,
                &list_style,
                list_width,
                select::is_native(props),
                icon,
                recipe.is_some() && ctx.tree.direction(node.id) == mikui_runtime::Direction::Rtl,
                list_top,
                row_height,
            );

            // #581 review round 3: same keyboard-focus ring
            // `CheckboxRenderer` paints, same `ctx.focused_node` signal —
            // around `trigger_rect` specifically (the disclosure control
            // itself), not `whole_rect` (which grows to include the open
            // option list) — see this renderer's own doc.
            if recipe.is_none() && focused {
                emit_focus_ring(
                    ctx.scene,
                    trigger_rect,
                    trigger_style.corner_radius,
                    crate::components::halo_color(
                        ctx.theme
                            .tokens
                            .primary_ring
                            .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
            }

            // A floating list and its trigger are distinct painted shapes.
            // Only the list carries option coordinates. When a short viewport
            // puts it over the trigger, hit testing still distinguishes them.
            let popup = recipe
                .filter(|_| open)
                .map(|_| Rect::new(Point::new(x, list_top), Size::new(list_width, list_height)));
            let mut add_hit = |rect, radius, value_rect| {
                ctx.hits.push(HitTestEntry {
                    rect,
                    node: node.id,
                    action: None,
                    disabled,
                    corner_radii: CornerRadii::all(radius),
                    clip_rect: None,
                    rounded_clip: None,
                    value_rect,
                    transform: None,
                });
            };
            ctx.cursor_y = (y + whole_rect.size.height).max(ctx.cursor_y);
            if let Some(list) = popup.filter(|list| list.size.height > 0.) {
                add_hit(trigger_rect, trigger_style.corner_radius, None);
                add_hit(list, list_style.corner_radius, Some(list));
                Ok(WgpuRenderOutcome::Floating {
                    primitives_from,
                    hits_from: ctx.hits.len() - 1,
                })
            } else {
                add_hit(whole_rect, trigger_style.corner_radius, None);
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }
    }

    /// Built-in `Textarea` renderer (#581). Not click-to-toggle like
    /// `CheckboxRenderer`/`RadioGroupRenderer` above — its `HitTestEntry`
    /// exists only so `WgpuApp::handle_mouse_press`/`place_textarea_caret`
    /// can resolve a click to this node's rect, through
    /// `crate::pointer::textarea_caret_hit`, the same way `NodeKind::
    /// TextField`'s own non-`Custom` click/focus path works — never
    /// through `crate::pointer::dispatch_custom_click`, which this
    /// `type_name` is deliberately absent from
    /// (`is_dynamically_activated_custom`'s own doc). `action: None`
    /// because a textarea never carries one (same reasoning
    /// `SliderRenderer`'s own doc gives): the caret/value write-back goes
    /// through `mikui_core::components::textarea::edit` from the
    /// app-level click/keyboard handlers instead, never from a fixed
    /// action resolved at render time.
    ///
    /// Reuses [`InputStyle`], resolving the fill against the target's
    /// blend space and the ambient backdrop while retaining the fixed
    /// text metrics shared by layout and caret hit-testing.
    /// `focused` comes from `ctx.tree.focused_text_field()` —
    /// the same singleton `TextField` uses (see `render_textarea`'s own
    /// doc on `mikui-web`'s side for why that's not a second, textarea-
    /// specific slot).
    pub struct TextareaRenderer;

    impl WgpuRenderable for TextareaRenderer {
        fn type_name(&self) -> &str {
            "textarea"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            let value = props.get("value").and_then(|v| v.as_str()).unwrap_or("");
            let placeholder = props
                .get("placeholder")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let disabled = props
                .get("disabled")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let rows = props.get("rows").and_then(|v| v.as_u64()).unwrap_or(3) as f32;
            let caret = props.get("caret").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let focused = !disabled && ctx.tree.focused_text_field() == Some(node.id);

            let base_style =
                ctx.theme
                    .input_and_blend_space(focused, ctx.blend_space, ctx.current_background);
            let mut base_style = crate::walker::input_group::area_style(
                ctx.tree,
                node,
                ctx.theme,
                ctx.viewport_width,
                base_style,
            );
            if crate::walker::in_invalid_field(ctx.tree, node.id)
                && node.resolved.foreground.is_none()
                && mikui_core::components::input_group::slot_parent(ctx.tree, node).is_none()
            {
                base_style.text_color = ctx.theme.tokens.destructive;
            }
            if let Some(color) =
                crate::walker::class_text_colour(ctx.theme, &node.resolved, ctx.viewport_width)
            {
                base_style.text_color = color;
            }
            if let Some(role) = node
                .resolved
                .focus_colors()
                .filter(|_| focused)
                .and_then(|(_, text)| text)
            {
                base_style.text_color = crate::walker::color_role_foreground(role, ctx.theme);
            }
            base_style.caret_color = base_style.text_color;
            let line_height = base_style
                .text_style
                .line_height_px
                .max(base_style.text_style.font_size_px);
            let default_height =
                rows * line_height + base_style.padding.top + base_style.padding.bottom;

            // Review follow-up: `ctx.resolved_size` — this node's own
            // `mikui_layout`-computed size, which already reflects
            // whatever `WgpuLeafMeasure::measure_custom`'s own
            // `"textarea"` arm resolved a `w-*`/`h-*` class to — takes
            // priority over the `width`/`height` props below, same
            // reasoning and pattern as `SliderRenderer`'s own fix. Before
            // this fix, a `Textarea::new(..).class("w-96")` painted and
            // hit-tested at `TEXTAREA_WIDTH_PX` regardless of the class.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(TEXTAREA_WIDTH_PX);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(default_height);
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);
            let rect = Rect::new(Point::new(x, y), Size::new(width, height));

            // Match TextField's group opacity over translucent backdrops.
            let use_layer =
                disabled && ctx.supports_disabled_layers && ctx.current_background.a < 1.0;
            let style = if disabled && !use_layer {
                dim_input_style(base_style, crate::components::DISABLED_CSS_ALPHA_FACTOR)
            } else {
                base_style
            };
            let painted_caret = focused.then_some(caret);
            let value_style = style;
            let mut painted_placeholder = None;
            let (display_value, style) = if value.is_empty() && !placeholder.is_empty() {
                let (muted, base_muted) =
                    crate::walker::resolve_text_field_placeholder_color(ctx.theme, disabled);
                let placeholder_style = InputStyle {
                    text_color: if use_layer { base_muted } else { muted },
                    ..style
                };
                painted_placeholder = Some(placeholder_style);
                (placeholder, placeholder_style)
            } else {
                (value, style)
            };
            if use_layer {
                ctx.scene
                    .push_layer_with_opacity(rect, crate::components::DISABLED_CSS_ALPHA_FACTOR);
            }
            let mark = ctx
                .registry
                .editor
                .borrow()
                .composing
                .filter(|mark| focused && mark.node == node.id);
            let composing = mark
                .filter(|_| !value.is_empty())
                .map(|mark| crate::walker::clamped_range(value, mark.range));
            let caret_rect = crate::components::textarea_composing(
                ctx.scene,
                rect,
                display_value,
                painted_caret,
                line_height,
                &style,
                ctx.text_system,
                ctx.slug_font_id.unwrap_or(mikui_text::FontId::BITMAP),
                composing,
                mark.is_none_or(|mark| mark.show_caret),
            );
            if let Some(caret_rect) = caret_rect {
                crate::walker::record_caret(ctx, node.id, caret_rect);
            }
            ctx.registry.note_field_paint(node.id, || {
                let layer = if use_layer {
                    crate::components::DISABLED_CSS_ALPHA_FACTOR
                } else {
                    1.0
                };
                let text_of = |input: InputStyle| crate::types::TextStyle {
                    color: input.text_color.multiply_alpha(layer),
                    ..input.text_style
                };
                crate::walker::FieldPaint {
                    text: text_of(value_style),
                    caret: value_style.caret_color.multiply_alpha(layer),
                    placeholder: painted_placeholder.map(text_of),
                    text_rect: rect.inset(value_style.padding),
                    caret_rect,
                }
            });
            if use_layer {
                ctx.scene.pop_layer();
            }

            ctx.hits.push(HitTestEntry {
                rect,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(style.corner_radius),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    /// Dim the paint colors shared by the Textarea and Select input chrome.
    fn dim_input_style(style: InputStyle, factor: f32) -> InputStyle {
        InputStyle {
            fill: style.fill.multiply_alpha(factor),
            stroke: style.stroke.multiply_alpha(factor),
            text_color: style.text_color.multiply_alpha(factor),
            caret_color: style.caret_color.multiply_alpha(factor),
            ..style
        }
    }

    /// Single-thumb slider. One hit target covers the allocated box.
    /// The thumb center travels inside it and defines the inverse mapping
    /// for pointer input. Its value lives in the tree, with no press action.
    ///
    /// - `min`, `max`, `step`, `value` (number) — see
    ///   `mikui_core::components::Slider`'s own doc
    /// - `disabled` (bool, default `false`)
    /// - `x`, `y` (number, optional) — absolute origin; defaults to the
    ///   walker's current `(content_x, cursor_y)`
    /// - `width` (number, optional) — defaults to `SLIDER_WIDTH_PX`,
    ///   unless `ctx.resolved_size` (the real layout-allocated size,
    ///   which already honors a `w-80`-style class — see
    ///   `WgpuLeafMeasure::measure_custom`'s `"slider"` arm) overrides it
    ///   (#580/#598 review follow-up)
    /// - `height` (number, optional) — defaults to the track height plus
    ///   the theme's hit padding above and below,
    ///   same `ctx.resolved_size` priority as `width` above
    pub struct SliderRenderer;

    impl WgpuRenderable for SliderRenderer {
        fn type_name(&self) -> &str {
            "slider"
        }

        fn render(
            &self,
            node: &Node,
            props: &serde_json::Value,
            ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            if !props.is_object() {
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            }
            let slider = mikui_core::components::slider::model(props);
            let disabled = slider.is_disabled();
            let fraction = slider.fraction();
            // #580/#598 review follow-up: `ctx.resolved_size` — this
            // node's own `mikui_layout`-computed size, which already
            // reflects whatever `WgpuLeafMeasure::measure_custom`'s own
            // `"slider"` arm resolved a `w-*`/`h-*` class to — takes
            // priority over the `width`/`height` props below. Before this
            // fix, this renderer re-derived its own size from `props`/a
            // hardcoded default independently of layout, so a class like
            // `w-80` (which never touches `props`) painted/hit-tested a
            // narrower box than what was actually reserved. `None` only
            // for an overlay `Custom` node with no layout entry of its
            // own (see `ctx.resolved_size`'s own doc) — the
            // props/hardcoded-default fallback chain below is unchanged
            // for that case.
            let width = ctx
                .resolved_size
                .map(|s| s.width)
                .or_else(|| {
                    props
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or(SLIDER_WIDTH_PX);
            let height = ctx
                .resolved_size
                .map(|s| s.height)
                .or_else(|| {
                    props
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as f32)
                })
                .unwrap_or_else(|| ctx.theme.slider_height());
            let x = props
                .get("x")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.content_x);
            let y = props
                .get("y")
                .and_then(|v| v.as_f64())
                .map(|v| v as f32)
                .unwrap_or(ctx.cursor_y);

            if width <= 0.0
                || height <= 0.0
                || ![x, y, x + width, y + height, fraction]
                    .into_iter()
                    .all(f32::is_finite)
            {
                return Ok(WgpuRenderOutcome::ChildrenHandled);
            }

            let bounds = Rect::new(Point::new(x, y), Size::new(width, height));
            let mut style = ctx.theme.retained_slider();
            // Dim the control as a group. Multiplying each paint's alpha
            // independently lets the range show through the thumb.
            let use_layer =
                disabled && ctx.supports_disabled_layers && ctx.current_background.a < 1.0;
            if use_layer {
                ctx.scene
                    .push_layer_with_opacity(bounds, crate::components::DISABLED_CSS_ALPHA_FACTOR);
            } else if disabled {
                style = dim_slider_style(style, ctx);
            }
            let (track, travel, diameter) =
                crate::components::slider_geometry(bounds, style.thumb_diameter);
            style.thumb_diameter = diameter;
            let regions =
                crate::components::paint_slider(ctx.scene, track, travel, fraction, &style);
            if use_layer {
                ctx.scene.pop_layer();
            }
            if !disabled && (ctx.focused_node == Some(node.id) || ctx.hovered_node == Some(node.id))
            {
                // Only a deliberately undersized box can have less than
                // the standard halo available around the thumb.
                let clip = width.min(height) < 4.0 * crate::components::FOCUS_RING_HALO_WIDTH_PX;
                if clip {
                    ctx.scene.push_clip(bounds);
                }
                emit_focus_ring(
                    ctx.scene,
                    regions.thumb_rect,
                    diameter * 0.5,
                    crate::components::halo_color(
                        ctx.theme
                            .tokens
                            .primary_ring
                            .multiply_alpha(FOCUS_RING_HALO_ALPHA),
                        ctx.current_background,
                        ctx.blend_space,
                    ),
                );
                if clip {
                    ctx.scene.pop_clip();
                }
            }
            ctx.hits.push(HitTestEntry {
                rect: bounds,
                node: node.id,
                action: None,
                disabled,
                corner_radii: CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: Some(travel),
                transform: None,
            });
            ctx.cursor_y = (y + height).max(ctx.cursor_y);
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    fn dim_slider_style(style: SliderStyle, ctx: &WgpuRenderCtx<'_>) -> SliderStyle {
        let backdrop = ctx.current_background;
        let dim =
            |color, over| crate::components::disabled_dim(color, over, backdrop, ctx.blend_space);
        SliderStyle {
            track_fill: dim(style.track_fill, backdrop),
            track_stroke: dim(style.track_stroke, style.track_fill),
            filled_fill: dim(style.filled_fill, style.track_fill),
            thumb_fill: dim(style.thumb_fill, backdrop),
            thumb_stroke: dim(style.thumb_stroke, style.thumb_fill),
            ..style
        }
    }

    /// Dim every color in a [`SegmentedStyle`] by `factor`, mirroring
    /// [`dim_toggle_style`]'s own disabled treatment — geometry fields
    /// (`track_stroke_width`, `track_corner_radius`, `highlight_inset`,
    /// `segment_corner_radius`) are untouched.
    fn dim_segmented_style(style: SegmentedStyle, factor: f32) -> SegmentedStyle {
        SegmentedStyle {
            track_fill: style.track_fill.multiply_alpha(factor),
            track_stroke: style.track_stroke.multiply_alpha(factor),
            highlight_fill: style.highlight_fill.multiply_alpha(factor),
            label_idle: style.label_idle.multiply_alpha(factor),
            label_active: style.label_active.multiply_alpha(factor),
            ..style
        }
    }

    fn tooltip_placement(s: Option<&str>) -> TooltipPlacement {
        match s.unwrap_or("top") {
            "bottom" => TooltipPlacement::Bottom,
            "left" => TooltipPlacement::Left,
            "right" => TooltipPlacement::Right,
            _ => TooltipPlacement::Top,
        }
    }

    fn alert_variant(s: Option<&str>) -> crate::components::AlertVariant {
        match s.unwrap_or("default") {
            "destructive" => crate::components::AlertVariant::Destructive,
            _ => crate::components::AlertVariant::Default,
        }
    }

    fn badge_variant(s: Option<&str>) -> BadgeVariant {
        match s.unwrap_or("default") {
            "destructive" => BadgeVariant::Destructive,
            "outline" => BadgeVariant::Outline,
            "secondary" => BadgeVariant::Secondary,
            "ghost" => BadgeVariant::Ghost,
            "link" => BadgeVariant::Link,
            _ => BadgeVariant::Default,
        }
    }

    /// `pub(crate)` (#654), not module-private: `walker::measure_custom`'s
    /// `"badge"` arm needs to parse the same `size` prop string
    /// [`BadgeRenderer::render`] does, so its layout-time reservation and
    /// this paint-time call agree on which [`BadgeSize`] a given `size`
    /// string resolves to.
    pub(crate) fn badge_size(s: Option<&str>) -> BadgeSize {
        match s.unwrap_or("default") {
            "sm" => BadgeSize::Sm,
            _ => BadgeSize::Default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::BlendSpace;
    use crate::theme::WgpuTheme;
    use crate::types::{Primitive, Scene, Size};
    use mikui_runtime::{AppTree, NodeId};
    use mikui_text::BitmapTextSystem;

    #[test]
    fn with_defaults_registers_builtin_atoms() {
        let registry = WgpuRendererRegistry::with_defaults();
        assert!(registry.has_renderer_for("badge"));
        assert!(registry.has_renderer_for("tooltip"));
        assert!(registry.has_renderer_for("toggle"));
        assert!(registry.has_renderer_for("checkbox"));
        assert!(registry.has_renderer_for("kbd"));
        assert!(registry.has_renderer_for("kbd_group"));
        let has_editor = cfg!(any(native_shell, target_arch = "wasm32"));
        assert_eq!(
            registry.has_renderer_for(mikui_core::components::combobox::TYPE_NAME),
            has_editor
        );
        assert_eq!(registry.combobox_geometry, has_editor);
        assert!(registry.has_renderer_for("segmented_select"));
        assert!(registry.has_renderer_for("radio_group"));
        assert!(registry.has_renderer_for("slider"));
        assert!(registry.has_renderer_for("separator"));
        assert!(registry.has_renderer_for("textarea"));
        assert!(!registry.has_renderer_for("anything-else"));
        assert!(!registry.has_fallback());
    }

    #[test]
    fn new_registry_starts_empty() {
        let registry = WgpuRendererRegistry::new();
        assert!(!registry.has_renderer_for("badge"));
        assert!(!registry.has_renderer_for("tooltip"));
        assert!(!registry.has_fallback());
    }

    struct TestWidget;
    impl WgpuRenderable for TestWidget {
        fn type_name(&self) -> &str {
            "test_widget"
        }
        fn render(
            &self,
            _node: &Node,
            _props: &serde_json::Value,
            _ctx: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, MikuiError> {
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    #[test]
    fn register_installs_renderer_for_type_name() {
        let mut registry = WgpuRendererRegistry::new();
        registry.register(TestWidget);
        assert!(registry.has_renderer_for("test_widget"));
        assert!(!registry.has_renderer_for("unknown"));
    }

    #[test]
    fn render_custom_node_routes_to_registered_handler() {
        use std::cell::Cell;
        use std::rc::Rc;

        struct CountWidget {
            fired: Rc<Cell<u32>>,
        }
        impl WgpuRenderable for CountWidget {
            fn type_name(&self) -> &str {
                "count_widget"
            }
            fn render(
                &self,
                _node: &Node,
                _props: &serde_json::Value,
                _ctx: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, MikuiError> {
                self.fired.set(self.fired.get() + 1);
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }

        let fired = Rc::new(Cell::new(0u32));
        let mut registry = WgpuRendererRegistry::new();
        registry.register(CountWidget {
            fired: Rc::clone(&fired),
        });

        // Build a tree with a single custom node so we have a real `Node`
        // to hand the renderer.
        let mut tree = AppTree::new();
        let root = tree.root();
        let custom_id = tree
            .push_custom(root, "count_widget", serde_json::Value::Null, "")
            .unwrap();
        let custom_node = tree.get(custom_id).expect("custom node");

        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let text_system = BitmapTextSystem::new();
        let mut ctx = WgpuRenderCtx {
            tree: &tree,
            registry: &registry,
            scene: &mut scene,
            theme: &theme,
            hits: &mut hits,
            viewport_width: 100.0,
            cursor_y: 0.0,
            content_x: 0.0,
            resolved_size: None,
            current_foreground: theme.body_style().color,
            current_background: Color {
                a: 1.0,
                ..theme.tokens.surface
            },
            text_system: &text_system,
            scroll_offsets: &HashMap::new(),
            scroll_content_lens: &HashMap::new(),
            scroll_viewports: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            highlighted_node: None,
            focused_node: None,
            slug_font_id: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            blend_space: BlendSpace::Linear,
            supports_disabled_layers: false,
        };

        let outcome = registry
            .render_custom_node(
                "count_widget",
                custom_node,
                &serde_json::Value::Null,
                &mut ctx,
            )
            .expect("dispatch ok");
        assert_eq!(outcome, WgpuRenderOutcome::ChildrenHandled);
        assert_eq!(fired.get(), 1);
    }

    #[test]
    fn fallback_is_routed_when_type_name_is_unregistered() {
        use std::cell::Cell;
        use std::rc::Rc;

        struct FallbackWidget {
            fired: Rc<Cell<u32>>,
        }
        impl WgpuRenderable for FallbackWidget {
            fn type_name(&self) -> &str {
                "__fallback__"
            }
            fn render(
                &self,
                _node: &Node,
                _props: &serde_json::Value,
                _ctx: &mut WgpuRenderCtx<'_>,
            ) -> Result<WgpuRenderOutcome, MikuiError> {
                self.fired.set(self.fired.get() + 1);
                Ok(WgpuRenderOutcome::ChildrenHandled)
            }
        }

        let fired = Rc::new(Cell::new(0u32));
        let mut registry = WgpuRendererRegistry::new();
        registry.set_fallback(FallbackWidget {
            fired: Rc::clone(&fired),
        });

        let mut tree = AppTree::new();
        let root = tree.root();
        let custom_id = tree
            .push_custom(root, "unregistered", serde_json::Value::Null, "")
            .unwrap();
        let custom_node = tree.get(custom_id).expect("custom node");

        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(100.0, 100.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let text_system = BitmapTextSystem::new();
        let mut ctx = WgpuRenderCtx {
            tree: &tree,
            registry: &registry,
            scene: &mut scene,
            theme: &theme,
            hits: &mut hits,
            viewport_width: 100.0,
            cursor_y: 0.0,
            content_x: 0.0,
            resolved_size: None,
            current_foreground: theme.body_style().color,
            current_background: Color {
                a: 1.0,
                ..theme.tokens.surface
            },
            text_system: &text_system,
            scroll_offsets: &HashMap::new(),
            scroll_content_lens: &HashMap::new(),
            scroll_viewports: &HashMap::new(),
            hovered_node: None,
            armed_node: None,
            highlighted_node: None,
            focused_node: None,
            slug_font_id: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            blend_space: BlendSpace::Linear,
            supports_disabled_layers: false,
        };

        registry
            .render_custom_node(
                "unregistered",
                custom_node,
                &serde_json::Value::Null,
                &mut ctx,
            )
            .expect("fallback dispatch ok");
        assert_eq!(fired.get(), 1, "fallback must fire for unknown type_name");
    }

    // ---- #192: Badge overlay must not disturb layout ----

    /// A genuinely `'static`, always-empty map for test helpers that build
    /// a [`WgpuRenderCtx`] with no live scroll state to report (#328) —
    /// a plain `&HashMap::new()` temporary doesn't outlive `render_ctx`'s
    /// own `'a` return lifetime.
    fn empty_scroll_offsets() -> &'static HashMap<NodeId, f32> {
        static EMPTY: std::sync::OnceLock<HashMap<NodeId, f32>> = std::sync::OnceLock::new();
        EMPTY.get_or_init(HashMap::new)
    }

    /// Same rationale as [`empty_scroll_offsets`], for `scroll_viewports`.
    fn empty_scroll_viewports() -> &'static HashMap<NodeId, crate::components::ScrollAreaViewport> {
        static EMPTY: std::sync::OnceLock<HashMap<NodeId, crate::components::ScrollAreaViewport>> =
            std::sync::OnceLock::new();
        EMPTY.get_or_init(HashMap::new)
    }

    fn render_ctx<'a>(
        tree: &'a AppTree,
        registry: &'a WgpuRendererRegistry,
        scene: &'a mut Scene,
        theme: &'a WgpuTheme,
        hits: &'a mut Vec<HitTestEntry>,
        text_system: &'a dyn TextSystem,
    ) -> WgpuRenderCtx<'a> {
        WgpuRenderCtx {
            tree,
            registry,
            scene,
            theme,
            hits,
            viewport_width: 400.0,
            cursor_y: 10.0,
            content_x: 0.0,
            resolved_size: None,
            current_foreground: theme.body_style().color,
            current_background: Color {
                a: 1.0,
                ..theme.tokens.surface
            },
            text_system,
            scroll_offsets: empty_scroll_offsets(),
            scroll_content_lens: empty_scroll_offsets(),
            scroll_viewports: empty_scroll_viewports(),
            hovered_node: None,
            armed_node: None,
            highlighted_node: None,
            focused_node: None,
            slug_font_id: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            blend_space: BlendSpace::Linear,
            supports_disabled_layers: false,
        }
    }

    /// A valid `&Node` to hand a custom renderer. The renderer's own
    /// `props` argument (not the node's stored props) is what every
    /// built-in renderer actually reads, so an empty-props placeholder
    /// node is enough here.
    fn dummy_custom_node(tree: &mut AppTree, type_name: &str) -> NodeId {
        let root = tree.root();
        tree.push_custom(root, type_name, serde_json::Value::Null, "")
            .unwrap()
    }

    #[test]
    fn badge_without_overlay_advances_cursor_y() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "badge");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "label": "v1", "x": 5.0, "y": 10.0, "height": 22.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("badge", &node, &props, &mut ctx)
            .expect("badge dispatch ok");
        assert_eq!(
            ctx.cursor_y, 32.0,
            "default badge flow must push the cursor past itself"
        );
    }

    #[test]
    fn breadcrumb_pushes_one_hit_test_per_non_current_item_with_its_own_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "breadcrumb");
        let home_action = tree.actions_mut().register_local(|_ctx| {});
        let products_action = tree.actions_mut().register_local(|_ctx| {});
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({
            "items": ["Home", "Products", "Widget"],
            "current_index": 2,
            "item_actions": [home_action, products_action, null],
            "x": 0.0,
            "y": 0.0,
            "height": 20.0,
        });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("breadcrumb", &node, &props, &mut ctx)
            .expect("breadcrumb dispatch ok");

        assert_eq!(
            ctx.hits.len(),
            2,
            "a HitTestEntry for Home and Products, none for the current page"
        );
        assert_eq!(ctx.hits[0].node, node_id);
        assert_eq!(ctx.hits[0].action, Some(home_action));
        assert_eq!(ctx.hits[1].action, Some(products_action));
        assert!(
            ctx.hits[1].rect.origin.x > ctx.hits[0].rect.origin.x,
            "Products must sit to the right of Home"
        );
    }

    #[test]
    fn badge_overlay_leaves_cursor_y_untouched() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "badge");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({
            "label": "3", "x": 5.0, "y": 10.0, "height": 22.0, "overlay": true,
        });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("badge", &node, &props, &mut ctx)
            .expect("badge dispatch ok");
        assert_eq!(
            ctx.cursor_y, 10.0,
            "an overlay badge must not push the anchor's next sibling down"
        );
    }

    #[test]
    fn badge_overlay_still_paints_the_same_primitives_as_non_overlay() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "badge");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let props_base = serde_json::json!({ "label": "9", "x": 5.0, "y": 10.0 });

        let mut scene_flow = Scene::new(Size::new(400.0, 300.0));
        let mut hits_flow: Vec<HitTestEntry> = Vec::new();
        let text_system = BitmapTextSystem::new();
        let mut ctx_flow = render_ctx(
            &tree,
            &registry,
            &mut scene_flow,
            &theme,
            &mut hits_flow,
            &text_system,
        );
        registry
            .render_custom_node("badge", &node, &props_base, &mut ctx_flow)
            .unwrap();

        let mut props_overlay = props_base.clone();
        props_overlay["overlay"] = serde_json::Value::Bool(true);
        let mut scene_overlay = Scene::new(Size::new(400.0, 300.0));
        let mut hits_overlay: Vec<HitTestEntry> = Vec::new();
        let mut ctx_overlay = render_ctx(
            &tree,
            &registry,
            &mut scene_overlay,
            &theme,
            &mut hits_overlay,
            &text_system,
        );
        registry
            .render_custom_node("badge", &node, &props_overlay, &mut ctx_overlay)
            .unwrap();

        assert_eq!(
            scene_flow.primitives, scene_overlay.primitives,
            "overlay must change layout bookkeeping only, not what's painted"
        );
    }

    // ---- #581: Separator paints a hairline, no hit entry ----

    #[test]
    fn separator_renderer_paints_one_quad_with_no_hit_entry() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "separator");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("separator", &node, &props, &mut ctx)
            .expect("separator dispatch ok");
        assert_eq!(
            ctx.cursor_y, 11.0,
            "default horizontal separator is a 1px-tall hairline"
        );

        assert_eq!(scene.primitives.len(), 1, "exactly one quad, no label");
        assert!(hits.is_empty(), "a separator is not interactive");
    }

    #[test]
    fn vertical_separator_defaults_to_a_tall_thin_rect() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "separator");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "orientation": "vertical", "x": 0.0, "y": 0.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("separator", &node, &props, &mut ctx)
            .expect("separator dispatch ok");

        let Primitive::Quad(quad) = &scene.primitives[0] else {
            panic!("expected a quad primitive")
        };
        assert_eq!(quad.rect.size.width, 1.0);
        assert_eq!(quad.rect.size.height, 100.0);
    }

    // ---- #580: Toggle paints a track+thumb and registers a hit entry ----

    #[test]
    fn toggle_renderer_registers_a_hit_entry_with_no_fixed_action() {
        // The real action depends on which way the toggle is about to
        // flip, which isn't known until a click actually lands — see
        // `ToggleRenderer`'s own doc. `WgpuApp::fire_action` resolves it
        // dynamically instead of reading it off the hit entry.
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "toggle");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "checked": true, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("toggle", &node, &props, &mut ctx)
            .expect("toggle dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(hits.len(), 1, "toggle must register exactly one hit entry");
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(scene.primitives.len(), 2, "toggle paints track and thumb");
        // The track, 32 by 18.4, keeps its quad; the round thumb is a path
        // under `slug`.
        assert!(matches!(
            scene.primitives[0],
            crate::types::Primitive::Quad(_)
        ));
        #[cfg(not(feature = "slug"))]
        assert!(matches!(
            scene.primitives[1],
            crate::types::Primitive::Quad(_)
        ));
        #[cfg(feature = "slug")]
        assert!(matches!(
            scene.primitives[1],
            crate::types::Primitive::VectorPath(_)
        ));
        assert_eq!(
            cursor_y,
            10.0 + theme.toggle().height,
            "toggle must advance the cursor past itself"
        );
    }

    #[test]
    fn toggle_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "toggle");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "checked": false, "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("toggle", &node, &props, &mut ctx)
            .expect("toggle dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled toggle's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn toggle_renderer_paints_a_non_empty_label_and_widens_its_hit_entry() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "toggle");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();

        let mut unlabeled_scene = Scene::new(Size::new(400.0, 300.0));
        let mut unlabeled_hits: Vec<HitTestEntry> = Vec::new();
        {
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut unlabeled_scene,
                &theme,
                &mut unlabeled_hits,
                &text_system,
            );
            registry
                .render_custom_node(
                    "toggle",
                    &node,
                    &serde_json::json!({ "checked": true }),
                    &mut ctx,
                )
                .expect("toggle dispatch ok");
        }

        let mut labeled_scene = Scene::new(Size::new(400.0, 300.0));
        let mut labeled_hits: Vec<HitTestEntry> = Vec::new();
        {
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut labeled_scene,
                &theme,
                &mut labeled_hits,
                &text_system,
            );
            registry
                .render_custom_node(
                    "toggle",
                    &node,
                    &serde_json::json!({ "checked": true, "label": "Airplane Mode" }),
                    &mut ctx,
                )
                .expect("toggle dispatch ok");
        }

        assert!(
            labeled_scene.primitives.iter().any(
                |p| matches!(p, crate::types::Primitive::Text(t) if t.content == "Airplane Mode")
            ),
            "a non-empty label prop must be painted"
        );
        assert!(
            labeled_hits[0].rect.size.width > unlabeled_hits[0].rect.size.width,
            "a labeled toggle's hit entry must widen to cover the label too"
        );
    }

    // ---- #581: Checkbox paints a box (+ indicator) and registers a hit entry ----

    #[test]
    fn checkbox_renderer_registers_a_hit_entry_with_no_fixed_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "checkbox");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "checked": true, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("checkbox", &node, &props, &mut ctx)
            .expect("checkbox dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(
            hits.len(),
            1,
            "checkbox must register exactly one hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(
            cursor_y, 28.0,
            "checkbox must advance the cursor past itself (y + default height 18)"
        );
    }

    #[test]
    fn checkbox_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "checkbox");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "checked": false, "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("checkbox", &node, &props, &mut ctx)
            .expect("checkbox dispatch ok");

        assert_eq!(hits.len(), 1);
        assert!(hits[0].disabled);
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn checkbox_renderer_paints_an_indicator_only_when_checked_or_indeterminate() {
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();

        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "checkbox");
        let node = tree.get(node_id).expect("node").clone();

        let mut unchecked_scene = Scene::new(Size::new(400.0, 300.0));
        let mut unchecked_hits: Vec<HitTestEntry> = Vec::new();
        {
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut unchecked_scene,
                &theme,
                &mut unchecked_hits,
                &text_system,
            );
            registry
                .render_custom_node("checkbox", &node, &serde_json::json!({}), &mut ctx)
                .expect("checkbox dispatch ok");
        }
        assert_eq!(
            unchecked_scene.primitives.len(),
            1,
            "unchecked paints only the box"
        );

        let mut checked_scene = Scene::new(Size::new(400.0, 300.0));
        let mut checked_hits: Vec<HitTestEntry> = Vec::new();
        {
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut checked_scene,
                &theme,
                &mut checked_hits,
                &text_system,
            );
            registry
                .render_custom_node(
                    "checkbox",
                    &node,
                    &serde_json::json!({ "checked": true }),
                    &mut ctx,
                )
                .expect("checkbox dispatch ok");
        }
        assert_eq!(
            checked_scene.primitives.len(),
            2,
            "checked paints the box plus an indicator"
        );
    }

    // ---- #580/#598: SegmentedSelect paints a track+segments and
    // registers a single whole-track hit entry ----

    #[test]
    fn segmented_select_renderer_registers_one_whole_track_hit_entry_with_no_fixed_action() {
        // Unlike one-entry-per-segment, a single whole-track entry is
        // what `dispatch_custom_click` expects to compute the clicked
        // segment's index from (see its own doc).
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "segmented_select");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["EN", "FR", "DE"], "selected": 1, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("segmented_select", &node, &props, &mut ctx)
            .expect("segmented_select dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(
            hits.len(),
            1,
            "segmented_select must register exactly one whole-track hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(
            hits[0].rect.size.width,
            3.0 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
            "default width must cover every option"
        );
        assert!(
            scene.primitives.iter().any(|p| match p {
                crate::types::Primitive::Quad(_) => true,
                #[cfg(feature = "slug")]
                crate::types::Primitive::VectorPath(_)
                | crate::types::Primitive::VectorPathWithBorder { .. } => true,
                _ => false,
            }),
            "segmented_select must paint the track and highlight chrome"
        );
        for label in ["EN", "FR", "DE"] {
            assert!(
                scene
                    .primitives
                    .iter()
                    .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == label)),
                "every option label must be painted, missing {label:?}"
            );
        }
        assert_eq!(
            cursor_y,
            10.0 + crate::components::SEGMENTED_SELECT_HEIGHT_PX,
            "segmented_select must advance the cursor past itself"
        );
    }

    #[test]
    fn segmented_select_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "segmented_select");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["A", "B"], "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("segmented_select", &node, &props, &mut ctx)
            .expect("segmented_select dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled segmented_select's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn segmented_select_renderer_preserves_disabled_palette_and_current_focus_behavior() {
        use crate::theme::SegmentedStyle;
        use crate::types::{CornerRadii, PanelLayout, Point, Rect};

        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "segmented_select");
        let node = tree.get(node_id).unwrap().clone();
        let text = BitmapTextSystem::new();
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            for disabled in [false, true] {
                for focused in [false, true] {
                    let mut scene = Scene::new(Size::new(64.0, 64.0));
                    let mut hits = Vec::new();
                    let mut ctx =
                        render_ctx(&tree, &registry, &mut scene, &theme, &mut hits, &text);
                    ctx.focused_node = focused.then_some(node_id);
                    let props = serde_json::json!({"options":["A","B"],"selected":1,"disabled":disabled,
                        "x":8.0,"y":8.0,"width":48.0,"height":24.0});
                    registry
                        .render_custom_node("segmented_select", &node, &props, &mut ctx)
                        .unwrap();
                    assert_eq!(ctx.cursor_y, 32.0);
                    let base = theme.segmented_select();
                    let factor = if disabled { 0.45 } else { 1.0 };
                    let style = SegmentedStyle {
                        track_fill: base.track_fill.multiply_alpha(factor),
                        track_stroke: base.track_stroke.multiply_alpha(factor),
                        highlight_fill: base.highlight_fill.multiply_alpha(factor),
                        label_idle: base.label_idle.multiply_alpha(factor),
                        label_active: base.label_active.multiply_alpha(factor),
                        ..base
                    };
                    let mut expected = Scene::new(Size::new(64.0, 64.0));
                    let rect = Rect::new(Point::new(8.0, 8.0), Size::new(48.0, 24.0));
                    crate::components::segmented_select(
                        &mut expected,
                        &mut PanelLayout::default(),
                        rect,
                        &["A", "B"],
                        1,
                        &style,
                        |i| i,
                    );
                    // This renderer currently has no additive focus paint. Keep that contract.
                    assert_eq!(scene.primitives, expected.primitives);
                    assert_eq!(hits.len(), 1);
                    assert_eq!(hits[0].rect, rect);
                    assert_eq!(
                        hits[0].corner_radii,
                        CornerRadii::all(base.track_corner_radius)
                    );
                    assert_eq!(hits[0].disabled, disabled);
                    assert_eq!(hits[0].action, None);
                }
            }
        }
    }

    // ---- #581: RadioGroup paints a vertical stack of rows and
    // registers a single whole-group hit entry ----

    #[test]
    fn radio_group_renderer_registers_one_whole_group_hit_entry_with_no_fixed_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "radio_group");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["Small", "Medium", "Large"], "selected": 1, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("radio_group", &node, &props, &mut ctx)
            .expect("radio_group dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(
            hits.len(),
            1,
            "radio_group must register exactly one whole-group hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(
            hits[0].rect.size.height,
            3.0 * crate::components::RADIO_GROUP_ROW_HEIGHT_PX,
            "default height must cover every option"
        );
        for label in ["Small", "Medium", "Large"] {
            assert!(
                scene
                    .primitives
                    .iter()
                    .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == label)),
                "every option label must be painted, missing {label:?}"
            );
        }
        assert_eq!(
            cursor_y,
            10.0 + 3.0 * crate::components::RADIO_GROUP_ROW_HEIGHT_PX,
            "radio_group must advance the cursor past itself"
        );
    }

    #[test]
    fn radio_group_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "radio_group");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["A", "B"], "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("radio_group", &node, &props, &mut ctx)
            .expect("radio_group dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled radio_group's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    // ---- #581: Tabs paints a track+triggers and registers a single
    // whole-bar hit entry, exactly like SegmentedSelect above ----

    #[test]
    fn tabs_renderer_registers_one_whole_bar_hit_entry_with_no_fixed_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "tabs");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({
            "labels": ["Account", "Password"], "selected": 1, "x": 5.0, "y": 10.0
        });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("tabs", &node, &props, &mut ctx)
            .expect("tabs dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(
            hits.len(),
            1,
            "tabs must register exactly one whole-bar hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(
            hits[0].rect.size.width,
            2.0 * crate::components::SEGMENTED_SELECT_SEGMENT_WIDTH_PX,
            "default width must cover every tab"
        );
        for label in ["Account", "Password"] {
            assert!(
                scene
                    .primitives
                    .iter()
                    .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == label)),
                "every tab label must be painted, missing {label:?}"
            );
        }
        assert_eq!(
            cursor_y,
            10.0 + crate::components::SEGMENTED_SELECT_HEIGHT_PX,
            "tabs must advance the cursor past itself"
        );
    }

    #[test]
    fn tabs_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "tabs");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "labels": ["A", "B"], "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("tabs", &node, &props, &mut ctx)
            .expect("tabs dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled tabs bar's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn select_renderer_covers_trigger_and_open_list_in_one_hit_entry_with_no_fixed_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "select");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({
            "options": ["Light", "Dark", "System"], "selected": 1, "open": true,
            "highlighted": 2, "x": 5.0, "y": 10.0
        });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("select", &node, &props, &mut ctx)
            .expect("select dispatch ok");

        assert_eq!(
            hits.len(),
            1,
            "select must register exactly one whole-control hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert_eq!(
            hits[0].rect.size.height,
            crate::components::SELECT_TRIGGER_HEIGHT_PX
                + 3.0 * crate::components::SELECT_OPTION_ROW_HEIGHT_PX,
            "the hit rect must cover the trigger plus all 3 open option rows"
        );
    }

    #[test]
    fn select_renderer_covers_only_the_trigger_while_closed() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "select");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["A", "B"], "selected": 0, "open": false });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("select", &node, &props, &mut ctx)
            .expect("select dispatch ok");

        assert_eq!(
            hits[0].rect.size.height,
            crate::components::SELECT_TRIGGER_HEIGHT_PX
        );
    }

    #[test]
    fn select_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "select");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "options": ["A", "B"], "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("select", &node, &props, &mut ctx)
            .expect("select dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled select's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn textarea_renderer_registers_a_hit_entry_with_no_fixed_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "textarea");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props =
            serde_json::json!({ "value": "hello", "rows": 3, "caret": 5, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("textarea", &node, &props, &mut ctx)
            .expect("textarea dispatch ok");

        assert_eq!(
            hits.len(),
            1,
            "textarea must register exactly one hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None);
        assert!(!hits[0].disabled);
        assert!(
            scene
                .primitives
                .iter()
                .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == "hello")),
            "the value must be painted"
        );
    }

    /// #581 review: an empty `Textarea` must paint its placeholder,
    /// mirroring `text_field_shows_placeholder_only_when_the_value_is_
    /// empty`'s own coverage for `TextField` — and a non-empty one must
    /// not show it at all.
    #[test]
    fn textarea_renderer_shows_its_placeholder_only_when_the_value_is_empty() {
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();

        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "textarea");
        let node = tree.get(node_id).expect("node").clone();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "value": "", "placeholder": "Type here" });
        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("textarea", &node, &props, &mut ctx)
            .expect("textarea dispatch ok");
        assert!(
            scene
                .primitives
                .iter()
                .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == "Type here")),
            "an empty textarea must paint its placeholder"
        );

        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "textarea");
        let node = tree.get(node_id).expect("node").clone();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "value": "hi", "placeholder": "Type here" });
        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("textarea", &node, &props, &mut ctx)
            .expect("textarea dispatch ok");
        assert!(
            !scene
                .primitives
                .iter()
                .any(|p| matches!(p, crate::types::Primitive::Text(t) if t.content == "Type here")),
            "a non-empty textarea must not show its placeholder"
        );
    }

    #[test]
    fn disabled_textarea_uses_the_targets_input_fill_and_dims_its_placeholder_once() {
        assert_disabled_input_composition("textarea");
    }

    #[test]
    fn disabled_command_query_uses_the_targets_input_fill_and_dims_its_placeholder_once() {
        assert_disabled_input_composition("command_query");
    }

    fn assert_disabled_input_composition(type_name: &str) {
        let registry = WgpuRendererRegistry::with_defaults();
        let theme = WgpuTheme::dark();
        let text_system = BitmapTextSystem::new();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, type_name);
        let node = tree.get(node_id).expect("node");
        let props = serde_json::json!({ "placeholder": "Type here", "disabled": true });
        let opaque_card = theme.tokens.card_fill.with_alpha(1.0);

        for (blend_space, backdrop, supports_layers, expected_layer) in [
            (BlendSpace::SrgbDirect, opaque_card, false, false),
            (BlendSpace::Linear, opaque_card, true, false),
            (BlendSpace::Linear, Color::TRANSPARENT, true, true),
        ] {
            let mut scene = Scene::new(Size::new(400.0, 300.0));
            let mut hits = Vec::new();
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut scene,
                &theme,
                &mut hits,
                &text_system,
            );
            ctx.blend_space = blend_space;
            ctx.current_background = backdrop;
            ctx.supports_disabled_layers = supports_layers;
            registry
                .render_custom_node(type_name, node, &props, &mut ctx)
                .expect("input dispatch ok");

            let primitive_opacity = if expected_layer {
                1.0
            } else {
                crate::components::DISABLED_CSS_ALPHA_FACTOR
            };
            let expected_fill = theme
                .input_and_blend_space(false, blend_space, backdrop)
                .fill
                .multiply_alpha(primitive_opacity);
            let expected_placeholder = theme
                .tokens
                .muted_foreground
                .multiply_alpha(primitive_opacity);
            let primitives = &scene.primitives;
            assert!(primitives
                .iter()
                .any(|p| matches!(p, Primitive::Quad(q) if q.fill == expected_fill)));
            assert!(primitives.iter().any(|p| matches!(p, Primitive::Text(t) if t.content == "Type here" && t.style.color == expected_placeholder)));
            if expected_layer {
                assert!(
                    matches!(primitives.first(), Some(Primitive::PushLayer(layer)) if layer.opacity == crate::components::DISABLED_CSS_ALPHA_FACTOR)
                );
                assert!(matches!(primitives.last(), Some(Primitive::PopLayer)));
            } else {
                assert!(!primitives
                    .iter()
                    .any(|p| matches!(p, Primitive::PushLayer(_) | Primitive::PopLayer)));
            }
        }
    }

    #[test]
    fn textarea_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "textarea");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "value": "ab", "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("textarea", &node, &props, &mut ctx)
            .expect("textarea dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled textarea's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);
    }

    #[test]
    fn textarea_renderer_paints_a_caret_only_when_this_node_is_the_focused_text_field() {
        // #581: the caret only shows while this exact node holds the
        // shared `AppTree::focused_text_field` singleton — matching
        // `TextField`'s own focused-only caret contract
        // (`components::textarea`'s own doc).
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "textarea");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let text_system = BitmapTextSystem::new();
        let props = serde_json::json!({ "value": "ab", "caret": 1 });

        let mut unfocused_scene = Scene::new(Size::new(400.0, 300.0));
        let mut unfocused_hits: Vec<HitTestEntry> = Vec::new();
        {
            let mut ctx = render_ctx(
                &tree,
                &registry,
                &mut unfocused_scene,
                &theme,
                &mut unfocused_hits,
                &text_system,
            );
            registry
                .render_custom_node("textarea", &node, &props, &mut ctx)
                .expect("textarea dispatch ok");
        }
        let unfocused_quads = unfocused_scene
            .primitives
            .iter()
            .filter(|p| matches!(p, crate::types::Primitive::Quad(_)))
            .count();
        assert_eq!(unfocused_quads, 1, "box only — no caret while unfocused");

        tree.focus_text_field(node_id);
        let mut focused_scene = Scene::new(Size::new(400.0, 300.0));
        let mut focused_hits: Vec<HitTestEntry> = Vec::new();
        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut focused_scene,
            &theme,
            &mut focused_hits,
            &text_system,
        );
        registry
            .render_custom_node("textarea", &node, &props, &mut ctx)
            .expect("textarea dispatch ok");
        let focused_quads = focused_scene
            .primitives
            .iter()
            .filter(|p| matches!(p, crate::types::Primitive::Quad(_)))
            .count();
        assert_eq!(focused_quads, 2, "box + caret while focused");
    }

    #[test]
    fn slider_renderer_registers_one_whole_track_hit_entry_matching_the_measured_box() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "slider");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props =
            serde_json::json!({ "min": 0.0, "max": 10.0, "value": 5.0, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("slider", &node, &props, &mut ctx)
            .expect("slider dispatch ok");
        let cursor_y = ctx.cursor_y;

        assert_eq!(
            hits.len(),
            1,
            "slider must register exactly one whole-track hit entry"
        );
        assert_eq!(hits[0].node, node_id);
        assert_eq!(hits[0].action, None, "a slider never has an action to fire");
        assert!(!hits[0].disabled);
        assert_eq!(
            hits[0].rect,
            crate::types::Rect::new(crate::types::Point::new(5.0, 10.0), Size::new(200.0, 24.0))
        );
        assert_eq!(
            hits[0].value_rect,
            Some(crate::types::Rect::new(
                crate::types::Point::new(16.0, 19.0),
                Size::new(178.0, 6.0)
            ))
        );
        assert!(
            scene.primitives.iter().any(|p| {
                let height = match p {
                    Primitive::Quad(q) => q.rect.size.height,
                    #[cfg(feature = "slug")]
                    Primitive::VectorPath(path)
                    | Primitive::VectorPathWithBorder { fill: path, .. } => {
                        path.path.bounds.height() * path.scale_px_per_unit
                    }
                    _ => return false,
                };
                (height - 6.0).abs() < 0.01
            }),
            "the retained slider track uses the pinned 6px height"
        );
        assert_eq!(
            cursor_y,
            10.0 + crate::components::SLIDER_HEIGHT_PX,
            "slider must advance the cursor past itself"
        );
    }

    #[test]
    fn slider_at_max_accepts_the_outer_thumb_half_without_stealing_sibling_hits() {
        let mut core = mikui_core::components::Mikui::new();
        let node_id = crate::slider_input::push_custom_slider(
            &mut core,
            None,
            serde_json::json!({"max": 10.0, "value": 10.0}),
            "",
        );
        let tree = core.tree_mut();

        let registry = WgpuRendererRegistry::with_defaults();
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props =
            serde_json::json!({ "min": 0.0, "max": 10.0, "value": 10.0, "x": 5.0, "y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(tree, &registry, &mut scene, &theme, &mut hits, &text_system);
        registry
            .render_custom_node("slider", &node, &props, &mut ctx)
            .expect("slider dispatch ok");

        assert!(crate::pointer::hit_test(&hits, crate::types::Point::new(206.0, 22.0)).is_none());
        let press_x = 200.0;
        let press =
            crate::types::Point::new(press_x, 10.0 + crate::components::SLIDER_HEIGHT_PX * 0.5);

        let click = crate::pointer::hit_test(&hits, press)
            .expect("a press on the outer half of the thumb must register a hit");
        assert_eq!(click.node, node_id);

        let value_rect = click.value_rect.unwrap_or(click.rect);
        crate::pointer::dispatch_custom_click(core.tree_mut(), click.node, value_rect, press);
        let mikui_runtime::NodeKind::Custom { props, .. } = &core.tree().get(node_id).unwrap().kind
        else {
            panic!("expected a Custom node")
        };
        assert_eq!(
            props["value"],
            serde_json::json!(10.0),
            "a press beyond the thumb center must clamp to the real max"
        );
    }

    #[test]
    fn slider_renderer_marks_a_disabled_hit_entry_disabled_with_no_action() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "slider");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "min": 0.0, "max": 10.0, "value": 5.0, "disabled": true });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("slider", &node, &props, &mut ctx)
            .expect("slider dispatch ok");

        assert!(
            hits[0].disabled,
            "a disabled slider's hit entry must block, not activate"
        );
        assert_eq!(hits[0].action, None);

        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        ctx.supports_disabled_layers = true;
        ctx.current_background = Color::TRANSPARENT;
        ctx.focused_node = Some(node_id);
        registry
            .render_custom_node("slider", &node, &props, &mut ctx)
            .unwrap();
        assert!(matches!(
            scene.primitives.as_slice(),
            [Primitive::PushLayer(_), _, _, _, Primitive::PopLayer]
        ));
    }

    // ---- #192: Tooltip renders only when visible, floats over layout ----

    #[test]
    fn tooltip_emits_nothing_when_not_visible() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "tooltip");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({ "content": "Save", "anchor_x": 10.0, "anchor_y": 10.0 });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        registry
            .render_custom_node("tooltip", &node, &props, &mut ctx)
            .expect("tooltip dispatch ok");
        assert!(
            scene.primitives.is_empty(),
            "an invisible tooltip must emit no primitives"
        );
    }

    #[test]
    fn tooltip_paints_and_never_advances_cursor_y_when_visible() {
        let registry = WgpuRendererRegistry::with_defaults();
        let mut tree = AppTree::new();
        let node_id = dummy_custom_node(&mut tree, "tooltip");
        let node = tree.get(node_id).expect("node").clone();
        let theme = WgpuTheme::default();
        let mut scene = Scene::new(Size::new(400.0, 300.0));
        let mut hits: Vec<HitTestEntry> = Vec::new();
        let props = serde_json::json!({
            "visible": true,
            "content": "Save",
            "anchor_x": 100.0,
            "anchor_y": 100.0,
            "anchor_width": 40.0,
            "anchor_height": 20.0,
        });
        let text_system = BitmapTextSystem::new();

        let mut ctx = render_ctx(
            &tree,
            &registry,
            &mut scene,
            &theme,
            &mut hits,
            &text_system,
        );
        let cursor_before = ctx.cursor_y;
        registry
            .render_custom_node("tooltip", &node, &props, &mut ctx)
            .expect("tooltip dispatch ok");
        assert!(
            !ctx.scene.primitives.is_empty(),
            "a visible tooltip must paint its bubble"
        );
        assert_eq!(
            ctx.cursor_y, cursor_before,
            "a tooltip floats over the layout and must never move the cursor"
        );
        assert!(
            ctx.hits.is_empty(),
            "a tooltip must not become hoverable itself"
        );
    }
}
