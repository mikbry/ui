//! `TextareaEditState` — multi-line text-editing state: caret, selection,
//! and IME composition (#581).
//!
//! Deliberately a *sibling* of [`super::text_edit::TextEditState`], not an
//! extension of it: that type is single-line by design at multiple layers
//! (its own line-break stripping, plus `mikui_runtime::tree`'s matching
//! enforcement on `NodeKind::TextField`), with extensive existing test
//! coverage pinning that behavior — retrofitting it to allow `\n` would be
//! invasive and regression-prone. This module instead duplicates the
//! caret/selection/IME logic that *is* shared, and adds what multi-line
//! editing needs on top: `\n` is preserved rather than stripped, and
//! [`TextareaEditState::move_up`]/[`TextareaEditState::move_down`] navigate
//! between **explicit newline-delimited lines** — not visual word-wrap,
//! which is a rendering-layer concern each backend handles differently
//! (web's native `<textarea>` wraps for free; `mikui-graphics`/`mikui-console`
//! render literal lines with no visual wrap for v1).
//!
//! Lowers to its own `NodeKind::Custom("textarea", …)` node (see
//! `mikui_core::components::Textarea`), not `NodeKind::TextField`.
//!
//! See [`super::text_edit`]'s own module doc for the shared design: pure
//! logic, no host dependency, byte-offset positions always on a UTF-8 char
//! boundary, movement and deletion by whole grapheme clusters.

use super::text_edit::{
    backspace_range, delete_range, line_range, next_cluster_boundary, prev_cluster_boundary,
    whole_clusters,
};
use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::ComponentState;
use unicode_segmentation::UnicodeSegmentation;

/// Cursor/selection/composition state for a multi-line editable text area.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextareaEditState {
    text: String,
    /// Byte offset, always on a char boundary.
    caret: usize,
    /// Byte offset of the selection anchor. `None` means no selection;
    /// collapses to `None` whenever `anchor == caret`.
    anchor: Option<usize>,
    /// Byte range `[start, end)` of IME preedit text currently inlined into
    /// `text`, while a composition is in progress.
    composing: Option<(usize, usize)>,
    /// The column, counted in clusters, [`Self::move_up`]/[`Self::move_down`] are
    /// trying to land on, across a *chain* of vertical moves — set to the
    /// intended (possibly clamped-away-from) column after every vertical
    /// move, so a short line in between doesn't permanently narrow the
    /// column a later move in the chain aims for. Every other caret-moving
    /// or text-editing method resets this to `None`, so the next vertical
    /// move starts fresh from wherever the caret actually ended up —
    /// standard editor behavior (e.g. move down through a short line, then
    /// a longer one: the longer line's move lands back on the original
    /// column, not the short line's clamped one; but typing or moving
    /// left/right first re-anchors it to the new position).
    preferred_column: Option<usize>,
    focused: bool,
}

impl ComponentState for TextareaEditState {}

/// Plain (non-modified) events [`TextareaEditState`] can
/// [`HeadlessComponent::handle_event`] — see
/// [`super::text_edit::TextEditEvent`]'s own doc for the same "a host
/// needing a modified combination calls the inherent method directly"
/// contract. `InsertNewline` is this type's one addition — Enter inserts a
/// line break here, unlike [`super::text_edit::TextEditState`], where
/// Enter is reserved for the host's own submit/confirm handling.
#[derive(Debug, Clone)]
pub enum TextareaEditEvent {
    InsertChar(char),
    InsertNewline,
    Backspace,
    Delete,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    MoveHome,
    MoveEnd,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for TextareaEditEvent {}

impl TextareaEditState {
    /// New state with `initial` as the text and the caret at its end.
    /// Unlike [`super::text_edit::TextEditState::new`], line breaks are
    /// preserved.
    pub fn new(initial: impl Into<String>) -> Self {
        let text = initial.into();
        let caret = text.len();
        Self {
            text,
            caret,
            anchor: None,
            composing: None,
            preferred_column: None,
            focused: false,
        }
    }

