//! Opt-in AppKit host for retained, single-line text fields.
//!
//! The standalone example owns application policy. This adapter borrows its
//! window and pairs the last presented hit list with the native input session.
use crate::components::{field_text_rect, line_left, shown_x};
use crate::editor_line::EditorLine;
use crate::input_router::appkit::AppKitInputRouter;
use crate::render::{report, AppKitRenderer, LostHandler};
use crate::walker::{walk_app_tree_windowed_with_preedit, PreeditPaint};
use crate::{
    text_field_caret_hit, BlendSpace, HitTestEntry, RenderOutcome, Size, TextEditState, WalkCache,
    WalkOptions, WgpuRendererRegistry, WgpuTheme,
};
use mikui_core::components::view_input::{EditorInput, EditorProjection};
use mikui_core::error::MikuiError;
use mikui_native::appkit::{
    AppKitEvent, AppKitInput, AppKitInputSessionId, AppKitPointerPosition, AppKitTextCaret,
    AppKitTextInputError, AppKitTextState, AppKitWindow, WindowMetrics,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::{FontId, TextSystem};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    extent: (u32, u32),
    scale: f64,
}

impl Geometry {
    fn read(metrics: WindowMetrics) -> Option<Self> {
        let [w, h] = metrics.backing_size.map(|size| size.round() as u32);
        let scale = metrics.scale_factor;
        (w > 0 && h > 0 && scale.is_finite() && scale > 0.0).then_some(Self {
            extent: (w, h),
            scale,
        })
    }

    fn viewport(self, zoom: f64) -> Size {
        let factor = self.scale * zoom;
        Size::new(
            (self.extent.0 as f64 / factor) as f32,
            (self.extent.1 as f64 / factor) as f32,
        )
    }
}

// Keep layout and input paired with the last presented frame, even when
// the surface has already been configured for a different backing size.
#[derive(Default)]
struct Presentation {
    geometry: Option<Geometry>,
    hits: Vec<HitTestEntry>,
    retry_pending: bool,
}

impl Presentation {
    fn begin(&mut self, fresh: bool) -> bool {
        std::mem::take(&mut self.retry_pending) || fresh
    }

    fn finish(
        &mut self,
        fresh: bool,
        outcome: RenderOutcome,
        geometry: Geometry,
        hits: Vec<HitTestEntry>,
    ) -> bool {
        if outcome == RenderOutcome::DeviceLost {
            // The device brings its own next frame.
            self.retry_pending = false;
            return false;
        }
        if outcome != RenderOutcome::Drawn {
            // Only a new invalidation (including reveal, resize or worker
            // wake) earns one follow-up turn. Yield to AppKit between tries.
            self.retry_pending = fresh;
            return false;
        }
        self.geometry = Some(geometry);
        self.hits = hits;
        true
    }
}

struct PrimaryPress {
    session: AppKitInputSessionId,
    background: bool,
}

/// A retained tree, its native editor and the surface presenting it.
/// Intended for text-field forms. Other controls have no action dispatch.
pub struct AppKitTextWindow<'window> {
    window: &'window AppKitWindow,
    input: AppKitInputRouter<'window>,
    renderer: Option<AppKitRenderer<'window>>,
    tree: AppTree,
    registry: WgpuRendererRegistry,
    cache: WalkCache,
    text: Arc<dyn TextSystem>,
    /// Regular face for layout and the native caret (#1197): Lato under
    /// `slug`, the bitmap face otherwise.
    font: FontId,
    #[cfg(feature = "slug")]
    slug_ids: crate::default_fonts::DefaultFontIds,
    preview: Option<Preview>,
    presentation: Presentation,
    zoom: f64,
    primary_press: Option<PrimaryPress>,
    on_graphics_lost: Option<LostHandler>,
    /// The time of the next attempt that a wake is set for.
    wake: Option<Instant>,
}

