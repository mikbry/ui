//! Laid out text, kept from one frame to the next.
//!
//! An application or a canvas is an owner. It tells which walk and which draw
//! it is in with a [`LayoutScope`], so that what it no longer shows is freed.
//! Text laid out outside a scope stays until the byte limit pushes it out.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use crate::bidi::BaseDirection;
use crate::canonical::VariationSettings;
use crate::font_id::{allocate_serial, FontId};
use crate::system::{
    HintingMode, LayoutGlyph, LayoutRun, LayoutSpec, TextAlign, TextCluster, TextSystem,
};

const MAX_BYTES: usize = 16 * 1024 * 1024;
/// A larger result is laid out each time.
const MAX_RESULT_BYTES: usize = 256 * 1024;
/// An owner's use goes once it is older than this many of its walks.
const WALKS_KEPT: u64 = 2;

pub(crate) type Laid = (Vec<LayoutRun>, Option<Arc<[TextCluster]>>);

/// Everything but the text that a layout depends on, with the registry's
/// revision, which empties the store. No scale: layout is in logical pixels.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SpecKey {
    font_id: FontId,
    font_generation: u32,
    font_size: u32,
    line_height: u32,
    align: TextAlign,
    // In the key, not cut off a shared result afterwards: a limit also puts
    // an ellipsis on the last line, and can turn shaped labels down.
    max_lines: Option<usize>,
    hinting: HintingMode,
    variations: VariationSettings,
    synthesis_flags: u32,
    base_direction: BaseDirection,
    width: Option<u32>,
}

impl SpecKey {
    fn new(spec: &LayoutSpec, width: Option<f32>) -> Self {
        // Every field by name, so that a new one cannot be left out.
        let LayoutSpec {
            font_id,
            font_generation,
            font_size_px,
            line_height_px,
            align,
            max_lines,
            hinting,
            variations,
            synthesis_flags,
            base_direction,
        } = spec;
        Self {
            font_id: *font_id,
            font_generation: *font_generation,
            font_size: font_size_px.to_bits(),
            line_height: line_height_px.to_bits(),
            align: *align,
            max_lines: *max_lines,
            hinting: *hinting,
            variations: variations.clone(),
            synthesis_flags: *synthesis_flags,
            base_direction: *base_direction,
            width: width.map(f32::to_bits),
        }
    }
}

struct Entry {
    laid: Arc<Laid>,
    bytes: usize,
    /// When it was last asked for.
    tick: u64,
    /// Each owner that used it, with the number of that owner's last walk
    /// then. Empty for text that no scope has asked for.
    uses: Vec<(u64, u64)>,
}

#[derive(Default)]
struct State {
    revision: u64,
    /// Two levels, so that a lookup copies no text.
    entries: HashMap<SpecKey, HashMap<Box<str>, Entry>>,
    walks: HashMap<u64, u64>,
    tick: u64,
    bytes: usize,
}

