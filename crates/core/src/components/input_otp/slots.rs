//! A single editable element drives ordinary group, slot and separator views.
use super::{HeadlessInputOtp, InputOtp, InputOtpPattern};
use crate::components::{
    field::FieldTarget,
    view_input::{EditorInput, EditorProjection},
    Icon, LowerToTree, LoweringRegistry, TextField, ViewUpdate,
};
use mikui_runtime::{
    view_geometry::{ElementAttributes, ViewGeometry},
    AppTree, ClassParseError, Direction, NodeId, NodeKind, TextVariant,
};
use mikui_style::input_otp::input_otp;
use std::rc::Rc;

type Change = Rc<dyn Fn(&str)>;

#[derive(Default)]
pub(super) struct Options {
    pub(super) id: Option<String>,
    name: Option<String>,
    pattern: InputOtpPattern,
    group: Option<usize>,
    separator: Option<Icon>,
    invalid: bool,
    required: bool,
    large: bool,
    rtl: Option<bool>,
    feedback: Option<(String, String)>,
    change: Option<Change>,
}

impl InputOtp {
    /// Use the shared element composition. The original constructor alone
    /// keeps the legacy custom-node contract for existing integrations.
    pub fn display_slots(mut self) -> Self {
        self.slots.get_or_insert_default();
        self
    }

    /// Maximum number of characters per group. Zero keeps a single group.
    pub fn grouped(mut self, width: usize) -> Self {
        self.slots.get_or_insert_default().group = (width > 0).then_some(width);
        self
    }

    pub fn separator(mut self, icon: Icon) -> Self {
        self.slots.get_or_insert_default().separator = Some(icon);
        self
    }
    pub fn pattern(mut self, pattern: InputOtpPattern) -> Self {
        self.slots.get_or_insert_default().pattern = pattern;
        self
    }
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.slots.get_or_insert_default().id = Some(id.into());
        self
    }
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        self.slots.get_or_insert_default().name = Some(name.into());
        self
    }
    pub fn required(mut self, required: bool) -> Self {
        self.slots.get_or_insert_default().required = required;
        self
    }
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.slots.get_or_insert_default().invalid = invalid;
        self
    }
    pub fn large(mut self, large: bool) -> Self {
        self.slots.get_or_insert_default().large = large;
        self
    }
    pub fn rtl(mut self, rtl: bool) -> Self {
        self.slots.get_or_insert_default().rtl = Some(rtl);
        self
    }
    pub fn with_feedback(mut self, empty: impl Into<String>, prefix: impl Into<String>) -> Self {
        self.slots.get_or_insert_default().feedback = Some((empty.into(), prefix.into()));
        self
    }
    pub fn on_change(mut self, change: impl Fn(&str) + 'static) -> Self {
        self.slots.get_or_insert_default().change = Some(Rc::new(change));
        self
    }
}

struct Parts {
    groups: Vec<NodeId>,
    cells: Vec<(NodeId, NodeId)>,
    feedback: Option<(NodeId, String, String)>,
    large: bool,
    change: Option<Change>,
    complete: Option<Rc<dyn Fn()>>,
}

#[derive(Clone)]
struct Mounted {
    parts: Rc<Parts>,
    model: HeadlessInputOtp,
    focused: bool,
    invalid: bool,
    disabled: bool,
}

impl PartialEq for Mounted {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.parts, &other.parts)
            && self.model == other.model
            && self.focused == other.focused
            && self.invalid == other.invalid
            && self.disabled == other.disabled
    }
}

fn part(tree: &mut AppTree, node: NodeId, name: &str) {
    tree.set_presentation(node, ElementAttributes(vec![("data-slot", name.into())]));
}

