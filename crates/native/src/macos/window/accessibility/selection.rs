//! The selected part of each element's text, for assistive technology.
//!
//! A range is kept beside the roles and values of a publication, and both the
//! selected text and its UTF-16 range are read from the text the element gives.
//! A text editor also has a caret, an empty part, and a number of characters.
use super::{
    AccessibilityEditor, AccessibilityNode, AccessibilityRole, AccessibilityValue, Element, Values,
};
use crate::macos::window::text_input::model::NsRange;
use crate::macos::{ns_string, sel, send1, Id};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::ptr;

#[link(name = "AppKit", kind = "framework")]
extern "C" {
    static NSAccessibilitySelectedTextChangedNotification: Id;
    fn NSAccessibilityPostNotification(target: Id, notification: Id);
}

/// A selected part: its range and its text.
type Part = (NsRange, String);

#[derive(Default)]
pub(super) struct Selections {
    /// The elements that were given an answer and have to lose it again.
    set: Vec<u64>,
    /// The non-empty parts of the publication, and where each editor's is.
    current: HashMap<u64, Part>,
    /// What observers were last told.
    delivered: HashMap<u64, Part>,
}

impl Selections {
    pub(super) fn reset(&mut self, elements: &HashMap<u64, Element>) {
        for element in self.set.drain(..).filter_map(|id| elements.get(&id)) {
            unsafe { write(element.0, ptr::null_mut(), NsRange::new(0, 0)) };
        }
    }

    pub(super) fn apply(
        &mut self,
        nodes: &[AccessibilityNode],
        values: &Values,
        selection: &HashMap<u64, Range<usize>>,
        editors: &HashMap<u64, AccessibilityEditor>,
        elements: &HashMap<u64, Element>,
    ) {
        self.current.clear();
        for node in nodes {
            if let Some(editor) = editors.get(&node.id) {
                let Some((value, element)) = values.get(&node.id).zip(elements.get(&node.id))
                else {
                    continue;
                };
                let (characters, part) = editor_part(value, editor.selection.clone());
                unsafe {
                    send1::<_, ()>(
                        element.0,
                        sel("setAccessibilityNumberOfCharacters:"),
                        characters as isize,
                    );
                }
                if let Some((range, part)) = part {
                    unsafe { write(element.0, ns_string(&part), range) };
                    self.set.push(node.id);
                    self.current.insert(node.id, (range, part));
                }
                continue;
            }
            // Only an element whose text is its name: a heading's value is its
            // level.
            let text = node.role == AccessibilityRole::StaticText
                && matches!(
                    values.get(&node.id),
                    None | Some(AccessibilityValue::Heading(_))
                );
            let Some((name, range)) = node
                .name
                .as_deref()
                .filter(|_| text)
                .zip(selection.get(&node.id))
            else {
                continue;
            };
            let Some(part) = name.get(range.clone()) else {
                continue;
            };
            let range = if part.is_empty() {
                NsRange::new(0, 0)
            } else {
                NsRange::from_bytes(name, range.clone())
            };
            let Some(element) = elements.get(&node.id) else {
                continue;
            };
            unsafe { write(element.0, ns_string(part), range) };
            self.set.push(node.id);
            if !part.is_empty() {
                self.current.insert(node.id, (range, part.to_owned()));
            }
        }
    }

    /// The published elements whose part is not what observers were told.
    /// A new element has nothing to report a change of.
    pub(super) fn changed(&self, nodes: &[AccessibilityNode], new: &[u64]) -> Vec<u64> {
        let new: HashSet<_> = new.iter().copied().collect();
        // Only elements of this publication have an element to post on.
        let mut changed: Vec<u64> = nodes
            .iter()
            .map(|node| node.id)
            .filter(|id| !new.contains(id) && self.current.get(id) != self.delivered.get(id))
            .collect();
        changed.sort_unstable();
        changed
    }

    pub(super) fn announced(&mut self, id: u64) {
        match self.current.get(&id) {
            Some(part) => self.delivered.insert(id, part.clone()),
            None => self.delivered.remove(&id),
        };
    }

    pub(super) fn delivered(&mut self) {
        self.delivered.clone_from(&self.current);
    }
}

/// The number of characters of an editor, and its selected part if it fits.
/// A password is counted in bullets: its text is not here to count otherwise.
fn editor_part(value: &AccessibilityValue, selected: Range<usize>) -> (usize, Option<Part>) {
    match value {
        AccessibilityValue::SecureTextField { characters } => {
            let part = (selected.start <= selected.end && selected.end <= *characters).then(|| {
                let range = NsRange::new(selected.start, selected.len());
                (range, "•".repeat(selected.len()))
            });
            (*characters, part)
        }
        AccessibilityValue::TextField(text)
        | AccessibilityValue::TextArea(text)
        | AccessibilityValue::ComboboxText(text) => {
            let part = text.get(selected.clone()).map(|part| {
                let range = NsRange::from_bytes(text, selected);
                (range, part.to_owned())
            });
            (text.encode_utf16().count(), part)
        }
        _ => (0, None),
    }
}

unsafe fn write(element: Id, text: Id, range: NsRange) {
    send1::<_, ()>(element, sel("setAccessibilitySelectedText:"), text);
    send1::<_, ()>(element, sel("setAccessibilitySelectedTextRange:"), range);
}

pub(super) unsafe fn post_changed(element: Id) {
    NSAccessibilityPostNotification(element, NSAccessibilitySelectedTextChangedNotification);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_changes_are_given_once_each_in_order_of_id_for_published_elements() {
        const COUNT: u64 = 3000;
        let node = |id| AccessibilityNode {
            id,
            parent: None,
            role: AccessibilityRole::StaticText,
            name: None,
            help: None,
            bounds: [0.0; 4],
            enabled: true,
            focusable: false,
            pressable: false,
        };
        let part = |text: &str| (NsRange::new(0, text.len()), text.to_owned());
        let mut selections = Selections::default();
        for id in 0..COUNT {
            // By thirds: newly selected, changed and no longer selected.
            if id % 3 != 2 {
                selections.current.insert(id, part("now"));
            }
            if id % 3 != 0 {
                selections.delivered.insert(id, part("then"));
            }
        }
        // Unchanged ones, and one that never had a part.
        for id in COUNT..COUNT + 10 {
            selections.current.insert(id, part("same"));
            selections.delivered.insert(id, part("same"));
        }
        // Published backwards, without every seventh, and each fifth is new.
        let nodes: Vec<_> = (0..COUNT + 11)
            .rev()
            .filter(|id| id % 7 != 0)
            .map(node)
            .collect();
        let new: Vec<_> = (0..COUNT).filter(|id| id % 5 == 0).collect();
        let expected: Vec<_> = (0..COUNT).filter(|id| id % 7 != 0 && id % 5 != 0).collect();
        assert_eq!(selections.changed(&nodes, &new), expected);
    }
}
