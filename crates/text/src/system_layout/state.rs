//! What a text system keeps for the fonts of the system: the provider, the
//! application's language, the faces seen and the bounded stores. Every lock
//! is released before the provider or a hook is called.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use super::chars::{is_ignorable, script_name};
use crate::font_id::{FontId, FontIdAllocator};
use crate::outline::{GlyphOutline, OutlineKey};
use crate::sfnt::apply_transform;
use crate::system::TextError;
use crate::system_fonts::{
    MissingGlyph, MissingGlyphHook, SystemFaceKey, SystemFonts, SystemPicture, SystemRequest,
    SystemShaped,
};

pub(super) const MAX_SPANS: usize = 1024;
pub(super) const MAX_SPAN_TEXT_BYTES: usize = 256 * 1024;
const MAX_PICTURES: usize = 4096;
pub(super) const MAX_PICTURE_BYTES: usize = 8 * 1024 * 1024;

/// A store limited in entries and in bytes, oldest out first.
pub(super) struct Bounded<K, V> {
    map: HashMap<K, V>,
    order: VecDeque<(K, usize)>,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl<K: Clone + Eq + Hash, V: Clone> Bounded<K, V> {
    pub(super) fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    pub(super) fn get(&self, key: &K) -> Option<V> {
        self.map.get(key).cloned()
    }

    pub(super) fn insert(&mut self, key: K, value: V, cost: usize) {
        if cost > self.max_bytes || self.map.contains_key(&key) {
            return;
        }
        while self.order.len() >= self.max_entries || self.bytes + cost > self.max_bytes {
            let Some((old, old_cost)) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&old);
            self.bytes -= old_cost;
        }
        self.bytes += cost;
        self.order.push_back((key.clone(), cost));
        self.map.insert(key, value);
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.map.len()
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SpanKey {
    text: String,
    weight: u16,
    italic: bool,
    language: Option<String>,
    rtl: bool,
}

impl SpanKey {
    fn of(request: &SystemRequest<'_>) -> Self {
        Self {
            text: request.text.to_owned(),
            weight: request.weight,
            italic: request.italic,
            language: request.language.map(str::to_owned),
            rtl: request.rtl,
        }
    }
}

type SingleKey = (SpanKey, SystemFaceKey);

type BreakKey = (String, Option<String>);

#[derive(Clone)]
pub(super) struct Attached {
    pub(super) provider: Arc<dyn SystemFonts>,
    /// Asked once, so that laying out stored text makes no call.
    pub(super) language: Option<String>,
}

#[derive(Default)]
struct Faces {
    ids: HashMap<SystemFaceKey, FontId>,
    keys: HashMap<FontId, SystemFaceKey>,
}

pub(crate) struct SystemState {
    attached: OnceLock<Attached>,
    language: RwLock<Option<String>>,
    /// Never thrown away: a run that a caller kept may name one.
    faces: Mutex<Faces>,
    spans: Mutex<Bounded<SpanKey, Arc<SystemShaped>>>,
    /// Clusters asked for in one face; `None`: the face does not have it all.
    singles: Mutex<Bounded<SingleKey, Option<Arc<SystemShaped>>>>,
    breaks: Mutex<Bounded<BreakKey, Arc<Vec<usize>>>>,
    pictures: Mutex<Bounded<(FontId, u32, u32), Option<SystemPicture>>>,
    hook: RwLock<Option<MissingGlyphHook>>,
}

impl Default for SystemState {
    fn default() -> Self {
        Self {
            attached: OnceLock::new(),
            language: RwLock::new(None),
            faces: Mutex::default(),
            spans: Mutex::new(Bounded::new(MAX_SPANS, MAX_SPAN_TEXT_BYTES)),
            singles: Mutex::new(Bounded::new(MAX_SPANS, MAX_SPAN_TEXT_BYTES)),
            breaks: Mutex::new(Bounded::new(MAX_SPANS, MAX_SPAN_TEXT_BYTES)),
            pictures: Mutex::new(Bounded::new(MAX_PICTURES, MAX_PICTURE_BYTES)),
            hook: RwLock::new(None),
        }
    }
}

impl SystemState {
    /// Keeps the first provider for ever. Whether this one was taken.
    pub(crate) fn attach(&self, provider: Arc<dyn SystemFonts>) -> bool {
        if self.attached.get().is_some() {
            return false;
        }
        let language = provider.language();
        self.attached.set(Attached { provider, language }).is_ok()
    }

    pub(super) fn attached(&self) -> Option<&Attached> {
        self.attached.get()
    }

    pub(crate) fn is_attached(&self) -> bool {
        self.attached.get().is_some()
    }

    /// Whether the application's language changed.
    pub(crate) fn set_language(&self, language: Option<&str>) -> bool {
        let mut current = self.language.write().expect("language poisoned");
        if current.as_deref() == language {
            return false;
        }
        *current = language.map(str::to_owned);
        true
    }

    /// The application's language, then the system's.
    pub(super) fn language(&self) -> Option<String> {
        self.language
            .read()
            .expect("language poisoned")
            .clone()
            .or_else(|| self.attached.get()?.language.clone())
    }

    /// The id of `key`, minted on first sight. `None` if ids ran out.
    pub(super) fn face_id(&self, key: SystemFaceKey, ids: &FontIdAllocator) -> Option<FontId> {
        let mut faces = self.faces.lock().expect("system faces poisoned");
        if let Some(&id) = faces.ids.get(&key) {
            return Some(id);
        }
        let id = ids.allocate().ok()?;
        faces.ids.insert(key, id);
        faces.keys.insert(id, key);
        Some(id)
    }

    pub(crate) fn face_key(&self, id: FontId) -> Option<SystemFaceKey> {
        let faces = self.faces.lock().expect("system faces poisoned");
        faces.keys.get(&id).copied()
    }

    pub(crate) fn outline(&self, key: &OutlineKey) -> Result<GlyphOutline, TextError> {
        let face = self
            .face_key(key.font_id)
            .ok_or(TextError::UnknownFont(key.font_id))?;
        let provider = &self.attached.get().expect("faces need a provider").provider;
        let mut outline = provider
            .outline(face, key.glyph_id)
            .ok_or(TextError::UnsupportedOutline)?;
        apply_transform(&mut outline, key.transform);
        Ok(outline)
    }

    pub(super) fn shape(
        &self,
        provider: &dyn SystemFonts,
        request: &SystemRequest<'_>,
    ) -> Arc<SystemShaped> {
        let key = SpanKey::of(request);
        if let Some(runs) = self.spans.lock().expect("spans poisoned").get(&key) {
            return runs;
        }
        let shaped = Arc::new(provider.shape(request));
        let mut spans = self.spans.lock().expect("spans poisoned");
        spans.insert(key, Arc::clone(&shaped), request.text.len());
        shaped
    }

    /// `request` shaped with `face` alone, if that face has all of it.
    pub(super) fn shape_in(
        &self,
        provider: &dyn SystemFonts,
        request: &SystemRequest<'_>,
        face: SystemFaceKey,
    ) -> Option<Arc<SystemShaped>> {
        let key = (SpanKey::of(request), face);
        if let Some(shaped) = self.singles.lock().expect("singles poisoned").get(&key) {
            return shaped;
        }
        let drawn = |byte: u32| {
            let rest = request.text.get(byte as usize..);
            rest.and_then(|rest| rest.chars().next())
                .is_some_and(|c| !is_ignorable(c))
        };
        let shaped = provider
            .shape_in(request, face)
            .filter(|shaped| {
                shaped.runs.iter().any(|run| !run.glyphs.is_empty())
                    && shaped.runs.iter().all(|run| run.face == face)
                    && !shaped.uncovered.iter().any(|&byte| drawn(byte))
            })
            .map(Arc::new);
        let mut singles = self.singles.lock().expect("singles poisoned");
        singles.insert(key, shaped.clone(), request.text.len());
        shaped
    }

    pub(super) fn line_breaks(
        &self,
        provider: &dyn SystemFonts,
        text: &str,
        language: Option<&str>,
    ) -> Arc<Vec<usize>> {
        let key = (text.to_owned(), language.map(str::to_owned));
        if let Some(breaks) = self.breaks.lock().expect("breaks poisoned").get(&key) {
            return breaks;
        }
        // "No answer" is stored too, or each layout would ask again.
        let breaks = Arc::new(provider.line_breaks(text, language).unwrap_or_default());
        let mut store = self.breaks.lock().expect("breaks poisoned");
        store.insert(key, Arc::clone(&breaks), text.len());
        breaks
    }

    pub(crate) fn picture(&self, id: FontId, glyph: u32, size_px: u32) -> Option<SystemPicture> {
        let face = self.face_key(id)?;
        let provider = Arc::clone(&self.attached.get()?.provider);
        let key = (id, glyph, size_px);
        if let Some(picture) = self.pictures.lock().expect("pictures poisoned").get(&key) {
            return picture;
        }
        let picture = provider.picture(face, glyph, size_px);
        let cost = picture.as_ref().map_or(0, |picture| picture.rgba.len());
        let mut pictures = self.pictures.lock().expect("pictures poisoned");
        pictures.insert(key, picture.clone(), cost);
        picture
    }

    #[cfg(test)]
    pub(super) fn counts(&self) -> (usize, usize) {
        let faces = self.faces.lock().unwrap().ids.len();
        (self.spans.lock().unwrap().len(), faces)
    }

    pub(crate) fn set_hook(&self, hook: MissingGlyphHook) {
        *self.hook.write().expect("hook poisoned") = Some(hook);
    }

    /// Name a character that no font can draw, once per process.
    pub(super) fn report_missing(&self, ch: char) {
        if !cfg!(debug_assertions) {
            return;
        }
        let script = script_name(ch);
        static NAMED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
        // In the browser one message for each script says what to register.
        let name = if cfg!(target_arch = "wasm32") {
            script.to_owned()
        } else {
            ch.to_string()
        };
        let mut named = NAMED.get_or_init(Mutex::default).lock().expect("poisoned");
        let new = named.insert(name);
        drop(named);
        if !new {
            return;
        }
        let hook = self.hook.read().expect("hook poisoned").clone();
        match hook {
            Some(hook) => hook(&MissingGlyph { ch, script }),
            None => eprintln!("no font for U+{:04X}", ch as u32),
        }
    }
}