impl<'window> AppKitTextWindow<'window> {
    /// Mount an initially unfocused form. Layout and input use the same zoom.
    pub fn new(window: &'window AppKitWindow, mut tree: AppTree, ui_scale: f64) -> Self {
        tree.blur_text_field();
        #[cfg(feature = "slug")]
        crate::attach_system_fonts(crate::default_fonts::shared().0.as_ref());
        let mut input = AppKitInputRouter::new(window);
        input.focus_lost();
        Self {
            window,
            input,
            renderer: None,
            tree,
            registry: WgpuRendererRegistry::with_defaults(),
            cache: WalkCache::new(),
            #[cfg(feature = "slug")]
            text: crate::default_fonts::shared().0,
            #[cfg(not(feature = "slug"))]
            text: Arc::new(mikui_text::BitmapTextSystem::new()),
            #[cfg(feature = "slug")]
            font: crate::default_fonts::shared().1.regular,
            #[cfg(not(feature = "slug"))]
            font: FontId::BITMAP,
            #[cfg(feature = "slug")]
            slug_ids: crate::default_fonts::shared().1,
            preview: None,
            presentation: Presentation::default(),
            zoom: if ui_scale.is_finite() && ui_scale > 0.0 {
                ui_scale.clamp(0.5, 3.0)
            } else {
                1.0
            },
            primary_press: None,
            on_graphics_lost: None,
            wake: None,
        }
    }

    /// Be told when the graphics device was lost and no other can be had, or a
    /// new one cannot serve the window. `handler` gets the reason, once.
    /// Without a handler one line goes to stderr.
    #[must_use]
    pub fn on_graphics_lost(mut self, handler: impl FnMut(&str) + 'static) -> Self {
        self.on_graphics_lost = Some(Rc::new(RefCell::new(handler)));
        self
    }

    /// A turn for a lost device: let go of the old one, and see to it that
    /// the frame which asks for the next comes.
    fn watch_device(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        renderer.release_lost_device();
        if let Some(reason) = renderer.take_device_failure() {
            report(self.on_graphics_lost.as_ref(), &reason);
        }
        let now = Instant::now();
        match renderer.redraw_at() {
            // Nothing can be shown: it goes on when the window is shown.
            _ if self.window.is_occluded()
                || Geometry::read(self.window.content_view().metrics()).is_none() => {}
            // A request made before the loop sleeps needs a wake as well.
            Some(at) if at <= now => {
                self.window.request_redraw();
                self.window.wake_for_retry();
            }
            Some(at) if self.wake != Some(at) => {
                self.wake = Some(at);
                self.window.wake_after(at - now);
            }
            _ => {}
        }
    }

    pub fn tree(&self) -> &AppTree {
        &self.tree
    }

    pub fn hit_test_entries(&self) -> &[HitTestEntry] {
        &self.presentation.hits
    }

    /// Configured drawable size in backing pixels.
    pub fn surface_size(&self) -> Option<(u32, u32)> {
        self.renderer.as_ref().map(AppKitRenderer::size)
    }

    #[doc(hidden)]
    pub fn __debug_drawable_timeout_enabled(&self) -> bool {
        self.renderer.as_ref().unwrap().drawable_timeout_enabled()
    }

    /// Drive from AppKitApplication::run. Returns true only after a submitted
    /// and presented frame. No acquisition while idle, closed or occluded.
    pub fn handle(&mut self, event: AppKitEvent<'_>) -> Result<bool, MikuiError> {
        self.watch_device();
        if matches!(event, AppKitEvent::ResignedKey) || !self.window.is_key() {
            self.input.focus_lost();
            self.blur();
        } else {
            if !self.input.session().is_active() {
                self.input.focus_gained();
                self.window.request_redraw();
            }
            if self.tree.focused_text_field().is_some() && self.input.text_input().is_none() {
                self.blur();
            }
            self.drain_edits()?;
        }
        let event = match event {
            AppKitEvent::BeforeWaiting => return self.draw(AppKitRenderer::render),
            AppKitEvent::BeforeDispatch(event) => event,
            _ => return Ok(false),
        };
        let Some(snapshot) = event.snapshot(self.input.session()) else {
            return Ok(false);
        };
        let Some(outcome) = self
            .input
            .route(&snapshot, &self.presentation.hits, self.zoom)
        else {
            return Ok(false);
        };
        match snapshot.input() {
            AppKitInput::PointerButton {
                button: 0,
                pressed,
                position,
            } => {
                self.primary_button(snapshot.session_id(), pressed, position, outcome.click)?;
            }
            AppKitInput::Key {
                pressed: true,
                repeat: false,
                code,
            } if !snapshot.modifiers().command() && self.preview.is_none() => {
                self.key(code, snapshot.modifiers().shift())?;
            }
            _ => {}
        }
        Ok(false)
    }

