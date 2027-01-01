//! The browser Canvas projection of the retained Combobox editor and popup.
use mikui_core::components::combobox::{self, Interaction, Snapshot, TYPE_NAME};
use mikui_core::components::{Combobox, Mikui};
use mikui_core::geometry as geo;
use mikui_graphics::editor_line::EditorLine;
use mikui_graphics::line_left;
use mikui_graphics::scene::{Quad, Stroke, Text};
use mikui_graphics::theme::InputStyle;
use mikui_graphics::types::{rect_contains_rounded, Color, CornerRadii, FontWeight, TextAlign};
use mikui_graphics::walker::RoundedClipChain;
use mikui_graphics::BlendSpace;
use mikui_graphics::{FieldPaint, HitTestEntry, NodeLayout, Point, Rect, Scene, Size, WgpuTheme};
use mikui_runtime::reconcile::reconcile_node;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, Direction, NodeId, NodeKind};
use mikui_text::bidi::BaseDirection;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Option(usize),
    Remove(usize),
    Toggle,
    Backdrop,
}

#[derive(Clone)]
struct Control {
    editor: NodeId,
    target: Target,
    rect: Rect,
    rounded_clip: Option<RoundedClipChain>,
    /// The Combobox as it was painted. A press is for that one only.
    revision: Option<u64>,
}

fn revision(tree: &AppTree, editor: NodeId) -> Option<u64> {
    tree.subtree_revision(tree.get(editor)?.parent?)
}

impl Control {
    fn contains(&self, point: Point) -> bool {
        mikui_graphics::rect_contains(self.rect, point)
            && self.rounded_clip.as_ref().is_none_or(|clips| {
                clips
                    .iter()
                    .all(|&(clip, radii)| rect_contains_rounded(clip, radii, point))
            })
    }
}

#[derive(Default)]
pub(super) struct Comboboxes {
    projected: Option<(NodeId, String)>,
    controls: Vec<Control>,
    popup: Option<(NodeId, Rect)>,
    press: Option<(i32, NodeId, Target, Option<u64>)>,
    scroll_index: usize,
    reveal: bool,
    queries: Vec<(NodeId, FieldPaint)>,
    // The place of the highlight among the rows, as last painted.
    highlight: Option<usize>,
}

/// The focused editor's caret and composition, for the combobox text that
/// stands in for the editor's own.
pub(super) struct EditorCaret {
    pub node: NodeId,
    pub text: String,
    pub position: usize,
    /// Whether the blink shows it now.
    pub visible: bool,
    pub composing: Option<(usize, usize)>,
    /// Where the painted caret is: the walk's answer on the way in, replaced
    /// where the combobox covers the editor.
    pub rect: Option<Rect>,
}

pub(super) struct Paint<'a> {
    pub cursor: Option<Point>,
    pub blend: BlendSpace,
    pub scene: &'a mut Scene,
    pub theme: &'a WgpuTheme,
    pub system: &'a dyn mikui_text::TextSystem,
    pub font: mikui_text::FontId,
    /// The width the walk resolved the fields' styles for.
    pub width: f32,
    /// The text of the editor being painted over, as its own field has it, and
    /// its placeholder's colour.
    pub own: Option<(InputStyle, Color)>,
    pub caret: Option<EditorCaret>,
    /// What was painted for each editor that stands in for its own.
    pub queries: Vec<(NodeId, FieldPaint)>,
}

impl Paint<'_> {
    fn fill(&self, fill: mikui_style::element::Paint, backdrop: Color) -> Color {
        mikui_graphics::css_fill(
            mikui_graphics::paint_color(fill, self.theme),
            backdrop,
            self.blend,
        )
    }

    /// The pointer is over `bounds`, a part of the control `hit` drew.
    fn hovers(&self, hit: &HitTestEntry, bounds: Rect) -> bool {
        self.cursor.is_some_and(|point| {
            let rect = bounds.intersect(editor_clip(hit));
            point.x >= rect.origin.x
                && point.x < rect.width_end()
                && point.y >= rect.origin.y
                && point.y < rect.height_end()
        })
    }

    fn text_width(&self, content: &str, size: f32) -> f32 {
        let spec = mikui_text::LayoutSpec {
            font_id: self.font,
            font_size_px: size,
            ..Default::default()
        };
        self.system
            .layout(content, &spec, None)
            .iter()
            .flat_map(|run| {
                run.glyphs
                    .iter()
                    .map(|glyph| run.origin_x_px + glyph.x_px + glyph.x_advance_px)
            })
            .fold(0.0, f32::max)
    }

    /// The editor's caret is under what is painted next.
    fn cover(&mut self, editor: NodeId) {
        if let Some(caret) = self.caret.as_mut().filter(|caret| caret.node == editor) {
            caret.rect = None;
        }
    }

    /// Resolve [`Paint::own`] for `editor`.
    fn resolve(&mut self, tree: &AppTree, editor: NodeId) {
        self.own =
            mikui_graphics::covered_field_style(self.theme, tree, editor, self.width, self.blend);
    }

    /// Paint the text that stands in for `editor`'s own, on one line centred
    /// on `slot`, whose height is not used.
    fn query(&mut self, editor: NodeId, slot: Rect, value: &str, placeholder: &str, rtl: bool) {
        let Some((input, muted)) = &self.own else {
            return;
        };
        let muted = *muted;
        // While it composes, the editor's own text is the one to show.
        let own = self
            .caret
            .as_ref()
            .filter(|caret| caret.node == editor && caret.composing.is_some())
            .map(|caret| caret.text.clone());
        let value = own.as_deref().unwrap_or(value);
        let text = stand_in(input, slot, rtl);
        let bounds = text.text_rect;
        let mut painted = text;
        let shown = if value.is_empty() {
            let style = mikui_graphics::types::TextStyle {
                color: muted,
                ..painted.text
            };
            painted.placeholder = Some(style);
            (placeholder, style)
        } else {
            (value, painted.text)
        };
        let size = painted.text.font_size_px;
        self.scene.push_clip(bounds);
        self.scene.text(Text {
            rect: bounds,
            content: shown.0.to_owned(),
            style: shown.1,
        });
        if let Some(caret) = self.caret.as_ref().filter(|caret| caret.node == editor) {
            let (position, visible, composing) = (caret.position, caret.visible, caret.composing);
            let limit = (bounds.size.width - 1.0).max(0.0);
            // How far a byte of the text is from the edge the text starts at.
            let offset = |byte: usize| {
                let prefix = value.get(..byte.min(value.len()))?;
                Some(self.text_width(prefix, size).min(limit))
            };
            // Text laid out in clusters or right to left shows in another
            // order than it is typed in, so a prefix of it does not say where
            // anything is.
            let line = query_line(self.system, self.font, &painted.text, value);
            let line = Some(&line).filter(|line| rtl || line.in_clusters());
            // `x` of a mark `width` wide, inside the box. `x` is from the
            // line's start, where `label` aligns it.
            let at = |line: &EditorLine<'_>, x: f32, width: f32| {
                let left = line_left(bounds, line.width(), base_direction(rtl));
                if rtl {
                    (left + x)
                        .min(bounds.width_end() - width)
                        .max(bounds.origin.x)
                } else {
                    left + x.min(limit)
                }
            };
            let underlines: Vec<Rect> = composing
                .and_then(|(start, end)| {
                    if let Some(line) = line {
                        value.get(start..end)?;
                        return Some(
                            line.spans(start, end)
                                .into_iter()
                                .map(|(left, right)| {
                                    let width = (right - left).max(size * 0.125);
                                    let x = at(line, left, width);
                                    rect(x, bounds.height_end() - 1.0, width, 1.0)
                                })
                                .collect(),
                        );
                    }
                    let (start, end) = (offset(start)?, offset(end)?);
                    let width = (end - start).max(size * 0.125);
                    let x = bounds.origin.x + start;
                    Some(vec![rect(x, bounds.height_end() - 1.0, width, 1.0)])
                })
                .unwrap_or_default();
            let bar = offset(position).map(|offset| {
                let x = match line {
                    Some(line) => value
                        .get(..position)
                        .map_or(bounds.origin.x, |_| at(line, line.x(position), 1.0)),
                    None => bounds.origin.x + offset,
                };
                rect(x, bounds.origin.y, 1.0, bounds.size.height)
            });
            let ink = painted.caret;
            for underline in underlines {
                box_fill(self.scene, underline, ink, 0.0, None);
            }
            if let Some(bar) = bar.filter(|_| visible) {
                box_fill(self.scene, bar, ink, 0.0, None);
            }
            painted.caret_rect = bar;
            let shown = bar.and_then(|bar| mikui_graphics::painted_rect(self.scene, bar));
            if let Some(caret) = self.caret.as_mut() {
                caret.rect = shown;
            }
        }
        self.scene.pop_clip();
        self.queries.push((editor, painted));
    }
}

fn base_direction(rtl: bool) -> BaseDirection {
    if rtl {
        BaseDirection::Rtl
    } else {
        BaseDirection::Ltr
    }
}

/// What the field's `input` style paints in one line centred on `slot`.
fn stand_in(input: &InputStyle, slot: Rect, rtl: bool) -> FieldPaint {
    let line = input.text_style.line_height_px;
    let top = slot.origin.y + (slot.size.height - line) / 2.0;
    FieldPaint {
        text: mikui_graphics::types::TextStyle {
            color: input.text_color,
            align: align(rtl),
            base_direction: base_direction(rtl),
            ..input.text_style
        },
        caret: input.caret_color,
        placeholder: None,
        text_rect: rect(slot.origin.x, top, slot.size.width, line),
        caret_rect: None,
    }
}

fn align(rtl: bool) -> TextAlign {
    if rtl {
        TextAlign::End
    } else {
        TextAlign::Start
    }
}

/// The line of text that stands in for an editor's own.
fn query_line<'a>(
    system: &dyn mikui_text::TextSystem,
    font: mikui_text::FontId,
    style: &mikui_graphics::types::TextStyle,
    value: &'a str,
) -> EditorLine<'a> {
    let style = mikui_graphics::types::TextStyle {
        align: TextAlign::Start,
        ..*style
    };
    EditorLine::measure(system, value, font, &style)
}