pub(super) fn lower(
    input: &mut InputOtp,
    options: Options,
    tree: &mut AppTree,
    parent: NodeId,
    registry: &LoweringRegistry,
) -> Result<NodeId, ClassParseError> {
    let recipe = input_otp(options.large);
    let model = HeadlessInputOtp::from_value_with_pattern(
        std::mem::take(&mut input.value),
        input.length,
        options.pattern,
    );
    let width = options.group.unwrap_or(input.length).max(1);
    let separators = input.length.saturating_sub(1) / width;
    let row_width = recipe.row_width(input.length, separators);
    let host_sized = !input.class.trim().is_empty();
    let intrinsic = (!options.large || host_sized) && input.length > 0;
    // Avoid competing width utilities. The order of the application's CSS
    // rules determines which utility wins, regardless of class token order.
    let class = if intrinsic && !crate::components::field::has_width_override(&input.class) {
        recipe.intrinsic_class(row_width)
    } else {
        String::new()
    };
    let root = tree.push_view(parent, format!("{} {} {}", recipe.root, class, input.class))?;
    part(tree, root, "input-otp-container");
    // Any caller class can define a width, including application CSS that
    // the utility parser does not know. Leave those defaults in the CSS layer.
    if intrinsic {
        if host_sized {
            tree.set_presentation(root, mikui_style::element::FallbackWidth(row_width));
        } else {
            tree.set_presentation(root, mikui_style::element::IntrinsicWidth(row_width));
        }
    }
    if let Some(rtl) = options.rtl {
        tree.set_direction(
            root,
            Some(if rtl { Direction::Rtl } else { Direction::Ltr }),
        );
    }
    tree.set_presentation(
        root,
        ViewGeometry {
            max_width: (!host_sized).then_some(row_width),
            full_width: !host_sized && !intrinsic,
            ..Default::default()
        },
    );
    let row = tree.push_view(root, recipe.row)?;
    tree.set_presentation(
        row,
        ViewGeometry {
            full_width: true,
            height: Some(recipe.height),
            ..Default::default()
        },
    );

    // The projected control contributes neither chrome nor an extra column.
    let anchor = tree.push_view(row, recipe.anchor)?;
    tree.declare_opacity(anchor, 0.0);
    let mut field = TextField::new(model.value())
        .disabled(input.disabled)
        .invalid(options.invalid)
        .required(options.required);
    if let Some(id) = options.id {
        field = field.id(id);
    }
    let editor = field.lower_to_tree(tree, anchor, registry)?;
    let (length, pattern) = (input.length, options.pattern);
    // The view may have shortened the code. A composition is not interrupted,
    // nor is its end before the sync has looked at it.
    tree.set_before_compare(editor, move |live, id, kind| {
        let NodeKind::TextField(field) = kind else {
            return;
        };
        let model =
            HeadlessInputOtp::from_value_with_pattern(field.value.as_str(), length, pattern);
        if field.value != model.value() && !live.is_composing(id) && !live.has_dropped_held_text(id)
        {
            field.value = model.value().to_owned();
            field.caret = field.caret.min(model.caret());
            field.anchor = field.anchor.map(|anchor| anchor.min(model.caret()));
        }
    });
    let mut attrs = vec![
        ("data-slot", "input-otp".into()),
        ("maxlength", input.length.to_string()),
        ("autocomplete", "one-time-code".into()),
        ("spellcheck", "false".into()),
        (
            "inputmode",
            if options.pattern == InputOtpPattern::Alphanumeric {
                "text"
            } else {
                "numeric"
            }
            .into(),
        ),
    ];
    if let Some(name) = options.name {
        attrs.push(("aria-label", name));
    }
    match options.pattern {
        InputOtpPattern::Digits => attrs.push(("pattern", "[0-9]*".into())),
        InputOtpPattern::Alphanumeric => attrs.push(("pattern", "[a-zA-Z0-9]*".into())),
        InputOtpPattern::Any => {}
    }
    tree.set_presentation(editor, ElementAttributes(attrs));
    tree.set_binding(root, FieldTarget(editor));
    let strip = tree.push_view(row, recipe.row)?;
    tree.set_presentation(
        strip,
        ViewGeometry {
            fill: true,
            gap: Some(recipe.gap),
            ..Default::default()
        },
    );
    tree.set_presentation(
        strip,
        ElementAttributes(vec![("aria-hidden", "true".into())]),
    );
    let mut outputs = vec![strip];
    let mut groups = Vec::new();
    let mut cells = Vec::new();
    for start in (0..input.length).step_by(width) {
        if start > 0 {
            let divider = tree.push_view(strip, recipe.separator)?;
            tree.set_presentation(
                divider,
                ElementAttributes(vec![
                    ("role", "separator".into()),
                    ("data-slot", "input-otp-separator".into()),
                ]),
            );
            if let Some(icon) = options.separator.clone() {
                icon.size(recipe.separator_size)
                    .lower_to_tree(tree, divider, registry)?;
            } else {
                tree.push_text(divider, "−", TextVariant::Body, recipe.character)?;
            }
        }
        let count = width.min(input.length - start);
        let group = tree.push_view(strip, recipe.group)?;
        part(tree, group, "input-otp-group");
        tree.set_presentation(
            group,
            ViewGeometry {
                fill: true,
                grow: Some(count.min(u16::MAX as usize) as u16),
                equal_children: true,
                padding: Some(recipe.border),
                gap: Some(recipe.border),
                height: Some(recipe.height),
                clip: true,
                ..Default::default()
            },
        );
        groups.push(group);
        outputs.push(group);
        for index in 0..count {
            let slot = tree.push_view(group, recipe.slot)?;
            tree.set_presentation(slot, recipe.corners(index == 0, index + 1 == count));
            tree.set_presentation(
                slot,
                ViewGeometry {
                    height: Some(recipe.height - 2 * recipe.border),
                    ..Default::default()
                },
            );
            let character = tree.push_text(slot, "", TextVariant::Body, recipe.character)?;
            cells.push((slot, character));
            outputs.extend([slot, character]);
        }
    }
    let feedback = if let Some((empty, prefix)) = options.feedback {
        let caption = tree.push_text(root, "", TextVariant::Body, recipe.feedback)?;
        tree.set_presentation(caption, ElementAttributes(vec![("role", "status".into())]));
        outputs.push(caption);
        Some((caption, empty, prefix))
    } else {
        None
    };
    EditorProjection::bind(
        tree,
        root,
        row,
        editor,
        cells.iter().map(|pair| pair.0).collect(),
        edit,
    );
    let parts = Rc::new(Parts {
        groups,
        cells,
        feedback,
        large: options.large,
        change: options.change,
        complete: input.on_complete.take(),
    });
    tree.set_binding(
        root,
        Mounted {
            parts,
            model,
            focused: false,
            invalid: options.invalid,
            disabled: input.disabled,
        },
    );
    tree.set_binding(root, ViewUpdate::new(sync, outputs));
    project(tree, root);
    Ok(root)
}