impl State {
    fn at_revision(&mut self, revision: u64) {
        if self.revision != revision {
            self.revision = revision;
            self.clear();
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    fn retain(&mut self, mut keep: impl FnMut(&mut Entry) -> bool) {
        let bytes = &mut self.bytes;
        self.entries.retain(|_, texts| {
            texts.retain(|_, entry| {
                let kept = keep(entry);
                if !kept {
                    *bytes -= entry.bytes;
                }
                kept
            });
            !texts.is_empty()
        });
    }

    /// Drop the uses that `keep` refuses, and the entries that lose their
    /// last one.
    fn retain_uses(&mut self, mut keep: impl FnMut(u64, u64) -> bool) {
        self.retain(|entry| {
            let used = !entry.uses.is_empty();
            entry.uses.retain(|&(owner, walk)| keep(owner, walk));
            !used || !entry.uses.is_empty()
        });
    }

    /// Least recently used out first. An eighth is freed at once, so that a
    /// full store does not look at every entry for each new one.
    fn evict(&mut self, max_bytes: usize) {
        if self.bytes <= max_bytes {
            return;
        }
        let mut ages: Vec<(u64, usize)> = self
            .entries
            .values()
            .flat_map(HashMap::values)
            .map(|entry| (entry.tick, entry.bytes))
            .collect();
        ages.sort_unstable();
        let mut left = self.bytes;
        let mut last_out = 0;
        for (tick, bytes) in ages {
            if left <= max_bytes - max_bytes / 8 {
                break;
            }
            left -= bytes;
            last_out = tick;
        }
        self.retain(|entry| entry.tick > last_out);
    }
}

impl Entry {
    fn used_by(&mut self, owner: Option<u64>, walks: &HashMap<u64, u64>) {
        let Some(owner) = owner else {
            return;
        };
        let walk = walks.get(&owner).copied().unwrap_or(0);
        match self.uses.iter_mut().find(|used| used.0 == owner) {
            Some(used) => used.1 = walk,
            None => self.uses.push((owner, walk)),
        }
    }
}

/// What a result and its key take in memory.
fn size_of_entry(text: &str, (runs, clusters): &Laid) -> usize {
    let runs_bytes: usize = runs
        .iter()
        .map(|run| {
            size_of::<LayoutRun>()
                + run.glyphs.len() * size_of::<LayoutGlyph>()
                + std::mem::size_of_val(run.variations.axes())
        })
        .sum();
    let clusters_bytes = clusters
        .as_ref()
        .map_or(0, |all| all.len() * size_of::<TextCluster>());
    size_of::<(Box<str>, Entry)>()
        + size_of::<Laid>()
        + size_of::<(u64, u64)>()
        + text.len()
        + runs_bytes
        + clusters_bytes
}

#[derive(Default)]
struct Counts {
    layouts: u64,
    texts: HashSet<String>,
}

/// The kept layouts of one text system.
#[doc(hidden)]
#[derive(Default)]
pub struct LayoutStore {
    state: Mutex<State>,
    off: AtomicBool,
    counting: AtomicBool,
    counts: Mutex<Counts>,
}

impl LayoutStore {
    /// The stored result for `text` under `spec` at `width`, or what `lay`
    /// makes of them. No lock is held while `lay` runs. `revision` is read
    /// again before the result is stored, as fonts or the language may have
    /// changed meanwhile.
    pub(crate) fn get_or_lay(
        &self,
        text: &str,
        spec: &LayoutSpec,
        width: Option<f32>,
        revision: impl Fn() -> u64,
        lay: impl FnOnce(Option<f32>) -> Laid,
    ) -> Laid {
        // As the wrapping reads it. The layout gets the same, so that all
        // widths of one key give one result.
        let width = width.filter(|width| width.is_finite() && *width > 0.0);
        if self.off.load(Ordering::Relaxed) {
            self.count(text);
            return lay(width);
        }
        let key = SpecKey::new(spec, width);
        let owner = OWNER.get();
        let asked_at = revision();
        let found = {
            let mut state = self.state();
            state.at_revision(asked_at);
            let State {
                entries,
                walks,
                tick,
                ..
            } = &mut *state;
            entries
                .get_mut(&key)
                .and_then(|texts| texts.get_mut(text))
                .map(|entry| {
                    *tick += 1;
                    entry.tick = *tick;
                    entry.used_by(owner, walks);
                    Arc::clone(&entry.laid)
                })
        };
        if let Some(laid) = found {
            return (*laid).clone();
        }
        self.count(text);
        let laid = lay(width);
        let bytes = size_of_entry(text, &laid);
        if bytes > MAX_RESULT_BYTES {
            return laid;
        }
        let kept = Arc::new(laid.clone());
        let mut state = self.state();
        if revision() != asked_at || state.revision != asked_at {
            return laid;
        }
        state.tick += 1;
        let mut entry = Entry {
            laid: kept,
            bytes,
            tick: state.tick,
            uses: Vec::new(),
        };
        entry.used_by(owner, &state.walks);
        let texts = state.entries.entry(key).or_default();
        // Another thread may have been first: its result stays.
        if !texts.contains_key(text) {
            texts.insert(text.into(), entry);
            state.bytes += bytes;
            state.evict(MAX_BYTES);
        }
        laid
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("layout store poisoned")
    }

    fn count(&self, text: &str) {
        if self.counting.load(Ordering::Relaxed) {
            let mut counts = self.counts.lock().expect("layout counts poisoned");
            counts.layouts += 1;
            if !counts.texts.contains(text) {
                counts.texts.insert(text.to_owned());
            }
        }
    }

    pub(crate) fn clear(&self) {
        self.state().clear();
    }

    fn begin_walk(&self, owner: u64) {
        *self.state().walks.entry(owner).or_insert(0) += 1;
    }

    fn end_walk(&self, owner: u64) {
        let mut state = self.state();
        let now = state.walks.get(&owner).copied().unwrap_or(0);
        state.retain_uses(|by, walk| by != owner || now - walk <= WALKS_KEPT);
    }

    fn release(&self, owner: u64) {
        let mut state = self.state();
        state.walks.remove(&owner);
        state.retain_uses(|by, _| by != owner);
    }

    /// Entries held and the bytes they take.
    pub fn size(&self) -> (usize, usize) {
        let state = self.state();
        let entries = state.entries.values().map(HashMap::len).sum();
        (entries, state.bytes)
    }

    /// Start counting from zero. For tests and measurements.
    pub fn count_layouts(&self) {
        *self.counts.lock().expect("layout counts poisoned") = Counts::default();
        self.counting.store(true, Ordering::Relaxed);
    }

    /// The layouts done since [`count_layouts`](Self::count_layouts), and the
    /// different texts among them.
    pub fn counted(&self) -> (u64, usize) {
        let counts = self.counts.lock().expect("layout counts poisoned");
        (counts.layouts, counts.texts.len())
    }

    /// Lay everything out anew, for tests that compare the two.
    pub fn set_enabled(&self, enabled: bool) {
        self.off.store(!enabled, Ordering::Relaxed);
        self.clear();
    }
}

impl std::fmt::Debug for LayoutStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (entries, bytes) = self.size();
        f.debug_struct("LayoutStore")
            .field("entries", &entries)
            .field("bytes", &bytes)
            .finish()
    }
}

