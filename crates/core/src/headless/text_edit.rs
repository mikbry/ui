//! `TextEditState` — single-line text-editing state: caret, selection, and
//! IME composition (#185).
//!
//! Pure logic, no winit/host dependency and no OS clipboard access: like
//! `mikui-wgpu`'s `pointer::PointerState`, one instance is owned by the
//! caller and kept across frames (a renderer that's immediate-mode retains
//! no component tree between frames). [`TextEditState::copy`] /
//! [`TextEditState::cut`] hand back an owned `String` for a host-provided
//! clipboard ([`crate::platform::PlatformHost`]) to store;
//! [`TextEditState::paste`] takes an owned `&str` the host supplies.
//! Nothing in this module touches an OS API.
//!
//! Positions (`caret`, selection bounds, composing range) are byte offsets
//! into [`TextEditState::text`], always on a UTF-8 char boundary. Movement
//! steps by `char`, not by byte, so multi-byte scalars (accents, CJK) move
//! correctly in one key press. Grapheme-cluster-aware movement (so e.g. a
//! base character + combining marks, or an emoji ZWJ sequence, moves as one
//! unit) is out of scope here — deferred to whichever issue adds a
//! grapheme-segmentation dependency.
//!
//! [`TextEditState`] only tracks logical state; it has no pixel/x-position
//! concept and no fixed-width character count. Caret/selection pixel
//! placement for rendering is each backend's own concern — e.g.
//! `mikui-wgpu`'s `components::text_field::text_field_editable` uses an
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
//! `mikui-wgpu`/`mikui-web` already do.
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
use crate::state::State;

/// Cursor/selection/composition state for a single-line editable text field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextEditState {
    text: String,
    /// Byte offset, always on a char boundary.
    caret: usize,
    /// Byte offset of the selection anchor. `None` means no selection;
    /// collapses to `None` whenever `anchor == caret`.
    anchor: Option<usize>,
    /// Byte range `[start, end)` of IME preedit text currently inlined into
    /// `text`, while a composition is in progress.
    composing: Option<(usize, usize)>,
    /// `(text, caret, anchor)` exactly as they were the instant the
    /// current composition began — `Some` whenever `composing` is,
    /// `None` otherwise (review follow-up). [`Self::set_composing`]
    /// takes this snapshot only on a *fresh* composition (not on a later
    /// `set_composing` call within the same session, which only ever
    /// replaces the preedit itself) — specifically so
    /// [`Self::cancel_composing`] can restore the field to exactly what
    /// it looked like before composing started, selection included,
    /// instead of merely deleting the current preedit range and leaving
    /// behind whatever that first `set_composing` call had already
    /// destroyed via `delete_selection`. Before this field existed,
    /// starting a composition with an active selection (`"hello"` with
    /// `"ell"` selected), then cancelling, permanently lost the deleted
    /// selection — `cancel_composing` only ever knew how to remove the
    /// preedit text itself, with no memory of what came before it.
    composing_snapshot: Option<(String, usize, Option<usize>)>,
    /// Whether the composing cursor should render as hidden (#317 review
    /// round 9, P2) — mirrors `winit::event::Ime::Preedit`'s own doc:
    /// "When it's `None`, the cursor should be hidden." Meaningless
    /// (never read for anything) while [`Self::is_composing`] is
    /// `false` — a caller that wants to know whether the caret should
    /// currently be drawn must check both, via
    /// [`Self::composing_cursor_hidden`]'s own doc, not this field
    /// alone. A *separate* field from [`Self::set_composing`]'s own
    /// `cursor: Option<usize>` parameter on purpose: that parameter's
    /// `None` already means "no explicit position given, default to
    /// the end" for every pre-existing (non-winit) caller of this
    /// method, so overloading it to also mean "hidden" would have
    /// silently changed what dozens of already-passing tests exercise
    /// without them asking for that.
    composing_cursor_hidden: bool,
    /// Whether this field currently has keyboard focus — [`Focusable`]'s
    /// backing store (#449). Purely additive: no inherent method below
    /// reads or depends on it, so a caller that builds a fresh
    /// `TextEditState` per frame (via [`Self::from_parts`]) and tracks
    /// focus itself, same as `mikui-wgpu`/`mikui-web` already do, is
    /// unaffected either way.
    focused: bool,
}

impl State for TextEditState {}