    /// Build state from an existing `(value, caret, anchor)` triple, the
    /// shape `mikui_runtime` carries for a `"textarea"` node's props —
    /// mirrors [`super::text_edit::TextEditState::from_parts`], minus the
    /// line-break stripping.
    pub fn from_parts(value: impl Into<String>, caret: usize, anchor: Option<usize>) -> Self {
        let text = value.into();
        let caret = clamp_to_char_boundary(&text, caret);
        let anchor = anchor
            .map(|a| clamp_to_char_boundary(&text, a))
            .filter(|a| *a != caret);
        Self {
            text,
            caret,
            anchor,
            composing: None,
            preferred_column: None,
            focused: false,
        }
    }

    /// Restore a sticky `preferred_column` a caller persisted from a prior
    /// instance (see the field's own doc comment) — needed because a
    /// caller that builds a fresh `TextareaEditState` per edit via
    /// [`Self::from_parts`] (every backend does, same as
    /// [`super::text_edit::TextEditState`]'s own callers) has nowhere
    /// else to carry it across calls. A no-op unless the very next call
    /// is [`Self::move_up`]/[`Self::move_down`] — any other mutating
    /// method resets it immediately, same as it always does.
    pub fn with_preferred_column(mut self, preferred_column: Option<usize>) -> Self {
        self.preferred_column = preferred_column;
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// The column a chain of [`Self::move_up`]/[`Self::move_down`] calls
    /// is currently trying to land on, if one is in progress — the
    /// counterpart callers persist via [`Self::with_preferred_column`].
    pub fn preferred_column(&self) -> Option<usize> {
        self.preferred_column
    }

    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.caret {
            return None;
        }
        Some(if anchor < self.caret {
            (anchor, self.caret)
        } else {
            (self.caret, anchor)
        })
    }

    pub fn composing(&self) -> Option<(usize, usize)> {
        self.composing
    }

    pub fn is_composing(&self) -> bool {
        self.composing.is_some()
    }

    fn set_caret(&mut self, pos: usize, extend_selection: bool) {
        if extend_selection {
            if self.anchor.is_none() {
                self.anchor = Some(self.caret);
            }
        } else {
            self.anchor = None;
        }
        self.caret = pos;
        // Reset by default; `move_up`/`move_down` re-set it right after
        // calling this, to persist the *intended* column across a chain
        // of vertical moves (see the field's own doc comment).
        self.preferred_column = None;
        self.normalize();
    }

    /// Byte offset of the start of the line `pos` sits on (the char right
    /// after the nearest `\n` at or before `pos`, or `0`).
    fn line_start(&self, pos: usize) -> usize {
        line_range(&self.text, pos).start
    }

    /// Byte offset of the end of the line `pos` sits on (the nearest `\n`
    /// at or after `pos`, or `self.text.len()`).
    fn line_end(&self, pos: usize) -> usize {
        line_range(&self.text, pos).end
    }

    /// Cluster count from the start of `pos`'s line up to `pos` — the
    /// "visual column" [`Self::move_up`]/[`Self::move_down`] try to
    /// preserve across lines.
    fn column_of(&self, pos: usize) -> usize {
        self.text[self.line_start(pos)..pos].graphemes(true).count()
    }

    /// Byte offset `column` clusters into the line starting at `line_start`,
    /// clamped to that line's own end, never inside a cluster.
    fn byte_at_column(&self, line_start: usize, column: usize) -> usize {
        let mut line = &self.text[line_start..self.line_end(line_start)];
        // A carriage return and the line feed after it are one cluster.
        if self.text[line_start + line.len()..].starts_with('\n') {
            line = line.strip_suffix('\r').unwrap_or(line);
        }
        line.grapheme_indices(true)
            .nth(column)
            .map_or(line_start + line.len(), |(i, _)| line_start + i)
    }

    pub fn move_left(&mut self, extend_selection: bool) {
        self.preferred_column = None;
        if !extend_selection {
            if let Some((start, _)) = self.selection() {
                self.anchor = None;
                self.caret = start;
                self.normalize();
                return;
            }
        }
        let pos = prev_cluster_boundary(&self.text, self.caret);
        self.set_caret(pos, extend_selection);
    }

