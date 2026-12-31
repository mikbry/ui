//! What a number field takes of a user's text, as Chrome's number input does.

use super::{AppTree, NodeId, NodeKind, TextFieldKind};

/// A `(text, caret, anchor)`, the offsets in bytes.
type Edit = (String, usize, Option<usize>);

impl AppTree {
    /// What the number field `id` takes of a user's edit to `value`: the text
    /// that replaces the selection loses what a browser's number input
    /// refuses. `None` when that is all of it, or `id` is no number field.
    pub fn number_edit(
        &self,
        id: NodeId,
        value: &str,
        caret: usize,
        anchor: Option<usize>,
    ) -> Option<Edit> {
        let NodeKind::TextField(field) = &self.get(id)?.kind else {
            return None;
        };
        let start = (field.value.as_str(), (field.caret, field.anchor));
        self.number_edit_of(id, start, (value, caret, anchor))
    }

    /// [`number_edit`](Self::number_edit) of the text and selection `start`.
    pub(super) fn number_edit_of(
        &self,
        id: NodeId,
        (old, (caret, anchor)): (&str, (usize, Option<usize>)),
        new: (&str, usize, Option<usize>),
    ) -> Option<Edit> {
        match &self.get(id)?.kind {
            NodeKind::TextField(field) if field.kind == TextFieldKind::Number => {}
            _ => return None,
        }
        let other = anchor.unwrap_or(caret);
        filtered(old, (caret.min(other), caret.max(other)), new)
    }
}

fn filtered(
    old: &str,
    (start, end): (usize, usize),
    (new, caret, anchor): (&str, usize, Option<usize>),
) -> Option<Edit> {
    // A caret that moved over a selection typed nothing.
    if old == new {
        return None;
    }
    // The new text is between what both have before the selection and after it.
    let same = |a: &mut dyn Iterator<Item = (u8, u8)>| a.take_while(|(a, b)| a == b).count();
    let mut from = same(&mut old.bytes().zip(new.bytes())).min(start);
    while !new.is_char_boundary(from) {
        from -= 1;
    }
    let tail = same(&mut old.bytes().rev().zip(new.bytes().rev()))
        .min(old.len().saturating_sub(end))
        .min(new.len() - from);
    let mut to = new.len() - tail;
    while !new.is_char_boundary(to) {
        to += 1;
    }
    let (before, after) = (&new[..from], &new[to..]);
    let kept = accepted(before, &new[from..to], after);
    if kept == new[from..to] {
        return None;
    }
    let moved = |offset: usize| {
        if offset <= from {
            offset
        } else if offset >= to {
            from + kept.len() + (offset - to)
        } else {
            let part = new.get(from..offset).unwrap_or_default();
            from + accepted(before, part, after).len()
        }
    };
    Some((
        [before, &kept, after].concat(),
        moved(caret),
        anchor.map(moved),
    ))
}

/// The characters of `text` that Chrome puts between `before` and `after`.
fn accepted(before: &str, text: &str, after: &str) -> String {
    let point = |text: &str| text.contains(['.', ',']);
    let exponent = |text: &str| text.contains(['e', 'E']);
    let mut kept = String::new();
    for typed in text.chars() {
        // Full-width forms that Chrome takes as ASCII.
        let c = match typed {
            '０'..='９' => char::from(b'0' + (u32::from(typed) - u32::from('０')) as u8),
            '．' => '.',
            '－' => '-',
            c => c,
        };
        let takes = match c {
            '0'..='9' | '+' | '-' => true,
            '.' | ',' => {
                !point(before)
                    && !point(&kept)
                    && !point(after)
                    && !exponent(before)
                    && !exponent(&kept)
            }
            'e' | 'E' => !exponent(before) && !exponent(&kept) && !exponent(after) && !point(after),
            _ => false,
        };
        if takes {
            kept.push(c);
        }
    }
    kept
}
