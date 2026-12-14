//! One text-input object per seat. Only the UI owner issues requests, resolves
//! Done serials and mutates fields. Rc identity survives history eviction and
//! cannot be reused while a queued batch still holds the old session.

use std::{collections::VecDeque, rc::Rc};

use mikui_core::headless::TextEditState;
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose, Event, ZwpTextInputV3,
};

const HISTORY: usize = 64;
const MAX_SURROUNDING: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    A,
    B,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Enable,
    Disable,
    Update,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Surrounding {
    text: String,
    cursor: i32,
    anchor: i32,
}

impl Surrounding {
    fn prepare(state: &TextEditState) -> Option<Self> {
        let text = state.text();
        let cursor = state.caret();
        let anchor = state.anchor().unwrap_or(cursor);
        let (left, right) = (cursor.min(anchor), cursor.max(anchor));
        // Keep the entire selection, splitting spare bytes between both sides.
        // Round the window inward without crossing either selection endpoint.
        let spare = MAX_SURROUNDING.checked_sub(right - left)?;
        let mut start = left
            .saturating_sub(spare / 2)
            .min(text.len().saturating_sub(MAX_SURROUNDING));
        while !text.is_char_boundary(start) {
            start += 1;
        }
        let mut end = text.len().min(start + MAX_SURROUNDING);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let window = &text[start..end];
        if window.contains('\0') {
            return None;
        }
        Some(Self {
            text: window.into(),
            cursor: (cursor - start) as i32,
            anchor: (anchor - start) as i32,
        })
    }
}

pub trait Wire {
    fn commit(&mut self, change: Change, state: &Surrounding, x: i32);
}

impl Wire for ZwpTextInputV3 {
    fn commit(&mut self, change: Change, state: &Surrounding, x: i32) {
        if change == Change::Disable {
            self.disable();
        } else {
            if change == Change::Enable {
                self.enable();
            }
            self.set_surrounding_text(state.text.clone(), state.cursor, state.anchor);
            self.set_content_type(ContentHint::Completion, ContentPurpose::Normal);
            self.set_cursor_rectangle(x, 10, 1, 16);
        }
        ZwpTextInputV3::commit(self);
    }
}

#[derive(Debug, Default)]
struct Pending {
    delete: (u32, u32),
    commit: Option<String>,
    preedit: Option<(String, i32, i32)>,
}

impl Pending {
    // Stage the entire Done sequence on a copy. Invalid byte ranges must
    // never expose a partial deletion, commit or composition cancellation.
    fn edit(&self, field: &mut TextEditState) -> Option<Surrounding> {
        let mut next = field.clone();
        next.cancel_composing();
        let (before, after) = self.delete;
        if (before, after) != (0, 0) {
            let (left, right) = next.selection().unwrap_or((next.caret(), next.caret()));
            let start = left.checked_sub(before as usize)?;
            let end = right.checked_add(after as usize)?;
            let mut text = next.text().to_owned();
            if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                return None;
            }
            text.replace_range(right..end, "");
            text.replace_range(start..left, "");
            next = TextEditState::from_parts(
                text,
                next.caret() - before as usize,
                next.anchor().map(|anchor| anchor - before as usize),
            );
        }
        if let Some(text) = &self.commit {
            next.commit_composing(text);
        }
        let surrounding = Surrounding::prepare(&next)?;
        if let Some((text, begin, end)) = &self.preedit {
            if !text.is_empty() {
                let cursor = match (*begin, *end) {
                    (-1, -1) => None,
                    (a, b)
                        if text.is_char_boundary(a as usize)
                            && text.is_char_boundary(b as usize) =>
                    {
                        Some((a as usize, b as usize))
                    }
                    _ => return None,
                };
                next.set_composing_with_cursor_range(text, cursor);
            }
        }
        *field = next;
        Some(surrounding)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Retired,
    Disabled,
    Unknown,
    Invalid,
}

#[derive(Debug, Clone)]
enum Provenance {
    Enabled(Rc<Field>),
    Disabled,
    Unknown,
}

#[derive(Debug)]
pub struct Batch {
    serial: u32,
    owner: Provenance,
    edits: Pending,
}

impl Batch {
    /// Negative control only. Replay the very same edits without provenance.
    pub fn unfenced(&self, mut field: TextEditState) -> TextEditState {
        self.edits.edit(&mut field).unwrap();
        field
    }
}

pub struct Fence<W> {
    wire: W,
    serial: u32,
    history: VecDeque<(u32, Provenance)>,
    entered: bool,
    active: Option<Rc<Field>>,
    fields: [TextEditState; 2],
    pending: Pending,
    x: i32,
    deferred: bool,
    queued: usize,
    surrounding: Surrounding,
}

