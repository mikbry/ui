//! The outset in a glyph key: `extract_slug_glyph` adds that weight to the
//! outline before it is encoded.

use mikui_vector::slug::SlugConfig;
use mikui_vector::{extract_slug_glyph, SfntFace, SlugBlobCache, SlugGlyphKey};

const LATO: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");

fn lato() -> SfntFace {
    SfntFace::parse(std::sync::Arc::from(LATO.to_vec()), 0).expect("Lato decodes")
}

fn h_key(face: &SfntFace) -> SlugGlyphKey {
    SlugGlyphKey {
        font_id: mikui_text::FontIdAllocator::new().allocate().unwrap(),
        font_generation: 0,
        glyph_id: u32::from(face.glyph_index('H').unwrap()),
        variation_axes: mikui_text::VariationSettings::empty(),
        synthesis_flags: 0,
        outline_transform: mikui_text::Affine2Fixed::IDENTITY,
        hint: None,
        outset: 0,
    }
}

fn cache() -> SlugBlobCache {
    SlugBlobCache::new(SlugConfig::new(4, 4, 1))
}

#[test]
fn keys_that_differ_only_in_the_outset_give_two_blobs() {
    let face = lato();
    let key = h_key(&face);
    let mut cache = cache();
    let plain = extract_slug_glyph(&mut cache, key.clone(), &face).unwrap();
    let heavy = extract_slug_glyph(&mut cache, key.clone().with_outset(100), &face).unwrap();
    assert_eq!(cache.len(), 2);
    assert!(heavy.bounds.x_max > plain.bounds.x_max, "the outline grew");
    assert!(heavy.bounds.y_max > plain.bounds.y_max, "the top rose");
}

#[test]
fn an_outset_of_zero_is_the_plain_key_and_blob() {
    let face = lato();
    let key = h_key(&face);
    let mut cache = cache();
    assert_eq!(key.clone().with_outset(0), key);
    let plain = extract_slug_glyph(&mut cache, key.clone(), &face).unwrap();
    let zero = extract_slug_glyph(&mut cache, key.with_outset(0), &face).unwrap();
    assert!(std::sync::Arc::ptr_eq(&plain, &zero));
    assert_eq!((cache.misses(), cache.hits()), (1, 1));
}

#[test]
fn a_blob_with_an_outset_is_built_once() {
    let face = lato();
    let key = h_key(&face).with_outset(48);
    let mut cache = cache();
    let first = extract_slug_glyph(&mut cache, key.clone(), &face).unwrap();
    let second = extract_slug_glyph(&mut cache, key, &face).unwrap();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    assert_eq!((cache.misses(), cache.hits()), (1, 1));
}

#[test]
fn entries_with_an_outset_do_not_count_as_hinted() {
    let face = lato();
    let key = h_key(&face);
    let mut cache = SlugBlobCache::with_max_hinted_blobs(SlugConfig::new(4, 4, 1), 1);
    extract_slug_glyph(&mut cache, key.clone().with_outset(48), &face).unwrap();
    extract_slug_glyph(&mut cache, key.with_outset(68), &face).unwrap();
    assert_eq!(cache.len(), 2);
}

#[test]
fn hinted_entries_with_an_outset_count_with_the_unhinted_ones() {
    let face = lato();
    let key = SlugGlyphKey {
        hint: Some(mikui_vector::slug::SlugHintSpec {
            mode: mikui_text::HintingMode::Light,
            size_px_q26_6: 13 * 64,
        }),
        ..h_key(&face)
    };
    let mut cache = SlugBlobCache::with_max_hinted_blobs(SlugConfig::new(4, 4, 1), 1);
    extract_slug_glyph(&mut cache, key.clone().with_outset(48), &face).unwrap();
    extract_slug_glyph(&mut cache, key.with_outset(68), &face).unwrap();
    assert_eq!(cache.len(), 2);
}

#[test]
fn hinting_comes_before_the_outset() {
    let face = lato();
    let key = SlugGlyphKey {
        hint: Some(mikui_vector::slug::SlugHintSpec {
            mode: mikui_text::HintingMode::Light,
            size_px_q26_6: 13 * 64,
        }),
        ..h_key(&face)
    };
    let spec = key.hint.unwrap();
    let glyph = face.glyph_index('H').unwrap();
    let hinted = mikui_text::hint_outline(
        &face.glyph_outline(glyph).unwrap(),
        spec.scale_px_per_unit(f32::from(face.units_per_em())),
        spec.mode,
    );
    let expected = mikui_text::outset_outline(&hinted, 100).ink_bounds;
    let blob = extract_slug_glyph(&mut cache(), key.with_outset(100), &face).unwrap();
    assert_eq!(blob.bounds.y_max, expected.max_y);
    assert_eq!(blob.bounds.x_max, expected.max_x);
    assert!(expected.max_y > hinted.ink_bounds.max_y);
}
