//! Writes of a client into an editor. A provider admits one against the frame
//! it read, from any thread; the owner makes them in order, through
//! [`WgpuApp::write_editor_text`].

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex, Weak};

use mikui_a11y::native::NativeSnapshot;
use mikui_core::text_access::TextUnit;
use mikui_runtime::NodeId;

use super::{Admissions, Inbox, Providers, WgpuApp};
use crate::app::text_requests::TextWrite;

pub(in crate::app) const MAX_WRITES: usize = 64;
/// In bytes of UTF-8.
pub(in crate::app) const MAX_TEXT: usize = 64 * 1024;

/// What a client asks of an editor. No `Debug`, as it holds a text.
#[cfg_attr(
    not(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    )),
    allow(dead_code)
)] // Only a host with a text interface writes.
pub(in crate::app) enum Write {
    SetValue(String),
    /// UIA has no request for it.
    #[cfg_attr(not(test), allow(dead_code))]
    ReplaceSelection(String),
    /// Counted in the shown text, so in bullets for a password.
    Select {
        location: usize,
        length: usize,
        unit: TextUnit,
    },
    /// `Select`, unless the editor has a selection when this is made. AT-SPI
    /// alone asks for this and the next.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    AddSelection {
        location: usize,
        length: usize,
        unit: TextUnit,
    },
    /// Collapse the selection to the caret that the editor has then.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    RemoveSelection,
    /// Replace from `start` to `end`, counted as for `Select` in the text that
    /// the editor holds when the write is made: an earlier write in the queue
    /// has changed it by then. During a composition it is held, so a
    /// composition that commits a change drops it, and any other end shows and
    /// reports it. Writes are made before the next window event, so this also
    /// holds for one queued just before an input method's commit. AT-SPI alone
    /// asks for it.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )]
    ReplaceRange {
        start: usize,
        end: usize,
        text: String,
        unit: TextUnit,
    },
}

impl Write {
    fn request(&self) -> TextWrite<'_> {
        match self {
            Self::SetValue(text) => TextWrite::SetValue(text),
            Self::ReplaceSelection(text) => TextWrite::ReplaceSelection(text),
            &Self::Select {
                location,
                length,
                unit,
            } => TextWrite::Select {
                location,
                length,
                unit,
            },
            &Self::AddSelection {
                location,
                length,
                unit,
            } => TextWrite::AddSelection {
                location,
                length,
                unit,
            },
            Self::RemoveSelection => TextWrite::RemoveSelection,
            &Self::ReplaceRange {
                start,
                end,
                ref text,
                unit,
            } => TextWrite::ReplaceRange {
                start,
                end,
                text,
                unit,
            },
        }
    }
}

/// Why a write was not queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(
        test,
        all(target_os = "windows", feature = "windows-accessibility"),
        all(target_os = "linux", feature = "linux-accessibility")
    )),
    allow(dead_code)
)] // Only a host with a text interface writes.
pub(in crate::app) enum WriteRefusal {
    /// The element is not an editor of the frame in place.
    Stale,
    Disabled,
    ReadOnly,
    TooLong,
    Full,
    Closed,
    WakeFailed,
}

struct Editor {
    tree: Weak<()>,
    node: NodeId,
    disabled: bool,
    writable: bool,
}

/// The editors of one frame, by the ID a host gives each element.
#[derive(Default)]
pub(in crate::app) struct Editors(HashMap<u64, Editor>);

impl Editors {
    pub(super) fn of(tree: Weak<()>, snapshot: &NativeSnapshot, providers: &Providers) -> Self {
        let editors = snapshot.iter().filter_map(|node| {
            let text = providers.details.editors.get(&node.id)?;
            let editor = Editor {
                tree: tree.clone(),
                node: node.source?,
                disabled: node.disabled,
                writable: text.writable,
            };
            Some((providers.ids[&node.id], editor))
        });
        Self(editors.collect())
    }
}

struct Queued {
    tree: Weak<()>,
    node: NodeId,
    write: Write,
}

