use super::{AppKitTextInputError, AppKitTextState};
use std::ops::Range;

pub(super) const TEXT_LIMIT: usize = 64 * 1024;
pub(in crate::macos) const NOT_FOUND: usize = isize::MAX as usize;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::macos) struct NsRange {
    pub location: usize,
    pub length: usize,
}

impl NsRange {
    pub const NONE: Self = Self::new(NOT_FOUND, 0);

    pub const fn new(location: usize, length: usize) -> Self {
        Self { location, length }
    }

    pub fn bytes(self, text: &str) -> Option<Range<usize>> {
        let end = self.location.checked_add(self.length)?;
        let boundary = |offset| {
            let mut units = 0;
            for (byte, ch) in text.char_indices() {
                if units == offset {
                    return Some(byte);
                }
                units += ch.len_utf16();
            }
            (units == offset).then_some(text.len())
        };
        Some(boundary(self.location)?..boundary(end)?)
    }

    pub(in crate::macos) fn from_bytes(text: &str, range: Range<usize>) -> Self {
        Self::new(
            text[..range.start].encode_utf16().count(),
            text[range].encode_utf16().count(),
        )
    }

    pub fn intersect_text(self, text: &str) -> Option<Self> {
        // Substrings may trim split surrogates inward. Edits and selections
        // still require exact boundaries in bytes().
        let mut chars = text.chars();
        let mut start = 0;
        while start < self.location {
            start += chars.next()?.len_utf16();
        }
        if self.length == 0 {
            return (start == self.location).then_some(self);
        }

        let limit = self.location.saturating_add(self.length);
        let mut end = start;
        for ch in chars {
            let next = end + ch.len_utf16();
            if next > limit {
                break;
            }
            end = next;
        }
        (end > start).then_some(Self::new(start, end - start))
    }
}

pub(super) fn validate(text: &str, selection: &Range<usize>) -> Result<(), AppKitTextInputError> {
    if text.len() > TEXT_LIMIT {
        return Err(AppKitTextInputError::TextTooLarge);
    }
    text.get(selection.clone())
        .ok_or(AppKitTextInputError::InvalidSelection)?;
    Ok(())
}

pub(super) struct Editor {
    pub state: AppKitTextState,
    before_mark: Option<AppKitTextState>,
}

impl Editor {
    pub fn new(state: AppKitTextState) -> Self {
        Self {
            state,
            before_mark: None,
        }
    }

    pub fn replace(
        &mut self,
        text: &str,
        selected: Option<NsRange>,
        replacement: NsRange,
    ) -> Option<()> {
        let marked = self.state.marked.as_ref();
        let range = if replacement == NsRange::NONE {
            marked.unwrap_or(&self.state.selection).clone()
        } else if selected.is_some() {
            // setMarkedText measures replacement from the start of the preedit.
            if let Some(marked) = marked {
                let relative = replacement.bytes(&self.state.text[marked.clone()])?;
                marked.start + relative.start..marked.start + relative.end
            } else {
                self.state.selection.clone()
            }
        } else {
            replacement.bytes(&self.state.text)?
        };
        if self.state.text.len() - range.len() + text.len() > TEXT_LIMIT {
            return None;
        }
        let relative = match selected {
            Some(selection) => selection.bytes(text)?,
            None => text.len()..text.len(),
        };
        let next_marked = selected.map(|_| {
            marked.map_or(range.start..range.start + text.len(), |marked| {
                marked.start..marked.end - range.len() + text.len()
            })
        });
        if selected.is_some() && self.before_mark.is_none() {
            self.before_mark = Some(self.state.clone());
        }
        self.state.text.replace_range(range.clone(), text);
        self.state.selection = range.start + relative.start..range.start + relative.end;
        // Empty marked text ends the composition. Nothing was committed, so
        // the text from before the composition comes back, as on cancel:
        // emptying a preedit typed over a selection must not delete it.
        let composing = next_marked
            .as_ref()
            .is_some_and(|marked| !marked.is_empty());
        if selected.is_some() && !composing {
            if let Some(before) = self.before_mark.take() {
                self.state = before;
            }
            self.state.marked = None;
            return Some(());
        }
        self.state.marked = next_marked;
        if selected.is_none() {
            self.before_mark = None;
        }
        Some(())
    }

    pub fn unmark(&mut self) -> Option<()> {
        self.before_mark.take()?;
        self.state.marked = None;
        Some(())
    }