    fn primary_button(
        &mut self,
        session: AppKitInputSessionId,
        pressed: bool,
        position: AppKitPointerPosition,
        click: Option<crate::ClickHit>,
    ) -> Result<(), MikuiError> {
        // NSWindow also sees chrome and out-of-view drag events. A local
        // background press has no armed node, but still owns its release.
        let [x, y] = position.logical;
        let [w, h] = self.window.content_view().metrics().logical_size;
        let inside = (0.0..w).contains(&x) && (0.0..h).contains(&y);
        if pressed {
            self.primary_press = inside.then_some(PrimaryPress {
                session,
                background: !self.input.router().gesture_owned(),
            });
            return Ok(());
        }
        let Some(press) = self.primary_press.take() else {
            return Ok(());
        };
        if !inside || press.session != session {
            return Ok(());
        }
        if let Some(click) = click {
            self.focus(Some(click.node), Some((x / self.zoom) as f32))?;
        } else if press.background {
            let point = crate::Point::new((x / self.zoom) as f32, (y / self.zoom) as f32);
            if crate::pointer::hit_entry(&self.presentation.hits, point).is_none() {
                self.blur();
            }
        }
        Ok(())
    }

    fn blur(&mut self) {
        // A release after resignation or a keyboard focus transfer cannot
        // act on the replacement editor, even if captured after refocus.
        self.primary_press = None;
        self.input.blur_text_input();
        if end_preview(&mut self.tree, &mut self.preview) {
            self.fire_action_reports();
        }
        if self.tree.blur_text_field() {
            self.window.request_redraw();
        }
    }

    fn key(&mut self, code: u16, shift: bool) -> Result<(), MikuiError> {
        if code == 48 {
            // Tab
            let fields = self
                .presentation
                .hits
                .iter()
                .filter(|hit| {
                    !hit.disabled
                        && matches!(
                            self.tree.get(hit.node).map(|node| &node.kind),
                            Some(NodeKind::TextField(_))
                        )
                })
                .map(|hit| hit.node);
            let current = self.tree.focused_text_field();
            let next = if shift {
                tab_target(fields.rev(), current)
            } else {
                tab_target(fields, current)
            };
            return self.focus(next, None);
        }
        if code == 53 {
            // Escape without marked text
            self.blur();
            return Ok(());
        }
        // Printable text comes only from NSTextInputClient.
        let mut apply: fn(&mut TextEditState, bool) = match code {
            51 => |edit, _| edit.backspace(),
            117 => |edit, _| edit.delete(),
            // Left and Right, which the field's direction settles below.
            123 | 124 => TextEditState::move_left,
            115 => TextEditState::move_home,
            119 => TextEditState::move_end,
            _ => return Ok(()),
        };
        let Some(node) = self.tree.focused_text_field() else {
            return Ok(());
        };
        let Some(mut edit) = field(&self.tree, node) else {
            return Ok(());
        };
        let arrow = matches!(code, 123 | 124);
        let input = EditorInput::Arrow {
            left: code == 123,
            extend: shift,
        };
        // A one-time code moves by slot, with its own rule for the direction.
        if arrow && EditorProjection::edit(&mut self.tree, node, input) {
            let Some(moved) = field(&self.tree, node) else {
                return Ok(());
            };
            edit = moved;
        } else {
            if arrow && !crate::walker::arrow_moves_back(&self.tree, node, code == 123, shift) {
                apply = TextEditState::move_right;
            }
            apply(&mut edit, shift);
        }
        if let Some(session) = self.input.text_input() {
            session
                .update(session.version(), edit.text(), selection(&edit))
                .map_err(input_error)?;
            self.store(node, &edit);
            self.fire_action_reports();
        }
        Ok(())
    }