    pub fn move_right(&mut self, extend_selection: bool) {
        self.preferred_column = None;
        if !extend_selection {
            if let Some((_, end)) = self.selection() {
                self.anchor = None;
                self.caret = end;
                self.normalize();
                return;
            }
        }
        let pos = next_cluster_boundary(&self.text, self.caret);
        self.set_caret(pos, extend_selection);
    }

    /// Move the caret up one explicit line, preserving its column across
    /// a chain of vertical moves (clamped to each line's own length where
    /// it's too short — see `preferred_column`). No-op already on
    /// the first line.
    pub fn move_up(&mut self, extend_selection: bool) {
        let current_line_start = self.line_start(self.caret);
        if current_line_start == 0 {
            return;
        }
        let column = self
            .preferred_column
            .unwrap_or_else(|| self.column_of(self.caret));
        let prev_line_start = self.line_start(current_line_start - 1);
        let pos = self.byte_at_column(prev_line_start, column);
        self.set_caret(pos, extend_selection);
        self.preferred_column = Some(column);
    }

    /// Move the caret down one explicit line (see [`Self::move_up`]).
    /// No-op already on the last line.
    pub fn move_down(&mut self, extend_selection: bool) {
        let current_line_end = self.line_end(self.caret);
        if current_line_end == self.text.len() {
            return;
        }
        let column = self
            .preferred_column
            .unwrap_or_else(|| self.column_of(self.caret));
        let next_line_start = current_line_end + 1;
        let pos = self.byte_at_column(next_line_start, column);
        self.set_caret(pos, extend_selection);
        self.preferred_column = Some(column);
    }

    /// Move to the start of the current *line* (not the whole text) —
    /// the multi-line counterpart of
    /// [`super::text_edit::TextEditState::move_home`].
    pub fn move_home(&mut self, extend_selection: bool) {
        let pos = self.line_start(self.caret);
        self.set_caret(pos, extend_selection);
    }

    /// Move to the end of the current line (see [`Self::move_home`]).
    pub fn move_end(&mut self, extend_selection: bool) {
        let mut pos = self.line_end(self.caret);
        // Before the carriage return of a CRLF, which is one cluster.
        if self.text[..pos].ends_with('\r') && self.text[pos..].starts_with('\n') {
            pos -= 1;
        }
        self.set_caret(pos, extend_selection);
    }

    pub fn select_all(&mut self) {
        self.preferred_column = None;
        self.anchor = Some(0);
        self.caret = self.text.len();
        self.normalize();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.normalize();
    }

    /// Resets `preferred_column` — every caller changes `caret`
    /// outside a `move_up`/`move_down` chain, whether or not there's
    /// actually a selection to remove.
    fn delete_selection(&mut self) -> Option<String> {
        self.preferred_column = None;
        let (start, end) = self.selection()?;
        let removed = self.text[start..end].to_string();
        self.text.replace_range(start..end, "");
        self.caret = start;
        self.anchor = None;
        self.normalize();
        Some(removed)
    }

    /// Before a deletion, not before text that replaces the selection, whose
    /// exact range a tool may have chosen.
    fn select_whole_clusters(&mut self) {
        if let Some(selection) = self.selection() {
            let (start, end) = whole_clusters(&self.text, selection);
            (self.anchor, self.caret) = (Some(start), end);
        }
    }

    /// Insert `s` at the caret, replacing the selection if any. Unlike
    /// [`super::text_edit::TextEditState::insert_str`], line breaks in
    /// `s` are preserved — this is a multi-line field.
    pub fn insert_str(&mut self, s: &str) {
        self.preferred_column = None;
        if !s.is_empty() || self.selection().is_some() {
            self.resolve_composing_before_edit();
        }
        self.delete_selection();
        self.text.insert_str(self.caret, s);
        self.caret += s.len();
        self.normalize();
    }

    pub fn insert_char(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.insert_str(c.encode_utf8(&mut buf));
    }

