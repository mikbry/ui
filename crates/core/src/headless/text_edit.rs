//! `TextEditState` — single-line text-editing state: caret, selection, and
//! IME composition (#185).
//!
//! Pure logic, no winit/host dependency and no OS clipboard access: like
//! `mikui-graphics`'s `pointer::PointerState`, one instance is owned by the
//! caller and kept across frames (a renderer that's immediate-mode retains
//! no component tree between frames). [`TextEditState::copy`] /
//! [`TextEditState::cut`] hand back an owned `String` for a host-provided
//! clipboard ([`crate::platform::PlatformHost`]) to store;
//! [`TextEditState::paste`] takes an owned `&str` the host supplies.
//! Nothing in this module touches an OS API.
//!
//! Positions (`caret`, selection bounds, composing range) are byte offsets
//! into [`TextEditState::text`], always on a UTF-8 char boundary. Movement,
//! Backspace and Delete take a whole grapheme cluster, so that a letter with
//! its marks, a flag or an emoji of several code points is one unit. An offset
//! given inside a cluster is accepted; the next step leaves it.
//!
//! [`TextEditState`] only tracks logical state; it has no pixel/x-position
//! concept and no fixed-width character count. Caret/selection pixel
//! placement for rendering is each backend's own concern — e.g.
//! `mikui-graphics`'s `components::text_field::text_field_editable` uses an
//! approximate advance width pending #182's glyph-measurement API, a
//! rendering-layer approximation this logical model doesn't need to know
//! about.
//!
//! ## Relationship to [`super::traits`]
//!
//! [`TextEditState`] implements [`super::traits::HeadlessComponent`] (with
//! `State = Self` — this type already carries its own data, unlike
//! [`super::toggle::Toggle`]'s separate `ToggleState`),
//! [`super::traits::Focusable`], and [`super::traits::KeyboardInteractable`]
//! — the same trio every other interactive headless primitive in this
//! module implements. [`TextEditEvent`] carries only the plain (non-
//! modified) operations [`KeyboardInteractable::handle_key_down`] can
//! express from a bare key name; a host that needs modified combinations
//! (Shift+Arrow to extend a selection, Ctrl+A to select all, …) calls the
//! richer inherent methods below directly, the same way
//! `mikui-graphics`/`mikui-web` already do.
//!
//! ## Invariants
//!
//! Two invariants hold after every mutating method returns:
//!
//! 1. The selection anchor is `None` whenever it would coincide with the
//!    caret, or whenever a composition is in progress (composing owns the
//!    caret exclusively while it's active — see `normalize`).
//! 2. The composing range is always valid relative to the *current* `text`
//!    — no method that changes `text`'s content mutates it without first
//!    resolving any stale composing range (see
//!    `resolve_composing_before_edit`).
//!
//! An earlier version of this module maintained these ad hoc, at whichever
//! call sites a review happened to catch; fixing one case (a collapsed
//! selection) left another (an active composition) unguarded, because
//! nothing forced every mutating method to maintain both. Every mutating
//! method now ends by calling `normalize()`, and every method that edits
//! `text` directly (outside the composing lifecycle itself) starts by
//! calling `resolve_composing_before_edit()` — so a new mutating method
//! added later only has to remember "call these," not re-derive the
//! invariants from scratch.

use super::traits::{Focusable, HeadlessComponent, KeyboardInteractable};
use crate::event::Event;
use crate::state::ComponentState;
use unicode_segmentation::GraphemeCursor;

/// Cursor/selection/composition state for a single-line editable text field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextEditState {
    text: String,
    /// Byte offset, always on a char boundary.
    caret: usize,
    /// Byte offset of the selection anchor. `None` means no selection;
    /// collapses to `None` whenever `anchor == caret`.
    anchor: Option<usize>,
    composing: Option<Composition>,
    /// Whether this field currently has keyboard focus — [`Focusable`]'s
    /// backing store (#449). Purely additive: no inherent method below
    /// reads or depends on it, so a caller that builds a fresh
    /// `TextEditState` per frame (via [`Self::from_parts`]) and tracks
    /// focus itself, same as `mikui-graphics`/`mikui-web` already do, is
    /// unaffected either way.
    focused: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Composition {
    /// Byte range of the preedit in the full display text.
    range: (usize, usize),
    /// Selected clause within that range, in the same byte coordinates.
    selection: Option<(usize, usize)>,
}

impl ComponentState for TextEditState {}

/// Plain (non-modified) events [`TextEditState`] can [`HeadlessComponent::
/// handle_event`]. Matches [`KeyboardInteractable::handle_key_down`]'s own
/// plain-key vocabulary — a host needing a modified combination (Shift to
/// extend a selection, Ctrl+A to select all, a clipboard shortcut, …) calls
/// the corresponding inherent method on [`TextEditState`] directly instead
/// of going through this enum, the same way every existing
/// `mikui-graphics`/`mikui-web` call site already does.
#[derive(Debug, Clone)]
pub enum TextEditEvent {
    InsertChar(char),
    Backspace,
    Delete,
    MoveLeft,
    MoveRight,
    MoveHome,
    MoveEnd,
    Focus,
    Blur,
    KeyDown(String),
}

impl Event for TextEditEvent {}

impl TextEditState {
    /// New state with `initial` as the text and the caret at its end. Line
    /// breaks are stripped, same as every other way text enters this type
    /// ([`Self::insert_str`], [`Self::set_composing`],
    /// [`Self::commit_composing`]) — this is a single-line field.
    pub fn new(initial: impl Into<String>) -> Self {
        let initial = initial.into();
        let text = strip_line_breaks(&initial).into_owned();
        let caret = text.len();
        Self {
            text,
            caret,
            anchor: None,
            composing: None,
            focused: false,
        }
    }

