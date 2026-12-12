//! Bounded, private text-session model for the standalone native proof.
//! Offsets at the AppKit boundary are UTF-16; editing uses UTF-8 bytes.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

pub const LIMIT: usize = 64 * 1024;
// Foundation NSNotFound is NSIntegerMax, not NSUIntegerMax.
pub const NOT_FOUND: usize = isize::MAX as usize;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NsRange {
    pub location: usize,
    pub length: usize,
}
impl NsRange {
    pub const NONE: Self = Self {
        location: NOT_FOUND,
        length: 0,
    };
    pub const fn new(location: usize, length: usize) -> Self {
        Self { location, length }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    StaleSession,
    StaleRevision,
    InvalidRange,
    InvalidText,
    TooLarge,
    Composing,
    Closed,
    Exhausted,
}

pub fn bytes(text: &str, range: NsRange) -> Result<Range<usize>, Reject> {
    let end = range
        .location
        .checked_add(range.length)
        .ok_or(Reject::InvalidRange)?;
    let boundary = |offset| {
        let mut units = 0;
        for (byte, ch) in text.char_indices() {
            if units == offset {
                return Ok(byte);
            }
            units += ch.len_utf16();
        }
        if units == offset {
            Ok(text.len())
        } else {
            Err(Reject::InvalidRange)
        }
    };
    Ok(boundary(range.location)?..boundary(end)?)
}
pub fn utf16(text: &str, range: Range<usize>) -> Result<NsRange, Reject> {
    if range.start > range.end {
        return Err(Reject::InvalidRange);
    }
    let before = text.get(..range.start).ok_or(Reject::InvalidRange)?;
    let inside = text.get(range).ok_or(Reject::InvalidRange)?;
    Ok(NsRange::new(
        before.encode_utf16().count(),
        inside.encode_utf16().count(),
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Session {
    pub attachment: u64,
    pub generation: u64,
    pub owner: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub session: Session,
    pub revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub text: String,
    pub selection: Range<usize>,
}
#[derive(Clone, Debug)]
struct Mark {
    range: Range<usize>,
    before: Snapshot,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mark,
    Commit,
    Cancel,
    Update,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub stamp: Stamp,
    pub kind: Kind,
    pub snapshot: Snapshot,
}

pub struct Editor {
    attachment: u64,
    generation: u64,
    active: Option<Session>,
    pub revision: u64,
    pub snapshot: Snapshot,
    mark: Option<Mark>,
    pub events: Vec<Event>,
    pub rejected: Vec<Reject>,
    closed: bool,
}
impl Editor {
    pub fn new() -> Result<Self, Reject> {
        // Never reuse an attachment identity within this process, even when
        // its editor and all native receivers have already been destroyed.
        static NEXT_ATTACHMENT: AtomicU64 = AtomicU64::new(1);
        // CAS keeps the workspace's Rust 1.87 floor without relying on the
        // subsequently renamed fetch_update/try_update convenience method.
        let mut candidate = NEXT_ATTACHMENT.load(Ordering::Relaxed);
        let attachment = loop {
            let next = candidate.checked_add(1).ok_or(Reject::Exhausted)?;
            match NEXT_ATTACHMENT.compare_exchange_weak(
                candidate,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break candidate,
                Err(current) => candidate = current,
            }
        };
        Ok(Self {
            attachment,
            generation: 0,
            active: None,
            revision: 0,
            snapshot: Snapshot {
                text: String::new(),
                selection: 0..0,
            },
            mark: None,
            events: Vec::new(),
            rejected: Vec::new(),
            closed: false,
        })
    }
    pub fn begin(&mut self, owner: u64, text: &str, selection: NsRange) -> Result<Session, Reject> {
        if self.closed {
            return Err(Reject::Closed);
        }
        if text.len() > LIMIT {
            return Err(Reject::TooLarge);
        }
        let selection = bytes(text, selection)?;
        let generation = self.generation.checked_add(1).ok_or(Reject::Exhausted)?;
        if let Some(old) = self.active {
            self.finish(old, false)?;
        }
        let session = Session {
            attachment: self.attachment,
            generation,
            owner,
        };
        self.generation = generation;
        self.active = Some(session);
        self.snapshot = Snapshot {
            text: text.into(),
            selection,
        };
        self.mark = None;
        self.revision = 0;
        Ok(session)
    }
    pub fn check(&self, session: Session) -> Result<(), Reject> {
        if self.closed {
            Err(Reject::Closed)
        } else if self.active != Some(session) {
            Err(Reject::StaleSession)
        } else {
            Ok(())
        }
    }
    pub fn stamp(&self, session: Session) -> Result<Stamp, Reject> {
        self.check(session)?;
        Ok(Stamp {
            session,
            revision: self.revision,
        })
    }
    fn check_stamp(&self, stamp: Stamp) -> Result<(), Reject> {
        self.check(stamp.session)?;
        if stamp.revision != self.revision {
            Err(Reject::StaleRevision)
        } else {
            Ok(())
        }
    }
    fn record(&mut self, session: Session, kind: Kind) {
        // Bounded proof queue. No application callback while native state is borrowed.
        if self.events.len() == 256 {
            self.events.remove(0);
        }
        self.events.push(Event {
            stamp: Stamp {
                session,
                revision: self.revision,
            },
            kind,
            snapshot: self.snapshot.clone(),
        });
    }
    pub fn reject(&mut self, error: Reject) {
        if self.rejected.len() == 256 {
            self.rejected.remove(0);
        }
        self.rejected.push(error);
    }
    pub fn marked(&self) -> NsRange {
        self.mark.as_ref().map_or(NsRange::NONE, |mark| {
            utf16(&self.snapshot.text, mark.range.clone()).expect("model range invariant")
        })
    }
    pub fn selected(&self) -> NsRange {
        utf16(&self.snapshot.text, self.snapshot.selection.clone()).expect("model range invariant")
    }
    pub fn replace(
        &mut self,
        stamp: Stamp,
        text: &str,
        selected: Option<NsRange>,
        replacement: NsRange,
    ) -> Result<(), Reject> {
        self.check_stamp(stamp)?;
        let range = if replacement == NsRange::NONE {
            self.mark
                .as_ref()
                .map_or_else(|| self.snapshot.selection.clone(), |m| m.range.clone())
        } else {
            bytes(&self.snapshot.text, replacement)?
        };
        let len = self.snapshot.text.len() - range.len();
        if text.len() > LIMIT || len + text.len() > LIMIT {
            return Err(Reject::TooLarge);
        }
        let selection = if let Some(selected) = selected {
            let relative = bytes(text, selected)?;
            range.start + relative.start..range.start + relative.end
        } else {
            range.start + text.len()..range.start + text.len()
        };
        let revision = self.revision.checked_add(1).ok_or(Reject::Exhausted)?;
        let mark = selected.map(|_| Mark {
            range: range.start..range.start + text.len(),
            before: self
                .mark
                .as_ref()
                .map_or_else(|| self.snapshot.clone(), |m| m.before.clone()),
        });
        self.snapshot.text.replace_range(range, text);
        self.snapshot.selection = selection;
        self.mark = mark; // Empty preedit remains a composition until explicit finish.
        self.revision = revision;
        self.record(
            stamp.session,
            if selected.is_some() {
                Kind::Mark
            } else {
                Kind::Commit
            },
        );
        Ok(())
    }
    pub fn unmark(&mut self, session: Session) -> Result<(), Reject> {
        self.check(session)?;
        if self.mark.is_some() {
            self.revision = self.revision.checked_add(1).ok_or(Reject::Exhausted)?;
            self.mark = None;
            self.record(session, Kind::Commit);
        }
        Ok(())
    }
    pub fn update(&mut self, stamp: Stamp, text: &str, selection: NsRange) -> Result<(), Reject> {
        self.check_stamp(stamp)?;
        if self.mark.is_some() {
            return Err(Reject::Composing);
        }
        if text.len() > LIMIT {
            return Err(Reject::TooLarge);
        }
        let selection = bytes(text, selection)?;
        let revision = self.revision.checked_add(1).ok_or(Reject::Exhausted)?;
        self.snapshot = Snapshot {
            text: text.into(),
            selection,
        };
        self.revision = revision;
        self.record(stamp.session, Kind::Update);
        Ok(())
    }
    pub fn finish(&mut self, session: Session, commit: bool) -> Result<(), Reject> {
        self.check(session)?;
        if self.mark.is_some() {
            self.revision = self.revision.checked_add(1).ok_or(Reject::Exhausted)?;
        }
        // Revoke before the caller can discard/deactivate the native context.
        self.active = None;
        if let Some(mark) = self.mark.take() {
            if !commit {
                self.snapshot = mark.before;
            }
            self.record(session, if commit { Kind::Commit } else { Kind::Cancel });
        }
        Ok(())
    }
    pub fn close(&mut self) {
        if let Some(session) = self.active {
            let _ = self.finish(session, false);
        }
        self.active = None;
        self.closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_boundaries_and_hostile_ranges() {
        let text = "a😀中e\u{301}👩‍💻";
        for start in 0..=text.len() {
            for end in start..=text.len() {
                if text.is_char_boundary(start) && text.is_char_boundary(end) {
                    assert_eq!(
                        bytes(text, utf16(text, start..end).unwrap()),
                        Ok(start..end)
                    );
                }
            }
        }
        for range in [
            NsRange::new(2, 0),
            NsRange::new(1, 1),
            NsRange::NONE,
            NsRange::new(usize::MAX, 1),
            NsRange::new(99, 0),
        ] {
            assert_eq!(bytes(text, range), Err(Reject::InvalidRange));
        }
        assert_eq!(utf16(text, 2..3), Err(Reject::InvalidRange));
    }
    #[test]
    fn replacement_cancel_empty_preedit_and_unmark() {
        let mut e = Editor::new().unwrap();
        let a = e.begin(7, "a😀中", NsRange::new(1, 2)).unwrap();
        e.replace(
            e.stamp(a).unwrap(),
            "拼音😀",
            Some(NsRange::new(2, 2)),
            NsRange::NONE,
        )
        .unwrap();
        assert_eq!(e.snapshot.text, "a拼音😀中");
        assert_eq!(e.marked(), NsRange::new(1, 4));
        assert_eq!(e.selected(), NsRange::new(3, 2));
        assert_eq!(
            e.update(e.stamp(a).unwrap(), "x", NsRange::new(0, 0)),
            Err(Reject::Composing)
        );
        e.replace(
            e.stamp(a).unwrap(),
            "",
            Some(NsRange::new(0, 0)),
            NsRange::NONE,
        )
        .unwrap();
        assert_ne!(e.marked(), NsRange::NONE);
        e.finish(a, false).unwrap();
        assert_eq!(e.snapshot.text, "a😀中");
        assert_eq!(e.selected(), NsRange::new(1, 2));
        let a = e.begin(7, "", NsRange::new(0, 0)).unwrap();
        e.replace(
            e.stamp(a).unwrap(),
            "日本",
            Some(NsRange::new(2, 0)),
            NsRange::NONE,
        )
        .unwrap();
        e.unmark(a).unwrap();
        let count = e.events.len();
        e.unmark(a).unwrap();
        e.finish(a, true).unwrap();
        assert_eq!(e.events.len(), count);
        assert_eq!(e.snapshot.text, "日本");
    }
    #[test]
    fn provenance_revision_transfer_and_commit_only() {
        let mut e = Editor::new().unwrap();
        let a = e.begin(1, "", NsRange::new(0, 0)).unwrap();
        let stale = e.stamp(a).unwrap();
        e.update(stale, "中", NsRange::new(1, 0)).unwrap();
        assert_eq!(
            e.replace(stale, "bad", None, NsRange::NONE),
            Err(Reject::StaleRevision)
        );
        e.replace(e.stamp(a).unwrap(), "😀", None, NsRange::NONE)
            .unwrap();
        assert_eq!(e.snapshot.text, "中😀");
        e.finish(a, false).unwrap();
        let b = e.begin(2, "B", NsRange::new(1, 0)).unwrap();
        assert_eq!(
            e.replace(stale, "bad", None, NsRange::NONE),
            Err(Reject::StaleSession)
        );
        let again = e.begin(1, "A", NsRange::new(1, 0)).unwrap();
        assert_ne!(again, a);
        assert_eq!(e.finish(b, true), Err(Reject::StaleSession));
        let foreign = Session {
            attachment: again.attachment + 1,
            ..again
        };
        assert_eq!(e.check(foreign), Err(Reject::StaleSession));
        e.close();
        assert_eq!(e.check(again), Err(Reject::Closed));
        assert_eq!(e.begin(1, "", NsRange::new(0, 0)), Err(Reject::Closed));
    }
    #[test]
    fn failed_edit_is_atomic_and_explicit_replacement_uses_document_offsets() {
        let mut e = Editor::new().unwrap();
        let a = e.begin(1, "😀中", NsRange::new(3, 0)).unwrap();
        let before = e.snapshot.clone();
        let stamp = e.stamp(a).unwrap();
        assert_eq!(
            e.replace(stamp, "x", Some(NsRange::new(2, 0)), NsRange::NONE),
            Err(Reject::InvalidRange)
        );
        assert_eq!(
            e.replace(stamp, "x", None, NsRange::new(1, 0)),
            Err(Reject::InvalidRange)
        );
        assert_eq!(
            e.replace(stamp, &"x".repeat(LIMIT + 1), None, NsRange::NONE),
            Err(Reject::TooLarge)
        );
        assert_eq!(e.snapshot, before);
        assert_eq!(e.stamp(a), Ok(stamp));
        e.replace(stamp, "漢", None, NsRange::new(0, 2)).unwrap();
        assert_eq!(e.snapshot.text, "漢中");
    }

    #[test]
    fn retired_attachment_token_cannot_enter_a_fresh_editor() {
        let mut old = Editor::new().unwrap();
        let session = old.begin(1, "old", NsRange::new(3, 0)).unwrap();
        let queued = old.stamp(session).unwrap();
        old.close();
        drop(old);
        let mut fresh = Editor::new().unwrap();
        let current = fresh.begin(1, "new", NsRange::new(3, 0)).unwrap();
        assert_eq!(current.generation, session.generation);
        assert_eq!(current.owner, session.owner);
        assert_ne!(current.attachment, session.attachment);
        assert_eq!(
            fresh.update(queued, "late", NsRange::new(0, 0)),
            Err(Reject::StaleSession)
        );
        assert_eq!(fresh.snapshot.text, "new");
    }
}