    fn focus(&mut self, target: Option<NodeId>, x: Option<f32>) -> Result<(), MikuiError> {
        let Some((node, mut edit)) =
            target.and_then(|id| field(&self.tree, id).map(|edit| (id, edit)))
        else {
            self.blur();
            return Ok(());
        };
        let Some(geometry) = self.presentation.geometry else {
            return Ok(());
        };
        let width = geometry.viewport(self.zoom).width;
        if let Some(x) = x {
            if let Some((_, value, caret)) = text_field_caret_hit(
                &self.tree,
                &self.presentation.hits,
                self.text.as_ref(),
                self.font,
                &WgpuTheme::default(),
                width,
                Some(node),
                x,
            ) {
                edit = TextEditState::from_parts(value, caret, None);
            }
        }
        let Some(caret) = self.caret(&self.presentation.hits, node, &edit, width) else {
            return Ok(());
        };
        if self.tree.focused_text_field() == Some(node) && self.preview.is_none() {
            if let Some(session) = self.input.text_input() {
                session
                    .update(session.version(), edit.text(), selection(&edit))
                    .map_err(input_error)?;
            }
        } else {
            self.blur();
            self.input
                .focus_text_input(node, edit.text(), selection(&edit), caret)
                .map_err(input_error)?;
            self.tree.focus_text_field(node);
        }
        self.store(node, &edit);
        Ok(())
    }

    fn store(&mut self, node: NodeId, edit: &TextEditState) {
        self.tree
            .edit_text_field(node, edit.text(), edit.caret(), edit.anchor());
        self.window.request_redraw();
    }

    /// Fire the change handlers that user edits queued.
    fn fire_action_reports(&mut self) {
        while let Some((action, value)) = self.tree.take_action_report() {
            if self.tree.fire_action_with(action, value).is_dirty() {
                self.tree.mark_dirty();
            }
            self.window.request_redraw();
        }
    }

    fn drain_edits(&mut self) -> Result<(), MikuiError> {
        while let Some(routed) = self.input.pending_text_edit() {
            if self.tree.focused_text_field() != Some(routed.node) {
                self.blur();
                break;
            }
            let edit = visible_edit(&routed.edit.state);
            let composing = edit.is_composing();
            if composing {
                show_preview(&mut self.tree, &mut self.preview, routed.node, edit);
                self.window.request_redraw();
            } else {
                self.store(routed.node, &edit);
                end_preview(&mut self.tree, &mut self.preview);
            }
            if !self.input.acknowledge_text_edit(routed.edit.version) {
                return Err(MikuiError::generic("AppKit edit lost its focus generation"));
            }
            self.fire_action_reports();
            if !composing {
                self.follow_tree(routed.node, &routed.edit.state)?;
            }
        }
        Ok(())
    }

    /// The tree can keep other than what was typed, as a number field and a
    /// change handler do. The session is then written from the tree. A queued
    /// edit was made on the old text: it is dropped, as the application does.
    fn follow_tree(&mut self, node: NodeId, native: &AppKitTextState) -> Result<(), MikuiError> {
        if self.tree.focused_text_field() != Some(node) {
            return Ok(());
        }
        let Some(edit) = field(&self.tree, node) else {
            return Ok(());
        };
        let selected = selection(&edit);
        if edit.text() == native.text && selected == native.selection {
            return Ok(());
        }
        let Some(session) = self.input.text_input() else {
            return Ok(());
        };
        match session.update(session.version(), edit.text(), selected.clone()) {
            Ok(_) => Ok(()),
            Err(AppKitTextInputError::PendingEdits | AppKitTextInputError::Composing) => {
                let width = self
                    .presentation
                    .geometry
                    .map(|geometry| geometry.viewport(self.zoom).width);
                let caret =
                    width.and_then(|width| self.caret(&self.presentation.hits, node, &edit, width));
                self.input.blur_text_input();
                if let Some(caret) = caret {
                    self.input
                        .focus_text_input(node, edit.text(), selected, caret)
                        .map_err(input_error)?;
                }
                Ok(())
            }
            Err(error) => Err(input_error(error)),
        }
    }