/// Unlike a pending action, a queued write outlives its frame: the client was
/// told that it will be made.
#[derive(Default)]
pub(super) struct Writes {
    /// Those of the last published frame and its generation. They outlive the
    /// fence of an action, so that a client is not refused between a key and
    /// the next frame. An empty tree or a closed window drops them.
    pub(super) editors: Option<(Arc<Admissions>, Arc<Editors>)>,
    queue: VecDeque<Queued>,
    /// Editors with a write that the last published frame may not show.
    unshown: HashSet<NodeId>,
    /// How many writes came before the pending action.
    pub(super) before_action: usize,
}

impl Writes {
    pub(super) fn len(&self) -> usize {
        self.queue.len()
    }

    pub(super) fn clear(&mut self) {
        self.editors = None;
        self.queue.clear();
        self.unshown.clear();
    }

    /// A frame is published: it shows all but what still waits.
    pub(super) fn published(&mut self) {
        self.unshown = self.queue.iter().map(|queued| queued.node).collect();
    }
}

impl Inbox {
    /// Whether the frame `generation` may be out of date for the editor `id`.
    #[cfg_attr(
        not(any(test, all(target_os = "linux", feature = "linux-accessibility"))),
        allow(dead_code)
    )] // AT-SPI alone asks.
    pub(in crate::app) fn awaits(&self, generation: &Arc<Admissions>, id: u64) -> bool {
        self.writes
            .editors
            .as_ref()
            .filter(|(current, _)| Arc::ptr_eq(current, generation))
            .and_then(|(_, editors)| editors.0.get(&id))
            .is_some_and(|editor| self.writes.unshown.contains(&editor.node))
    }

    /// Queue `write` for the editor `id` of the frame `generation`, and wake
    /// the owner. Nothing stays queued when this refuses.
    #[cfg_attr(
        not(any(
            test,
            all(target_os = "windows", feature = "windows-accessibility"),
            all(target_os = "linux", feature = "linux-accessibility")
        )),
        allow(dead_code)
    )] // Only a host with a text interface writes.
    pub(in crate::app) fn write(
        &mut self,
        generation: &Arc<Admissions>,
        id: u64,
        write: Write,
        wake: impl FnOnce() -> bool,
    ) -> Result<(), WriteRefusal> {
        if self.closed {
            return Err(WriteRefusal::Closed);
        }
        let editor = self
            .writes
            .editors
            .as_ref()
            .filter(|(current, _)| Arc::ptr_eq(current, generation))
            .and_then(|(_, editors)| editors.0.get(&id))
            // A replaced tree is gone.
            .filter(|editor| editor.tree.strong_count() > 0)
            .ok_or(WriteRefusal::Stale)?;
        if editor.disabled {
            return Err(WriteRefusal::Disabled);
        }
        match &write {
            Write::Select { .. } | Write::AddSelection { .. } | Write::RemoveSelection => {}
            _ if !editor.writable => return Err(WriteRefusal::ReadOnly),
            Write::SetValue(text)
            | Write::ReplaceSelection(text)
            | Write::ReplaceRange { text, .. }
                if text.len() > MAX_TEXT =>
            {
                return Err(WriteRefusal::TooLong)
            }
            _ => {}
        }
        if self.writes.len() >= MAX_WRITES {
            return Err(WriteRefusal::Full);
        }
        let queued = Queued {
            tree: editor.tree.clone(),
            node: editor.node,
            write,
        };
        let node = queued.node;
        self.writes.queue.push_back(queued);
        if !wake() {
            self.writes.queue.pop_back();
            return Err(WriteRefusal::WakeFailed);
        }
        self.writes.unshown.insert(node);
        Ok(())
    }
}

/// Make up to `limit` waiting writes, oldest first. The inbox is not locked
/// while one runs, and each asks for its tree again: the handler of an earlier
/// one can have replaced it.
pub(super) fn apply(app: &Rc<RefCell<WgpuApp>>, inbox: &Mutex<Inbox>, limit: usize) {
    for _ in 0..limit {
        let Some(next) = inbox.lock().unwrap().writes.queue.pop_front() else {
            return;
        };
        let mut app = app.borrow_mut();
        let current = app
            .core()
            .is_some_and(|core| next.tree.ptr_eq(&core.borrow().tree().identity()));
        if current {
            // What the editor refuses by now changes nothing.
            app.write_editor_text(next.node, next.write.request());
        }
    }
}