fn editor_parent(tree: &AppTree, editor: NodeId) -> Option<(NodeId, &serde_json::Value)> {
    let node = tree.get(editor)?;
    if !matches!(node.kind, NodeKind::TextField(_)) {
        return None;
    }
    let parent = tree.get(node.parent?)?;
    let NodeKind::Custom { type_name, props } = &parent.kind else {
        return None;
    };
    (type_name == TYPE_NAME).then_some((parent.id, props))
}

pub(super) fn is_editor(tree: &AppTree, editor: NodeId) -> bool {
    editor_parent(tree, editor).is_some()
}

pub(super) fn is_disabled_editor(tree: &AppTree, editor: NodeId) -> bool {
    editor_parent(tree, editor).is_some_and(|(_, props)| props["disabled"] == true)
}

fn owner(tree: &AppTree, editor: NodeId) -> Option<(NodeId, Snapshot)> {
    let (parent, props) = editor_parent(tree, editor)?;
    Some((parent, Snapshot::from_props(props)?))
}

fn project(tree: &mut AppTree, editor: NodeId, state: &Snapshot, select: bool) {
    // This runs for every frame. The old text must not be held for the end of
    // a composition; the frame after it projects.
    if tree.is_composing(editor) {
        tree.set_text_field_presentation(editor, &state.placeholder, state.disabled);
        tree.set_text_field_invalid(editor, state.appearance.invalid);
        return;
    }
    let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
        return;
    };
    let value = state.display();
    let (caret, anchor) = if select {
        (value.len(), Some(0))
    } else if field.value == value {
        (field.caret, field.anchor)
    } else {
        (value.len(), None)
    };
    tree.set_text_field_state(
        editor,
        value,
        caret,
        anchor,
        &state.placeholder,
        state.disabled,
    );
    tree.set_text_field_invalid(editor, state.appearance.invalid);
}

/// The tree of a view that returns `next`. Lowering can drop captured values, so
/// it happens before the canvas is borrowed.
pub(super) fn lower(next: Combobox) -> Option<AppTree> {
    Some(Mikui::new().child(next).into_parts().0)
}

/// Make the Combobox `id` equal to the lowered `spare`, as a run of its view
/// does. Its text field is not the view's and stays; the next frame projects the
/// new state. A refused `spare` stays with the caller, to be dropped later.
pub(super) fn run_again(
    tree: &mut AppTree,
    id: NodeId,
    spare: &mut Option<AppTree>,
    retired: &mut Retired,
) -> Result<(), String> {
    if combobox::options(tree, id).is_none() {
        return Err(format!("{id:?} is no live Combobox of this canvas"));
    }
    let spare = spare.take().expect("a lowered view");
    let next = spare.get(spare.root()).expect("a root").children[0];
    reconcile_node(tree, id, spare, next, retired)
        .map(|_| ())
        .map_err(|error| format!("the Combobox cannot be updated: {error:?}"))
}

impl Comboboxes {
    pub(super) fn prepare(&mut self, tree: &mut AppTree, focused: Option<NodeId>) {
        let combos: Vec<_> = tree
            .nodes()
            .filter_map(|node| {
                let NodeKind::Custom { type_name, props } = &node.kind else {
                    return None;
                };
                if type_name != TYPE_NAME {
                    return None;
                }
                Some((node.id, Snapshot::from_props(props)?))
            })
            .collect();
        let prior = self.projected.take();
        for (id, mut state) in combos {
            let editor = match tree.get(id).map(|node| node.children.as_slice()) {
                Some([editor]) => *editor,
                Some([]) => {
                    let editor = tree
                        .push_text_field(id, "", "", "w-full h-8", false, false, None)
                        .expect("combobox editor");
                    // The view has no such child, and must not remove it.
                    tree.set_added_by_renderer(editor);
                    editor
                }
                _ => continue,
            };
            let composing = tree.is_composing(editor);
            // A program's text that a composition's end showed is not typing.
            let held = (!composing)
                .then(|| tree.take_shown_held_text(editor))
                .flatten();
            let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
                continue;
            };
            let previous = prior.as_ref().filter(|(node, _)| *node == editor);
            let current = focused == Some(editor) && !state.disabled;
            // The composing text filters after the end, against the text that
            // was projected before it.
            if composing && current {
            } else if current
                && previous.is_some_and(|(_, projected)| projected != &field.value)
                && held.as_ref() != Some(&field.value)
            {
                let value = field.value.clone();
                if let Some((filtered, _)) =
                    combobox::interact(tree, id, Interaction::Filter(&value))
                {
                    state = filtered;
                    self.reveal = true;
                }
            } else if !current && state.model.is_open() {
                // Disabled nodes reject all interactions, including Dismiss.
                if state.disabled {
                    if let Some(NodeKind::Custom { props, .. }) =
                        tree.get(id).map(|node| &node.kind)
                    {
                        let mut closed = props.clone();
                        closed["open"] = false.into();
                        tree.set_custom_props(id, &closed);
                    }
                    state.model.close();
                } else if let Some((closed, _)) = combobox::interact(tree, id, Interaction::Dismiss)
                {
                    state = closed;
                }
            }
            project(
                tree,
                editor,
                &state,
                current && previous.is_none() && !state.model.is_open(),
            );
            if current {
                let shown = previous.filter(|_| composing);
                let shown = shown.map_or(state.display(), |(_, shown)| shown);
                self.projected = Some((editor, shown.to_owned()));
            }
        }
    }

    fn act(&mut self, tree: &mut AppTree, editor: NodeId, interaction: Interaction<'_>) -> bool {
        let Some((id, _)) = owner(tree, editor) else {
            return false;
        };
        let Some((state, action)) = combobox::interact(tree, id, interaction) else {
            return false;
        };
        project(tree, editor, &state, !state.model.is_open());
        if !tree.is_composing(editor) {
            self.projected = Some((editor, state.display().to_owned()));
        }
        self.reveal = true;
        if let Some(action) = action {
            tree.fire_action(action);
        }
        true
    }

    pub(super) fn open(&mut self, tree: &mut AppTree, editor: NodeId) -> bool {
        self.act(tree, editor, Interaction::Open)
    }

    /// Open the closed popup of `editor`, the one place where its text shows.
    pub(super) fn open_popup(&mut self, tree: &mut AppTree, editor: NodeId) -> bool {
        let closed = owner(tree, editor)
            .is_some_and(|(_, state)| state.appearance.popup && !state.model.is_open());
        closed && self.open(tree, editor)
    }

    pub(super) fn key(&mut self, tree: &mut AppTree, editor: NodeId, key: &str) -> bool {
        let Some((_, state)) = owner(tree, editor) else {
            return false;
        };
        let interaction = match key {
            "ArrowDown" => Interaction::Next,
            "ArrowUp" => Interaction::Previous,
            "Enter" if state.model.is_open() => Interaction::Confirm,
            "Enter" if state.appearance.popup => Interaction::Open,
            "Escape" if state.model.is_open() => Interaction::Dismiss,
            "Backspace" if state.appearance.multiple && state.display().is_empty() => {
                let Some(&last) = state.values.last() else {
                    return false;
                };
                Interaction::Remove(last)
            }
            _ => return false,
        };
        self.act(tree, editor, interaction)
    }

    fn control_at(&self, point: Point) -> Option<Control> {
        let popup = self
            .popup
            .filter(|(_, rect)| mikui_graphics::rect_contains(*rect, point));
        self.controls
            .iter()
            .rev()
            .find(|control| {
                control.contains(point)
                    && popup.is_none_or(|(editor, _)| {
                        editor == control.editor && matches!(control.target, Target::Option(_))
                    })
            })
            .cloned()
            .or_else(|| {
                popup.map(|(editor, rect)| Control {
                    editor,
                    rect,
                    target: Target::Backdrop,
                    rounded_clip: None,
                    revision: None,
                })
            })
    }

    /// Whether an open popup is painted at `point`.
    pub(super) fn covers(&self, point: Point) -> bool {
        self.popup
            .is_some_and(|(_, rect)| mikui_graphics::rect_contains(rect, point))
    }

    /// Closes the open popup and leaves the focus where it is.
    pub(super) fn dismiss(&mut self, tree: &mut AppTree) {
        if let Some((editor, _)) = self.popup {
            self.act(tree, editor, Interaction::Dismiss);
        }
    }

    pub(super) fn press(&mut self, cursor: Point, pointer: i32) -> bool {
        if self.press.is_some() {
            return true;
        }
        let Some(control) = self.control_at(cursor) else {
            return false;
        };
        self.press = Some((pointer, control.editor, control.target, control.revision));
        true
    }

    pub(super) fn release(
        &mut self,
        tree: &mut AppTree,
        cursor: Point,
        pointer: i32,
    ) -> Option<Option<NodeId>> {
        let (pressed_pointer, editor, target, pressed) = self.press?;
        if pressed_pointer != pointer {
            return Some(None);
        }
        self.press = None;
        let current = self
            .control_at(cursor)
            .is_some_and(|control| control.target == target && control.editor == editor);
        if !current || revision(tree, editor) != pressed {
            return Some(None);
        }
        let Some((_, state)) = owner(tree, editor) else {
            return Some(None);
        };
        let interaction = match target {
            Target::Option(index) => Interaction::Choose(index),
            Target::Remove(index) => Interaction::Remove(index),
            Target::Toggle if state.appearance.clearable && state.model.value().is_some() => {
                Interaction::Clear
            }
            Target::Toggle if state.model.is_open() => Interaction::Dismiss,
            Target::Toggle => Interaction::Open,
            Target::Backdrop => return Some(None),
        };
        self.act(tree, editor, interaction);
        Some(Some(editor))
    }

    pub(super) fn cancel(&mut self, pointer: i32) {
        if self.press.is_some_and(|(active, ..)| active == pointer) {
            self.press = None;
        }
    }

    pub(super) fn wheel(&mut self, cursor: Point, delta: f32) -> bool {
        if !self
            .popup
            .is_some_and(|(_, rect)| mikui_graphics::rect_contains(rect, cursor))
        {
            return false;
        }
        let rows = (delta.abs() / 30.0).ceil().max(1.0) as usize;
        self.scroll_index = if delta > 0.0 {
            self.scroll_index.saturating_add(rows)
        } else {
            self.scroll_index.saturating_sub(rows)
        };
        true
    }

    pub(super) fn paint(
        &mut self,
        tree: &AppTree,
        hits: &[&HitTestEntry],
        focus: Option<NodeId>,
        paint: &mut Paint<'_>,
        viewport: Rect,
        unobscured: impl Fn(NodeId, Rect) -> bool,
    ) {
        self.controls.clear();
        self.popup = None;
        paint.queries.clear();
        let mut popup = None;
        for &hit in hits {
            let Some((combobox, state)) = owner(tree, hit.node) else {
                continue;
            };
            let clip = editor_clip(hit);
            if !nonempty(clip) || !unobscured(hit.node, clip) {
                continue;
            }
            let rtl = tree.direction(hit.node) == Direction::Rtl;
            if state.appearance.nova {
                paint.scene.push_clip(clip);
                let rounded = hit.rounded_clip.as_deref().map_or(&[][..], Vec::as_slice);
                for &(rect, radii) in rounded {
                    paint.scene.push_clip_rounded(rect, radii);
                }
                let tone = tree
                    .presentation::<mikui_style::element::ActionHover>(combobox)
                    .filter(|_| !state.disabled)
                    .copied();
                paint.resolve(tree, hit.node);
                self.paint_controls(paint, hit, &state, tone, rtl, focus == Some(hit.node));
                for _ in 0..=rounded.len() {
                    paint.scene.pop_clip();
                }
            }
            let anchor = clip.intersect(viewport);
            if focus == Some(hit.node) && state.model.is_open() && nonempty(anchor) {
                popup = Some((
                    NodeLayout {
                        node: hit.node,
                        rect: hit.rect,
                    },
                    state,
                    rtl,
                ));
            }
        }
        if let Some((anchor, state, rtl)) = popup {
            paint.resolve(tree, anchor.node);
            self.paint_popup(paint, anchor, &state, rtl, viewport, unobscured);
        }
        self.queries = std::mem::take(&mut paint.queries);
        for control in &mut self.controls {
            control.revision = revision(tree, control.editor);
        }
    }

    /// The caret offset at `x` in the text that stands in for `editor`'s own,
    /// as next to chips; `None` where the editor paints its own.
    #[allow(clippy::too_many_arguments)] // a hit test's geometry, as `text_field_caret_hit`
    pub(super) fn caret_at(
        &self,
        tree: &AppTree,
        system: &dyn mikui_text::TextSystem,
        font: mikui_text::FontId,
        editor: NodeId,
        x: f32,
        // The character under `x`, for a double click, not the nearest caret.
        word: bool,
    ) -> Option<usize> {
        let painted = &self.queries.iter().rfind(|(node, _)| *node == editor)?.1;
        let bounds = painted.text_rect;
        let NodeKind::TextField(field) = &tree.get(editor)?.kind else {
            return None;
        };
        let line = query_line(system, font, &painted.text, &field.value);
        let left = line_left(bounds, line.width(), painted.text.base_direction);
        Some(if word {
            line.character_at(x - left)
        } else {
            line.caret_at(x - left)
        })
    }

    /// The text painted over covered editors in the last frame.
    pub(super) fn painted(&self) -> &[(NodeId, FieldPaint)] {
        &self.queries
    }

    pub(super) fn debug(&self, tree: &AppTree, layouts: &[NodeLayout]) -> String {
        let rects = |rect: Rect| serde_json::json!({"x": rect.origin.x,"y":rect.origin.y,"width":rect.size.width,"height":rect.size.height});
        let data: Vec<_> = layouts.iter().filter_map(|layout| {
            let (_, state) = owner(tree, layout.node)?;
            let actions: Vec<_> = self.controls.iter().filter(|control| control.editor == layout.node).filter_map(|control| {
                let label = match control.target {
                    Target::Toggle if state.appearance.popup => state.label.clone(),
                    Target::Toggle | Target::Remove(_) => String::new(),
                    _ => return None,
                };
                Some(serde_json::json!({"label":label,"bounds":rects(control.rect)}))
            }).collect();
            let rows: Vec<_> = self.controls.iter().filter_map(|control| {
                if control.editor != layout.node { return None; }
                let Target::Option(index) = control.target else { return None; };
                Some(serde_json::json!({"title":state.model.items()[index].label(),"bounds":rects(control.rect),
                    "group":state.group(index),"description":state.description(index)}))
            }).collect();
            let panel = self.popup.filter(|(editor, _)| *editor == layout.node);
            Some(serde_json::json!({"panel":panel.map(|(_, rect)| rects(rect)),"bounds":rects(layout.rect),"rows":rows,"actions":actions,"open":state.model.is_open(),
                "input":state.display(),"query":state.model.query(),"values":state.values,
                "active":state.model.selected_index(),"value":state.model.value(),"disabled":state.disabled,
                "rtl":tree.direction(layout.node)==Direction::Rtl,
                "selectedTitle":state.model.value().map(|index|state.model.items()[index].label())}))
        }).collect();
        serde_json::to_string(&data).unwrap_or_default()
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(width, height))
}