    fn caret(
        &self,
        hits: &[HitTestEntry],
        node: NodeId,
        edit: &TextEditState,
        width: f32,
    ) -> Option<AppKitTextCaret> {
        let field = self.tree.get(node)?;
        let style = crate::walker::input_group::editor_style(
            &self.tree,
            field,
            width,
            WgpuTheme::default().input_for_viewport(true, width),
        );
        let hit = hits.iter().find(|hit| hit.node == node)?;
        Some(text_caret(
            hit,
            &style,
            self.text.as_ref(),
            self.font,
            edit,
            self.zoom,
            crate::walker::input_group::set_height_ratio(
                &self.tree,
                field,
                self.registry.device_pixel_ratio,
            ),
        ))
    }

    #[doc(hidden)]
    pub fn __debug_application_renderer(&self) -> Option<crate::render::ApplicationRenderer> {
        self.renderer
            .as_ref()
            .map(|renderer| renderer.__debug_application().clone())
    }

    /// Fixture: draw with a presentation of the test's own.
    #[doc(hidden)]
    pub fn __debug_draw_with(
        &mut self,
        render: impl FnOnce(
            &mut AppKitRenderer<'window>,
            &crate::Scene,
            &dyn mikui_text::TextSystem,
        ) -> Result<RenderOutcome, MikuiError>,
    ) -> Result<bool, MikuiError> {
        self.draw(render)
    }

    /// Foreground fixture. Fail one acquisition after layout and surface
    /// configuration without relying on the compositor to starve the pool.
    #[doc(hidden)]
    pub fn __debug_skip_draw(&mut self) -> Result<bool, MikuiError> {
        let mut attempted = false;
        self.draw(|_, _, _| {
            attempted = true;
            Ok(RenderOutcome::Skipped)
        })?;
        Ok(attempted)
    }