    /// Build state from an existing `(value, caret, anchor)` triple — the
    /// shape `mikui_runtime::TextFieldProps` carries (#312) — rather than
    /// always placing the caret at the end like [`Self::new`]. `caret`/
    /// `anchor` are clamped to a valid char boundary within `value` the
    /// same way `AppTree::set_text_field_value` does, so a caller
    /// round-tripping through the tree never has to re-derive that safety
    /// itself. Like [`Self::new`], line breaks are stripped (single-line
    /// field).
    pub fn from_parts(value: impl Into<String>, caret: usize, anchor: Option<usize>) -> Self {
        let text = strip_line_breaks(&value.into()).into_owned();
        let caret = clamp_to_char_boundary(&text, caret);
        let anchor = anchor
            .map(|a| clamp_to_char_boundary(&text, a))
            .filter(|a| *a != caret);
        Self {
            text,
            caret,
            anchor,
            composing: None,
            focused: false,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The raw, directional selection anchor (#312) — `None` when there's
    /// no selection, otherwise the byte offset the selection extends
    /// *from* (which may be before or after [`Self::caret`]). Unlike
    /// [`Self::selection`], this is not normalized to `start <= end`: it's
    /// the shape `mikui_runtime::TextFieldProps::anchor` carries, so a
    /// caller writing this state back into the tree (e.g. after a
    /// Shift+Left/Right key) round-trips it exactly rather than losing
    /// which end is the moving one.
    pub fn anchor(&self) -> Option<usize> {
        self.anchor
    }

    /// Normalized `(start, end)` with `start <= end`, or `None` when there's
    /// no selection (anchor absent, or coincides with the caret).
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

    /// Byte range `[start, end)` of the in-progress IME composition, if any.
    pub fn composing(&self) -> Option<(usize, usize)> {
        self.composing.as_ref().map(|composing| composing.range)
    }

    /// Byte range of the selected clause in the current preedit, if any.
    pub fn composing_selection(&self) -> Option<(usize, usize)> {
        self.composing.as_ref()?.selection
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
        self.normalize();
    }

    /// Move the caret one cluster left. A plain (non-extending) move with an
    /// active selection collapses to the selection start instead of moving
    /// one further cluster, matching standard text-field behavior.
    pub fn move_left(&mut self, extend_selection: bool) {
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

    /// Move the caret one cluster right. See [`Self::move_left`] for the
    /// collapse-on-plain-move-with-selection behavior.
    pub fn move_right(&mut self, extend_selection: bool) {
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

    pub fn move_home(&mut self, extend_selection: bool) {
        self.set_caret(0, extend_selection);
    }

    pub fn move_end(&mut self, extend_selection: bool) {
        self.set_caret(self.text.len(), extend_selection);
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.text.len();
        self.normalize();
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.normalize();
    }

    /// Delete the current selection, if any, collapsing the caret to its
    /// start. Returns the removed text. Never needs to call
    /// `resolve_composing_before_edit` itself: a selection can't
    /// coexist with an in-progress composition (`normalize`
    /// enforces that), so whenever this actually mutates `text`, composing
    /// is already `None`.
    fn delete_selection(&mut self) -> Option<String> {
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

    /// Insert `s` at the caret, replacing the selection if any. The caret
    /// lands just after the inserted text. Line breaks are stripped — this
    /// is a single-line field, so pasted or typed multi-line text is
    /// flattened onto one line rather than silently violating the
    /// single-line caret/selection rendering contract.
    pub fn insert_str(&mut self, s: &str) {
        let s = strip_line_breaks(s);
        // Only resolve composing when this will actually change `text` —
        // an empty insert with nothing selected is a true no-op and must
        // not have the side effect of silently ending an unrelated
        // in-progress composition.
        if !s.is_empty() || self.selection().is_some() {
            self.resolve_composing_before_edit();
        }
        self.delete_selection();
        self.text.insert_str(self.caret, &s);
        self.caret += s.len();
        self.normalize();
    }

    pub fn insert_char(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.insert_str(c.encode_utf8(&mut buf));
    }

    /// Delete the selection, or the cluster before the caret.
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

    /// Delete the selection, or the cluster after the caret.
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

    /// The selected text, without mutating. `None` if there's no selection
    /// — always the case while composing, since a selection can't coexist
    /// with an in-progress composition (`normalize` enforces that). The
    /// host-provided clipboard ([`crate::platform::PlatformHost`]) stores
    /// the result; this never touches an OS clipboard itself.
    pub fn copy(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        Some(self.text[start..end].to_string())
    }

    /// Remove and return the selected text, for the host clipboard
    /// ([`crate::platform::PlatformHost`]). Always `None` while composing,
    /// for the same reason as [`Self::copy`] — and since it then never
    /// touches `text`, it must never touch `composing` either (unlike
    /// [`Self::insert_str`] / [`Self::backspace`] / [`Self::delete`], a
    /// no-op `cut` is not an edit).
    pub fn cut(&mut self) -> Option<String> {
        self.select_whole_clusters();
        self.delete_selection()
    }

    /// Insert host-supplied clipboard text at the caret, replacing the
    /// selection. `mikui` never reads the OS clipboard itself — the host
    /// hands the string in after reading it (see
    /// [`crate::platform::PlatformHost`]).
    pub fn paste(&mut self, s: &str) {
        self.insert_str(s);
    }

    /// Begin or update an IME composition: replaces any in-progress preedit
    /// with `preedit`, inserting at the caret (replacing the selection, if
    /// any) when no composition was active yet. Mirrors
    /// `winit::event::Ime::Preedit(text, cursor_range)` — `cursor` is the
    /// caret position *within* `preedit`, in bytes, defaulting to
    /// `preedit.len()` when the host doesn't supply one.
    pub fn set_composing(&mut self, preedit: &str, cursor: Option<usize>) {
        self.set_composing_with_cursor_range(preedit, cursor.map(|cursor| (cursor, cursor)));
    }

    /// Update the preedit with both byte offsets of the IME's cursor range.
    /// The second offset places the caret. A nonempty range selects a clause.
    pub fn set_composing_with_cursor_range(
        &mut self,
        preedit: &str,
        cursor_range: Option<(usize, usize)>,
    ) {
        let (anchor, cursor) = cursor_range.unwrap_or((preedit.len(), preedit.len()));
        let remap = |offset| {
            let offset = clamp_to_char_boundary(preedit, offset);
            let removed = preedit.as_bytes()[..offset]
                .iter()
                .filter(|&&byte| matches!(byte, b'\r' | b'\n'))
                .count();
            offset - removed
        };
        let (anchor, cursor) = (remap(anchor), remap(cursor));
        let preedit = strip_line_breaks(preedit);
        let start = if let Some(Composition {
            range: (start, end),
            ..
        }) = self.composing.take()
        {
            self.text.replace_range(start..end, "");
            start
        } else {
            self.delete_selection();
            self.caret
        };
        self.text.insert_str(start, &preedit);
        let end = start + preedit.len();
        self.composing = Some(Composition {
            range: (start, end),
            selection: (anchor != cursor)
                .then_some((start + anchor.min(cursor), start + anchor.max(cursor))),
        });
        self.caret = start + cursor;
        self.normalize();
    }

    /// Commit the in-progress composition as final text — or, for an IME
    /// that commits directly without a preedit phase, insert `commit_text`
    /// at the caret. Clears composing state; the caret lands just after the
    /// committed text.
    pub fn commit_composing(&mut self, commit_text: &str) {
        if let Some(Composition {
            range: (start, end),
            ..
        }) = self.composing.take()
        {
            let commit_text = strip_line_breaks(commit_text);
            self.text.replace_range(start..end, &commit_text);
            self.caret = start + commit_text.len();
        } else {
            self.insert_str(commit_text);
        }
        self.normalize();
    }

    /// Cancel an in-progress composition, removing the preedit text
    /// entirely and restoring the caret to where composition started.
    /// No-op if no composition is in progress.
    pub fn cancel_composing(&mut self) {
        if let Some(Composition {
            range: (start, end),
            ..
        }) = self.composing.take()
        {
            self.text.replace_range(start..end, "");
            self.caret = start;
        }
        self.normalize();
    }

    /// Resolve an in-progress IME composition in place — stop tracking its
    /// range, leaving the preedit text already live in `text` as ordinary
    /// committed text — before any edit that changes `text`'s content and
    /// isn't itself part of the composition lifecycle ([`Self::set_composing`]
    /// / [`Self::commit_composing`] / [`Self::cancel_composing`], which
    /// manage `composing` directly). Without this, such an edit can shift
    /// or shrink `text` while a stale `composing` range still points at the
    /// old positions, so a later `commit_composing` / `cancel_composing`
    /// slices out of bounds and panics. [`Self::insert_str`],
    /// [`Self::backspace`], and [`Self::delete`] call this right before any
    /// point where they're about to mutate `text` directly outside the
    /// composition lifecycle itself. ([`Self::cut`] doesn't need to: a
    /// selection can't coexist with an in-progress composition, so its only
    /// text mutation, via [`Self::delete_selection`], never runs while
    /// composing is active.)
    fn resolve_composing_before_edit(&mut self) {
        self.composing = None;
    }

    /// Enforce the invariants every mutating method must leave true — see
    /// the module-level "Invariants" doc. Every mutating method ends by
    /// calling this.
    fn normalize(&mut self) {
        // A selection collapsed back onto its anchor (e.g. shift+right back
        // to where shift+left started) must drop the anchor, not just leave
        // it coincident with the caret — otherwise it resurfaces as a
        // selection, with byte offsets that are no longer valid, once a
        // later edit moves the caret away again.
        if self.anchor == Some(self.caret) {
            self.anchor = None;
        }
        // A selection and an in-progress composition are mutually
        // exclusive: the composition owns the caret position while it's
        // active, so any anchor set while composing (e.g. a shift+arrow or
        // select_all while an IME composition is in progress) is dropped
        // rather than left to coexist with it.
        if self.composing.is_some() {
            self.anchor = None;
        }
    }
}

impl HeadlessComponent for TextEditState {
    type State = Self;
    type Event = TextEditEvent;

    fn new() -> Self {
        Self::default()
    }

    fn state(&self) -> &Self::State {
        self
    }

    fn handle_event(&mut self, event: Self::Event) {
        match event {
            TextEditEvent::InsertChar(c) => self.insert_char(c),
            TextEditEvent::Backspace => self.backspace(),
            TextEditEvent::Delete => self.delete(),
            TextEditEvent::MoveLeft => self.move_left(false),
            TextEditEvent::MoveRight => self.move_right(false),
            TextEditEvent::MoveHome => self.move_home(false),
            TextEditEvent::MoveEnd => self.move_end(false),
            TextEditEvent::Focus => self.focus(),
            TextEditEvent::Blur => self.blur(),
            TextEditEvent::KeyDown(key) => self.handle_key_down(&key),
        }
    }
}

impl Focusable for TextEditState {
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

impl KeyboardInteractable for TextEditState {
    /// Plain (non-modified) key handling: named navigation/edit keys, plus
    /// any single-char key as typed input. A host that needs a modified
    /// combination (Shift+Arrow to extend a selection, Ctrl+A, a clipboard
    /// shortcut, …) calls the corresponding inherent method directly
    /// instead — this trait's `&str` key has no modifier information to
    /// dispatch on, same limitation every other `KeyboardInteractable`
    /// impl in this module already has.
    fn handle_key_down(&mut self, key: &str) {
        match key {
            "ArrowLeft" => self.move_left(false),
            "ArrowRight" => self.move_right(false),
            "Home" => self.move_home(false),
            "End" => self.move_end(false),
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
        // No-op, same as `Toggle`/`Slider`/`MenuList`.
    }
}

/// Strip `\r` and `\n` from `s`. [`TextEditState`] is a single-line field —
/// both its logical model (one `caret`/selection along one axis) and each
/// backend's rendering assume text never breaks across lines, so any line
/// breaks arriving via paste, typed input, or IME commit/preedit are
/// flattened onto one line rather than silently producing a caret model the
/// renderer can't place.
pub(super) fn strip_line_breaks(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains(['\r', '\n']) {
        std::borrow::Cow::Owned(s.chars().filter(|c| *c != '\r' && *c != '\n').collect())
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Clamp `pos` to `[0, s.len()]`, then snap down to the nearest UTF-8 char
/// boundary at or before it (#312). Mirrors `mikui_runtime::tree`'s private
/// helper of the same name/shape — kept duplicated rather than shared
/// across the crate boundary, same as the rest of this module's pure
/// byte-offset logic.
fn clamp_to_char_boundary(s: &str, pos: usize) -> usize {
    let mut pos = pos.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

/// The start of the grapheme cluster before `at`, a char boundary of `s`, or
/// of the one that `at` is inside; `0` at the start.
pub(super) fn prev_cluster_boundary(s: &str, at: usize) -> usize {
    // With all of the text as its one chunk, a cursor's calls cannot fail.
    GraphemeCursor::new(at, s.len(), true)
        .prev_boundary(s, 0)
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// The end of the grapheme cluster after `at`, a char boundary of `s`, or of
/// the one that `at` is inside; `s.len()` at the end.
pub(super) fn next_cluster_boundary(s: &str, at: usize) -> usize {
    // From the start of the cluster: a step from inside a flag miscounts.
    let mut cursor = GraphemeCursor::new(at, s.len(), true);
    let start = match cursor.is_boundary(s, 0) {
        Ok(false) => prev_cluster_boundary(s, at),
        _ => at,
    };
    GraphemeCursor::new(start, s.len(), true)
        .next_boundary(s, 0)
        .ok()
        .flatten()
        .unwrap_or(s.len())
}

/// Whether `at`, a char boundary of `s`, is within a grapheme cluster.
fn splits_cluster(s: &str, at: usize) -> bool {
    matches!(
        GraphemeCursor::new(at, s.len(), true).is_boundary(s, 0),
        Ok(false)
    )
}

/// What Backspace takes at `at`: the cluster before it, or the whole of the
/// one it is inside.
pub(super) fn backspace_range(s: &str, at: usize) -> std::ops::Range<usize> {
    let end = if splits_cluster(s, at) {
        next_cluster_boundary(s, at)
    } else {
        at
    };
    prev_cluster_boundary(s, at)..end
}

/// `start..end` with each end that is inside a cluster moved out of it: what a
/// deletion of that selection takes, so that no half of a character stays.
pub(crate) fn whole_clusters(s: &str, (start, end): (usize, usize)) -> (usize, usize) {
    let start = if splits_cluster(s, start) {
        prev_cluster_boundary(s, start)
    } else {
        start
    };
    let end = if splits_cluster(s, end) {
        next_cluster_boundary(s, end)
    } else {
        end
    };
    (start, end)
}

/// What Delete takes at `at`, as [`backspace_range`] for Backspace.
pub(super) fn delete_range(s: &str, at: usize) -> std::ops::Range<usize> {
    let start = if splits_cluster(s, at) {
        prev_cluster_boundary(s, at)
    } else {
        at
    };
    start..next_cluster_boundary(s, at)
}

/// The byte range of the run of characters around `at`, which must be a
/// character boundary of `text`: the word the character at `at` belongs to
/// (alphanumerics and `_`), or the whole run of other characters, such as
/// spaces or punctuation. A character is never parted from the marks and
/// joiners that belong to it: `at` may be on one of them. Empty, at `at`, when
/// no character starts there.
pub fn word_range(text: &str, at: usize) -> std::ops::Range<usize> {
    // A whole grapheme cluster is of one kind.
    fn is_word(cluster: &str) -> bool {
        #[cfg(test)]
        tests::LOOKED_AT.set(tests::LOOKED_AT.get() + 1);
        cluster.chars().any(|c| c.is_alphanumeric() || c == '_')
    }
    if at >= text.len() {
        return at..at;
    }
    let mut inside = at;
    while !text.is_char_boundary(inside) {
        inside -= 1;
    }
    // Only the clusters of the word and the two around it are segmented. With
    // all of the text as its one chunk, a cursor never asks for more, so its
    // calls cannot fail.
    let cursor = |from| GraphemeCursor::new(from, text.len(), true);
    let mut back = cursor(inside);
    let start = if matches!(back.is_boundary(text, 0), Ok(true)) {
        inside
    } else {
        back.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
    };
    let mut ahead = cursor(start);
    let mut next = || ahead.next_boundary(text, 0).ok().flatten();
    let mut run = start..next().unwrap_or(text.len());
    let word = is_word(&text[run.clone()]);
    while let Ok(Some(previous)) = back.prev_boundary(text, 0) {
        if is_word(&text[previous..run.start]) != word {
            break;
        }
        run.start = previous;
    }
    while let Some(end) = next() {
        if is_word(&text[run.end..end]) != word {
            break;
        }
        run.end = end;
    }
    run
}

/// The byte range of the line holding `at`, a character boundary of `text`:
/// the text between two `\n`, neither included.
pub fn line_range(text: &str, at: usize) -> std::ops::Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |index| index + 1);
    let end = text[at..].find('\n').map_or(text.len(), |index| at + index);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    std::thread_local! {
        /// The clusters that [`word_range`] has looked at.
        pub(super) static LOOKED_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// The word of `at`, found by segmenting from the beginning of the text.
    fn word_from_the_start(text: &str, at: usize) -> std::ops::Range<usize> {
        if at >= text.len() {
            return at..at;
        }
        let mut run = 0..0;
        let mut class = None;
        for (start, cluster) in text.grapheme_indices(true) {
            let word = cluster.chars().any(|c| c.is_alphanumeric() || c == '_');
            if class != Some(word) {
                if run.contains(&at) {
                    break;
                }
                class = Some(word);
                run.start = start;
            }
            run.end = start + cluster.len();
        }
        run
    }

    #[test]
    fn a_word_found_from_the_middle_is_the_one_found_from_the_start() {
        let flag = "\u{1f1eb}";
        let pieces = [
            "a",
            "b",
            "_",
            "7",
            " ",
            "!",
            "\u{301}",
            "\u{308}",
            "\u{200d}",
            "\u{200c}",
            "\r",
            "\n",
            flag,
            "\u{1f1f7}",
            "\u{1100}",
            "\u{1161}",
            "\u{11a8}",
            "\u{ac00}",
            "\u{ac01}",
            "\u{1f469}",
            "\u{1f4bb}",
            "\u{1f3fd}",
            "\u{fe0f}",
            "\u{20e3}",
            "\u{600}",
            "\u{903}",
            "\u{915}",
            "\u{94d}",
            "\u{93c}",
            "\u{93f}",
            "\u{e01}",
            "\u{e33}",
            "\u{e0020}",
            "\u{2764}",
        ];
        let mut texts: Vec<String> = [
            "",
            "cafe\u{301}s au lait",
            "one\r\ntwo\r\n\r\nthree\n\rfour",
            "\u{1f469}\u{200d}\u{1f4bb} a\u{200d}b \u{1f469}\u{1f3fd}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{1100}\u{1100}\u{1161}\u{11a8}\u{11a8} \u{ac00}\u{11a8}\u{ac01}\u{1161}",
            "\u{915}\u{94d}\u{915}\u{93c}\u{94d}\u{200d}\u{94d}\u{915}\u{94d}\u{915}x \u{915}\u{94d}\u{94d}\u{915}",
        ]
        .map(str::to_owned)
        .into();
        // Runs of flags, odd and even, alone and between other things.
        for count in 1..10 {
            let run = flag.repeat(count);
            texts.push(run.clone());
            texts.push(format!("a{run}b"));
            texts.push(format!(" {run}\u{301}{run} "));
            texts.push(format!("{run}\u{200d}{run}"));
        }
        // Every pair and then longer mixtures, the same on each run.
        for first in pieces {
            for second in pieces {
                texts.push(format!("{first}{second}"));
                texts.push(format!("x{first}{second}{first} {second}"));
            }
        }
        let mut seed = 1_u64;
        for _ in 0..20_000 {
            let mut text = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                text.push_str(pieces[(seed >> 33) as usize % pieces.len()]);
            }
            texts.push(text);
        }
        for text in texts {
            // Offsets inside a character and past the end too.
            for at in 0..=text.len() + 1 {
                assert_eq!(
                    word_range(&text, at),
                    word_from_the_start(&text, at),
                    "{text:?} at {at}"
                );
            }
        }
    }

    #[test]
    fn the_work_for_a_word_does_not_grow_with_the_text_before_it() {
        let text = "word ".repeat(200_000);
        let at = text.len() - 3;
        LOOKED_AT.set(0);
        assert_eq!(word_range(&text, at), at - 2..at + 2);
        // The word, and the cluster on each side that ends it.
        assert!(LOOKED_AT.get() <= 6, "{}", LOOKED_AT.get());
    }

    /// The word of each character of `text`, without repeats.
    fn words(text: &str) -> Vec<&str> {
        let mut words: Vec<&str> = text
            .char_indices()
            .map(|(at, _)| &text[word_range(text, at)])
            .collect();
        words.dedup();
        words
    }

    #[test]
    fn a_word_keeps_its_marks_and_joiners() {
        // A combining accent, Arabic vowel marks, Devanagari vowel signs and
        // a virama, and a zero width joiner.
        for word in [
            "cafe\u{301}",
            "cafe\u{301}s",
            "\u{643}\u{64e}\u{62a}\u{64e}\u{628}\u{64e}",
            "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}",
            "ab\u{200d}cd",
        ] {
            assert_eq!(words(word), [word]);
            let text = format!("{word} next");
            assert_eq!(words(&text), [word, " ", "next"]);
        }
        // A mark stays with the space or the sign that it is on.
        assert_eq!(words("a \u{301}b"), ["a", " \u{301}", "b"]);
    }

    #[test]
    fn plain_text_has_the_words_of_its_characters() {
        let text = "one  two_3, f(x) = -4.5\r\n\t\u{e9}t\u{e9}!";
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        for (at, c) in text.char_indices() {
            let same = |other: char| is_word(other) == is_word(c);
            let start = text[..at]
                .rfind(|other| !same(other))
                .map_or(0, |i| i + text[i..].chars().next().unwrap().len_utf8());
            let end = text[at..]
                .find(|other| !same(other))
                .map_or(text.len(), |i| at + i);
            assert_eq!(word_range(text, at), start..end, "at {at}");
        }
        assert_eq!(word_range(text, text.len()), text.len()..text.len());
    }

    #[test]
    fn new_places_caret_at_end() {
        let state = TextEditState::new("hello");
        assert_eq!(state.text(), "hello");
        assert_eq!(state.caret(), 5);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn from_parts_round_trips_value_caret_and_anchor() {
        let state = TextEditState::from_parts("hello", 2, Some(4));
        assert_eq!(state.text(), "hello");
        assert_eq!(state.caret(), 2);
        assert_eq!(state.anchor(), Some(4));
        assert_eq!(state.selection(), Some((2, 4)));
    }

    #[test]
    fn from_parts_clamps_an_out_of_range_caret_and_anchor() {
        let state = TextEditState::from_parts("hi", 999, Some(999));
        assert_eq!(state.caret(), 2);
        assert_eq!(state.anchor(), None);
    }

    #[test]
    fn from_parts_snaps_a_mid_char_offset_down_to_a_char_boundary() {
        let state = TextEditState::from_parts("é", 1, None);
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn anchor_tracks_which_end_is_moving_after_a_shift_left() {
        let mut state = TextEditState::from_parts("hello", 2, None);
        state.move_left(true);
        // The anchor is the stationary end (2); the caret is the moving one.
        assert_eq!(state.anchor(), Some(2));
        assert_eq!(state.caret(), 1);
    }

    #[test]
    fn new_strips_line_breaks_to_stay_single_line() {
        // Regression for #228 review round 2 P2: `new()` is also a way text
        // enters this type, so it must apply the same single-line
        // normalization as insert_str/set_composing/commit_composing.
        let state = TextEditState::new("first\r\nsecond");
        assert_eq!(state.text(), "firstsecond");
        assert_eq!(state.caret(), "firstsecond".len());
    }

    #[test]
    fn move_left_right_basic() {
        let mut state = TextEditState::new("abc");
        state.move_left(false);
        assert_eq!(state.caret(), 2);
        state.move_left(false);
        state.move_left(false);
        assert_eq!(state.caret(), 0);
        // Stays clamped at the start.
        state.move_left(false);
        assert_eq!(state.caret(), 0);

        state.move_right(false);
        state.move_right(false);
        state.move_right(false);
        assert_eq!(state.caret(), 3);
        // Stays clamped at the end.
        state.move_right(false);
        assert_eq!(state.caret(), 3);
    }

    #[test]
    fn move_left_right_steps_one_char_not_one_byte_on_multibyte_text() {
        // "日本語" is three chars, each 3 UTF-8 bytes (9 bytes total).
        let mut state = TextEditState::new("日本語");
        assert_eq!(state.caret(), 9);
        state.move_left(false);
        assert_eq!(state.caret(), 6);
        state.move_left(false);
        assert_eq!(state.caret(), 3);
        state.move_right(false);
        assert_eq!(state.caret(), 6);
    }

    #[test]
    fn a_whole_cluster_is_moved_over_and_deleted() {
        // A family, a flag, a skin tone and a combining mark.
        for cluster in [
            "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
            "\u{1f1eb}\u{1f1f7}",
            "\u{1f44d}\u{1f3fd}",
            "e\u{301}",
        ] {
            let text = format!("a{cluster}{cluster}");
            let end = 1 + cluster.len();
            let mut state = TextEditState::new(text.clone());
            state.move_left(false);
            assert_eq!(state.caret(), end, "{cluster}");
            state.move_left(false);
            state.move_right(false);
            assert_eq!(state.caret(), end, "{cluster}");
            state.backspace();
            assert_eq!(state.text(), format!("a{cluster}"));
            state.move_home(false);
            state.move_right(false);
            state.delete();
            assert_eq!(state.text(), "a");
            // Backspace and Delete from inside a cluster take all of it.
            let inside = 1 + cluster.chars().next().unwrap().len_utf8();
            for delete in [false, true] {
                let mut state = TextEditState::from_parts(text.clone(), inside, None);
                if delete {
                    state.delete();
                } else {
                    state.backspace();
                }
                assert_eq!(state.text(), format!("a{cluster}"));
                assert_eq!(state.caret(), 1, "{cluster}");
            }
            // An offset inside a cluster is accepted, and steps out of it.
            let inside = 1 + cluster.chars().next().unwrap().len_utf8();
            let mut state = TextEditState::from_parts(text.clone(), inside, None);
            state.move_left(false);
            assert_eq!(state.caret(), 1, "{cluster}");
            let mut state = TextEditState::from_parts(text, inside, None);
            state.move_right(false);
            assert_eq!(state.caret(), end, "{cluster}");
        }
    }

    #[test]
    fn shift_left_extends_selection_then_plain_left_collapses_to_start() {
        let mut state = TextEditState::new("hello");
        state.move_left(true);
        state.move_left(true);
        assert_eq!(state.selection(), Some((3, 5)));
        // Plain (non-shift) left collapses to the selection start rather
        // than moving one further char.
        state.move_left(false);
        assert_eq!(state.caret(), 3);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn shift_right_extends_selection_then_plain_right_collapses_to_end() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        assert_eq!(state.selection(), Some((0, 2)));
        state.move_right(false);
        assert_eq!(state.caret(), 2);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn shift_arrow_back_to_anchor_clears_selection_highlight() {
        let mut state = TextEditState::new("hello");
        state.move_left(true);
        assert!(state.selection().is_some());
        state.move_right(true);
        assert_eq!(state.selection(), None, "anchor == caret collapses");
    }

    #[test]
    fn home_end_move_without_extending_by_default() {
        let mut state = TextEditState::new("hello");
        state.move_left(false);
        state.move_home(false);
        assert_eq!(state.caret(), 0);
        assert_eq!(state.selection(), None);
        state.move_end(false);
        assert_eq!(state.caret(), 5);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn shift_home_end_select_to_bounds() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_end(true);
        assert_eq!(state.selection(), Some((0, 5)));
        state.clear_selection();
        state.move_end(false);
        state.move_home(true);
        assert_eq!(state.selection(), Some((0, 5)));
    }

    #[test]
    fn select_all_selects_everything() {
        let mut state = TextEditState::new("hello");
        state.move_left(false);
        state.select_all();
        assert_eq!(state.selection(), Some((0, 5)));
        assert_eq!(state.caret(), 5);
    }

    #[test]
    fn insert_char_at_caret_without_selection() {
        let mut state = TextEditState::new("helo");
        state.move_left(false);
        state.insert_char('l');
        assert_eq!(state.text(), "hello");
        assert_eq!(state.caret(), 4);
    }

    #[test]
    fn insert_str_replaces_selection() {
        let mut state = TextEditState::new("hello world");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        assert_eq!(state.selection(), Some((0, 5)));
        state.insert_str("goodbye");
        assert_eq!(state.text(), "goodbye world");
        assert_eq!(state.caret(), 7);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn backspace_deletes_selection_when_present() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        state.backspace();
        assert_eq!(state.text(), "llo");
        assert_eq!(state.caret(), 0);
        assert_eq!(state.selection(), None);
    }

    #[test]
    fn backspace_deletes_prev_char_when_no_selection() {
        let mut state = TextEditState::new("hello");
        state.backspace();
        assert_eq!(state.text(), "hell");
        assert_eq!(state.caret(), 4);
    }

    #[test]
    fn backspace_at_start_is_a_noop() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.backspace();
        assert_eq!(state.text(), "hello");
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn delete_removes_selection_when_present() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(true);
        state.move_right(true);
        state.delete();
        assert_eq!(state.text(), "llo");
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn delete_removes_next_char_when_no_selection() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.delete();
        assert_eq!(state.text(), "ello");
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn delete_at_end_is_a_noop() {
        let mut state = TextEditState::new("hello");
        state.delete();
        assert_eq!(state.text(), "hello");
        assert_eq!(state.caret(), 5);
    }

    #[test]
    fn copy_returns_selection_without_mutating() {
        let mut state = TextEditState::new("hello world");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        assert_eq!(state.copy(), Some("hello".to_string()));
        assert_eq!(state.text(), "hello world", "copy must not mutate");
        assert_eq!(state.selection(), Some((0, 5)), "copy must not clear it");
    }

    #[test]
    fn copy_with_no_selection_returns_none() {
        let state = TextEditState::new("hello");
        assert_eq!(state.copy(), None);
    }

    #[test]
    fn cut_removes_and_returns_selection() {
        let mut state = TextEditState::new("hello world");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        assert_eq!(state.cut(), Some("hello".to_string()));
        assert_eq!(state.text(), " world");
        assert_eq!(state.caret(), 0);
    }

    #[test]
    fn paste_inserts_host_supplied_text_replacing_selection() {
        let mut state = TextEditState::new("hello world");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        state.paste("goodbye");
        assert_eq!(state.text(), "goodbye world");
    }

    #[test]
    fn ime_composition_lifecycle_commit() {
        let mut state = TextEditState::new("ab");
        state.move_left(false); // caret between 'a' and 'b'
        state.set_composing("n", None);
        assert_eq!(state.text(), "anb");
        assert!(state.is_composing());
        assert_eq!(state.composing(), Some((1, 2)));

        // IME updates the preedit as the user keeps typing — must replace,
        // not append.
        state.set_composing("ni", None);
        assert_eq!(state.text(), "anib");
        assert_eq!(state.composing(), Some((1, 3)));

        // Commit finalizes the composed text (e.g. IME picks a kanji).
        state.commit_composing("んい");
        assert_eq!(state.text(), "aんいb");
        assert!(!state.is_composing());
        assert_eq!(state.composing(), None);
    }

    #[test]
    fn ime_composition_cancel_removes_preedit_and_restores_caret() {
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("xyz", None);
        assert_eq!(state.text(), "axyzb");
        state.cancel_composing();
        assert_eq!(state.text(), "ab");
        assert_eq!(state.caret(), 1);
        assert!(!state.is_composing());
    }

    #[test]
    fn ime_composing_replaces_selection() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        for _ in 0..5 {
            state.move_right(true);
        }
        state.set_composing("n", None);
        assert_eq!(state.text(), "n");
        assert_eq!(state.composing(), Some((0, 1)));
    }

    #[test]
    fn ime_preedit_cursor_places_caret_within_preedit() {
        let mut state = TextEditState::new("");
        state.set_composing("abc", Some(1));
        assert_eq!(state.caret(), 1);
    }

    #[test]
    fn ime_commit_without_prior_preedit_inserts_directly() {
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.commit_composing("X");
        assert_eq!(state.text(), "aXb");
        assert_eq!(state.caret(), 2);
    }

    #[test]
    fn shift_left_then_shift_right_back_to_anchor_does_not_resurrect_selection() {
        // Regression for #228 review P1: collapsing a selection back onto
        // its anchor via shift+arrow must drop the anchor, not just leave
        // it coincident with the caret.
        let mut state = TextEditState::new("abc");
        state.move_left(true);
        state.move_right(true);
        assert_eq!(state.selection(), None);

        state.insert_char('d');
        state.insert_char('e');
        assert_eq!(state.text(), "abcde");

        // Previously panicked: a stale anchor from the collapsed selection
        // above would be reinterpreted as a real selection once the caret
        // moved away, and `delete_selection` would slice past the now-
        // shorter string.
        state.backspace();
        state.backspace();
        assert_eq!(state.text(), "abc");
    }

    #[test]
    fn backspace_during_composition_resolves_composing_before_edit() {
        // Regression for #228 review P1: an ordinary edit (backspace) while
        // composing must not leave a stale `composing` range pointing past
        // the now-shorter text, or a later cancel/commit panics slicing it.
        let mut state = TextEditState::new("");
        state.set_composing("x", None);
        assert_eq!(state.text(), "x");
        state.backspace();
        assert_eq!(state.text(), "");
        assert!(!state.is_composing());
        // Previously panicked: `composing` was still `Some((0, 1))` here,
        // one byte past the end of the now-empty string.
        state.cancel_composing();
        assert_eq!(state.text(), "");
    }

    #[test]
    fn insert_during_composition_resolves_composing_before_edit() {
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("x", None);
        assert_eq!(state.text(), "axb");
        state.insert_char('y');
        assert_eq!(state.text(), "axyb");
        assert!(!state.is_composing());
        // No-op: composing was already resolved by the insert above.
        state.cancel_composing();
        assert_eq!(state.text(), "axyb");
    }

    #[test]
    fn paste_strips_line_breaks_to_stay_single_line() {
        // Regression for #228 review P2: this is a single-line field, so a
        // multi-line paste is flattened onto one line rather than breaking
        // the caret/selection model's one-line assumption.
        let mut state = TextEditState::new("");
        state.paste("first\r\nsecond");
        assert_eq!(state.text(), "firstsecond");
    }

    #[test]
    fn ime_composing_and_commit_strip_line_breaks() {
        let mut state = TextEditState::new("");
        state.set_composing("a\nb", None);
        assert_eq!(state.text(), "ab");
        state.commit_composing("c\r\nd");
        assert_eq!(state.text(), "cd");
    }

    #[test]
    fn set_composing_cursor_remap_does_not_split_a_multibyte_char() {
        // Regression for #228 review round 2 P1: `cursor` is a byte offset
        // into the *unstripped* preedit the host supplied. "\néx" with
        // cursor 1 means "right after the \n, right before é" — once the
        // \n is stripped, that must land at byte 0 of "éx" (before é, a
        // valid char boundary), not byte 1 (which would be the middle of
        // é's 2-byte UTF-8 encoding).
        let mut state = TextEditState::new("");
        state.set_composing("\néx", Some(1));
        assert_eq!(state.text(), "éx");
        assert_eq!(
            state.caret(),
            0,
            "cursor must land before é, not mid-byte inside it"
        );
        // Previously, an unremapped cursor landed at byte 1 — inside é's
        // 2-byte encoding — and this would panic slicing a non-boundary.
        state.delete();
        assert_eq!(
            state.text(),
            "x",
            "delete must remove all of é, not split it"
        );
    }

    #[test]
    fn set_composing_cursor_remap_counts_only_breaks_before_the_cursor() {
        // A line break *after* the cursor must not affect the remap.
        let mut state = TextEditState::new("");
        state.set_composing("ab\ncd", Some(1));
        assert_eq!(state.text(), "abcd");
        assert_eq!(state.caret(), 1);
    }

    #[test]
    fn set_composing_cursor_remap_handles_crlf_before_cursor() {
        let mut state = TextEditState::new("");
        state.set_composing("ab\r\ncd", Some(5));
        assert_eq!(state.text(), "abcd");
        // Both \r and \n (2 bytes) were before the original cursor (5), so
        // the remapped cursor is 5 - 2 = 3, landing right before 'd'.
        assert_eq!(state.caret(), 3);
    }

    // --- Structural audit regressions (#228 review follow-up): fixing the
    // selection/composing interaction above one call site at a time missed
    // others. These exercise every remaining text/caret/selection-mutating
    // method against both invariants (anchor collapses when it would
    // coincide with the caret or while composing; composing never outlives
    // a text edit that doesn't itself resolve it).

    #[test]
    fn delete_during_composition_resolves_composing_before_edit() {
        let mut state = TextEditState::new("");
        state.set_composing("x", None);
        state.move_home(false); // caret before the preedit, so delete() hits it
        state.delete();
        assert_eq!(state.text(), "");
        assert!(!state.is_composing());
        // Would previously panic: a stale `composing` range past the end.
        state.cancel_composing();
        assert_eq!(state.text(), "");
    }

    #[test]
    fn paste_during_composition_resolves_composing_before_edit() {
        let mut state = TextEditState::new("");
        state.set_composing("xx", None);
        state.paste("y");
        // The preedit "xx" is already live in `text`; resolving composing
        // in place leaves it as ordinary text, so "y" lands after it.
        assert_eq!(state.text(), "xxy");
        assert!(!state.is_composing());
        // Would previously panic: a stale `composing` range past content
        // that's since shifted/grown.
        state.cancel_composing();
        assert_eq!(state.text(), "xxy");
    }

    #[test]
    fn empty_paste_during_composition_does_not_disturb_composing() {
        // Unlike a real insert, an empty insert changes nothing — it must
        // not have the side effect of silently ending an unrelated
        // in-progress composition.
        let mut state = TextEditState::new("");
        state.set_composing("x", None);
        state.paste("");
        assert_eq!(state.text(), "x");
        assert!(state.is_composing(), "empty paste must not end composing");
    }

    #[test]
    fn backspace_at_start_during_composition_does_not_disturb_composing() {
        // A backspace that deletes nothing (caret at the very start, no
        // selection) must not have the side effect of silently ending an
        // unrelated in-progress composition.
        let mut state = TextEditState::new("");
        state.set_composing("x", None);
        state.move_home(false);
        state.backspace();
        assert_eq!(state.text(), "x");
        assert!(
            state.is_composing(),
            "no-op backspace must not end composing"
        );
    }

    #[test]
    fn delete_at_end_during_composition_does_not_disturb_composing() {
        let mut state = TextEditState::new("");
        state.set_composing("x", None);
        state.move_end(false);
        state.delete();
        assert_eq!(state.text(), "x");
        assert!(state.is_composing(), "no-op delete must not end composing");
    }

    #[test]
    fn select_all_while_composing_does_not_create_a_selection() {
        // A selection and an in-progress composition are mutually
        // exclusive — the composition owns the caret while it's active.
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("x", None);
        state.select_all();
        assert_eq!(
            state.selection(),
            None,
            "select_all must not create a selection during composition"
        );
        assert!(state.is_composing(), "composing must survive select_all");
    }

    #[test]
    fn shift_arrow_while_composing_does_not_create_a_selection() {
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("x", None);
        state.move_left(true);
        assert_eq!(
            state.selection(),
            None,
            "shift+arrow must not create a selection during composition"
        );
    }

    #[test]
    fn cut_and_copy_while_composing_return_none_and_leave_composing_untouched() {
        // No selection can exist while composing (enforced by `normalize`),
        // so cut/copy during composition always have nothing to act on —
        // and, unlike insert_str/backspace/delete, a no-op cut is not an
        // edit, so it must not end the composition as a side effect.
        let mut state = TextEditState::new("ab");
        state.move_left(false);
        state.set_composing("x", None);
        state.select_all(); // still no selection — composing excludes it
        assert_eq!(state.copy(), None);
        assert_eq!(state.cut(), None);
        assert_eq!(
            state.text(),
            "axb",
            "cut must not touch text with nothing to cut"
        );
        assert!(
            state.is_composing(),
            "cut/copy must not disturb an unrelated composition"
        );
    }

    #[test]
    fn default_state_is_empty() {
        let state = TextEditState::default();
        assert_eq!(state.text(), "");
        assert_eq!(state.caret(), 0);
        assert_eq!(state.selection(), None);
        assert!(!state.is_composing());
    }

    // ---- #449: HeadlessComponent/Focusable/KeyboardInteractable conformance ----

    #[test]
    fn new_state_is_unfocused() {
        let state = <TextEditState as HeadlessComponent>::new();
        assert!(!state.is_focused());
    }

    #[test]
    fn focus_and_blur_track_focused_state() {
        let mut state = TextEditState::new("hi");
        assert!(!state.is_focused());
        state.focus();
        assert!(state.is_focused());
        state.blur();
        assert!(!state.is_focused());
    }

    #[test]
    fn handle_key_down_moves_caret_and_edits_text() {
        let mut state = TextEditState::new("ab");
        state.handle_key_down("ArrowLeft");
        assert_eq!(state.caret(), 1);
        state.handle_key_down("x");
        assert_eq!(state.text(), "axb");
        state.handle_key_down("Backspace");
        assert_eq!(state.text(), "ab");
        assert_eq!(state.caret(), 1);
        state.handle_key_down("Delete");
        assert_eq!(state.text(), "a");
    }

    #[test]
    fn handle_key_down_ignores_multi_char_unnamed_keys() {
        // A key like "Tab"/"Escape" this module doesn't name must not fall
        // through to insertion just because it's a multi-char string.
        let mut state = TextEditState::new("ab");
        state.handle_key_down("Tab");
        assert_eq!(state.text(), "ab");
    }

    #[test]
    fn handle_event_dispatches_to_the_matching_inherent_method() {
        let mut state = TextEditState::new("ab");
        state.handle_event(TextEditEvent::MoveLeft);
        assert_eq!(state.caret(), 1);
        state.handle_event(TextEditEvent::InsertChar('x'));
        assert_eq!(state.text(), "axb");
        state.handle_event(TextEditEvent::Focus);
        assert!(state.is_focused());
        state.handle_event(TextEditEvent::Blur);
        assert!(!state.is_focused());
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
                    let new = || TextEditState::from_parts(text.clone(), caret, Some(anchor));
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
