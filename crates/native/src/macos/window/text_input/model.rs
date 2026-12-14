use super::{AppKitTextInputError, AppKitTextState};
use std::ops::Range;

pub(super) const TEXT_LIMIT: usize = 64 * 1024;
pub(super) const NOT_FOUND: usize = isize::MAX as usize;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NsRange {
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

    pub fn from_bytes(text: &str, range: Range<usize>) -> Self {
        Self::new(
            text[..range.start].encode_utf16().count(),
            text[range].encode_utf16().count(),
        )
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

    // Validate all ranges before changing the document, including the
    // selection relative to the replacement (not the whole document).
    pub fn replace(
        &mut self,
        text: &str,
        selected: Option<NsRange>,
        replacement: NsRange,
    ) -> Option<()> {
        let range = if replacement == NsRange::NONE {
            self.state
                .marked
                .as_ref()
                .unwrap_or(&self.state.selection)
                .clone()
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
        if selected.is_some() && self.before_mark.is_none() {
            self.before_mark = Some(self.state.clone());
        }
        self.state.text.replace_range(range.clone(), text);
        self.state.selection = range.start + relative.start..range.start + relative.end;
        self.state.marked = selected.map(|_| range.start..range.start + text.len());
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
        assert_eq!(editor.state.marked, Some(1..1));
        editor.cancel().unwrap();
        assert_eq!(editor.state, original);

        editor.replace("漢", None, NsRange::new(1, 2)).unwrap();
        assert_eq!(editor.state.text, "a漢中");
        assert_eq!(editor.state.selection, 4..4);
        assert_eq!(editor.unmark(), None);
    }
}