    fn draw(
        &mut self,
        render: impl FnOnce(
            &mut AppKitRenderer<'window>,
            &crate::Scene,
            &dyn mikui_text::TextSystem,
        ) -> Result<RenderOutcome, MikuiError>,
    ) -> Result<bool, MikuiError> {
        if self.window.is_occluded() {
            return Ok(false);
        }
        let fresh = self.window.take_redraw_request();
        if !self.presentation.begin(fresh) {
            return Ok(false);
        }
        let Some(geometry) = Geometry::read(self.window.content_view().metrics()) else {
            return Ok(false);
        };
        let viewport = geometry.viewport(self.zoom);
        self.registry
            .set_device_pixel_ratio((geometry.scale * self.zoom) as f32);
        let theme = WgpuTheme::default();
        let focused_node = self.tree.focused_text_field();
        let options = WalkOptions {
            viewport,
            theme,
            text_system: self.text.as_ref(),
            #[cfg(feature = "slug")]
            slug_font_id: Some(self.slug_ids.regular),
            #[cfg(not(feature = "slug"))]
            slug_font_id: None,
            #[cfg(feature = "slug")]
            slug_font_id_bold: Some(self.slug_ids.bold),
            #[cfg(not(feature = "slug"))]
            slug_font_id_bold: None,
            #[cfg(feature = "slug")]
            slug_font_id_medium: Some(self.slug_ids.medium),
            #[cfg(not(feature = "slug"))]
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &Default::default(),
            hovered_node: None,
            armed_node: None,
            focused_node,
            root_backdrop: Some(theme.tokens.surface),
            blend_space: BlendSpace::Linear,
        };
        let preview = focused_node
            .zip(self.preview.as_ref())
            .map(|(node, (_, state))| PreeditPaint {
                node,
                state,
                show_caret: true,
            });
        let (output, _) = walk_app_tree_windowed_with_preedit(
            &mut self.tree,
            &self.registry,
            &options,
            Some(&mut self.cache),
            true,
            preview,
        )?;
        let (width, height) = geometry.extent;
        if self.renderer.is_none() {
            self.renderer = Some(AppKitRenderer::for_appkit(self.window)?);
        }
        let renderer = self.renderer.as_mut().expect("initialized above");
        if renderer.size() != geometry.extent
            || self
                .presentation
                .geometry
                .is_some_and(|old| old.scale != geometry.scale)
        {
            renderer.resize(width, height);
        }
        #[cfg(feature = "slug")]
        {
            renderer.set_slug_font(Some(self.slug_ids.regular));
            renderer.set_slug_font_bold(Some(self.slug_ids.bold));
            renderer.set_slug_font_medium(Some(self.slug_ids.medium));
            renderer.set_text_smoothing(crate::TextSmoothing::Auto);
        }
        let outcome = render(renderer, &output.scene, self.text.as_ref())?;
        if !self
            .presentation
            .finish(fresh, outcome, geometry, output.hit_tests)
        {
            if outcome == RenderOutcome::NeedsReconfigure {
                renderer.resize(width, height);
            }
            if self.presentation.retry_pending {
                self.window.wake_for_retry();
            }
            self.watch_device();
            return Ok(false);
        }
        self.tree.clear_dirty();
        if let Some((node, session)) = focused_node.zip(self.input.text_input()) {
            let committed = field(&self.tree, node);
            let caret = self
                .preview
                .as_ref()
                .map(|(_, edit)| edit)
                .or(committed.as_ref())
                .and_then(|edit| self.caret(&self.presentation.hits, node, edit, viewport.width));
            if let Some(caret) = caret {
                session.set_caret(caret).map_err(input_error)?;
            } else {
                self.blur();
            }
        }
        Ok(true)
    }

    /// Wait for submitted GPU work before diagnostics or teardown.
    pub fn wait_for_gpu(&self) -> Result<(), MikuiError> {
        // A lost device has no work to wait for, and must not be polled.
        if let Some(device) = self
            .renderer
            .as_ref()
            .and_then(|renderer| renderer.device())
        {
            device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: Some(Duration::from_secs(5)),
                })
                .map_err(|e| MikuiError::rendering(e.to_string()))?;
        }
        Ok(())
    }
}

/// Marked text and the field that composes it.
type Preview = (NodeId, TextEditState);

/// Keep marked text out of the field's value, in an open composition.
fn show_preview(
    tree: &mut AppTree,
    preview: &mut Option<Preview>,
    node: NodeId,
    edit: TextEditState,
) {
    tree.begin_text_composition(node);
    let shown = edit
        .composing()
        .filter(|(start, end)| start != end)
        .map(|_| (edit.text(), edit.caret(), edit.anchor()));
    tree.set_text_composition_preedit(node, shown);
    *preview = Some((node, edit));
    tree.mark_dirty();
}

/// The one way to drop the marked text: its composition ends with it.
fn end_preview(tree: &mut AppTree, preview: &mut Option<Preview>) -> bool {
    let Some((node, _)) = preview.take() else {
        return false;
    };
    tree.end_text_composition(node);
    tree.mark_dirty();
    true
}

fn tab_target(mut fields: impl Iterator<Item = NodeId>, current: Option<NodeId>) -> Option<NodeId> {
    let first = fields.next()?;
    if current != Some(first) && !fields.any(|id| Some(id) == current) {
        return Some(first);
    }
    Some(fields.next().unwrap_or(first))
}