fn nonempty(rect: Rect) -> bool {
    rect.size.width > 0.0 && rect.size.height > 0.0
}

fn editor_clip(hit: &HitTestEntry) -> Rect {
    hit.rect.intersect(hit.clip_rect.unwrap_or(hit.rect))
}

fn box_fill(scene: &mut Scene, bounds: Rect, fill: Color, radius: f32, stroke: Option<Color>) {
    scene.quad(Quad {
        rect: bounds,
        fill,
        corner_radii: CornerRadii::all(radius),
        stroke: stroke.map(|color| Stroke { color, width: 1.0 }),
    });
}

fn label(
    scene: &mut Scene,
    theme: &WgpuTheme,
    bounds: Rect,
    content: &str,
    color: Color,
    font_size_px: f32,
    rtl: bool,
) {
    scene.text(Text {
        rect: bounds,
        content: content.to_owned(),
        style: mikui_graphics::types::TextStyle {
            font_size_px,
            line_height_px: bounds.size.height,
            align: align(rtl),
            weight: FontWeight::Regular,
            color,
            base_direction: base_direction(rtl),
            ..theme.body_style()
        },
    });
}

impl Comboboxes {
    fn register_chrome(&mut self, hit: &HitTestEntry, rect: Rect, target: Target) {
        let rect = rect.intersect(editor_clip(hit));
        if nonempty(rect) && !hit.disabled {
            self.controls.push(Control {
                editor: hit.node,
                rect,
                target,
                rounded_clip: hit.rounded_clip.clone(),
                revision: None,
            });
        }
    }

    fn paint_controls(
        &mut self,
        paint: &mut Paint<'_>,
        hit: &HitTestEntry,
        state: &Snapshot,
        tone: Option<mikui_style::element::ActionHover>,
        rtl: bool,
        focused: bool,
    ) {
        let editor = hit.node;
        let bounds = hit.rect;
        let theme = paint.theme;
        let inset = 4.0;
        let text_top = bounds.origin.y + 5.0;
        let panel = theme.tokens.surface;
        let ink = theme.tokens.body_foreground;
        let muted = theme.tokens.muted_foreground;
        let inner = rect(
            bounds.origin.x + 2.0,
            bounds.origin.y + 2.0,
            (bounds.size.width - 4.0).max(0.0),
            (bounds.size.height - 4.0).max(0.0),
        );
        if state.appearance.multiple
            || state.appearance.popup
            || state.appearance.leading_icon.is_some()
        {
            box_fill(paint.scene, inner, panel, 5.0, None);
            paint.cover(editor);
        }
        if state.appearance.multiple {
            let mut used = inset;
            for &index in &state.values {
                let Some(item) = state.model.items().get(index) else {
                    continue;
                };
                let width =
                    (paint.text_width(item.label(), 12.0) + 24.0).min(bounds.size.width - used);
                if width < 26.0 {
                    break;
                }
                let left = if rtl {
                    bounds.width_end() - used - width
                } else {
                    bounds.origin.x + used
                };
                box_fill(
                    paint.scene,
                    rect(left, text_top, width, 22.0),
                    theme.tokens.muted,
                    4.0,
                    None,
                );
                let text_x = if rtl { left + 18.0 } else { left + 6.0 };
                label(
                    paint.scene,
                    theme,
                    rect(text_x, text_top, width - 22.0, 22.0),
                    item.label(),
                    ink,
                    12.0,
                    rtl,
                );
                let x = if rtl { left + 4.0 } else { left + width - 14.0 };
                let remove = rect(x, text_top, 14.0, 22.0);
                let over = tone.filter(|_| paint.hovers(hit, remove));
                let color = tone.map_or(muted, |tone| {
                    let color = |paint| mikui_graphics::paint_color(paint, theme);
                    match over {
                        Some(_) => color(tone.hover_foreground),
                        None => mikui_graphics::css_text(
                            color(tone.foreground).multiply_alpha(tone.rest_opacity),
                            theme.tokens.muted,
                            paint.blend,
                        ),
                    }
                });
                if let Some(tone) = over {
                    let fill = paint.fill(tone.hover_fill, theme.tokens.muted);
                    box_fill(paint.scene, remove, fill, 4.0, None);
                }
                label(paint.scene, theme, remove, "×", color, 13.0, rtl);
                self.register_chrome(hit, remove, Target::Remove(index));
                used += width + 4.0;
            }
            let x = if rtl {
                bounds.origin.x + inset
            } else {
                bounds.origin.x + used
            };
            paint.query(
                editor,
                rect(
                    x,
                    text_top,
                    (bounds.size.width - used - inset).max(0.0),
                    22.0,
                ),
                state.display(),
                &state.placeholder,
                rtl,
            );
            return;
        }
        let x = if rtl {
            bounds.origin.x + 2.0
        } else {
            bounds.width_end() - 26.0
        };
        let button = if state.appearance.popup {
            bounds
        } else {
            rect(x, bounds.origin.y + 2.0, 24.0, bounds.size.height - 4.0)
        };
        if !state.disabled {
            self.register_chrome(hit, button, Target::Toggle);
        }
        let over = tone.filter(|_| paint.hovers(hit, button));
        let hover_fill = over.map(|tone| paint.fill(tone.hover_fill, panel));
        if let Some(fill) = hover_fill.filter(|_| state.appearance.popup) {
            box_fill(paint.scene, inner, fill, 5.0, None);
        }
        if state.appearance.popup || state.appearance.leading_icon.is_some() {
            let start = if state.appearance.leading_icon.is_some() {
                27.0
            } else {
                10.0
            };
            let left = if rtl {
                bounds.origin.x + 26.0
            } else {
                bounds.origin.x + start
            };
            let slot = rect(
                left,
                text_top,
                (bounds.size.width - start - 28.0).max(0.0),
                22.0,
            );
            if state.appearance.popup {
                // A button, not a field.
                let value = state.model.value().map_or(state.label.as_str(), |index| {
                    state.model.items()[index].label()
                });
                label(paint.scene, theme, slot, value, ink, 14.0, rtl);
            } else {
                paint.query(editor, slot, state.display(), &state.placeholder, rtl);
            }
        }
        if let Some(icon) = &state.appearance.leading_icon {
            let left = if rtl {
                bounds.width_end() - 22.0
            } else {
                bounds.origin.x + 8.0
            };
            mikui_graphics::paint_icon_document(
                icon,
                paint.scene,
                rect(left, text_top + 3.0, 16.0, 16.0),
                muted,
            );
        }
        if !state.appearance.popup {
            box_fill(
                paint.scene,
                rect(x, bounds.origin.y + 4.0, 22.0, bounds.size.height - 8.0),
                panel,
                3.0,
                None,
            );
            if let Some(fill) = hover_fill {
                box_fill(paint.scene, button, fill, 5.0, None);
            }
        }
        let glyph_color = if let Some(tone) = tone {
            let paint = over.map_or(tone.foreground, |tone| tone.hover_foreground);
            mikui_graphics::paint_color(paint, theme)
        } else if state.disabled {
            muted.multiply_alpha(0.45)
        } else {
            muted
        };
        if state.appearance.clearable && state.model.value().is_some() {
            label(
                paint.scene,
                theme,
                rect(x + 6.0, text_top, 14.0, 22.0),
                "×",
                glyph_color,
                14.0,
                false,
            );
        } else {
            mikui_graphics::paint_disclosure_chevron(
                paint.scene,
                Point::new(x + 11.0, text_top + 11.0),
                state.model.is_open(),
                glyph_color,
            );
        }
        if focused && state.appearance.popup {
            box_fill(
                paint.scene,
                bounds,
                Color::TRANSPARENT,
                6.0,
                Some(theme.tokens.primary_ring),
            );
        }
    }