    pub fn cancel(&mut self) -> Option<()> {
        self.state = self.before_mark.take()?;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substring_keeps_only_complete_scalars_within_the_proposal() {
        let text = "a😀中🦀";
        for (proposed, expected) in [
            (NsRange::new(2, 3), Some(NsRange::new(3, 1))),
            (NsRange::new(2, 2), Some(NsRange::new(3, 1))),
            (NsRange::new(2, usize::MAX), Some(NsRange::new(3, 3))),
            (NsRange::new(1, 4), Some(NsRange::new(1, 3))),
            (NsRange::new(3, 0), Some(NsRange::new(3, 0))),
            (NsRange::new(6, 0), Some(NsRange::new(6, 0))),
            (NsRange::new(2, 0), None),
            (NsRange::new(2, 1), None),
            (NsRange::new(4, 1), None),
            (NsRange::new(6, 1), None),
            (NsRange::new(7, 0), None),
            (NsRange::NONE, None),
        ] {
            assert_eq!(proposed.intersect_text(text), expected, "{proposed:?}");
        }
    }

    #[test]
    fn unicode_ranges_and_failed_edit_retry() {
        let original = AppKitTextState {
            text: "a😀中".into(),
            selection: 1..5,
            marked: None,
        };
        let mut editor = Editor::new(original.clone());
        assert_eq!(NsRange::new(1, 2).bytes(&original.text), Some(1..5));
        assert_eq!(NsRange::new(2, 0).bytes(&original.text), None);
        assert_eq!(NsRange::new(usize::MAX, 1).bytes(&original.text), None);
        assert_eq!(
            validate(&original.text, &(2..5)),
            Err(AppKitTextInputError::InvalidSelection)
        );
        assert_eq!(
            editor.replace("拼😀", Some(NsRange::new(2, 0)), NsRange::NONE),
            None
        );
        assert_eq!(editor.state, original);

        editor
            .replace("拼😀", Some(NsRange::new(1, 2)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state.text, "a拼😀中");
        assert_eq!(editor.state.selection, 4..8);
        assert_eq!(editor.state.marked, Some(1..8));
        editor
            .replace("", Some(NsRange::new(0, 0)), NsRange::NONE)
            .unwrap();
        // Emptying the preedit typed over the selection ends the composition
        // and brings the selected text back: nothing is lost.
        assert_eq!(editor.state, original);
        assert_eq!(editor.unmark(), None);
        assert_eq!(editor.cancel(), None);

        editor.replace("漢", None, NsRange::new(1, 2)).unwrap();
        assert_eq!(editor.state.text, "a漢中");
        assert_eq!(editor.state.selection, 4..4);
        assert_eq!(editor.unmark(), None);
    }

    #[test]
    fn empty_marked_text_ends_the_composition_and_non_empty_still_marks() {
        let mut editor = Editor::new(AppKitTextState {
            text: "ab".into(),
            selection: 2..2,
            marked: None,
        });
        editor
            .replace("x", Some(NsRange::new(1, 0)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state.marked, Some(2..3));
        editor
            .replace("", Some(NsRange::new(0, 0)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state.marked, None);
        assert_eq!(editor.state.text, "ab");
        assert_eq!(editor.state.selection, 2..2);
        assert_eq!(editor.unmark(), None);
    }

    #[test]
    fn emptying_a_preedit_typed_over_a_selection_keeps_the_selected_text() {
        let original = AppKitTextState {
            text: "a😀中".into(),
            selection: 1..5,
            marked: None,
        };
        let mut editor = Editor::new(original.clone());
        editor
            .replace("k", Some(NsRange::new(1, 0)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state.text, "ak中");
        assert_eq!(editor.state.marked, Some(1..2));
        editor
            .replace("", Some(NsRange::new(0, 0)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state, original);
        assert_eq!(editor.cancel(), None);
        // A shortened but non-empty preedit stays a composition.
        editor
            .replace("ka", Some(NsRange::new(2, 0)), NsRange::NONE)
            .unwrap();
        editor
            .replace("k", Some(NsRange::new(1, 0)), NsRange::NONE)
            .unwrap();
        assert_eq!(editor.state.text, "ak中");
        assert_eq!(editor.state.marked, Some(1..2));
        editor.cancel().unwrap();
        assert_eq!(editor.state, original);
    }

    #[test]
    fn marked_replacement_is_relative_and_keeps_the_rest_of_preedit() {
        let original = AppKitTextState {
            text: "🦀中尾".into(),
            selection: 4..7,
            marked: None,
        };
        let mut editor = Editor::new(original.clone());
        editor
            .replace("前😀後", Some(NsRange::new(1, 2)), NsRange::new(0, 0))
            .unwrap();
        let initial_mark = editor.state.clone();
        assert_eq!(initial_mark.text, "🦀前😀後尾");
        for invalid in [NsRange::new(2, 1), NsRange::new(1, 1), NsRange::new(4, 1)] {
            assert_eq!(editor.replace("!", Some(NsRange::new(1, 0)), invalid), None);
            assert_eq!(editor.state, initial_mark);
        }

        editor
            .replace("拼", Some(NsRange::new(1, 0)), NsRange::new(1, 2))
            .unwrap();
        assert_eq!(editor.state.text, "🦀前拼後尾");
        assert_eq!(editor.state.selection, 10..10);
        assert_eq!(editor.state.marked, Some(4..13));
        editor.cancel().unwrap();
        assert_eq!(editor.state, original);

        editor
            .replace("😀", Some(NsRange::new(2, 0)), NsRange::NONE)
            .unwrap();
        editor.replace("界", None, NsRange::new(2, 2)).unwrap();
        assert_eq!(editor.state.text, "🦀界尾");
        assert_eq!(editor.state.marked, None);
    }
}