impl<W: Wire> Fence<W> {
    pub fn new(wire: W) -> Self {
        Self {
            wire,
            serial: 0,
            history: VecDeque::new(),
            entered: false,
            active: None,
            fields: [TextEditState::new("A"), TextEditState::new("B")],
            pending: Pending::default(),
            x: 0,
            deferred: false,
            queued: 0,
            surrounding: Surrounding::default(),
        }
    }

    pub fn field(&self, field: Field) -> &TextEditState {
        &self.fields[field as usize]
    }

    fn send(&mut self, change: Change) {
        self.wire.commit(change, &self.surrounding, self.x);
        self.serial = self.serial.wrapping_add(1);
        let owner = self
            .active
            .clone()
            .map_or(Provenance::Disabled, Provenance::Enabled);
        println!("commit {} {change:?} {owner:?}", self.serial);
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back((self.serial, owner));
    }

    pub fn entered(&self) -> bool {
        self.entered
    }

    pub fn enter(&mut self, target: bool) {
        self.retire();
        self.entered = target;
        // wlroots can retain the enabled bit across Leave. Finish the
        // boundary on Enter, when the compositor accepts requests again.
        if matches!(self.history.back(), Some((_, Provenance::Enabled(_)))) {
            self.send(Change::Disable);
        }
    }

    pub fn leave(&mut self) {
        self.entered = false;
        self.retire();
    }

    fn retire(&mut self) {
        if let Some(field) = self.active.take() {
            self.fields[*field as usize].cancel_composing();
        }
        self.pending = Pending::default();
        self.deferred = false;
        self.queued = 0;
    }

    /// Return whether the requested focus is active after the transition.
    pub fn focus(&mut self, field: Option<Field>) -> bool {
        if self.active.as_deref() == field.as_ref() {
            return true;
        }
        if !self.entered {
            return false;
        }
        // Validate the new owner before even disabling the current one.
        let target = match field {
            Some(field) => {
                let Some(snapshot) = Surrounding::prepare(self.field(field)) else {
                    return false;
                };
                Some((field, snapshot))
            }
            None => None,
        };
        if self.active.is_some() {
            self.retire();
            self.send(Change::Disable);
        }
        if let Some((field, snapshot)) = target {
            self.pending = Pending::default();
            self.active = Some(Rc::new(field));
            self.surrounding = snapshot;
            self.send(Change::Enable);
        }
        true
    }

    pub fn move_cursor(&mut self, x: i32) {
        self.x = x;
        if self.active.is_some() && !self.deferred {
            self.send(Change::Update);
        }
    }

    fn owns(&self, session: &Rc<Field>) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| Rc::ptr_eq(active, session))
    }

    pub fn receive(&mut self, event: Event) -> Option<Batch> {
        match event {
            Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                self.pending.preedit = text.map(|s| (s, cursor_begin, cursor_end));
            }
            Event::CommitString { text } => self.pending.commit = text,
            Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => {
                self.pending.delete = (before_length, after_length);
            }
            Event::Done { serial } => {
                // Equality within a bounded window, never integer ordering.
                let owner = self
                    .history
                    .iter()
                    .find(|(n, _)| *n == serial)
                    .map_or(Provenance::Unknown, |(_, owner)| owner.clone());
                // Cursor updates can run before the UI drains its FIFO. A
                // matching Done must not release an earlier hold on receipt.
                if matches!(&owner, Provenance::Enabled(session) if self.owns(session)) {
                    self.queued += 1;
                    self.deferred |= serial != self.serial;
                }
                let batch = Batch {
                    serial,
                    owner,
                    edits: std::mem::take(&mut self.pending),
                };
                println!("Done {batch:?}");
                return Some(batch);
            }
            _ => {}
        }
        None
    }

    pub fn apply(&mut self, batch: Batch) -> Outcome {
        let session = match batch.owner {
            Provenance::Unknown => return Outcome::Unknown,
            Provenance::Disabled => return Outcome::Disabled,
            Provenance::Enabled(session) => session,
        };
        if !self.owns(&session) {
            return Outcome::Retired;
        }
        self.queued -= 1;
        // A cursor update may also have advanced the serial since receipt.
        self.deferred |= batch.serial != self.serial;
        let outcome = match batch.edits.edit(&mut self.fields[*session as usize]) {
            Some(surrounding) => {
                self.deferred |= self.surrounding != surrounding;
                self.surrounding = surrounding;
                Outcome::Applied
            }
            None => Outcome::Invalid,
        };
        // Even a rejected edit drains its Done. Flush the last valid snapshot
        // and latest geometry only when a current Done finishes the queue.
        if self.deferred && self.queued == 0 && batch.serial == self.serial {
            self.deferred = false;
            self.send(Change::Update);
        }
        outcome
    }
}

#[cfg(test)]
mod tests;
