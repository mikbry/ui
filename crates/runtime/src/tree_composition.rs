//! Text compositions of an input method, and what happens to the writes that
//! arrive while one is open (ADR 0026).

use serde_json::Value;

use super::{clamp_to_char_boundary, strip_line_breaks, AppTree, NodeId, NodeKind};
use crate::actions::ActionValue;

/// A program's text that waits for a composing field. Opaque except for its
/// text, so that a writer can put back what it replaced. `Debug` never shows
/// the text.
#[derive(Clone, PartialEq)]
pub struct HeldText {
    text: String,
    /// Caret and anchor. A view gives none, so the ones on screen stay.
    selection: Option<(usize, Option<usize>)>,
    /// The `preferred_column` prop of a multi-line editor.
    column: Value,
    by_view: bool,
}

impl HeldText {
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Debug for HeldText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeldText").finish_non_exhaustive()
    }
}

/// One open composition. Never printed.
#[derive(Clone)]
pub(super) struct Composition {
    /// The field as it was at the start. Never changes.
    before: HeldText,
    held: Option<HeldText>,
    /// The edit on screen of a host that does not write it into the field.
    preedit: Option<HeldText>,
}

/// The props that are the text of a multi-line editor.
const TEXT_PROPS: [&str; 4] = ["value", "caret", "anchor", "preferred_column"];

