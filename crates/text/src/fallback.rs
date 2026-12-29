//! Ordered, scalar-level face selection. Shaping/source clusters belong to #302.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::composite::ValidatedFallback;
use crate::{
    Affine2Fixed, CompositeTextSystem, FontId, GlyphCacheKey, GlyphFormat, LayoutSpec, SfntFace,
    TextSystem,
};

/// A fallback chain must contain registered SFNT faces only.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FallbackError {
    /// Unknown, bitmap, or another non-SFNT face was supplied.
    #[error("fallback selection requires a registered SFNT face: {0:?}")]
    NotSfnt(FontId),
}

/// Selection happens before a font-local glyph ID exists. Keep the source
/// scalar separate from the rendering key (all primary misses otherwise alias
/// glyph zero). The value supplies the actual target identity and glyph ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SelectionKey {
    source: char,
    glyph: GlyphCacheKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Decision {
    pub target: FontId,
    pub glyph_id: u32,
}

#[derive(Default)]
pub(crate) struct FallbackState {
    chains: HashMap<FontId, Vec<FontId>>,
    cache: Mutex<HashMap<SelectionKey, Decision>>,
    #[cfg(test)]
    walks: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(crate) questions: std::sync::atomic::AtomicUsize,
}

impl FallbackState {
    #[cfg(feature = "opentype-shaping")]
    pub(crate) fn chain(&self, primary: FontId) -> &[FontId] {
        self.chains
            .get(&primary)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(crate) fn invalidate(&mut self) {
        self.cache
            .get_mut()
            .expect("fallback cache poisoned")
            .clear();
    }
}

impl CompositeTextSystem {
    /// Opt a primary SFNT face into ordered secondary face fallback.
    ///
    /// The primary always wins; the first secondary mapping a scalar wins;
    /// bitmap is the implicit final tier. Secondary chains are not recursive.
    /// Empty lists restore the default SFNT-to-bitmap behavior. Duplicates and
    /// the primary itself are ignored. Invalid lists leave the old policy and
    /// cache intact. Effective policy changes refresh the font registry revision;
    /// identical policies preserve it. Registering a face alone never opts it
    /// into a chain.
    pub fn set_fallback_chain(
        &mut self,
        primary: FontId,
        secondary: &[FontId],
    ) -> Result<(), FallbackError> {
        for &id in std::iter::once(&primary).chain(secondary) {
            if self.sfnt_face(id).is_none() {
                return Err(FallbackError::NotSfnt(id));
            }
        }
        let mut chain = Vec::new();
        for &id in secondary {
            if id != primary && !chain.contains(&id) {
                chain.push(id);
            }
        }
        if self
            .fallback
            .chains
            .get(&primary)
            .map(Vec::as_slice)
            .unwrap_or_default()
            != chain.as_slice()
        {
            self.fallback.chains.insert(primary, chain);
            self.invalidate_font_registry();
        }
        Ok(())
    }
}

pub(crate) struct Resolver<'a> {
    system: &'a CompositeTextSystem,
    lacking: std::cell::Cell<bool>,
}

impl<'a> Resolver<'a> {
    pub(crate) fn new(system: &'a CompositeTextSystem) -> Self {
        Self {
            system,
            lacking: Default::default(),
        }
    }

    /// Whether a character that was asked for has no face.
    pub(crate) fn met_lacking(&self) -> bool {
        self.lacking.get()
    }