/// A composition's end drops a held program write when the text changed. Text
/// that normalises to the start is no change, so the write shows after all.
fn show_held_after_no_change(tree: &mut AppTree, root: NodeId, editor: NodeId) {
    let Some(mounted) = tree.binding::<Mounted>(root) else {
        return;
    };
    let mut model = mounted.model.clone();
    tree.show_dropped_held_text(editor, |start, ended| {
        // The sync may be behind the text that the composition started from.
        model.apply_edit(start, start.len(), None);
        let mut after = model.clone();
        after.apply_edit(ended, ended.len(), None);
        after.value() == model.value()
    });
}

fn edit(tree: &mut AppTree, root: NodeId, input: EditorInput<'_>) {
    let Some(projection) = tree.binding::<EditorProjection>(root) else {
        return;
    };
    let editor = projection.editor;
    // The end of a composition may not have been synced yet.
    show_held_after_no_change(tree, root, editor);
    let Some(NodeKind::TextField(field)) = tree.get(editor).map(|node| &node.kind) else {
        return;
    };
    // The composing text is not normalised or written back until it ends. A
    // tool's write does not touch it, as it is held.
    let composing = tree.is_composing(editor);
    if field.disabled || composing && !matches!(input, EditorInput::Replace { .. }) {
        return;
    }
    let Some(mounted) = tree.binding::<Mounted>(root) else {
        return;
    };
    let mut model = mounted.model.clone();
    match tree.pending_text(editor) {
        Some((value, caret, anchor)) => model.apply_edit(&value, caret, anchor),
        None => model.apply_edit(&field.value, field.caret, field.anchor),
    };
    match input {
        EditorInput::Insert(text) => {
            model.apply_paste(text);
        }
        EditorInput::Arrow { left, extend } => {
            model.move_slot(left == (tree.direction(editor) == Direction::Rtl), extend);
        }
        EditorInput::Replace { range, text, taken } => {
            if let Some((anchor, caret)) = range {
                model.set_selection(caret, Some(anchor));
            }
            if !text.is_empty() {
                // A full code has no room, which is not an error of a paste.
                let room = model.selection().is_some() || !model.is_complete();
                if !(model.apply_paste(text).accepted && room) {
                    taken.set(false);
                    return;
                }
            } else if model.selection().is_some() {
                model.backspace();
            }
        }
    }
    if composing {
        let next = (model.value().to_owned(), model.caret(), model.anchor());
        // Holding what is there already would move the caret at the end.
        if tree.pending_text(editor) != Some(next) {
            tree.hold_user_text(editor, model.value(), model.caret(), model.anchor());
        }
        return;
    }
    // Let sync commit this edit and emit the normal change notification.
    tree.set_text_field_value(editor, model.value(), model.caret(), model.anchor());
}