    fn paint_popup(
        &mut self,
        paint: &mut Paint<'_>,
        anchor: NodeLayout,
        state: &Snapshot,
        rtl: bool,
        viewport: Rect,
        unobscured: impl FnOnce(NodeId, Rect) -> bool,
    ) {
        let editor = anchor.node;
        let anchor = anchor.rect;
        let theme = paint.theme;
        let nova = state.appearance.nova;
        let visible: Vec<_> = (0..state.model.len())
            .filter(|&index| state.model.is_item_visible(index))
            .collect();
        let rich = visible
            .iter()
            .any(|&index| state.description(index).is_some());
        let row_height = match (rich, nova) {
            (true, _) => 43.0,
            (false, true) => 28.0,
            (false, false) => 29.0,
        };
        let search = match (state.appearance.popup, nova) {
            (false, _) => 0.0,
            (true, true) => 36.0,
            (true, false) => 33.0,
        };
        // In the list, each shown row's top and that of its group's heading.
        let mut rows = Vec::with_capacity(visible.len());
        let (mut end, mut previous) = (4.0_f32, None);
        for &index in &visible {
            let group = state.group(index);
            let lead = end;
            if group.is_some() && group != previous {
                end += 19.0;
            }
            previous = group;
            rows.push((index, lead, end));
            end += row_height;
        }
        let content = match (visible.is_empty(), nova) {
            (false, _) => end + 4.0,
            (true, true) => 36.0,
            (true, false) => 8.0 + row_height,
        };
        // The reference's panel stands against the input inside the field, and
        // against the whole field where there is no such input.
        let input = nova && !state.appearance.popup && !state.appearance.multiple;
        let (start, finish) = match (input, &state.appearance.leading_icon) {
            (false, _) => (0.0, 0.0),
            (true, None) => (1.0, 28.2),
            (true, Some(_)) => (25.0, 28.2),
        };
        let left = if rtl { finish } else { start };
        let anchored = (anchor.size.width - start - finish).max(0.0);
        let wider = if nova && !state.appearance.multiple {
            28.0
        } else {
            0.0
        };
        let placed = combobox::Panel {
            anchor: geo::Rect::new(
                geo::Point::new(anchor.origin.x + left, anchor.origin.y),
                geo::Size::new(anchored, anchor.size.height),
            ),
            gap: 6.0,
            width: (anchored + wider).min(viewport.size.width),
            fixed: search,
            list: content.min(if nova { 252.0 } else { 6.0 * row_height + 8.0 }),
            reserve: if nova { 36.0 } else { search },
            rtl,
        }
        .place(geo::Rect::new(
            geo::Point::new(viewport.origin.x, viewport.origin.y),
            geo::Size::new(viewport.size.width, viewport.size.height),
        ));
        let bounds = rect(
            placed.origin.x,
            placed.origin.y,
            placed.size.width,
            placed.size.height,
        );
        if !nonempty(bounds) || !unobscured(editor, bounds) {
            return;
        }
        let list = rect(
            bounds.origin.x,
            bounds.origin.y + search,
            bounds.size.width,
            (bounds.size.height - search).max(0.0),
        );
        // The list scrolls by rows, and ends with its last row at its end.
        let hidden = (content - list.size.height).max(0.0);
        // A list too low for a row and its heading scrolls past the heading.
        let offset = |at: usize| {
            let (_, lead, top) = rows[at];
            let whole = top + row_height + 4.0 - list.size.height;
            (lead - 4.0).max(whole.min(top - 4.0)).min(hidden)
        };
        // The first scroll place that shows the whole of a row.
        let shows = |at: usize| {
            let needed = rows[at].2 + row_height + 4.0 - list.size.height;
            (0..at).find(|&i| offset(i) >= needed).unwrap_or(at)
        };
        let highlight = visible
            .iter()
            .position(|&index| state.model.is_selected(index));
        // A run of the view can move the highlight too.
        if let Some(at) = highlight.filter(|_| highlight != self.highlight) {
            self.scroll_index = self.scroll_index.clamp(shows(at), at);
        }
        self.highlight = highlight;
        if self.reveal {
            self.scroll_index = highlight.map_or(0, shows);
            self.reveal = false;
        }
        let last = (0..rows.len()).find(|&i| offset(i) >= hidden);
        // No row starts as low as that in a list lower than the last one.
        self.scroll_index = self
            .scroll_index
            .min(last.unwrap_or(rows.len().saturating_sub(1)));
        let scrolled = if rows.is_empty() {
            0.0
        } else {
            offset(self.scroll_index)
        };
        self.popup = Some((editor, bounds));
        box_fill(
            paint.scene,
            bounds,
            theme.tokens.surface,
            8.0,
            Some(theme.tokens.border),
        );
        paint.scene.push_clip(bounds);
        let y = bounds.origin.y + 4.0;
        let x = bounds.origin.x + 8.0;
        let width = (bounds.size.width - 16.0).max(0.0);
        let muted = theme.tokens.muted_foreground;
        let ink = theme.tokens.body_foreground;
        if search > 0.0 {
            paint.query(
                editor,
                rect(x, y, width, 28.0),
                state.model.query(),
                &state.placeholder,
                rtl,
            );
            box_fill(
                paint.scene,
                rect(x, y + 29.0, width, 1.0),
                theme.tokens.border,
                0.0,
                None,
            );
        }
        // The reference's rows scroll through the list's padding. Ours stop at it.
        let inset = if nova { 0.0 } else { 4.0 };
        let clip = rect(
            list.origin.x,
            list.origin.y + inset,
            list.size.width,
            (list.size.height - 2.0 * inset).max(0.0),
        );
        paint.scene.push_clip(clip);
        for &(index, lead, top) in &rows {
            let from = list.origin.y - scrolled;
            if from + top + row_height <= clip.origin.y || from + lead >= clip.height_end() {
                continue;
            }
            if let Some(group) = state.group(index).filter(|_| lead < top) {
                label(
                    paint.scene,
                    theme,
                    rect(x, from + lead, width, 19.0),
                    group,
                    muted,
                    12.0,
                    rtl,
                );
            }
            let y = from + top;
            let option = rect(
                bounds.origin.x + 4.0,
                y,
                bounds.size.width - 8.0,
                row_height,
            );
            if state.model.is_selected(index) {
                box_fill(paint.scene, option, theme.tokens.accent, 5.0, None);
            }
            let disabled = state.model.is_item_disabled(index);
            let item = &state.model.items()[index];
            let line = if rich { 22.0 } else { row_height };
            label(
                paint.scene,
                theme,
                rect(
                    x + if rtl { 15.0 } else { 0.0 },
                    y,
                    (width - 15.0).max(0.0),
                    line,
                ),
                item.label(),
                if disabled { muted } else { ink },
                14.0,
                rtl,
            );
            if let Some(description) = state.description(index) {
                label(
                    paint.scene,
                    theme,
                    rect(x, y + line, width, 16.0),
                    description,
                    muted,
                    12.0,
                    rtl,
                );
            }
            if state.is_value(index) {
                label(
                    paint.scene,
                    theme,
                    rect(if rtl { x } else { x + width - 14.0 }, y, 14.0, line),
                    "✓",
                    ink,
                    13.0,
                    rtl,
                );
            }
            let shown = option.intersect(clip);
            if !disabled && shown.size.height > 0.5 {
                self.controls.push(Control {
                    editor,
                    rect: shown,
                    target: Target::Option(index),
                    rounded_clip: None,
                    revision: None,
                });
            }
        }
        if visible.is_empty() {
            label(
                paint.scene,
                theme,
                rect(x, list.origin.y + 4.0, width, row_height),
                &state.empty_message,
                muted,
                13.0,
                rtl,
            );
        }
        paint.scene.pop_clip();
        paint.scene.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{
        combobox::ComboboxAppearance, Combobox, Mikui, Select, Text as Label,
    };
    use mikui_graphics::scene::Primitive;
    use mikui_runtime::reconcile::reconcile;
    use std::{cell::RefCell, rc::Rc, sync::Arc};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn chrome_uses_the_editors_visible_rect_and_rounded_scroll_clip() {
        let mut core = Mikui::new().child(Combobox::new("Language").item("Rust").appearance(
            ComboboxAppearance {
                nova: true,
                popup: true,
                ..Default::default()
            },
        ));
        let mut boxes = Comboboxes::default();
        boxes.prepare(core.tree_mut(), None);
        let parent = core.tree().get(core.tree().root()).unwrap().children[0];
        let editor = core.tree().get(parent).unwrap().children[0];
        let clipping = rect(0., 30., 120., 60.);
        let radii = CornerRadii::all(12.);
        let mut hit = HitTestEntry {
            node: editor,
            rect: rect(0., 10., 120., 42.),
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(4.),
            clip_rect: Some(clipping),
            rounded_clip: Some(Arc::new(vec![(clipping, radii)])),
            value_rect: None,
            transform: None,
        };
        let viewport = rect(0., 0., 240., 180.);
        let mut scene = Scene::new(viewport.size);
        let mut paint = Paint {
            queries: Vec::new(),
            width: 1024.0,
            own: None,
            scene: &mut scene,
            theme: &WgpuTheme::default(),
            system: &mikui_text::BitmapTextSystem::new(),
            font: mikui_text::FontId::BITMAP,
            caret: None,
            cursor: None,
            blend: mikui_graphics::BlendSpace::Linear,
        };
        boxes.paint(core.tree(), &[&hit], None, &mut paint, viewport, |_, _| {
            true
        });
        assert_eq!(boxes.controls.len(), 1);
        assert_eq!(boxes.controls[0].rect, rect(0., 30., 120., 22.));
        assert!(
            matches!(paint.scene.primitives[0], Primitive::PushClip(clip) if clip == boxes.controls[0].rect)
        );
        assert!(
            matches!(paint.scene.primitives[1], Primitive::PushClipRounded(clip, _) if clip == clipping)
        );
        assert!(!boxes.press(Point::new(60., 22.), 1));
        assert!(!boxes.press(Point::new(1., 31.), 1));
        assert!(boxes.press(Point::new(60., 38.), 1));
        boxes.cancel(1);

        paint.scene.primitives.clear();
        hit.rect = rect(0., 0., 120., 20.);
        boxes.paint(core.tree(), &[&hit], None, &mut paint, viewport, |_, _| {
            true
        });
        assert!(boxes.controls.is_empty());
        assert!(paint.scene.primitives.is_empty());
    }

    /// The glyph shader blends the mark as CSS does, so an alpha already solved
    /// for a linear target, as a fill needs, would correct it twice.
    #[wasm_bindgen_test]
    fn a_resting_chips_mark_is_blended_once() {
        let mut core = Mikui::new().child(
            Combobox::new("Language")
                .item("Rust")
                .values([0])
                .appearance(ComboboxAppearance {
                    nova: true,
                    multiple: true,
                    ..Default::default()
                }),
        );
        let mut boxes = Comboboxes::default();
        boxes.prepare(core.tree_mut(), None);
        let parent = core.tree().get(core.tree().root()).unwrap().children[0];
        let hit = HitTestEntry {
            node: core.tree().get(parent).unwrap().children[0],
            rect: rect(0., 0., 200., 36.),
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(4.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        };
        let viewport = rect(0., 0., 240., 180.);
        let space = mikui_graphics::BlendSpace::Linear;
        for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
            let mut scene = Scene::new(viewport.size);
            let mut paint = Paint {
                queries: Vec::new(),
                width: 1024.0,
                own: None,
                scene: &mut scene,
                theme: &theme,
                system: &mikui_text::BitmapTextSystem::new(),
                font: mikui_text::FontId::BITMAP,
                caret: None,
                cursor: None,
                blend: space,
            };
            boxes.paint(core.tree(), &[&hit], None, &mut paint, viewport, |_, _| {
                true
            });
            let mark = scene
                .primitives
                .iter()
                .find_map(|primitive| match primitive {
                    Primitive::Text(text) if text.content == "×" => Some(text.style.color),
                    _ => None,
                });
            let mark = mark.expect("a chip with its mark");
            let ink = mikui_graphics::paint_color(mikui_style::element::Paint::Foreground, &theme);
            let half = ink.multiply_alpha(0.5);
            let chip = theme.tokens.muted;
            assert_eq!(mark, mikui_graphics::css_text(half, chip, space));
            let twice = mikui_graphics::css_fill(half, chip, space);
            assert!((mark.a - twice.a).abs() > 0.05, "{mark:?}, {twice:?}");
        }
    }

    #[wasm_bindgen_test]
    fn foreground_surface_occlusion_removes_combobox_chrome_and_popup_hits() {
        let mut core = Mikui::new().child(Combobox::new("Language").item("Rust").appearance(
            ComboboxAppearance {
                nova: true,
                ..Default::default()
            },
        ));
        let mut boxes = Comboboxes::default();
        boxes.prepare(core.tree_mut(), None);
        let parent = core.tree().get(core.tree().root()).unwrap().children[0];
        let editor = core.tree().get(parent).unwrap().children[0];
        boxes.open(core.tree_mut(), editor);
        let hit = HitTestEntry {
            node: editor,
            rect: rect(0., 0., 120., 36.),
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(4.),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
            transform: None,
        };
        let viewport = rect(0., 0., 240., 180.);
        let mut scene = Scene::new(viewport.size);
        let mut paint = Paint {
            queries: Vec::new(),
            width: 1024.0,
            own: None,
            scene: &mut scene,
            theme: &WgpuTheme::default(),
            system: &mikui_text::BitmapTextSystem::new(),
            font: mikui_text::FontId::BITMAP,
            caret: None,
            cursor: None,
            blend: mikui_graphics::BlendSpace::Linear,
        };
        boxes.paint(
            core.tree(),
            &[&hit],
            Some(editor),
            &mut paint,
            viewport,
            |_, _| true,
        );
        assert!(boxes.popup.is_some());
        assert!(!boxes.controls.is_empty());
        paint.scene.primitives.clear();
        boxes.paint(
            core.tree(),
            &[&hit],
            Some(editor),
            &mut paint,
            viewport,
            |_, _| false,
        );
        assert!(boxes.popup.is_none());
        assert!(!boxes.press(Point::new(105., 18.), 1));
        assert!(paint.scene.primitives.is_empty());
    }

    /// What a run of the view can differ in.
    #[derive(Clone, Copy)]
    struct View {
        /// A label that starts with `-` is a disabled option.
        options: &'static [&'static str],
        placeholder: &'static str,
        empty: &'static str,
        class: &'static str,
        disabled: bool,
        sibling: &'static str,
        owner: Owner,
        form: Form,
        value: Option<usize>,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Owner {
        Combobox,
        Select,
        Gone,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Form {
        Plain,
        Nova,
        Multiple,
        Popup,
    }

    const FORMS: [Form; 4] = [Form::Plain, Form::Nova, Form::Multiple, Form::Popup];

    const VIEW: View = View {
        options: &["Angular", "Astro", "Ember"],
        placeholder: "Pick",
        empty: "Nothing here",
        class: "",
        disabled: false,
        sibling: "One",
        owner: Owner::Combobox,
        form: Form::Plain,
        value: None,
    };

    type Hits = Rc<RefCell<Vec<usize>>>;

    impl View {
        fn build(self, hits: &Hits) -> Mikui {
            let log = Rc::clone(hits);
            let app = match self.owner {
                Owner::Combobox => {
                    let combo = Combobox::new("Framework").appearance(ComboboxAppearance {
                        nova: self.form != Form::Plain,
                        multiple: self.form == Form::Multiple,
                        popup: self.form == Form::Popup,
                        ..Default::default()
                    });
                    let combo = (self.options.iter()).fold(combo, |combo, label| {
                        match label.strip_prefix('-') {
                            Some(label) => combo.item_disabled(label),
                            None => combo.item(*label),
                        }
                    });
                    let combo = match self.value {
                        Some(value) => combo.value(value),
                        None => combo,
                    };
                    Mikui::new().child(
                        combo
                            .placeholder(self.placeholder)
                            .empty_message(self.empty)
                            .class(self.class)
                            .disabled(self.disabled)
                            .on_select(move |i| log.borrow_mut().push(i)),
                    )
                }
                Owner::Select => Mikui::new().child(Select::new().option("Astro")),
                Owner::Gone => Mikui::new(),
            };
            app.child(Label::new(self.sibling))
        }
    }

    /// The canvas's Combobox state with a focused one, driven a frame at a time.
    struct Screen {
        core: Mikui,
        boxes: Comboboxes,
        owner: NodeId,
        editor: NodeId,
        focused: Option<NodeId>,
        painted: String,
        hits: Hits,
    }

    impl Screen {
        fn new(view: View) -> Self {
            let hits = Hits::default();
            let mut core = view.build(&hits);
            let mut boxes = Comboboxes::default();
            boxes.prepare(core.tree_mut(), None);
            let owner = core.tree().get(core.tree().root()).unwrap().children[0];
            let editor = core.tree().get(owner).unwrap().children[0];
            core.tree_mut().focus_text_field(editor);
            let mut screen = Self {
                core,
                boxes,
                owner,
                editor,
                focused: Some(editor),
                painted: String::new(),
                hits,
            };
            screen.frame();
            screen
        }

        /// The same, with `text` typed and its list open.
        fn typed(view: View, text: &str) -> Self {
            let mut screen = Self::new(view);
            let editor = screen.editor;
            screen.core.tree_mut().set_text_field_state(
                editor,
                text,
                text.len(),
                Some(0),
                view.placeholder,
                false,
            );
            screen.frame();
            screen
        }

        fn frame(&mut self) {
            let viewport = rect(0., 0., 320., 480.);
            let tree = self.core.tree_mut();
            crate::canvas::clear_focused_node_if_hidden_at_viewport(tree, &mut self.focused, 800.);
            self.boxes.prepare(tree, self.focused);
            let shown =
                tree.get(self.editor).is_some() && !tree.is_hidden_at_viewport(self.editor, 800.);
            let hit = HitTestEntry {
                node: self.editor,
                rect: rect(0., 0., 240., 36.),
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(4.),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            };
            let hits: &[&HitTestEntry] = if shown { &[&hit] } else { &[] };
            let mut scene = Scene::new(viewport.size);
            let mut paint = Paint {
                queries: Vec::new(),
                width: 1024.0,
                own: None,
                scene: &mut scene,
                theme: &WgpuTheme::default(),
                system: &mikui_text::BitmapTextSystem::new(),
                font: mikui_text::FontId::BITMAP,
                caret: None,
                cursor: None,
                blend: mikui_graphics::BlendSpace::Linear,
            };
            self.boxes
                .paint(tree, hits, self.focused, &mut paint, viewport, |_, _| true);
            self.painted = paint
                .scene
                .primitives
                .iter()
                .filter_map(|primitive| match primitive {
                    Primitive::Text(text) => Some(format!("{}|", text.content)),
                    _ => None,
                })
                .collect();
        }

        fn run(&mut self, view: View) {
            let next = view.build(&self.hits).into_parts().0;
            let tree = self.core.tree_mut();
            let (root, next_root) = (tree.root(), next.root());
            reconcile(tree, root, next, next_root, &mut Retired::default()).unwrap();
            self.frame();
        }

        fn key(&mut self, key: &str) -> bool {
            let handled = self.boxes.key(self.core.tree_mut(), self.editor, key);
            self.frame();
            handled
        }

        fn state(&self) -> Snapshot {
            owner(self.core.tree(), self.editor).expect("an editor").1
        }

        fn label(&self, at: Option<usize>) -> Option<String> {
            at.map(|at| self.state().model.items()[at].label().to_owned())
        }

        /// The options that have a painted row to press.
        fn rows(&self) -> Vec<(String, Rect)> {
            let state = self.state();
            (self.boxes.controls.iter())
                .filter_map(|control| match control.target {
                    Target::Option(at) => {
                        Some((state.model.items()[at].label().to_owned(), control.rect))
                    }
                    _ => None,
                })
                .collect()
        }

        fn shown(&self) -> Vec<String> {
            self.rows().into_iter().map(|(label, _)| label).collect()
        }

        fn centre(rect: Rect) -> Point {
            Point::new(
                rect.origin.x + rect.size.width / 2.,
                rect.origin.y + rect.size.height / 2.,
            )
        }

        fn row(&self, label: &str) -> Point {
            let row = self.rows().into_iter().find(|(found, _)| found == label);
            Self::centre(row.expect("a row").1)
        }

        fn control(&self, wanted: impl Fn(Target) -> bool) -> Point {
            let found = self.boxes.controls.iter().find(|c| wanted(c.target));
            Self::centre(found.expect("a control").rect)
        }

        fn press(&mut self, at: Point) {
            assert!(self.boxes.press(at, 1));
        }

        fn release(&mut self, at: Point) {
            self.boxes.release(self.core.tree_mut(), at, 1);
            self.frame();
        }

        /// What a person would lose if the editor were replaced.
        #[track_caller]
        fn assert_editing(&self, text: &str) {
            let tree = self.core.tree();
            assert_eq!(tree.get(self.owner).unwrap().children, [self.editor]);
            assert_eq!(tree.focused_text_field(), Some(self.editor));
            let NodeKind::TextField(field) = &tree.get(self.editor).unwrap().kind else {
                panic!("a field");
            };
            assert_eq!(
                (field.value.as_str(), field.caret, field.anchor),
                (text, text.len(), Some(0))
            );
            let state = self.state();
            assert!(state.model.is_open());
            assert_eq!(state.model.query(), text);
        }

        #[track_caller]
        fn assert_closed(&self) {
            assert!(!self.state().model.is_open());
            assert!(self.boxes.popup.is_none());
            assert!(self.shown().is_empty());
        }
    }

    const MANY: &[&str] = &["O1", "O2", "O3", "O4", "O5", "O6", "O7", "O8", "O9"];
    /// The same, with `O2` last.
    const MOVED: &[&str] = &["O1", "O3", "O4", "O5", "O6", "O7", "O8", "O9", "O2"];

    #[wasm_bindgen_test]
    fn a_run_reveals_a_highlight_that_it_moved_and_no_other_scroll() {
        let view = View {
            options: MANY,
            ..VIEW
        };
        let mut screen = Screen::new(view);
        screen.key("ArrowDown");
        screen.key("ArrowDown");
        screen.run(View {
            options: MOVED,
            ..view
        });
        assert_eq!(screen.shown(), ["O5", "O6", "O7", "O8", "O9", "O2"]);
        // The user scrolls away from it.
        let over = screen.row("O5");
        assert!(screen.boxes.wheel(over, -1000.));
        screen.frame();
        let scrolled = screen.shown();
        assert_eq!(scrolled.first().unwrap(), "O1");
        screen.run(View {
            options: MOVED,
            sibling: "Two",
            ..view
        });
        assert_eq!(screen.shown(), scrolled);
    }

    #[wasm_bindgen_test]
    fn an_open_list_and_its_editor_stay_when_the_view_runs_again() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for next in [
                View {
                    placeholder: "Choose",
                    ..view
                },
                View {
                    sibling: "Two",
                    ..view
                },
                View {
                    options: &["Angular", "Astro", "Elm"],
                    ..view
                },
            ] {
                let mut screen = Screen::typed(view, "Ast");
                assert_eq!(screen.shown(), ["Astro"], "{form:?}");
                screen.key("ArrowDown");
                for _ in 0..2 {
                    screen.run(next);
                    screen.assert_editing("Ast");
                    assert_eq!(screen.shown(), ["Astro"]);
                    let active = screen.state().model.selected_index();
                    let at = (form, next.placeholder, next.sibling, next.options);
                    assert_eq!(screen.label(active).as_deref(), Some("Astro"), "{at:?}");
                }
                assert!(screen.key("Escape"));
                screen.assert_closed();
                assert!(screen.hits.borrow().is_empty());
            }
        }
    }

