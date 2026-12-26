//! The selected part of each element's text, for assistive technology.
//!
//! A range is kept beside the roles and values of a publication, and both the
//! selected text and its UTF-16 range are read from the text the element gives.
use super::{AccessibilityNode, AccessibilityRole, AccessibilityValue, Element, Values};
use crate::macos::window::text_input::model::NsRange;
use crate::macos::{ns_string, sel, send1, Id};
use std::collections::HashMap;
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
    /// The non-empty parts of the publication.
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
        elements: &HashMap<u64, Element>,
    ) {
        self.current.clear();
        for node in nodes {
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
        let mut changed: Vec<u64> = self
            .current
            .keys()
            .chain(
                self.delivered
                    .keys()
                    .filter(|id| !self.current.contains_key(id)),
            )
            .filter(|id| self.current.get(id) != self.delivered.get(id) && !new.contains(id))
            .copied()
            .collect();
        // Only elements of this publication have an element to post on.
        changed.retain(|id| nodes.iter().any(|node| node.id == *id));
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

unsafe fn write(element: Id, text: Id, range: NsRange) {
    send1::<_, ()>(element, sel("setAccessibilitySelectedText:"), text);
    send1::<_, ()>(element, sel("setAccessibilitySelectedTextRange:"), range);
}

pub(super) unsafe fn post_changed(element: Id) {
    NSAccessibilityPostNotification(element, NSAccessibilitySelectedTextChangedNotification);
}