fn sync(tree: &mut AppTree, root: NodeId) -> Option<()> {
    let projection = tree.binding::<EditorProjection>(root)?.clone();
    let editor = projection.editor;
    // Before the position is taken: the sync after the end needs it.
    if tree.is_composing(editor) {
        return None;
    }
    show_held_after_no_change(tree, root, editor);
    // The program's text that a composition's end showed: not a change.
    let shown_held = tree.take_shown_held_text(editor);
    let NodeKind::TextField(field) = &tree.get(editor)?.kind else {
        return None;
    };
    let mut mounted = tree.binding::<Mounted>(root)?.clone();
    let position = projection.take_position();
    let focused = tree.focused_text_field() == Some(editor) && !field.disabled;
    if shown_held.is_none()
        && focused == mounted.focused
        && position.is_none()
        && field.invalid == mounted.invalid
        && field.disabled == mounted.disabled
        && field.value == mounted.model.value()
        && field.caret == mounted.model.caret()
        && field.anchor == mounted.model.anchor()
    {
        return None;
    }
    let model = &mut mounted.model;
    if let Some(shown) = shown_held {
        model.apply_edit(&shown, shown.len(), None);
    }
    let edit = model.apply_edit(&field.value, field.caret, field.anchor);
    if focused {
        if let Some(position) = position {
            model.place_caret(position);
        } else if !mounted.focused {
            model.focus_end();
        }
    }
    mounted.focused = focused;
    mounted.invalid = field.invalid;
    mounted.disabled = field.disabled;
    tree.set_text_field_value(editor, model.value(), model.caret(), model.anchor());
    if edit.value_changed
        && (mounted.parts.change.is_some() || edit.completed && mounted.parts.complete.is_some())
    {
        let parts = mounted.parts.clone();
        let value = model.value().to_owned();
        projection.notify(move || {
            if let Some(change) = &parts.change {
                change(&value);
            }
            if edit.completed {
                if let Some(complete) = &parts.complete {
                    complete();
                }
            }
        });
    }
    tree.set_binding(root, mounted);
    project(tree, root)
}

fn project(tree: &mut AppTree, root: NodeId) -> Option<()> {
    let mounted = tree.binding::<Mounted>(root)?.clone();
    let model = &mounted.model;
    let parts = &mounted.parts;
    let recipe = input_otp(parts.large);
    for &group in &parts.groups {
        tree.set_presentation(group, recipe.frame(mounted.invalid));
        tree.set_presentation(group, recipe.outline(mounted.invalid));
        tree.declare_opacity(
            group,
            if mounted.disabled {
                recipe.disabled_opacity
            } else {
                1.0
            },
        );
    }
    let mut chars = model.value().chars();
    for (index, &(slot, text)) in parts.cells.iter().enumerate() {
        let active = mounted.focused && model.slot_is_active(index);
        let ch = chars.next();
        let content = match ch {
            Some(ch) => ch.to_string(),
            None if active => recipe.caret.to_string(),
            None => String::new(),
        };
        tree.set_text(text, &content);
        tree.set_presentation(slot, recipe.cell(active, mounted.invalid));
        let mut attrs = vec![
            ("data-slot", "input-otp-slot".into()),
            ("data-active", active.to_string()),
        ];
        if mounted.invalid {
            attrs.push(("aria-invalid", "true".into()));
        }
        tree.set_presentation(slot, ElementAttributes(attrs));
    }
    if let Some((caption, empty, prefix)) = &parts.feedback {
        let value = if model.value().is_empty() {
            empty.clone()
        } else {
            format!("{prefix}{}", model.value())
        };
        tree.set_text(*caption, &value);
    }
    Some(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
