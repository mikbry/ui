//! A fixed-length code over one single-line editor. Slots are projections
//! of the editor's text and selection.

use super::text_edit::TextEditState;
use std::ops::Range;

/// Which characters can occupy a slot in a one-time code.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum InputOtpPattern {
    #[default]
    Digits,
    Alphanumeric,
    Any,
}

impl InputOtpPattern {
    pub fn accepts(self, ch: char) -> bool {
        match self {
            Self::Digits => ch.is_ascii_digit(),
            Self::Alphanumeric => ch.is_ascii_alphanumeric(),
            Self::Any => !matches!(ch, '\r' | '\n'),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputOtpState {
    pub value: String,
    pub length: usize,
}

/// Result of a proposed edit or a selection change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputOtpEdit {
    pub accepted: bool,
    pub value_changed: bool,
    pub selection_changed: bool,
    /// A value change that filled the final empty slot.
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputOtp {
    editor: TextEditState,
    length: usize,
    pattern: InputOtpPattern,
}

impl InputOtp {
    pub fn new(length: usize) -> Self {
        Self::with_pattern(length, InputOtpPattern::Digits)
    }

    pub fn with_pattern(length: usize, pattern: InputOtpPattern) -> Self {
        Self {
            editor: TextEditState::default(),
            length,
            pattern,
        }
    }

    pub fn from_value(value: impl Into<String>, length: usize) -> Self {
        Self::from_value_with_pattern(value, length, InputOtpPattern::Digits)
    }

    /// Initialize from up to `length` accepted characters, starting with the
    /// caret at the end of the code.
    pub fn from_value_with_pattern(
        value: impl Into<String>,
        length: usize,
        pattern: InputOtpPattern,
    ) -> Self {
        let value: String = value
            .into()
            .chars()
            .filter(|&ch| pattern.accepts(ch))
            .take(length)
            .collect();
        Self {
            editor: TextEditState::new(value),
            length,
            pattern,
        }
    }

    pub fn value(&self) -> &str {
        self.editor.text()
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn pattern(&self) -> InputOtpPattern {
        self.pattern
    }

    /// The moving end of the selection as a UTF-8 byte offset.
    pub fn caret(&self) -> usize {
        self.editor.caret()
    }

    /// The fixed end of the selection as a UTF-8 byte offset.
    pub fn anchor(&self) -> Option<usize> {
        self.editor.anchor()
    }

    pub fn selection(&self) -> Option<Range<usize>> {
        self.editor.selection().map(|(start, end)| start..end)
    }

    pub fn is_complete(&self) -> bool {
        self.value().chars().count() == self.length
    }

    /// Apply a proposed value and directional selection from a single-line
    /// editor. The retained prefix must match the pattern. Byte offsets are
    /// clamped to that prefix. An invalid edit preserves value and selection.
    pub fn apply_edit(&mut self, value: &str, caret: usize, anchor: Option<usize>) -> InputOtpEdit {
        let value = &value[..slot_offset(value, self.length)];
        if !value.chars().all(|ch| self.pattern.accepts(ch)) {
            return InputOtpEdit::default();
        }
        self.commit(TextEditState::from_parts(value, caret, anchor))
    }

    /// Move only the selection, expressed in UTF-8 byte offsets.
    pub fn set_selection(&mut self, caret: usize, anchor: Option<usize>) -> InputOtpEdit {
        self.commit(TextEditState::from_parts(self.value(), caret, anchor))
    }

    /// Select a filled slot for replacement, or move to the first empty slot.
    pub fn place_caret(&mut self, slot: usize) -> InputOtpEdit {
        let slot = slot.min(self.length.saturating_sub(1));
        let start = slot_offset(self.value(), slot);
        let end = slot_offset(self.value(), slot + 1);
        self.set_selection(end, Some(start))
    }

    /// Advance between slots, or extend the current character selection.
    pub fn move_slot(&mut self, forward: bool, extend: bool) {
        if extend {
            if forward {
                self.editor.move_right(true);
            } else {
                self.editor.move_left(true);
            }
        } else if let Some(slot) = self.active_slot() {
            self.place_caret(if forward {
                slot + 1
            } else {
                slot.saturating_sub(1)
            });
        }
    }

    /// Place initial focus after a partial code or on the last filled slot.
    pub fn focus_end(&mut self) -> InputOtpEdit {
        self.place_caret(self.value().chars().count())
    }

    /// The first active slot. A complete code keeps its last slot active when
    /// the editor reports a collapsed caret at the end.
    pub fn active_slot(&self) -> Option<usize> {
        let start = self
            .selection()
            .map_or_else(|| self.caret(), |range| range.start);
        self.length
            .checked_sub(1)
            .map(|last| self.value()[..start].chars().count().min(last))
    }

    /// A selection spanning multiple characters activates all its slots.
    pub fn slot_is_active(&self, slot: usize) -> bool {
        if let Some(range) = self.selection() {
            let start = slot_offset(self.value(), slot);
            slot < self.length && range.contains(&start)
        } else {
            self.active_slot() == Some(slot)
        }
    }

    /// Insert an accepted character at the caret or replace the selection.
    /// Returns whether the value changed.
    pub fn insert(&mut self, ch: char) -> bool {
        let mut bytes = [0; 4];
        self.apply_paste(ch.encode_utf8(&mut bytes)).value_changed
    }

    /// Delete the selection or the character immediately before the caret.
    pub fn backspace(&mut self) -> bool {
        let before = self.value().len();
        self.editor.backspace();
        self.value().len() != before
    }

    /// Strip line breaks as in the single-line editor, then validate the
    /// part of the paste that fits without displacing existing characters.
    pub fn apply_paste(&mut self, text: &str) -> InputOtpEdit {
        let selected = self
            .selection()
            .map_or(0, |range| self.value()[range].chars().count());
        let available = self.length - self.value().chars().count() + selected;
        let text = super::text_edit::strip_line_breaks(text);
        let text = &text[..slot_offset(&text, available)];
        if !text.chars().all(|ch| self.pattern.accepts(ch)) {
            return InputOtpEdit::default();
        }
        let mut editor = self.editor.clone();
        if !text.is_empty() {
            editor.insert_str(text);
        }
        self.commit(editor)
    }

    /// Legacy paste filters disallowed characters before filling the field.
    pub fn paste(&mut self, text: &str) -> bool {
        let filtered: String = text
            .chars()
            .filter(|&ch| self.pattern.accepts(ch))
            .collect();
        self.apply_paste(&filtered).value_changed
    }

    fn commit(&mut self, editor: TextEditState) -> InputOtpEdit {
        let was_complete = self.is_complete();
        let value_changed = self.value() != editor.text();
        let selection_changed = self.caret() != editor.caret() || self.anchor() != editor.anchor();
        self.editor = editor;
        InputOtpEdit {
            accepted: true,
            value_changed,
            selection_changed,
            completed: value_changed && !was_complete && self.is_complete(),
        }
    }
}

fn slot_offset(value: &str, slot: usize) -> usize {
    value
        .char_indices()
        .nth(slot)
        .map_or(value.len(), |(offset, _)| offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_edits_clip_the_proposal_then_validate_it_atomically() {
        let mut otp = InputOtp::from_value_with_pattern("AB", 3, InputOtpPattern::Alphanumeric);
        assert_eq!(
            otp.apply_edit("AB", 0, Some(2)),
            InputOtpEdit {
                accepted: true,
                selection_changed: true,
                ..Default::default()
            }
        );
        let before = otp.clone();
        assert_eq!(otp.apply_edit("A!B", 3, None), InputOtpEdit::default());
        assert_eq!(otp, before);
        assert_eq!(
            otp.apply_edit("Az9!", 4, None),
            InputOtpEdit {
                accepted: true,
                value_changed: true,
                selection_changed: true,
                completed: true,
            }
        );
        assert_eq!((otp.value(), otp.caret(), otp.anchor()), ("Az9", 3, None));
    }

    #[test]
    fn completion_tracks_only_a_value_transition_into_a_full_code() {
        let mut otp = InputOtp::from_value("1234", 4);
        assert!(!otp.set_selection(1, Some(3)).completed);
        assert!(!otp.apply_edit("4321", 4, None).completed);
        assert!(!otp.apply_edit("", 0, None).completed);
        assert!(otp.apply_edit("9876", 4, None).completed);
        assert!(!otp.apply_edit("9876", 4, None).completed);
    }

    #[test]
    fn single_line_paste_strips_line_breaks_before_bounding_and_validation() {
        let mut otp = InputOtp::new(4);
        assert!(otp.apply_paste("12\r\n34").completed);
        assert_eq!(otp.value(), "1234");
        otp.place_caret(1);
        assert!(otp.apply_paste("\n89").value_changed);
        assert_eq!(otp.value(), "1834");
    }

    #[test]
    fn strict_paste_preserves_the_suffix_and_rejects_without_losing_selection() {
        let mut otp = InputOtp::from_value_with_pattern("AB12", 4, InputOtpPattern::Alphanumeric);
        otp.set_selection(1, Some(3));
        assert_eq!(otp.selection(), Some(1..3));
        assert_eq!(otp.apply_paste("?9"), InputOtpEdit::default());
        assert_eq!(
            (otp.value(), otp.caret(), otp.anchor()),
            ("AB12", 1, Some(3))
        );
        assert!(otp.apply_paste("z9long").value_changed);
        assert_eq!((otp.value(), otp.caret(), otp.anchor()), ("Az92", 3, None));
    }

    #[test]
    fn unicode_edits_preserve_byte_boundaries_and_activate_the_selected_slots() {
        let mut otp = InputOtp::with_pattern(3, InputOtpPattern::Any);
        assert!(otp.apply_edit("é🦀中tail", 9, Some(2)).completed);
        assert_eq!(otp.value(), "é🦀中");
        assert_eq!(otp.selection(), Some(2..9));
        assert_eq!(otp.active_slot(), Some(1));
        assert!(!otp.slot_is_active(0));
        assert!(otp.slot_is_active(1));
        assert!(otp.slot_is_active(2));
        assert!(!otp.slot_is_active(3));
        otp.set_selection(4, Some(1));
        assert_eq!((otp.caret(), otp.anchor()), (2, Some(0)));
        assert!(otp.slot_is_active(0));
        assert!(!otp.apply_edit("é\n中", 4, None).accepted);
        assert!(otp.insert('ø'));
        assert_eq!(otp.value(), "ø🦀中");
    }

    #[test]
    fn focus_and_slot_clicks_select_existing_characters_or_place_an_insertion_caret() {
        let mut otp = InputOtp::from_value("12", 4);
        otp.focus_end();
        assert_eq!(otp.selection(), None);
        assert_eq!(otp.active_slot(), Some(2));
        otp.place_caret(0);
        assert_eq!(otp.selection(), Some(0..1));
        assert!(otp.insert('3'));
        assert_eq!(otp.value(), "32");
        assert!(otp.apply_paste("45").completed);
        otp.focus_end();
        assert_eq!(otp.selection(), Some(3..4));
        assert_eq!(otp.active_slot(), Some(3));
        assert!(otp.backspace());
        assert_eq!(otp.value(), "345");
    }

    #[test]
    fn zero_slots_has_no_active_slot_or_completion_event() {
        let mut otp = InputOtp::new(0);
        assert!(otp.is_complete());
        assert_eq!(otp.active_slot(), None);
        assert!(!otp.slot_is_active(0));
        otp.place_caret(usize::MAX);
        assert_eq!((otp.caret(), otp.anchor()), (0, None));
        assert!(otp.apply_edit("123", usize::MAX, None).accepted);
        assert!(!otp.apply_paste("123").completed);
        assert!(otp.value().is_empty());
    }

    #[test]
    fn insert_appends_accepted_characters_up_to_length() {
        let mut otp = InputOtp::new(4);
        assert!(otp.insert('1'));
        assert!(otp.insert('2'));
        assert_eq!(otp.value(), "12");
        assert!(!otp.is_complete());
    }

    #[test]
    fn insert_rejects_non_digits() {
        let mut otp = InputOtp::new(4);
        assert!(!otp.insert('a'));
        assert_eq!(otp.value(), "");
    }

    #[test]
    fn insert_is_a_no_op_once_complete() {
        let mut otp = InputOtp::from_value("1234", 4);
        assert!(otp.is_complete());
        assert!(!otp.insert('5'));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn backspace_drops_the_last_character() {
        let mut otp = InputOtp::from_value("123", 4);
        assert!(otp.backspace());
        assert_eq!(otp.value(), "12");
    }

    #[test]
    fn backspace_on_an_empty_value_is_a_no_op() {
        let mut otp = InputOtp::new(4);
        assert!(!otp.backspace());
    }

    #[test]
    fn paste_filters_non_digits_and_truncates_to_length() {
        let mut otp = InputOtp::new(4);
        assert!(otp.paste("1a2-3456"));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn paste_into_a_partially_filled_value_fills_only_the_remaining_room() {
        let mut otp = InputOtp::from_value("12", 4);
        assert!(otp.paste("3456"));
        assert_eq!(otp.value(), "1234");
    }

    #[test]
    fn from_value_truncates_an_overlong_initial_value() {
        let otp = InputOtp::from_value("123456789", 4);
        assert_eq!(otp.value(), "1234");
    }

    /// Review (request-changes): `String::truncate(length)` used to
    /// treat `length` (a character count) as a byte offset — each
    /// full-width digit below is 3 UTF-8 bytes, so truncating a
    /// 6-character, 18-byte string at byte offset 4 landed mid-
    /// character and panicked instead of ever reaching a `from_value`
    /// caller.
    #[test]
    fn from_value_does_not_panic_on_multi_byte_characters_past_the_slot_count() {
        let otp = InputOtp::from_value("１２３４５６", 4);
        assert_eq!(otp.value(), "");
    }

    /// Non-digit (here, non-ASCII-digit) characters must be filtered
    /// out the same way `paste` already filters them, not merely
    /// truncated to length — an initial value containing a rejected
    /// character must not leave it in `value` for `is_complete`/
    /// `insert`/`backspace` to have to tolerate.
    #[test]
    fn from_value_filters_non_digits_the_same_way_paste_does() {
        let otp = InputOtp::from_value("1a2-3456", 4);
        assert_eq!(otp.value(), "1234");
    }
}