pub(crate) fn text_caret(
    hit: &HitTestEntry,
    style: &crate::theme::InputStyle,
    text: &dyn mikui_text::TextSystem,
    font: FontId,
    edit: &TextEditState,
    zoom: f64,
    device_pixel_ratio: Option<f32>,
) -> AppKitTextCaret {
    let rect = field_text_rect(hit.value_box(), style, text, font, device_pixel_ratio);
    let line = EditorLine::measure(text, edit.text(), font, &style.text_style);
    let base = style.text_style.base_direction;
    let left = line_left(rect, line.width(), base);
    let x = shown_x(rect, left + line.x(edit.caret()), base);
    let points = |v: f32| v as f64 * zoom;
    AppKitTextCaret {
        position: [points(x), points(rect.origin.y)],
        size: [zoom, points(rect.size.height.max(1.0))],
    }
}

pub(crate) fn input_error(error: AppKitTextInputError) -> MikuiError {
    MikuiError::generic(format!("AppKit text input: {error:?}"))
}

pub(crate) fn field(tree: &AppTree, node: NodeId) -> Option<TextEditState> {
    match &tree.get(node)?.kind {
        NodeKind::TextField(field) if !field.disabled => Some(TextEditState::from_parts(
            &field.value,
            field.caret,
            field.anchor,
        )),
        _ => None,
    }
}

pub(crate) fn selection(edit: &TextEditState) -> Range<usize> {
    edit.selection()
        .map_or(edit.caret()..edit.caret(), |(a, b)| a..b)
}