    /// What `CanvasHandle::update_combobox` runs in a mounted canvas.
    #[wasm_bindgen_test]
    fn an_update_of_one_combobox_keeps_its_editor_and_takes_the_new_handler() {
        let mut screen = Screen::typed(VIEW, "Ast");
        let hits = Hits::default();
        let log = Rc::clone(&hits);
        let next = Combobox::new("Framework")
            .item("Aurelia")
            .item("Astro")
            .on_select(move |at| log.borrow_mut().push(at));
        let (tree, id) = (screen.core.tree_mut(), screen.owner);
        run_again(tree, id, &mut lower(next), &mut Retired::default()).unwrap();
        screen.frame();
        screen.assert_editing("Ast");
        assert_eq!(screen.shown(), ["Astro"]);
        screen.key("Enter");
        assert_eq!(*hits.borrow(), [1]);
        assert!(screen.hits.borrow().is_empty());
        let (tree, editor) = (screen.core.tree_mut(), screen.editor);
        let other = Combobox::new("Other");
        assert!(run_again(tree, editor, &mut lower(other), &mut Retired::default()).is_err());
    }

    #[wasm_bindgen_test]
    fn the_painted_empty_message_follows_the_run() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            let mut screen = Screen::typed(view, "zz");
            assert!(screen.painted.contains("Nothing here|"));
            screen.run(View {
                empty: "No match",
                ..view
            });
            screen.assert_editing("zz");
            assert!(screen.painted.contains("No match|"), "{}", screen.painted);
            assert!(screen.shown().is_empty());
        }
    }

    #[wasm_bindgen_test]
    fn the_list_closes_after_a_run_on_escape_blur_disabled_and_hidden() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for next in [
                View {
                    disabled: true,
                    ..view
                },
                View {
                    class: "hidden",
                    ..view
                },
            ] {
                let mut screen = Screen::typed(view, "Ast");
                screen.run(next);
                screen.assert_closed();
                assert!(screen.hits.borrow().is_empty());
                // Nothing opens it again.
                screen.run(view);
                screen.assert_closed();
            }
            let mut screen = Screen::typed(view, "Ast");
            screen.run(view);
            screen.focused = None;
            screen.frame();
            screen.assert_closed();
        }
    }

    #[wasm_bindgen_test]
    fn a_removed_or_replaced_owner_takes_its_editor() {
        for owner in [Owner::Gone, Owner::Select] {
            let mut screen = Screen::typed(VIEW, "Ast");
            let row = screen.row("Astro");
            screen.press(row);
            screen.run(View { owner, ..VIEW });
            assert!(screen.core.tree().get(screen.editor).is_none());
            assert!(screen.boxes.popup.is_none() && screen.boxes.controls.is_empty());
            screen.release(row);
            assert!(screen.hits.borrow().is_empty());
        }
    }

    #[wasm_bindgen_test]
    fn enter_after_the_options_changed_chooses_the_highlighted_one_or_none() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for (options, chosen) in [
                (&["Aurelia", "Angular", "Astro", "Ember"][..], Some("Astro")),
                (&["Angular", "Ember"], None),
                (&["Angular", "-Astro", "Ember"], None),
            ] {
                let mut screen = Screen::typed(view, "Ast");
                // A nova list highlights nothing by itself.
                screen.key("ArrowDown");
                screen.run(View { options, ..view });
                screen.assert_editing("Ast");
                screen.key("Enter");
                let hits = screen.hits.borrow().clone();
                let labels: Vec<_> = hits.iter().map(|&at| screen.label(Some(at))).collect();
                let expected: Vec<_> = chosen.map(|c| Some(c.to_owned())).into_iter().collect();
                assert_eq!(labels, expected, "{form:?} {options:?}");
            }
        }
    }

    #[wasm_bindgen_test]
    fn a_press_on_an_old_option_chooses_nothing() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for options in [
                &["Aurelia", "Angular", "Astro", "Ember"][..],
                &["Angular", "-Astro", "Ember"],
                &["Astro", "Angular", "Ember"],
            ] {
                let next = View { options, ..view };
                // Released in the same place, then on the row the option has now.
                let mut screen = Screen::typed(view, "A");
                let old = screen.row("Astro");
                screen.press(old);
                screen.run(next);
                screen.release(old);
                assert!(screen.hits.borrow().is_empty(), "{form:?} {options:?}");
                screen.assert_editing("A");
            }
            let mut screen = Screen::typed(view, "Ast");
            let row = screen.row("Astro");
            screen.press(row);
            screen.run(View {
                sibling: "Two",
                ..view
            });
            screen.release(row);
            assert_eq!(*screen.hits.borrow(), [1], "sibling {form:?}");
        }
    }

    #[wasm_bindgen_test]
    fn a_press_on_a_chip_or_the_toggle_does_not_outlive_its_meaning() {
        for form in [Form::Nova, Form::Popup, Form::Multiple] {
            let view = View { form, ..VIEW };
            let mut screen = Screen::typed(view, "Ast");
            if form == Form::Multiple {
                assert!(screen.key("ArrowDown"));
                assert!(screen.key("Enter"));
                assert_eq!(screen.state().values, [1]);
            }
            let wanted = |target| match target {
                Target::Remove(_) => form == Form::Multiple,
                Target::Toggle => form != Form::Multiple,
                _ => false,
            };
            let at = screen.control(wanted);
            let open = screen.state().model.is_open();
            let chosen = screen.state().values.clone();
            screen.press(at);
            screen.run(View {
                options: &["Aurelia", "Angular", "Astro", "Ember"],
                ..view
            });
            screen.release(at);
            assert_eq!(screen.state().model.is_open(), open, "{form:?}");
            assert_eq!(screen.state().values.len(), chosen.len(), "{form:?}");

            let at = screen.control(wanted);
            screen.press(at);
            screen.run(View {
                options: &["Aurelia", "Angular", "Astro", "Ember"],
                sibling: "Two",
                ..view
            });
            screen.release(at);
            if form == Form::Multiple {
                assert!(screen.state().values.is_empty());
            } else {
                assert_ne!(screen.state().model.is_open(), open, "{form:?}");
            }
        }
    }

    #[wasm_bindgen_test]
    fn one_editor_in_the_tab_order_and_to_assistive_technology() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            let mut screen = Screen::typed(view, "Ast");
            let check = |screen: &Screen| {
                let tree = screen.core.tree();
                let layouts: Vec<_> = tree
                    .nodes()
                    .map(|node| NodeLayout {
                        node: node.id,
                        rect: rect(0., 0., 10., 10.),
                    })
                    .collect();
                let order = crate::canvas::focus_order(tree, &layouts);
                assert_eq!(order, [screen.editor]);
                let fields: Vec<_> = tree
                    .nodes()
                    .filter(|node| matches!(node.kind, NodeKind::TextField(_)))
                    .collect();
                assert_eq!(fields.len(), 1);
                let semantics = mikui_runtime::tree_access_semantics(tree, fields[0]);
                // The canvas editor is named by its placeholder.
                let NodeKind::TextField(field) = &fields[0].kind else {
                    unreachable!()
                };
                assert_eq!(semantics.name.as_deref(), Some(field.placeholder.as_str()));
            };
            check(&screen);
            screen.run(View {
                placeholder: "Choose",
                ..view
            });
            check(&screen);
        }
    }

    #[wasm_bindgen_test]
    fn a_covered_editor_has_the_size_and_line_of_its_field() {
        let viewport = rect(0., 0., 1024., 240.);
        let icon =
            mikui_runtime::IconDocument::new(mikui_core::components::icon::glyph::check_document());
        // Beside chips the text is small at every width.
        for (multiple, width, size, line) in [
            (false, 767., 16., 24.),
            (false, 768., 14., 20.),
            (true, 767., 14., 20.),
            (true, 768., 14., 20.),
        ] {
            let mut core = Mikui::new().child(
                Combobox::new("Language")
                    .item("Rust")
                    .placeholder("Choose")
                    .appearance(ComboboxAppearance {
                        nova: true,
                        multiple,
                        leading_icon: (!multiple).then(|| icon.clone()),
                        ..Default::default()
                    }),
            );
            let tree = core.tree_mut();
            let mut boxes = Comboboxes::default();
            boxes.prepare(tree, None);
            let parent = tree.get(tree.root()).unwrap().children[0];
            let editor = tree.get(parent).unwrap().children[0];
            tree.focus_text_field(editor);
            boxes.prepare(tree, Some(editor));
            let hit = HitTestEntry {
                node: editor,
                rect: rect(0., 10., 200., 32.),
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(4.),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            };
            let theme = WgpuTheme::default();
            let mut scene = Scene::new(viewport.size);
            let mut paint = Paint {
                queries: Vec::new(),
                width,
                own: None,
                scene: &mut scene,
                theme: &theme,
                system: &mikui_text::BitmapTextSystem::new(),
                font: mikui_text::FontId::BITMAP,
                caret: Some(EditorCaret {
                    node: editor,
                    text: String::new(),
                    position: 0,
                    visible: true,
                    composing: None,
                    rect: None,
                }),
                cursor: None,
                blend: mikui_graphics::BlendSpace::Linear,
            };
            boxes.paint(tree, &[&hit], Some(editor), &mut paint, viewport, |_, _| {
                true
            });
            let caret = paint.caret.and_then(|caret| caret.rect).expect("a caret");
            let text = scene
                .primitives
                .iter()
                .find_map(|primitive| match primitive {
                    Primitive::Text(text) if text.content == "Choose" => Some(text),
                    _ => None,
                })
                .expect("the placeholder");
            let found = (text.style.font_size_px, text.style.line_height_px);
            assert_eq!(found, (size, line), "chips {multiple} at {width}");
            assert_eq!(
                text.style.color.a,
                theme.tokens.muted_foreground.a * if multiple { 0.5 } else { 1.0 }
            );
            assert_eq!((text.rect.size.height, caret.size.height), (line, line));
            // Centred in the row of the chips and the icon.
            assert_eq!(text.rect.origin.y + line / 2.0, 26.0);
        }
    }

    #[wasm_bindgen_test]
    fn a_composing_editor_holds_no_projected_query() {
        for confirmed in [false, true] {
            let mut core = Mikui::new()
                .child(Combobox::new("Language").item("Rust").item("Go").value(0))
                .child(Combobox::new("Other").item("Rust").value(0));
            let tree = core.tree_mut();
            let mut boxes = Comboboxes::default();
            boxes.prepare(tree, None);
            let parents = tree.get(tree.root()).unwrap().children.clone();
            let [editor, other] =
                [parents[0], parents[1]].map(|id| tree.get(id).unwrap().children[0]);
            boxes.prepare(tree, Some(editor));
            tree.begin_text_composition(editor);
            tree.edit_text_field(editor, "G", 1, None);
            for _ in 0..3 {
                boxes.prepare(tree, Some(editor));
            }
            assert!(tree.held_text(editor).is_none());
            let value = |tree: &AppTree, id| match &tree.get(id).unwrap().kind {
                NodeKind::TextField(field) => field.value.clone(),
                _ => panic!("not an editor"),
            };
            assert_eq!(value(tree, editor), "G");
            if !confirmed {
                tree.edit_text_field(editor, "Rust", 4, None);
            }
            tree.end_text_composition(editor);
            boxes.prepare(tree, Some(editor));
            let (_, state) = owner(tree, editor).unwrap();
            assert_eq!(value(tree, editor), if confirmed { "G" } else { "Rust" });
            assert_eq!(state.model.is_open(), confirmed);
            assert_eq!(value(tree, other), "Rust");
        }
    }

    #[wasm_bindgen_test]
    fn a_held_text_shown_by_a_cancel_is_not_taken_for_typing() {
        let mut core =
            Mikui::new().child(Combobox::new("Language").item("Rust").item("Go").value(0));
        let tree = core.tree_mut();
        let mut boxes = Comboboxes::default();
        boxes.prepare(tree, None);
        let parent = tree.get(tree.root()).unwrap().children[0];
        let editor = tree.get(parent).unwrap().children[0];
        boxes.prepare(tree, Some(editor));
        tree.begin_text_composition(editor);
        tree.set_text_field_value(editor, "Zed", 3, None);
        tree.end_text_composition(editor);
        for _ in 0..2 {
            boxes.prepare(tree, Some(editor));
            let (_, state) = owner(tree, editor).unwrap();
            assert!(!state.model.is_open());
            assert_eq!(state.model.query(), "");
        }
        tree.edit_text_field(editor, "G", 1, None);
        boxes.prepare(tree, Some(editor));
        let (_, state) = owner(tree, editor).unwrap();
        assert!(state.model.is_open());
        assert_eq!(state.model.query(), "G");
    }

    /// The chips, the popup's search and the slot beside a leading icon each
    /// stand in for the editor, so each paints the composing text itself.
    #[wasm_bindgen_test]
    fn a_covered_editor_paints_its_composing_text_and_caret() {
        let viewport = rect(0., 0., 240., 240.);
        let icon =
            mikui_runtime::IconDocument::new(mikui_core::components::icon::glyph::check_document());
        for (multiple, popup, leading_icon) in [
            (true, false, None),
            (false, true, None),
            (false, false, Some(icon)),
        ] {
            let mut core = Mikui::new().child(Combobox::new("Language").item("Rust").appearance(
                ComboboxAppearance {
                    nova: true,
                    multiple,
                    popup,
                    leading_icon,
                    ..Default::default()
                },
            ));
            let tree = core.tree_mut();
            let mut boxes = Comboboxes::default();
            boxes.prepare(tree, None);
            let parent = tree.get(tree.root()).unwrap().children[0];
            let editor = tree.get(parent).unwrap().children[0];
            if popup {
                combobox::interact(tree, parent, Interaction::Open).unwrap();
            }
            boxes.prepare(tree, Some(editor));
            let hit = HitTestEntry {
                node: editor,
                rect: rect(0., 10., 200., 32.),
                action: None,
                disabled: false,
                corner_radii: CornerRadii::all(4.),
                clip_rect: None,
                rounded_clip: None,
                value_rect: None,
                transform: None,
            };
            let theme = WgpuTheme::default();
            let mut scene = Scene::new(viewport.size);
            let mut paint = Paint {
                queries: Vec::new(),
                width: 1024.0,
                own: None,
                scene: &mut scene,
                theme: &theme,
                system: &mikui_text::BitmapTextSystem::new(),
                font: mikui_text::FontId::BITMAP,
                caret: Some(EditorCaret {
                    node: editor,
                    text: "ni".into(),
                    position: 2,
                    visible: false,
                    composing: Some((0, 2)),
                    rect: None,
                }),
                cursor: None,
                blend: mikui_graphics::BlendSpace::Linear,
            };
            boxes.paint(tree, &[&hit], Some(editor), &mut paint, viewport, |_, _| {
                true
            });
            let caret = paint.caret.and_then(|caret| caret.rect).expect("a caret");
            assert!(scene.primitives.iter().any(|primitive| matches!(
                primitive,
                Primitive::Text(text) if text.content == "ni"
            )));
            assert!(scene.primitives.iter().any(|primitive| matches!(
                primitive,
                Primitive::Quad(quad) if quad.fill == theme.tokens.body_foreground
                    && quad.rect.size.height == 1.0
                    && (quad.rect.width_end() - caret.origin.x).abs() < 0.01
            )));

            // At rest the editor is still covered, and has a caret, known while
            // the blink hides it.
            scene.primitives.clear();
            let mut paint = Paint {
                queries: Vec::new(),
                width: 1024.0,
                own: None,
                scene: &mut scene,
                theme: &theme,
                system: &mikui_text::BitmapTextSystem::new(),
                font: mikui_text::FontId::BITMAP,
                caret: Some(EditorCaret {
                    node: editor,
                    text: "ni".into(),
                    position: 0,
                    visible: false,
                    composing: None,
                    rect: Some(viewport),
                }),
                cursor: None,
                blend: mikui_graphics::BlendSpace::Linear,
            };
            boxes.paint(tree, &[&hit], Some(editor), &mut paint, viewport, |_, _| {
                true
            });
            let rect = paint.caret.and_then(|caret| caret.rect);
            assert!(rect.is_some());
            assert_ne!(rect, Some(viewport));
            assert!(!scene.primitives.iter().any(|primitive| matches!(
                primitive,
                Primitive::Text(text) if text.content == "ni"
            )));
        }
    }

    impl Screen {
        /// Compose as the tree does it: the editor holds the composing text.
        fn compose(&mut self, text: &str) {
            let (tree, editor) = (self.core.tree_mut(), self.editor);
            tree.begin_text_composition(editor);
            tree.edit_text_field(editor, text, text.len(), None);
            self.frame();
        }

        fn finish(&mut self, confirmed: bool) {
            let (tree, editor) = (self.core.tree_mut(), self.editor);
            if confirmed {
                assert!(tree.confirm_text_composition(editor));
            } else {
                assert!(tree.cancel_text_composition(editor));
            }
            self.frame();
        }

        fn text(&self) -> (String, usize, Option<usize>) {
            let node = self.core.tree().get(self.editor).expect("the same editor");
            let NodeKind::TextField(field) = &node.kind else {
                panic!("an editor");
            };
            (field.value.clone(), field.caret, field.anchor)
        }

        fn chosen(&self) -> Vec<String> {
            let state = self.state();
            (0..state.model.len())
                .filter(|&at| state.is_value(at))
                .map(|at| state.model.items()[at].label().to_owned())
                .collect()
        }

        /// Choose `Astro`, close the list and forget the report.
        fn choose_astro(&mut self) {
            for key in ["ArrowDown", "ArrowDown", "Enter"] {
                assert!(self.key(key), "{key}");
            }
            if self.state().model.is_open() {
                assert!(self.key("Escape"));
            }
            assert_eq!(self.chosen(), ["Astro"]);
            self.hits.borrow_mut().clear();
        }
    }

    #[wasm_bindgen_test]
    fn a_composition_goes_on_while_the_view_runs_again() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for next in [
                view,
                View {
                    placeholder: "Choose",
                    ..view
                },
                View {
                    sibling: "Two",
                    ..view
                },
                View {
                    options: &["Angular", "Astro", "Elm"],
                    ..view
                },
            ] {
                for confirmed in [true, false] {
                    let mut screen = Screen::typed(view, "A");
                    screen.compose("As");
                    let composing = screen.text();
                    for _ in 0..2 {
                        screen.run(next);
                        assert!(screen.core.tree().is_composing(screen.editor));
                        assert_eq!(screen.core.tree().focused_text_field(), Some(screen.editor));
                        assert_eq!(screen.text(), composing, "{form:?}");
                        assert!(screen.state().model.is_open(), "{form:?}");
                        assert_eq!(screen.shown(), ["Angular", "Astro"], "{form:?}");
                    }
                    screen.finish(confirmed);
                    let (text, rows): (_, &[&str]) = if confirmed {
                        ("As", &["Astro"])
                    } else {
                        ("A", &["Angular", "Astro"])
                    };
                    assert_eq!(screen.text().0, text, "{form:?}");
                    assert_eq!(screen.shown(), rows, "{form:?}");
                    assert!(screen.hits.borrow().is_empty());
                }
            }
        }
    }

    #[wasm_bindgen_test]
    fn a_cancel_gives_back_the_chosen_option_wherever_the_run_put_it() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for (options, chosen) in [
                (&["Aurelia", "Angular", "Astro", "Ember"][..], Some("Astro")),
                (&["Ember", "Astro", "Angular"], Some("Astro")),
                (&["Angular", "Ember"], None),
            ] {
                let mut screen = Screen::new(view);
                screen.choose_astro();
                screen.compose("Em");
                screen.run(View { options, ..view });
                screen.finish(false);
                assert_eq!(screen.chosen(), Vec::from_iter(chosen), "{form:?}");
                assert!(!screen.state().model.is_open(), "{form:?}");
                assert_eq!(screen.text().0, screen.state().display(), "{form:?}");
                assert!(screen.hits.borrow().is_empty());
            }
        }
    }

    #[wasm_bindgen_test]
    fn enter_after_a_confirm_takes_the_highlighted_option_or_none() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for options in [
                &["Aurelia", "Angular", "Astro", "Ember"][..],
                &["Angular", "Ember"],
            ] {
                let mut screen = Screen::typed(view, "A");
                screen.compose("As");
                screen.run(View { options, ..view });
                screen.finish(true);
                let highlighted = screen.label(screen.state().model.selected_index());
                let highlighted = highlighted.filter(|label| screen.shown().contains(label));
                if form == Form::Plain && options.contains(&"Astro") {
                    assert_eq!(highlighted.as_deref(), Some("Astro"));
                }
                assert!(screen.hits.borrow().is_empty());
                screen.key("Enter");
                let chosen: Vec<_> = (screen.hits.borrow().iter())
                    .map(|&at| options[at].to_owned())
                    .collect();
                assert_eq!(chosen, Vec::from_iter(highlighted), "{form:?}");
            }
        }
    }

    /// A run decides the start value of a list that had no option.
    #[wasm_bindgen_test]
    fn a_value_decided_during_a_composition_shows_after_a_cancel() {
        // `value` is the choice of a single list only.
        for form in [Form::Plain, Form::Nova, Form::Popup] {
            let empty = View {
                options: &[],
                form,
                ..VIEW
            };
            for confirmed in [true, false] {
                let mut screen = Screen::new(empty);
                screen.compose("Em");
                screen.run(View {
                    value: Some(1),
                    form,
                    ..VIEW
                });
                assert_eq!(screen.text().0, "Em", "{form:?}");
                assert_eq!(screen.chosen(), ["Astro"], "{form:?}");
                screen.finish(confirmed);
                assert_eq!(screen.chosen(), ["Astro"], "{form:?}");
                assert_eq!(screen.state().model.is_open(), confirmed, "{form:?}");
                let shown = match form {
                    _ if confirmed => "Em",
                    _ => "Astro",
                };
                assert_eq!(screen.text().0, shown, "{form:?}");
                assert!(screen.hits.borrow().is_empty());
            }
        }
    }

    #[wasm_bindgen_test]
    fn a_composing_combobox_still_closes_when_it_should() {
        for form in FORMS {
            let view = View { form, ..VIEW };
            for change in [
                View {
                    class: "hidden",
                    ..view
                },
                View {
                    disabled: true,
                    ..view
                },
                View {
                    owner: Owner::Gone,
                    ..view
                },
                View {
                    owner: Owner::Select,
                    ..view
                },
            ] {
                for confirmed in [true, false] {
                    let mut screen = Screen::typed(view, "A");
                    screen.compose("As");
                    screen.run(change);
                    let removed = screen.core.tree().get(screen.editor).is_none();
                    assert_eq!(removed, change.owner != Owner::Combobox);
                    assert!(screen.boxes.popup.is_none(), "{form:?}");
                    if removed {
                        assert!(!screen.core.tree().is_composing(screen.editor));
                        assert!(screen.boxes.controls.is_empty());
                    } else {
                        assert!(!screen.state().model.is_open(), "{form:?}");
                        // The tree's composition lasts until its own end.
                        screen.finish(confirmed);
                        assert!(!screen.state().model.is_open(), "{form:?}");
                        assert!(screen.boxes.popup.is_none(), "{form:?}");
                    }
                    assert!(screen.hits.borrow().is_empty());
                }
            }
        }
    }
}