/// Plain (non-modified) events [`TextEditState`] can [`HeadlessComponent::
/// handle_event`]. Matches [`KeyboardInteractable::handle_key_down`]'s own
/// plain-key vocabulary — a host needing a modified combination (Shift to
/// extend a selection, Ctrl+A to select all, a clipboard shortcut, …) calls
/// the corresponding inherent method on [`TextEditState`] directly instead
/// of going through this enum, the same way every existing
/// `mikui-wgpu`/`mikui-web` call site already does.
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
            composing_snapshot: None,
            composing_cursor_hidden: false,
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
            composing_snapshot: None,
            composing_cursor_hidden: false,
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
        self.composing
    }

    pub fn is_composing(&self) -> bool {
        self.composing.is_some()
    }

    /// Whether the composing cursor should currently render as hidden
    /// (#317 review round 9, P2) — `false` whenever [`Self::is_composing`]
    /// is `false`, since there is no composing cursor to hide at all; a
    /// caller deciding whether to paint a caret must check
    /// `is_composing() && !composing_cursor_hidden()` the same way it
    /// already checks focus — see [`Self::composing_cursor_hidden`]'s own
    /// field doc for why this is a separate flag from
    /// [`Self::set_composing`]'s `cursor` parameter.
    pub fn composing_cursor_hidden(&self) -> bool {
        self.is_composing() && self.composing_cursor_hidden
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

    /// Move the caret one char left. A plain (non-extending) move with an
    /// active selection collapses to the selection start instead of moving
    /// one further char, matching standard text-field behavior.
    pub fn move_left(&mut self, extend_selection: bool) {
        if !extend_selection {
            if let Some((start, _)) = self.selection() {
                self.anchor = None;
                self.caret = start;
                self.normalize();
                return;
            }
        }
        let pos = prev_char_boundary(&self.text, self.caret);
        self.set_caret(pos, extend_selection);
    }

    /// Move the caret one char right. See [`Self::move_left`] for the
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
        let pos = next_char_boundary(&self.text, self.caret);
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

    /// Delete the selection, or the char before the caret.
    pub fn backspace(&mut self) {
        if self.delete_selection().is_none() && self.caret != 0 {
            self.resolve_composing_before_edit();
            let start = prev_char_boundary(&self.text, self.caret);
            self.text.replace_range(start..self.caret, "");
            self.caret = start;
        }
        self.normalize();
    }

    /// Delete the selection, or the char after the caret.
    pub fn delete(&mut self) {
        if self.delete_selection().is_none() && self.caret != self.text.len() {
            self.resolve_composing_before_edit();
            let end = next_char_boundary(&self.text, self.caret);
            self.text.replace_range(self.caret..end, "");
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
    ///
    /// #317 review round 10, finding 3: kept at its original two-argument
    /// signature on purpose — this is a `pub fn` on a `pub` type, so a
    /// third required argument here would have broken every downstream
    /// crate calling it, not just this workspace's own call sites. A
    /// caller that cares whether the composing cursor should render as
    /// hidden sets that *separately*, via [`Self::set_composing_cursor_hidden`],
    /// right after this call — see that method's own doc for why it's
    /// additive rather than a new parameter here. Resets
    /// [`Self::composing_cursor_hidden`] to `false` on every call,
    /// matching what every pre-existing caller of this two-argument
    /// signature already implicitly expected (visible, unless told
    /// otherwise) before that flag existed at all.
    pub fn set_composing(&mut self, preedit: &str, cursor: Option<usize>) {
        // `cursor` is a byte offset into the *unstripped* `preedit` the host
        // handed us, so it must be clamped and remapped against that string
        // before stripping — remapping against the already-stripped string
        // would leave it pointing at whatever byte happened to end up at
        // that offset post-strip, which isn't a char boundary in general
        // (e.g. `cursor` landing inside a multi-byte char that shifted left
        // to fill the gap left by a removed `\n`).
        self.composing_cursor_hidden = false;
        let cursor = cursor.unwrap_or(preedit.len()).min(preedit.len());
        let (preedit, cursor) = strip_line_breaks_with_cursor(preedit, cursor);
        let start = if let Some((start, end)) = self.composing.take() {
            self.text.replace_range(start..end, "");
            start
        } else {
            // A fresh composition — snapshot the field exactly as it is
            // right now, selection included, before `delete_selection`
            // destroys it, so `cancel_composing` has something to
            // restore (review follow-up — see `composing_snapshot`'s
            // own doc).
            self.composing_snapshot = Some((self.text.clone(), self.caret, self.anchor));
            self.delete_selection();
            self.caret
        };
        self.text.insert_str(start, &preedit);
        let end = start + preedit.len();
        self.composing = Some((start, end));
        self.caret = start + cursor;
        self.normalize();
    }

    /// Mark whether the composing cursor should render as hidden (#317
    /// review round 9, P2, re-landed in round 10 as its own additive
    /// method — see [`Self::set_composing`]'s own doc for why it isn't a
    /// parameter there instead). Mirrors `winit::event::Ime::Preedit`'s
    /// own doc: "When it's `None`, the cursor should be hidden." Call
    /// right after [`Self::set_composing`], which always resets this to
    /// `false` first — calling it in the other order would have this
    /// overwritten right back to `false`.
    ///
    /// A no-op bookkeeping-wise while [`Self::is_composing`] is `false`
    /// — nothing currently renders a composing cursor to hide — but
    /// still recorded rather than rejected, since a caller may legitimately
    /// call this once right after `set_composing` establishes a
    /// composition, with no way to have called it in a different order.
    pub fn set_composing_cursor_hidden(&mut self, hidden: bool) {
        self.composing_cursor_hidden = hidden;
    }

    /// Commit the in-progress composition as final text — or, for an IME
    /// that commits directly without a preedit phase, insert `commit_text`
    /// at the caret. Clears composing state; the caret lands just after the
    /// committed text.
    pub fn commit_composing(&mut self, commit_text: &str) {
        if let Some((start, end)) = self.composing.take() {
            let commit_text = strip_line_breaks(commit_text);
            self.text.replace_range(start..end, &commit_text);
            self.caret = start + commit_text.len();
            // Nothing left to cancel back to — see `composing_snapshot`'s
            // own doc on the "`Some` iff `composing` is" invariant.
            self.composing_snapshot = None;
            self.composing_cursor_hidden = false;
        } else {
            self.insert_str(commit_text);
        }
        self.normalize();
    }

    /// Cancel an in-progress composition, restoring the field to exactly
    /// how it looked right before this composition began (review
    /// follow-up) — not merely removing the preedit text, which would
    /// leave behind whatever selection `set_composing` had already
    /// deleted to make room for it. No-op if no composition is in
    /// progress.
    pub fn cancel_composing(&mut self) {
        if self.composing.take().is_some() {
            if let Some((text, caret, anchor)) = self.composing_snapshot.take() {
                self.text = text;
                self.caret = caret;
                self.anchor = anchor;
            }
            self.composing_cursor_hidden = false;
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
        // The preedit text is being folded into ordinary committed text
        // by the caller right after this (same as `commit_composing`),
        // so there's nothing left to cancel back to — keeps the
        // "`composing_snapshot` is `Some` iff `composing` is" invariant
        // true from every path that clears `composing`, not just
        // `commit_composing`/`cancel_composing` themselves.
        self.composing_snapshot = None;
        self.composing_cursor_hidden = false;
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
fn strip_line_breaks(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains(['\r', '\n']) {
        std::borrow::Cow::Owned(s.chars().filter(|c| *c != '\r' && *c != '\n').collect())
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Like [`strip_line_breaks`], but also remaps a byte offset that's valid
/// in `s` (e.g. an IME preedit cursor) into the stripped string — not just
/// clamping it to the new, shorter length, but actually subtracting the
/// bytes removed *before* it, since those bytes no longer exist in the
/// result. Without this, a cursor that lands after a removed `\r`/`\n` ends
/// up pointing at whatever byte shifted into that offset post-strip, which
/// in general isn't even a char boundary (e.g. the middle of a multi-byte
/// char that shifted left to fill the gap) — a cursor in [`TextEditState`]
/// must always land on one.
fn strip_line_breaks_with_cursor(s: &str, cursor: usize) -> (std::borrow::Cow<'_, str>, usize) {
    if !s.contains(['\r', '\n']) {
        return (std::borrow::Cow::Borrowed(s), cursor);
    }
    let removed_before_cursor: usize = s
        .char_indices()
        .take_while(|(byte_idx, _)| *byte_idx < cursor)
        .filter(|(_, c)| *c == '\r' || *c == '\n')
        .map(|(_, c)| c.len_utf8())
        .sum();
    let stripped = s.chars().filter(|c| *c != '\r' && *c != '\n').collect();
    (
        std::borrow::Cow::Owned(stripped),
        cursor - removed_before_cursor,
    )
}

/// The byte offset of the char immediately before `byte_idx` (which must be
/// a valid char boundary), or `0` at the start of the string.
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

fn prev_char_boundary(s: &str, byte_idx: usize) -> usize {
    if byte_idx == 0 {
        return 0;
    }
    s[..byte_idx]
        .char_indices()
        .next_back()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

/// The byte offset of the char immediately after `byte_idx` (which must be a
/// valid char boundary), or `s.len()` at the end of the string.
fn next_char_boundary(s: &str, byte_idx: usize) -> usize {
    s[byte_idx..]
        .char_indices()
        .nth(1)
        .map(|(i, _)| byte_idx + i)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// #317 review round 3 (P2) — cancelling a composition that replaced
    /// an active selection must restore the selection, not merely remove
    /// the preedit and leave the deletion it caused behind. Before
    /// `composing_snapshot` existed, `"hello"` with `"ell"` selected,
    /// then a preedit, then cancel landed on `"ho"` — the first
    /// `set_composing` call's own `delete_selection()` destroyed `"ell"`
    /// with nothing remembering it, so `cancel_composing` could only
    /// remove the preedit it did know about.
    #[test]
    fn cancelling_a_composition_that_replaced_a_selection_restores_it() {
        let mut state = TextEditState::new("hello");
        // Select "ell" (byte range [1, 4)).
        state.move_home(false);
        state.move_right(false);
        for _ in 0..3 {
            state.move_right(true);
        }
        assert_eq!(state.selection(), Some((1, 4)));

        state.set_composing("x", None);
        assert_eq!(state.text(), "hxo");

        state.cancel_composing();
        assert_eq!(
            state.text(),
            "hello",
            "cancelling must restore the text the selection deleted, not \
             just remove the preedit"
        );
        assert_eq!(
            state.selection(),
            Some((1, 4)),
            "the original selection must be restored too"
        );
        assert!(!state.is_composing());
    }

    /// #317 review round 3 (P2): committing (not cancelling) a
    /// composition that replaced a selection must keep the committed
    /// text — `composing_snapshot` existing at all must never leak into
    /// a later, unrelated cancel.
    #[test]
    fn committing_a_composition_that_replaced_a_selection_keeps_the_commit() {
        let mut state = TextEditState::new("hello");
        state.move_home(false);
        state.move_right(false);
        for _ in 0..3 {
            state.move_right(true);
        }
        assert_eq!(state.selection(), Some((1, 4)));

        state.set_composing("x", None);
        state.commit_composing("x");
        assert_eq!(state.text(), "hxo");

        // A later cancel with nothing composing must be a no-op — not
        // reach back into the snapshot the already-committed session
        // left behind.
        state.cancel_composing();
        assert_eq!(state.text(), "hxo");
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

    /// #317 review round 9 (P2), finding 2: `winit::event::Ime::Preedit`'s
    /// own doc — "When it's `None`, the cursor should be hidden" — must
    /// be tracked distinctly from `cursor`'s own "no explicit position,
    /// default to the end" meaning, not conflated with it.
    #[test]
    fn set_composing_cursor_hidden_is_tracked_independently_of_cursor_position() {
        let mut state = TextEditState::new("ab");
        assert!(
            !state.composing_cursor_hidden(),
            "nothing is composing yet, so nothing can be hidden"
        );

        state.set_composing("候補", None);
        state.set_composing_cursor_hidden(true);
        assert!(state.is_composing());
        assert!(
            state.composing_cursor_hidden(),
            "a hidden request must be tracked even though no explicit \
             cursor position was supplied either"
        );
        // The caret still needs a real, usable position for continued
        // editing even while hidden — defaults to the end, same as
        // before this flag existed.
        assert_eq!(state.caret(), "ab".len() + "候補".len());

        // A later preedit update in the same session can un-hide the
        // cursor again.
        state.set_composing("候補2", Some(3));
        assert!(
            !state.composing_cursor_hidden(),
            "a later update with an explicit position must clear the \
             hidden flag, not leave it stuck from the earlier call"
        );

        state.commit_composing("候補2");
        assert!(
            !state.composing_cursor_hidden(),
            "nothing is composing anymore, so nothing can be hidden"
        );
    }

    /// #317 review round 9 (P2), finding 2, sibling check: `cursor_hidden`
    /// must stay independent of `cursor` in the *other* direction too —
    /// an explicit position with the hidden flag set must still track
    /// that real position (for continued editing) while reporting hidden
    /// (for rendering).
    #[test]
    fn set_composing_cursor_hidden_with_an_explicit_position_still_hides() {
        let mut state = TextEditState::new("");
        state.set_composing("ab", Some(1));
        state.set_composing_cursor_hidden(true);
        assert!(state.composing_cursor_hidden());
        assert_eq!(state.caret(), 1);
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
}