// The native state already includes the replacement. Select that exact run
// before applying it as a preview, leaving the committed tree untouched.
pub(crate) fn visible_edit(state: &AppKitTextState) -> TextEditState {
    if let Some(mark) = &state.marked {
        let mut edit = TextEditState::from_parts(&state.text, mark.end, Some(mark.start));
        edit.set_composing_with_cursor_range(
            &state.text[mark.clone()],
            Some((
                state.selection.start - mark.start,
                state.selection.end - mark.start,
            )),
        );
        edit
    } else {
        TextEditState::from_parts(
            &state.text,
            state.selection.end,
            Some(state.selection.start),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_drawable_keeps_presented_hits_and_rearms_on_invalidation() {
        let small = Geometry {
            extent: (427, 269),
            scale: 1.0,
        };
        let large = Geometry {
            extent: (731, 405),
            scale: 1.0,
        };
        let hits = |geometry: Geometry| {
            vec![HitTestEntry {
                node: NodeId::from_raw(1, 0),
                rect: crate::Rect::new(
                    crate::Point::new(32.0, 32.0),
                    Size::new(geometry.viewport(1.0).width - 64.0, 40.0),
                ),
                action: None,
                disabled: false,
                corner_radii: crate::CornerRadii::all(0.0),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            }]
        };
        let mut frame = Presentation::default();
        assert!(!frame.begin(false));
        assert!(frame.begin(true));
        assert!(frame.finish(true, RenderOutcome::Drawn, small, hits(small)));
        let point = crate::Point::new(500.0, 50.0);
        // A lost device takes no retry of its own.
        assert!(frame.begin(true));
        assert!(!frame.finish(true, RenderOutcome::DeviceLost, large, hits(large)));
        assert_eq!(frame.geometry, Some(small));
        assert!(!frame.begin(false));
        for outcome in [RenderOutcome::Skipped, RenderOutcome::NeedsReconfigure] {
            for fresh in [true, false] {
                assert!(frame.begin(fresh));
                assert!(!frame.finish(fresh, outcome, large, hits(large)));
                assert_eq!(frame.geometry, Some(small));
                assert!(crate::hit_test(&frame.hits, point).is_none());
            }
            assert!(!frame.begin(false), "persistent failure must go idle");
        }
        assert!(frame.begin(true));
        assert!(!frame.finish(true, RenderOutcome::Skipped, large, hits(large)));
        // A reveal racing a queued retry still gets its own follow-up.
        assert!(frame.begin(true));
        assert!(!frame.finish(true, RenderOutcome::Skipped, large, hits(large)));
        assert!(frame.begin(false));
        assert!(frame.finish(false, RenderOutcome::Drawn, large, hits(large)));
        assert_eq!(frame.geometry, Some(large));
        assert!(crate::hit_test(&frame.hits, point).is_some());
        assert!(!frame.begin(false));
    }

    #[test]
    fn scale_only_changes_relayout_and_zero_extent_suspends() {
        let mut metrics = WindowMetrics {
            logical_size: [600.0, 360.0],
            backing_size: [1200.0, 720.0],
            scale_factor: 2.0,
            in_live_resize: true,
        };
        let retina = Geometry::read(metrics).unwrap();
        assert_eq!(retina.extent, (1200, 720));
        assert_eq!(retina.viewport(1.5), Size::new(400.0, 240.0));
        metrics.scale_factor = 1.0;
        metrics.logical_size = metrics.backing_size;
        let standard = Geometry::read(metrics).unwrap();
        assert_ne!(standard, retina);
        assert_eq!(standard.viewport(1.5), Size::new(800.0, 480.0));
        for size in [[0.0, 720.0], [1200.0, 0.0]] {
            metrics.backing_size = size;
            assert_eq!(Geometry::read(metrics), None);
        }
    }

    #[test]
    fn tab_starts_at_an_edge_and_wraps_in_both_directions() {
        let a = NodeId::from_raw(1, 0);
        let b = NodeId::from_raw(2, 0);
        let c = NodeId::from_raw(3, 0);
        let order = [a, b, c];
        for (current, forward, reverse) in [(None, a, c), (Some(a), b, c), (Some(c), a, b)] {
            assert_eq!(tab_target(order.into_iter(), current), Some(forward));
            assert_eq!(tab_target(order.into_iter().rev(), current), Some(reverse));
        }
        assert_eq!(tab_target([].into_iter(), None), None);
    }

    #[test]
    fn marked_utf8_replacement_is_painted_once_with_its_selected_clause() {
        let mut document = AppKitTextState {
            text: "a😀中文b".into(),
            marked: Some(5..11),
            selection: 5..8,
        };
        let preview = visible_edit(&document);
        assert_eq!(preview.text(), document.text);
        assert_eq!(preview.composing(), Some((5, 11)));
        assert_eq!(preview.composing_selection(), Some((5, 8)));
        assert_eq!(preview.caret(), 8);
        document.marked = None;
        let committed = visible_edit(&document);
        assert!(!committed.is_composing());
        assert_eq!(selection(&committed), document.selection);
        document.selection = 11..11;
        assert_eq!(selection(&visible_edit(&document)), 11..11);
    }

    #[test]
    fn a_confirm_commits_the_marked_range_where_it_is_shown() {
        let mut tree = AppTree::new();
        let node = tree
            .push_text_field(tree.root(), "Rocket", "", "", false, false, None)
            .unwrap();
        let mut preview = None;
        let state = AppKitTextState {
            text: "R東ket".into(),
            marked: Some(1..4),
            selection: 4..4,
        };
        show_preview(&mut tree, &mut preview, node, visible_edit(&state));
        assert!(tree.confirm_text_composition(node));
        assert_eq!(field(&tree, node).unwrap().text(), "R東ket");
        assert_eq!(field(&tree, node).unwrap().caret(), 4);
    }

    #[test]
    fn marked_text_opens_a_composition_that_ends_with_it() {
        let mut tree = AppTree::new();
        let node = tree
            .push_text_field(tree.root(), "Rocket", "", "", false, false, None)
            .unwrap();
        let mut preview = None;
        let state = AppKitTextState {
            text: "Rocket東京".into(),
            marked: Some(6..12),
            selection: 12..12,
        };
        show_preview(&mut tree, &mut preview, node, visible_edit(&state));
        assert!(tree.is_composing(node));
        assert!(!tree.set_text_field_value(node, "Tokyo", 5, None));
        assert!(end_preview(&mut tree, &mut preview));
        assert!(!tree.is_composing(node));
        assert_eq!(field(&tree, node).unwrap().text(), "Tokyo");
        assert!(!end_preview(&mut tree, &mut preview));
    }
}