impl AppTree {
    fn is_textarea(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|node| &node.kind),
            Some(NodeKind::Custom { type_name, .. }) if type_name == "textarea"
        )
    }

    /// Whether `id` can compose and report: a `TextField` or a textarea.
    pub(super) fn is_editor(&self, id: NodeId) -> bool {
        matches!(
            self.get(id).map(|node| &node.kind),
            Some(NodeKind::TextField(_))
        ) || self.is_textarea(id)
    }

    /// What an editor shows.
    fn editor_text(&self, id: NodeId) -> Option<HeldText> {
        let (text, selection, column) = match &self.get(id)?.kind {
            NodeKind::TextField(field) => (
                field.value.clone(),
                (field.caret, field.anchor),
                Value::Null,
            ),
            NodeKind::Custom { type_name, props } if type_name == "textarea" => {
                let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
                (
                    props["value"].as_str().unwrap_or("").to_owned(),
                    (offset("caret").unwrap_or(0), offset("anchor")),
                    props["preferred_column"].clone(),
                )
            }
            _ => return None,
        };
        Some(HeldText {
            text,
            selection: Some(selection),
            column,
            by_view: false,
        })
    }

    /// Put `write` on screen, whether or not the field is read-only.
    fn write_editor(&mut self, id: NodeId, write: &HeldText) {
        let Some(shown) = self.editor_text(id) else {
            return;
        };
        let (caret, anchor) = write.selection.or(shown.selection).unwrap_or_default();
        if !self.is_textarea(id) {
            self.update_text_field(id, &write.text, caret, anchor, None);
            return;
        }
        let Some(NodeKind::Custom { props, .. }) = self.get(id).map(|node| &node.kind) else {
            return;
        };
        let mut props = props.clone();
        let caret = clamp_to_char_boundary(&write.text, caret);
        let anchor = anchor
            .map(|anchor| clamp_to_char_boundary(&write.text, anchor))
            .filter(|&anchor| anchor != caret);
        props["value"] = write.text.as_str().into();
        props["caret"] = caret.into();
        props["anchor"] = anchor.into();
        props["preferred_column"] = write.column.clone();
        self.write_custom_props(id, &props);
    }

    pub(super) fn push_text_report(&mut self, id: NodeId) {
        let Some(action) = self.text_change_action(id) else {
            return;
        };
        if let Some(shown) = self.editor_text(id) {
            let value = ActionValue::Text(shown.text);
            self.reports.push_back((action, value));
        }
    }

    pub(super) fn queue_text_report(&mut self, id: NodeId) {
        let disabled = match self.get(id).map(|node| &node.kind) {
            Some(NodeKind::TextField(field)) => field.disabled,
            Some(NodeKind::Custom { props, .. }) => props["disabled"] == true,
            _ => return,
        };
        if !disabled {
            self.push_text_report(id);
        }
    }

    /// The text that a composing field started with.
    pub(super) fn composition_start(&self, id: NodeId) -> Option<&str> {
        self.compositions
            .get(&id)
            .map(|composition| composition.before.text.as_str())
    }

    /// Open a composition on a `TextField` or textarea. Until it ends, a
    /// user's edit ([`edit_text_field`](Self::edit_text_field), or
    /// [`edit_textarea`](Self::edit_textarea)) writes without a report, and a
    /// program's write of the text, caret or anchor is held: nothing on screen
    /// moves, and the last write wins. A second call changes nothing. No
    /// composition opens on a field that is already read-only or disabled, as
    /// it takes no input.
    ///
    /// Only [`end_text_composition`](Self::end_text_composition),
    /// [`confirm_text_composition`](Self::confirm_text_composition),
    /// [`cancel_text_composition`](Self::cancel_text_composition) and the
    /// removal of the node close it.
    pub fn begin_text_composition(&mut self, id: NodeId) {
        let Some(before) = self.editor_text(id) else {
            return;
        };
        if self.takes_no_input(id) {
            return;
        }
        self.dropped_held.remove(&id);
        self.compositions.entry(id).or_insert(Composition {
            before,
            held: None,
            preedit: None,
        });
    }

    fn takes_no_input(&self, id: NodeId) -> bool {
        self.get(id).is_some_and(|node| match &node.kind {
            NodeKind::TextField(field) => {
                field.disabled
                    || node
                        .class
                        .raw()
                        .split_whitespace()
                        .any(|token| token == "readonly")
            }
            NodeKind::Custom { props, .. } => props["disabled"] == true,
            _ => false,
        })
    }

    /// Whether a composition is open on this node.
    pub fn is_composing(&self, id: NodeId) -> bool {
        self.compositions.contains_key(&id)
    }

    /// For a host that keeps composing text outside the field: remember the
    /// whole `(text, caret, anchor)` that the user sees, so that
    /// [`confirm_text_composition`](Self::confirm_text_composition) can commit
    /// it. It is the whole text, as marked text may replace any range. `None`
    /// when nothing is marked. Nothing on screen changes. A user's edit of the
    /// text forgets it. Returns `false` when the node is not composing.
    pub fn set_text_composition_preedit(
        &mut self,
        id: NodeId,
        shown: Option<(&str, usize, Option<usize>)>,
    ) -> bool {
        let Some(composition) = self.compositions.get_mut(&id) else {
            return false;
        };
        composition.preedit = shown.map(|(text, caret, anchor)| HeldText {
            text: text.to_owned(),
            selection: Some((caret, anchor)),
            column: Value::Null,
            by_view: false,
        });
        true
    }

    pub(super) fn forget_preedit(&mut self, id: NodeId) {
        if let Some(composition) = self.compositions.get_mut(&id) {
            composition.preedit = None;
        }
    }

    /// The program's text that waits for the end of the composition.
    pub fn held_text(&self, id: NodeId) -> Option<HeldText> {
        self.compositions.get(&id)?.held.clone()
    }

    /// Remove the held text, so that it leaves no trace, and return it.
    pub fn withdraw_held_text(&mut self, id: NodeId) -> Option<HeldText> {
        self.compositions.get_mut(&id)?.held.take()
    }

    /// Hold `previous` again, or nothing. A writer that takes back only its
    /// own write reads [`held_text`](Self::held_text) before writing and gives
    /// it back here. Returns `false` when the node is not composing.
    pub fn restore_held_text(&mut self, id: NodeId, previous: Option<HeldText>) -> bool {
        let Some(composition) = self.compositions.get_mut(&id) else {
            return false;
        };
        composition.held = previous;
        true
    }

    /// Hold a program's write of a composing `TextField`.
    pub(super) fn hold_field_write(
        &mut self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) {
        if self.is_textarea(id) {
            return;
        }
        let Some(composition) = self.compositions.get_mut(&id) else {
            return;
        };
        let text = strip_line_breaks(value).into_owned();
        let caret = clamp_to_char_boundary(&text, caret);
        let anchor = anchor
            .map(|anchor| clamp_to_char_boundary(&text, anchor))
            .filter(|&anchor| anchor != caret);
        composition.held = Some(HeldText {
            text,
            selection: Some((caret, anchor)),
            column: Value::Null,
            by_view: false,
        });
    }

    /// For a composing textarea: hold the text of `props`, and give back what
    /// to write now, which keeps the text on screen.
    pub(super) fn hold_props(&mut self, id: NodeId, props: &Value) -> Option<Value> {
        if !self.is_textarea(id) {
            return None;
        }
        let NodeKind::Custom { props: shown, .. } = &self.get(id)?.kind else {
            return None;
        };
        let shown = shown.clone();
        let composition = self.compositions.get_mut(&id)?;
        let Some(object) = props.as_object() else {
            return Some(shown);
        };
        let mut now = object.clone();
        for key in TEXT_PROPS {
            match shown.get(key) {
                Some(value) => now.insert(key.to_owned(), value.clone()),
                None => now.remove(key),
            };
        }
        if let Some(text) = props["value"].as_str() {
            let offset = |key: &str| props[key].as_u64().map(|at| at as usize);
            composition.held = Some(HeldText {
                text: text.to_owned(),
                selection: offset("caret").map(|caret| (caret, offset("anchor"))),
                column: props["preferred_column"].clone(),
                by_view: false,
            });
        }
        Some(now.into())
    }

    /// Keep the text that a view gives a composing editor until the
    /// composition ends. `None`, when the view does not decide it, removes
    /// only what a view held.
    pub(crate) fn hold_text(&mut self, id: NodeId, decided: Option<String>) {
        let Some(composition) = self.compositions.get_mut(&id) else {
            return;
        };
        match decided {
            Some(text) => {
                composition.held = Some(HeldText {
                    text,
                    selection: None,
                    column: Value::Null,
                    by_view: true,
                });
            }
            None => composition.held = composition.held.take().filter(|held| !held.by_view),
        }
    }

    /// The input method has finished. If the text differs from the one at the
    /// start, queue one report with it and drop the held text: the handler, or
    /// the next view run, decides then. Otherwise show the held text, without
    /// a report. Does nothing when no composition is open. A component that
    /// normalises its text can still ask for a dropped one with
    /// [`show_dropped_held_text`](Self::show_dropped_held_text).
    pub fn end_text_composition(&mut self, id: NodeId) {
        let Some(Composition { before, held, .. }) = self.compositions.remove(&id) else {
            return;
        };
        let Some(shown) = self.editor_text(id) else {
            return;
        };
        if shown.text != before.text {
            // Not `queue_text_report`: a field disabled meanwhile still
            // reports what was typed.
            self.push_text_report(id);
            if let Some(held) = held {
                let dropped = (before.text, shown.text, held);
                self.dropped_held.insert(id, dropped);
            }
        } else if let Some(held) = held {
            self.show_held(id, &held);
        }
    }

    /// Whether [`show_dropped_held_text`](Self::show_dropped_held_text) has
    /// yet to be asked: the ended text is then best left as it is.
    pub fn has_dropped_held_text(&self, id: NodeId) -> bool {
        self.dropped_held.contains_key(&id)
    }

    /// For a component that normalises its text, after the end of a
    /// composition that dropped a held write. If `unchanged`, given the text at
    /// the start and the ended one, says that they read the same, show the held write as after a
    /// cancel, and return `true`. Ask before writing the normalised text: a
    /// later write wins, and nothing is shown then. It can be asked once.
    pub fn show_dropped_held_text(
        &mut self,
        id: NodeId,
        unchanged: impl FnOnce(&str, &str) -> bool,
    ) -> bool {
        let Some((start, ended, held)) = self.dropped_held.remove(&id) else {
            return false;
        };
        let untouched = self.editor_text(id).is_some_and(|now| now.text == ended);
        if !untouched || !unchanged(&start, &ended) {
            return false;
        }
        self.show_held(id, &held);
        true
    }

    fn show_held(&mut self, id: NodeId, held: &HeldText) {
        self.write_editor(id, held);
        if let Some(shown) = self.editor_text(id) {
            self.shown_held.insert(id, shown.text);
        }
    }

    /// The text that the end of a composition showed from a held write,
    /// without a report. It is given once. A component that reports changes
    /// of its own compares the next one with it, so the program's text is not
    /// taken for the user's.
    pub fn take_shown_held_text(&mut self, id: NodeId) -> Option<String> {
        self.shown_held.remove(&id)
    }

    /// End a composition now and keep what is composing, so that a program can
    /// write at once afterwards. A remembered preedit is written as the user
    /// saw it. Then it is as
    /// [`end_text_composition`](Self::end_text_composition). Returns `false`
    /// when no composition is open.
    pub fn confirm_text_composition(&mut self, id: NodeId) -> bool {
        let Some(composition) = self.compositions.get_mut(&id) else {
            return false;
        };
        if let Some(mut shown) = composition.preedit.take() {
            if !self.is_textarea(id) {
                // A single-line field takes no line break, and drops it itself.
                shown.text = strip_line_breaks(&shown.text).into_owned();
            }
            self.write_editor(id, &shown);
        }
        self.end_text_composition(id);
        true
    }

    /// End a composition now and drop what is composing, so that a program can
    /// write at once afterwards: the text, caret and anchor are those of the
    /// start again, with no report. A held text is then shown. Returns `false`
    /// when no composition is open.
    pub fn cancel_text_composition(&mut self, id: NodeId) -> bool {
        let Some(Composition { before, held, .. }) = self.compositions.remove(&id) else {
            return false;
        };
        self.write_editor(id, &before);
        if let Some(held) = held {
            self.show_held(id, &held);
        }
        true
    }
}