    pub(crate) fn face(&self, id: FontId) -> Option<&'a SfntFace> {
        self.system.sfnt_face(id)
    }

    pub(crate) fn validated(&self, id: FontId) -> ValidatedFallback {
        self.system
            .validated_fallback(id)
            .expect("selected face is registered")
    }

    pub(crate) fn select(&self, source: char, spec: &LayoutSpec) -> Decision {
        let decision = self.decide(source, spec);
        // Line breaks and joiners need no face.
        let silent = source.is_control()
            || matches!(source, '\u{2028}' | '\u{2029}')
            || crate::system_layout::is_ignorable(source);
        if decision.target == FontId::BITMAP && !silent {
            self.lacking.set(true);
        }
        decision
    }

    fn decide(&self, source: char, spec: &LayoutSpec) -> Decision {
        #[cfg(test)]
        self.system
            .fallback
            .questions
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let key = SelectionKey {
            source,
            glyph: GlyphCacheKey {
                font_id: spec.font_id,
                font_generation: self.system.font_generation(spec.font_id).unwrap_or(0),
                glyph_id: 0, // unresolved; source above is the lookup identity
                size_px_q26_6: (spec.font_size_px * 64.0).round() as i32,
                variations: spec.variations.clone(),
                format: GlyphFormat::Alpha,
                subpixel_variant: 0,
                synthesis_flags: spec.synthesis_flags,
                hinting: spec.hinting,
                transform: Affine2Fixed::IDENTITY,
            },
        };
        let mut cache = self
            .system
            .fallback
            .cache
            .lock()
            .expect("fallback cache poisoned");
        if let Some(&decision) = cache.get(&key) {
            return decision;
        }
        #[cfg(test)]
        self.system
            .fallback
            .walks
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let chain = self.system.fallback.chains.get(&spec.font_id);
        let decision = std::iter::once(spec.font_id)
            .chain(chain.into_iter().flatten().copied())
            .find_map(|id| {
                self.face(id)?.glyph_index(source).map(|gid| Decision {
                    target: id,
                    glyph_id: gid as u32,
                })
            })
            .unwrap_or(Decision {
                target: FontId::BITMAP,
                glyph_id: crate::normalize_bitmap_char(source) as u32,
            });
        // Bound memory for long-running text editors. Eviction only repeats
        // selection; it cannot change rendering identity.
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(key, decision);
        decision
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfnt::test_support::{kern_table_format0, synth_font_with_extra, triangle_glyf};
    use crate::{FontSource, TextAlign, TextEngine, TextRenderClass};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    // Repository-authored triangle with one format-4 mapping. No external
    // font data/license or fixture generator dependency. Faces deliberately
    // reuse glyph ID 1. Supplementary coverage is tested with the CFF fixture.
    fn fixture(ch: char, upem: u16, advance: u16) -> Arc<[u8]> {
        let mut bytes = synth_font_with_extra(
            &triangle_glyf(),
            vec![(*b"kern", kern_table_format0(&[(1, 1, -40)]))],
        )
        .to_vec();
        let count = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
        for i in 0..count {
            let record = 12 + i * 16;
            let tag: [u8; 4] = bytes[record..record + 4].try_into().unwrap();
            let offset =
                u32::from_be_bytes(bytes[record + 8..record + 12].try_into().unwrap()) as usize;
            match &tag {
                b"cmap" => {
                    let cp = u16::try_from(ch as u32).unwrap();
                    bytes[offset + 26..offset + 28].copy_from_slice(&cp.to_be_bytes());
                    bytes[offset + 32..offset + 34].copy_from_slice(&cp.to_be_bytes());
                    bytes[offset + 36..offset + 38]
                        .copy_from_slice(&1u16.wrapping_sub(cp).to_be_bytes());
                }
                b"head" => bytes[offset + 18..offset + 20].copy_from_slice(&upem.to_be_bytes()),
                b"hmtx" => bytes[offset + 4..offset + 6].copy_from_slice(&advance.to_be_bytes()),
                _ => {}
            }
        }
        Arc::from(bytes)
    }

    fn system() -> (CompositeTextSystem, LayoutSpec, FontId, FontId) {
        let mut sys = CompositeTextSystem::new();
        let primary = sys.register_sfnt_face(fixture('A', 1000, 600), 0).unwrap();
        let secondary = sys
            .register_sfnt_face(fixture('中', 2000, 1500), 0)
            .unwrap();
        let other = sys.register_sfnt_face(fixture('中', 1000, 900), 0).unwrap();
        let spec = LayoutSpec {
            font_id: primary,
            font_size_px: 20.0,
            line_height_px: 24.0,
            ..Default::default()
        };
        (sys, spec, secondary, other)
    }

    #[test]
    fn three_tiers_are_opted_in_ordered_and_keep_glyph_identities() {
        let (mut sys, spec, secondary, other) = system();
        let competing_primary = sys.register_sfnt_face(fixture('A', 1000, 900), 0).unwrap();
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, FontId::BITMAP);
        let walks = sys.fallback.walks.load(Ordering::Relaxed);
        sys.set_fallback_chain(spec.font_id, &[]).unwrap();
        sys.layout("中", &spec, None);
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), walks);
        // Even explicitly listing the primary cannot change primary precedence.
        sys.set_fallback_chain(
            spec.font_id,
            &[competing_primary, secondary, other, secondary, spec.font_id],
        )
        .unwrap();
        let runs = sys.layout("A中🦀A", &spec, None);
        assert_eq!(
            runs.iter().map(|r| r.font_id).collect::<Vec<_>>(),
            [spec.font_id, secondary, FontId::BITMAP, spec.font_id]
        );
        assert_eq!(runs[0].glyphs[0].glyph_id, 1);
        assert_eq!(runs[0].glyphs[0].x_advance_px, 12.0);
        assert_eq!(runs[1].glyphs[0].glyph_id, 1);
        assert_ne!(
            runs[0].cache_key(&runs[0].glyphs[0]),
            runs[1].cache_key(&runs[1].glyphs[0])
        );
        assert_eq!(runs[1].glyphs[0].x_advance_px, 15.0); // target's own upem
        assert_eq!(runs[2].render_class, TextRenderClass::Bitmap);
        let image = sys
            .rasterize(runs[2].cache_key(&runs[2].glyphs[0]))
            .unwrap();
        assert!(image.data.iter().any(|&v| v != 0));
        for pair in runs.windows(2) {
            assert_eq!(
                pair[1].origin_x_px,
                pair[0].origin_x_px + pair[0].glyphs.iter().map(|g| g.x_advance_px).sum::<f32>()
            );
            assert_eq!(pair[0].line_y_baseline_px, pair[1].line_y_baseline_px);
        }
        sys.set_fallback_chain(spec.font_id, &[other, secondary])
            .unwrap();
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, other);
        sys.set_fallback_chain(spec.font_id, &[]).unwrap();
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, FontId::BITMAP);
    }

    #[test]
    fn only_effective_policy_changes_refresh_registry_revision() {
        let (mut sys, spec, secondary, other) = system();
        let primary = spec.font_id;
        let initial = sys.font_registry_revision().unwrap();
        sys.set_fallback_chain(primary, &[primary]).unwrap();
        assert_eq!(sys.font_registry_revision(), Some(initial));

        sys.set_fallback_chain(primary, &[secondary, other])
            .unwrap();
        let configured = sys.font_registry_revision().unwrap();
        assert_ne!(configured, initial);
        sys.set_fallback_chain(primary, &[primary, secondary, secondary, other])
            .unwrap();
        assert_eq!(sys.font_registry_revision(), Some(configured));
        assert_eq!(
            sys.set_fallback_chain(primary, &[other, FontId::BITMAP]),
            Err(FallbackError::NotSfnt(FontId::BITMAP))
        );
        assert_eq!(
            sys.set_fallback_chain(FontId::BITMAP, &[]),
            Err(FallbackError::NotSfnt(FontId::BITMAP))
        );
        assert_eq!(sys.font_registry_revision(), Some(configured));
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, secondary);

        sys.set_fallback_chain(primary, &[other, secondary])
            .unwrap();
        let reordered = sys.font_registry_revision().unwrap();
        assert_ne!(reordered, configured);
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, other);
        sys.set_fallback_chain(primary, &[]).unwrap();
        let cleared = sys.font_registry_revision().unwrap();
        assert_ne!(cleared, reordered);
        assert_eq!(sys.layout("中", &spec, None)[0].font_id, FontId::BITMAP);
        sys.set_fallback_chain(primary, &[]).unwrap();
        assert_eq!(sys.font_registry_revision(), Some(cleared));
        for id in [primary, secondary, other] {
            assert_eq!(sys.font_generation(id), Some(0));
            assert_eq!(sys.render_class(id), Some(TextRenderClass::Slug));
            assert_eq!(sys.font_source(id), Some(FontSource::Bytes));
        }
    }

    #[test]
    fn cache_reuses_all_tiers_and_invalidates_on_policy_registration_and_reload() {
        let (mut sys, mut spec, secondary, other) = system();
        sys.set_fallback_chain(spec.font_id, &[secondary]).unwrap();
        let text = "A中🦀";
        sys.layout(text, &spec, None);
        let walks = sys.fallback.walks.load(Ordering::Relaxed);
        assert_eq!(walks, 3);
        sys.layout(text, &spec, Some(40.0));
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), walks);
        // An identical effective policy preserves warm decisions.
        sys.set_fallback_chain(spec.font_id, &[secondary, secondary])
            .unwrap();
        sys.layout(text, &spec, None);
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), walks);
        assert_eq!(
            sys.set_fallback_chain(spec.font_id, &[other, FontId::BITMAP]),
            Err(FallbackError::NotSfnt(FontId::BITMAP))
        );
        sys.layout(text, &spec, None);
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), walks);
        spec.font_size_px = 24.0;
        sys.layout(text, &spec, None);
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), walks + 3);
        sys.register_sfnt_face(fixture('B', 1000, 600), 0).unwrap();
        assert!(sys.fallback.cache.lock().unwrap().is_empty());
        // Newly registered faces are never implicitly added to the policy.
        assert_eq!(sys.layout("B", &spec, None)[0].font_id, FontId::BITMAP);
        sys.layout(text, &spec, None);
        sys.reload_face(secondary, FontSource::Bytes).unwrap();
        assert!(sys.fallback.cache.lock().unwrap().is_empty());
        let runs = sys.layout(text, &spec, None);
        assert_eq!(runs[1].font_generation, 1);
        assert_eq!(runs[0].font_generation, 0);
        sys.reload_face(spec.font_id, FontSource::Bytes).unwrap();
        assert!(sys.fallback.cache.lock().unwrap().is_empty());
        assert_eq!(sys.layout(text, &spec, None)[0].font_generation, 1);
        sys.set_fallback_chain(spec.font_id, &[other]).unwrap();
        assert!(sys.fallback.cache.lock().unwrap().is_empty());
        assert_eq!(sys.layout(text, &spec, None)[1].font_id, other);
    }

    #[test]
    fn multiline_wrap_alignment_and_scalar_to_byte_mapping_survive_face_switches() {
        let (mut sys, mut spec, secondary, _) = system();
        sys.set_fallback_chain(spec.font_id, &[secondary]).unwrap();
        let text = "A中\n🦀A";
        spec.align = TextAlign::End;
        let engine = TextEngine::new(Arc::new(sys));
        let prepared = engine.prepare(text, spec);
        let layout = prepared.layout(Some(40.0));
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.lines[0].width_px, 27.0);
        assert_eq!(layout.runs[0].origin_x_px, 13.0);
        let bytes: Vec<_> = text.char_indices().map(|(byte, _)| byte).collect();
        let glyph_bytes: Vec<_> = layout
            .runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .map(|g| bytes[g.cluster as usize])
            .collect();
        assert_eq!(glyph_bytes, [0, 1, 5, 9]);
        assert_eq!(
            layout.lines[1].baseline_px - layout.lines[0].baseline_px,
            24.0
        );
        let narrow = prepared.layout(Some(20.0));
        assert_eq!(narrow.lines.len(), 4);
        assert!(Arc::ptr_eq(&layout, &prepared.layout(Some(40.0))));
    }

    #[test]
    fn cff_secondary_keeps_gpos_and_does_not_kern_across_faces_or_bitmap() {
        let mut sys = CompositeTextSystem::new();
        let primary = sys.register_sfnt_face(fixture('中', 1000, 600), 0).unwrap();
        let secondary = sys
            .register_sfnt_face(
                Arc::from(
                    &include_bytes!("../tests/fixtures/cff/MikuiSerifFixture-BoldItalic.otf")[..],
                ),
                0,
            )
            .unwrap();
        sys.set_fallback_chain(primary, &[secondary]).unwrap();
        let face = sys.sfnt_face(secondary).unwrap();
        let a = face.glyph_index('A').unwrap();
        let v = face.glyph_index('V').unwrap();
        let spec = LayoutSpec {
            font_id: primary,
            font_size_px: face.units_per_em() as f32,
            ..Default::default()
        };
        let runs = sys.layout("AV中AV🦀AV", &spec, None);
        assert_eq!(runs.len(), 5);
        assert!(face.kerning(a, v) < 0);
        for index in [0, 2, 4] {
            let run = &runs[index];
            assert_eq!(run.font_id, secondary);
            assert_eq!(
                run.glyphs[1].x_px,
                face.advance_width(a) as f32 + face.kerning(a, v) as f32
            );
            assert_eq!(run.glyphs[1].x_advance_px, face.advance_width(v) as f32);
            assert!(sys
                .glyph_outline(&crate::OutlineKey {
                    font_id: secondary,
                    font_generation: run.font_generation,
                    glyph_id: a as u32,
                    variations: Default::default(),
                    synthesis_flags: 0,
                    transform: Affine2Fixed::IDENTITY,
                })
                .is_ok());
        }
    }

    #[test]
    fn equal_local_glyph_ids_do_not_kern_across_face_boundaries() {
        let (mut sys, spec, secondary, _) = system();
        sys.set_fallback_chain(spec.font_id, &[secondary]).unwrap();
        let runs = sys.layout("A中中A", &spec, None);
        assert_eq!(runs.len(), 3);
        // All four scalars map to local glyph 1, and both faces kern (1, 1).
        // Only the two adjacent secondary glyphs are a valid pair.
        assert_eq!(runs[0].glyphs[0].x_advance_px, 12.0);
        assert_eq!(runs[1].glyphs[0].x_advance_px, 14.6);
        assert_eq!(runs[1].glyphs[1].x_px, 14.6);
        assert_eq!(runs[1].glyphs[1].x_advance_px, 15.0);
        assert_eq!(runs[2].glyphs[0].x_advance_px, 12.0);
    }

    #[test]
    fn supplementary_cff_mapping_and_blank_space_are_successful_hits() {
        let mut sys = CompositeTextSystem::new();
        let primary = sys.register_sfnt_face(fixture('A', 1000, 600), 0).unwrap();
        let secondary = sys
            .register_sfnt_face(
                Arc::from(&include_bytes!("../tests/fixtures/cff/MikuiCIDFixture-Regular.otf")[..]),
                0,
            )
            .unwrap();
        sys.set_fallback_chain(primary, &[secondary]).unwrap();
        let spec = LayoutSpec {
            font_id: primary,
            ..Default::default()
        };
        let runs = sys.layout("A𠀋 🦀", &spec, None);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[1].font_id, secondary);
        assert_eq!(runs[1].glyphs.len(), 2);
        let space = &runs[1].glyphs[1];
        assert!(space.x_advance_px > 0.0);
        let outline = sys
            .glyph_outline(&crate::OutlineKey {
                font_id: secondary,
                font_generation: 0,
                glyph_id: space.glyph_id,
                variations: Default::default(),
                synthesis_flags: 0,
                transform: Affine2Fixed::IDENTITY,
            })
            .unwrap();
        assert!(outline.commands.is_empty());
        assert_eq!(runs[1].glyphs[0].cluster, 1);
        assert_eq!(runs[2].glyphs[0].cluster, 3);
    }

    #[test]
    fn cached_decisions_separate_render_state_and_survive_failed_registration() {
        let (mut sys, mut spec, secondary, _) = system();
        sys.set_fallback_chain(spec.font_id, &[secondary]).unwrap();
        for state in 0..4 {
            match state {
                1 => spec.hinting = crate::HintingMode::Light,
                2 => spec.synthesis_flags = 1,
                3 => {
                    spec.variations = crate::VariationSettings::new(vec![crate::VariationAxis {
                        tag: crate::OpenTypeTag::new(*b"wght"),
                        value: crate::Fixed16_16::ONE,
                    }])
                    .unwrap()
                }
                _ => {}
            }
            sys.layout("中", &spec, None);
            assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), state + 1);
            sys.layout("中", &spec, Some(40.0));
            assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), state + 1);
        }
        assert!(sys
            .register_sfnt_face(Arc::from(&b"invalid"[..]), 0)
            .is_err());
        sys.layout("中", &spec, None);
        assert_eq!(sys.fallback.walks.load(Ordering::Relaxed), 4);
        let unknown = crate::FontIdAllocator::new().allocate().unwrap();
        assert_eq!(
            sys.set_fallback_chain(spec.font_id, &[unknown]),
            Err(FallbackError::NotSfnt(unknown))
        );
        assert_eq!(
            sys.set_fallback_chain(FontId::BITMAP, &[secondary]),
            Err(FallbackError::NotSfnt(FontId::BITMAP))
        );
    }

    #[test]
    fn synthetic_ellipsis_uses_secondary_without_borrowing_source_clusters() {
        let mut sys = CompositeTextSystem::new();
        let primary = sys.register_sfnt_face(fixture('A', 1000, 600), 0).unwrap();
        let ellipsis = sys.register_sfnt_face(fixture('…', 1000, 400), 0).unwrap();
        sys.set_fallback_chain(primary, &[ellipsis]).unwrap();
        let spec = LayoutSpec {
            font_id: primary,
            max_lines: Some(1),
            ..Default::default()
        };
        let runs = sys.layout("AA\nAA", &spec, None);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[1].font_id, ellipsis);
        assert_eq!(runs[1].glyphs[0].cluster, 5);
        assert_eq!(runs[1].glyphs[0].fallback_char, Some('…'));
    }
}