thread_local! {
    static OWNER: Cell<Option<u64>> = const { Cell::new(None) };
}

/// One application or canvas, as far as kept layouts go. Dropping it frees
/// what only it used.
#[doc(hidden)]
#[derive(Debug)]
pub struct LayoutOwner {
    id: u64,
    /// Where it has uses, to give them up.
    store: RefCell<Weak<LayoutStore>>,
}

impl Default for LayoutOwner {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: allocate_serial(&NEXT).expect("layout owners exhausted"),
            store: RefCell::default(),
        }
    }
}

impl LayoutOwner {
    /// Start a walk over `system`. [`LayoutScope::finish`] ends it and frees
    /// what the last walks did not use; a scope only dropped frees nothing.
    pub fn walk(&mut self, system: &dyn TextSystem) -> LayoutScope {
        let store = self.remember(system);
        if let Some(store) = &store {
            store.begin_walk(self.id);
        }
        self.enter(store)
    }

    /// A draw from `system`, or other work that is no walk and so frees
    /// nothing.
    pub fn draw(&self, system: &dyn TextSystem) -> LayoutScope {
        self.remember(system);
        self.enter(None)
    }

    fn remember(&self, system: &dyn TextSystem) -> Option<Arc<LayoutStore>> {
        let store = system.layout_store().cloned();
        if let Some(store) = &store {
            *self.store.borrow_mut() = Arc::downgrade(store);
        }
        store
    }

    fn enter(&self, store: Option<Arc<LayoutStore>>) -> LayoutScope {
        LayoutScope {
            owner: self.id,
            before: OWNER.replace(Some(self.id)),
            store,
            thread: std::marker::PhantomData,
        }
    }

    /// Give up what this owner used, as when it changes its text system.
    pub fn release(&mut self) {
        if let Some(store) = self.store.take().upgrade() {
            store.release(self.id);
        }
    }
}

impl Drop for LayoutOwner {
    fn drop(&mut self) {
        self.release();
    }
}

/// While it lives, layouts on this thread are the owner's.
#[doc(hidden)]
#[must_use]
pub struct LayoutScope {
    owner: u64,
    before: Option<u64>,
    store: Option<Arc<LayoutStore>>,
    /// The scope is the thread's.
    thread: std::marker::PhantomData<*const ()>,
}

impl LayoutScope {
    /// The walk went through.
    pub fn finish(self) {
        if let Some(store) = &self.store {
            store.end_walk(self.owner);
        }
    }
}

impl Drop for LayoutScope {
    fn drop(&mut self) {
        OWNER.set(self.before);
    }
}

#[cfg(test)]
mod tests;