    /// Insert a line break at the caret — Enter's action in a textarea,
    /// unlike [`super::text_edit::TextEditState`], which has no equivalent
    /// (Enter is reserved there for the host's own submit/confirm
    /// handling).
    pub fn insert_newline(&mut self) {
        self.insert_char('\n');
    }

    pub fn backspace(&mut self) {
        self.select_whole_clusters();
        if self.delete_selection().is_none() && self.caret != 0 {
            self.resolve_composing_before_edit();
            let range = backspace_range(&self.text, self.caret);
            self.caret = range.start;
            self.text.replace_range(range, "");
        }
        self.normalize();
    }

    pub fn delete(&mut self) {
        self.select_whole_clusters();
        if self.delete_selection().is_none() && self.caret != self.text.len() {
            self.resolve_composing_before_edit();
            let range = delete_range(&self.text, self.caret);
            self.caret = range.start;
            self.text.replace_range(range, "");
        }
        self.normalize();
    }

    pub fn copy(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.text[start..end].to_string())
    }

    pub fn cut(&mut self) -> Option<String> {
        self.select_whole_clusters();
        self.delete_selection()
    }

    pub fn paste(&mut self, s: &str) {
        self.insert_str(s);
    }

    /// Begin or update an IME composition — mirrors
    /// [`super::text_edit::TextEditState::set_composing`] exactly, minus
    /// the line-break stripping (an IME preedit practically never carries
    /// a literal newline, but this type has no single-line invariant to
    /// protect either way).
    pub fn set_composing(&mut self, preedit: &str, cursor: Option<usize>) {
        self.preferred_column = None;
        let cursor = cursor.unwrap_or(preedit.len()).min(preedit.len());
        let start = if let Some((start, end)) = self.composing.take() {
            self.text.replace_range(start..end, "");
            start
        } else {
            self.delete_selection();
            self.caret
        };
        self.text.insert_str(start, preedit);
        let end = start + preedit.len();
        self.composing = Some((start, end));
        self.caret = start + cursor;
        self.normalize();
    }

    pub fn commit_composing(&mut self, commit_text: &str) {
        self.preferred_column = None;
        if let Some((start, end)) = self.composing.take() {
            self.text.replace_range(start..end, commit_text);
            self.caret = start + commit_text.len();
        } else {
            self.insert_str(commit_text);
        }
        self.normalize();
    }

    pub fn cancel_composing(&mut self) {
        self.preferred_column = None;
        if let Some((start, end)) = self.composing.take() {
            self.text.replace_range(start..end, "");
            self.caret = start;
        }
        self.normalize();
    }

    fn resolve_composing_before_edit(&mut self) {
        self.composing = None;
    }

    fn normalize(&mut self) {
        if self.anchor == Some(self.caret) {
            self.anchor = None;
        }
        if self.composing.is_some() {
            self.anchor = None;
        }
    }
}

impl HeadlessComponent for TextareaEditState {
    type State = Self;
    type Event = TextareaEditEvent;

    fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> &Self::State {
        self
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            TextareaEditEvent::InsertChar(c) => self.insert_char(c),
            TextareaEditEvent::InsertNewline => self.insert_newline(),
            TextareaEditEvent::Backspace => self.backspace(),
            TextareaEditEvent::Delete => self.delete(),
            TextareaEditEvent::MoveLeft => self.move_left(false),
            TextareaEditEvent::MoveRight => self.move_right(false),
            TextareaEditEvent::MoveUp => self.move_up(false),
            TextareaEditEvent::MoveDown => self.move_down(false),
            TextareaEditEvent::MoveHome => self.move_home(false),
            TextareaEditEvent::MoveEnd => self.move_end(false),
            TextareaEditEvent::Focus => self.focus(),
            TextareaEditEvent::Blur => self.blur(),
            TextareaEditEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for TextareaEditState {
    fn focus(&mut self) {
        self.focused = true;
    }

    fn blur(&mut self) {
        self.focused = false;
    }

    fn is_focused(&self) -> bool {
        self.focused
    }
}

impl KeyboardInteractable for TextareaEditState {
    /// Plain (non-modified) key handling — see
    /// [`super::text_edit::TextEditState`]'s own doc for the same
    /// limitation. `"Enter"` inserts a line break (this type's one
    /// addition over `TextEditState`'s key vocabulary); `ArrowUp`/
    /// `ArrowDown` move between explicit lines.
    fn handle_key_down(&mut self, key: &str) {
        match key {
            "ArrowLeft" => self.move_left(false),
            "ArrowRight" => self.move_right(false),
            "ArrowUp" => self.move_up(false),
            "ArrowDown" => self.move_down(false),
            "Home" => self.move_home(false),
            "End" => self.move_end(false),
            "Enter" => self.insert_newline(),
            "Backspace" => self.backspace(),
            "Delete" => self.delete(),
            _ => {
                let mut chars = key.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    if !c.is_control() {
                        self.insert_char(c);
                    }
                }
            }
        }
    }

    fn handle_key_up(&mut self, _key: &str) {
        // No-op, same as every other headless component here.
    }
}

fn clamp_to_char_boundary(s: &str, pos: usize) -> usize {
    let mut pos = pos.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_preserves_line_breaks() {
        let state = TextareaEditState::new("first\nsecond");
        assert_eq!(state.text(), "first\nsecond");
        assert_eq!(state.caret(), "first\nsecond".len());
    }

    #[test]
    fn insert_str_preserves_line_breaks() {
        let mut state = TextareaEditState::new("");
        state.insert_str("first\nsecond");
        assert_eq!(state.text(), "first\nsecond");
    }

    #[test]
    fn enter_key_inserts_a_newline() {
        let mut state = TextareaEditState::new("ab");
        state.move_left(false);
        state.handle_key_down("Enter");
        assert_eq!(state.text(), "a\nb");
        assert_eq!(state.caret(), 2);
    }

    #[test]
    fn move_home_end_operate_on_the_current_line_only() {
        let mut state = TextareaEditState::new("ab\ncd");
        state.move_end(false);
        assert_eq!(state.caret(), 5, "caret starts at the very end (line 2)");
        state.move_home(false);
        assert_eq!(
            state.caret(),
            3,
            "home goes to the start of line 2, not byte 0"
        );
    }

    #[test]
    fn move_up_and_down_preserve_column() {
        // Caret at column 3 of line 1 ("abc|d") — built directly via
        // `from_parts` rather than `move_home` + three `move_right`s,
        // since `new`'s caret starts at the very end of the text (the
        // last line), not line 1.
        let mut state = TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
        assert_eq!(state.caret(), 3);

        state.move_down(false);
        // Line 2 ("xy") is only 2 chars long — must clamp to its end.
        assert_eq!(state.text()[..state.caret()].lines().last(), Some("xy"));
        assert_eq!(state.caret(), 7, "clamped to the end of the short line");

        state.move_down(false);
        // Line 3 ("efgh") is long enough for the *original* column 3
        // ("efg|h") — the sticky preferred column survives passing
        // through the too-short line 2, rather than narrowing to the
        // clamped column (2) that line 2's own landing spot happened to
        // produce.
        assert_eq!(state.caret(), 11);

        state.move_up(false);
        assert_eq!(state.caret(), 7, "back to the end of the short line");

        state.move_up(false);
        assert_eq!(state.caret(), 3, "back to the original column 3 of line 1");
    }

    #[test]
    fn deletion_and_vertical_moves_keep_clusters_whole() {
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        let mut state = TextareaEditState::new(format!("ab\n{family}e\u{301}"));
        state.backspace();
        assert_eq!(state.text(), format!("ab\n{family}"));
        state.backspace();
        assert_eq!(state.text(), "ab\n");

        // Column one of the first line is after the whole family below it.
        let text = format!("ab\n{family}x");
        let mut state = TextareaEditState::from_parts(text, 1, None);
        state.move_down(false);
        assert_eq!(state.caret(), 3 + family.len());
        state.move_up(false);
        assert_eq!(state.caret(), 1);

        // Backspace and Delete from inside a flag take all of it.
        let flag = "\u{1f1eb}\u{1f1f7}";
        for delete in [false, true] {
            let mut state = TextareaEditState::from_parts(format!("a{flag}b"), 5, None);
            if delete {
                state.delete();
            } else {
                state.backspace();
            }
            assert_eq!((state.text(), state.caret()), ("ab", 1));
        }

        let mut state = TextareaEditState::from_parts("x\r\ny", 0, None);
        state.move_end(false);
        state.backspace();
        assert_eq!(state.text(), "\r\ny");

        // The end of a line with a carriage return is not inside the break.
        let mut state = TextareaEditState::from_parts("abc\nx\r\ny", 3, None);
        state.move_down(false);
        assert_eq!(state.caret(), 5);
    }

    #[test]
    fn horizontal_movement_resets_the_sticky_preferred_column() {
        let mut state = TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
        state.move_down(false); // clamped to column 2, end of "xy" (caret 7)
        assert_eq!(state.caret(), 7);
        // A plain left/right move re-anchors the sticky column to
        // wherever the caret actually is now, instead of leaving it
        // pointed at the original column 3.
        state.move_left(false);
        assert_eq!(state.caret(), 6);
        state.move_down(false);
        // Column 1 (from the re-anchored caret, "x|y") of line 3 ("efgh").
        assert_eq!(state.caret(), 9);
    }

    #[test]
    fn preferred_column_round_trips_through_a_fresh_from_parts_instance_per_move() {
        // Every real backend builds a fresh `TextareaEditState` per edit
        // via `from_parts` (same pattern `TextEditState`'s callers use),
        // so the sticky `preferred_column` from `move_up_and_down_preserve_
        // column` only actually survives a chain of moves if the caller
        // persists it out-of-band (into the tree's own props) and feeds
        // it back in via `with_preferred_column` on the next instance.
        let state = TextareaEditState::from_parts("abcd\nxy\nefgh", 3, None);
        assert_eq!(state.preferred_column(), None, "nothing set yet");

        let mut state = state;
        state.move_down(false);
        assert_eq!(state.caret(), 7, "clamped to the end of the short line");
        let persisted_column = state.preferred_column();
        assert_eq!(persisted_column, Some(3), "the original, unclamped column");

        // Simulate the next edit arriving as a brand-new instance, the
        // way a real backend's write-back/rebuild cycle works.
        let mut state = TextareaEditState::from_parts(state.text(), state.caret(), state.anchor())
            .with_preferred_column(persisted_column);
        state.move_down(false);
        assert_eq!(
            state.caret(),
            11,
            "lands on the original column 3 of line 3, not the clamped 2"
        );
    }

    #[test]
    fn move_up_from_the_first_line_is_a_noop() {
        // Built directly at caret 0 (line 1) via `from_parts` — `new`'s
        // caret starts at the very end of the text (the *last* line), so
        // a `move_home` from there would land on line 2's start, not
        // line 1's, and this wouldn't actually exercise the no-op path.
        let mut state = TextareaEditState::from_parts("ab\ncd", 0, None);
        state.move_up(false);
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn move_down_from_the_last_line_is_a_noop() {
        let mut state = TextareaEditState::new("ab\ncd");
        state.move_end(false);
        state.move_down(false);
        assert_eq!(state.caret(), 5);
    }

    #[test]
    fn move_left_right_basic() {
        let mut state = TextareaEditState::new("abc");
        state.move_left(false);
        assert_eq!(state.caret(), 2);
        state.move_right(false);
        assert_eq!(state.caret(), 3);
    }

    #[test]
    fn shift_left_extends_selection_then_plain_left_collapses_to_start() {
        let mut state = TextareaEditState::new("hello");
        state.move_left(true);
        state.move_left(true);
        assert_eq!(state.selection(), Some((3, 5)));
        state.move_left(false);
        assert_eq!(state.caret(), 3);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn select_all_selects_everything_including_newlines() {
        let mut state = TextareaEditState::new("ab\ncd");
        state.select_all();
        assert_eq!(state.selection(), Some((0, 5)));
    }

    #[test]
    fn backspace_deletes_a_newline() {
        let mut state = TextareaEditState::new("a\nb");
        state.move_home(false); // start of line 2, right after \n
        state.backspace();
        assert_eq!(state.text(), "ab");
        assert_eq!(state.caret(), 1);
    }

    #[test]
    fn copy_cut_paste_round_trip() {
        let mut state = TextareaEditState::new("hello world");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        assert_eq!(state.copy(), Some("hello".to_string()));
        assert_eq!(state.cut(), Some("hello".to_string()));
        assert_eq!(state.text(), " world");
        state.paste("goodbye");
        assert_eq!(state.text(), "goodbye world");
    }

    #[test]
    fn ime_composition_lifecycle_commit() {
        let mut state = TextareaEditState::new("ab");
        state.move_left(false);
        state.set_composing("n", None);
        assert_eq!(state.text(), "anb");
        assert!(state.is_composing());
        state.commit_composing("んい");
        assert_eq!(state.text(), "aんいb");
        assert!(!state.is_composing());
    }

    #[test]
    fn ime_composition_cancel_removes_preedit_and_restores_caret() {
        let mut state = TextareaEditState::new("ab");
        state.move_left(false);
        state.set_composing("xyz", None);
        state.cancel_composing();
        assert_eq!(state.text(), "ab");
        assert_eq!(state.caret(), 1);
    }

    #[test]
    fn from_parts_round_trips_value_caret_and_anchor() {
        let state = TextareaEditState::from_parts("ab\ncd", 1, Some(4));
        assert_eq!(state.text(), "ab\ncd");
        assert_eq!(state.caret(), 1);
        assert_eq!(state.anchor(), Some(4));
    }

    #[test]
    fn from_parts_clamps_an_out_of_range_caret() {
        let state = TextareaEditState::from_parts("hi", 999, None);
        assert_eq!(state.caret(), 2);
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut state = TextareaEditState::new("hi");
        assert!(!state.is_focused());
        state.focus();
        assert!(state.is_focused());
        state.blur();
        assert!(!state.is_focused());
    }

    #[test]
    fn handle_event_dispatches_to_the_matching_inherent_method() {
        let mut state = TextareaEditState::new("ab");
        state.handle_event(TextareaEditEvent::MoveLeft);
        assert_eq!(state.caret(), 1);
        state.handle_event(TextareaEditEvent::InsertNewline);
        assert_eq!(state.text(), "a\nb");
    }

    /// Clusters of several characters, between an "a" and a "b".
    const CLUSTERS: [&str; 3] = [
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "\u{1f1eb}\u{1f1f7}",
        "e\u{301}",
    ];

    #[test]
    fn a_deletion_of_a_selection_that_splits_a_cluster_takes_all_of_it() {
        for cluster in CLUSTERS {
            let text = format!("a{cluster}b");
            let inside = 1 + cluster.chars().next().unwrap().len_utf8();
            for ((from, to), left) in [
                // The start inside, the end inside, both inside, neither.
                ((inside, text.len()), "a".to_string()),
                ((0, inside), "b".to_string()),
                (
                    (
                        inside,
                        inside + cluster[inside - 1..].chars().next().unwrap().len_utf8(),
                    ),
                    "ab".to_string(),
                ),
                ((0, 1), format!("{cluster}b")),
                ((text.len() - 1, text.len()), format!("a{cluster}")),
            ] {
                let cut = text.len() - left.len();
                for (caret, anchor) in [(from, to), (to, from)] {
                    let new = || TextareaEditState::from_parts(text.clone(), caret, Some(anchor));
                    let mut state = new();
                    state.backspace();
                    assert_eq!(state.text(), left, "backspace {from}..{to} of {cluster}");
                    let mut state = new();
                    state.delete();
                    assert_eq!(state.text(), left, "delete {from}..{to} of {cluster}");
                    let mut state = new();
                    let removed = state.cut().unwrap();
                    assert_eq!(state.text(), left, "cut {from}..{to} of {cluster}");
                    assert_eq!(removed.len(), cut);
                    // Text put over a selection keeps the exact range.
                    let mut state = new();
                    state.insert_str("x");
                    assert_eq!(state.text(), format!("{}x{}", &text[..from], &text[to..]));
                }
            }
        }
    }
}
