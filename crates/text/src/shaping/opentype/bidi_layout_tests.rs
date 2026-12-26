//! Face choice that needs a face with partial coverage.

use std::sync::Arc;

use crate::sfnt::test_support::{synth_font_with_extra, triangle_glyf};
use crate::{CompositeTextSystem, LayoutSpec, TextSystem};

/// A one-glyph face that maps only `ch`.
fn only(ch: char) -> Arc<[u8]> {
    let mut bytes = synth_font_with_extra(&triangle_glyf(), vec![]).to_vec();
    let count = u16::from_be_bytes(bytes[4..6].try_into().unwrap()) as usize;
    for i in 0..count {
        let record = 12 + i * 16;
        if &bytes[record..record + 4] == b"cmap" {
            let at =
                u32::from_be_bytes(bytes[record + 8..record + 12].try_into().unwrap()) as usize;
            let cp = ch as u16;
            bytes[at + 26..at + 28].copy_from_slice(&cp.to_be_bytes());
            bytes[at + 32..at + 34].copy_from_slice(&cp.to_be_bytes());
            bytes[at + 36..at + 38].copy_from_slice(&1u16.wrapping_sub(cp).to_be_bytes());
        }
    }
    Arc::from(bytes)
}

#[test]
fn joined_letters_are_not_cut_when_one_face_has_them() {
    let mut system = CompositeTextSystem::new();
    let lato = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../tests/fixtures/lato/Lato-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    // Next in the list, a face with beh alone.
    let beh = system.register_sfnt_face(only('\u{628}'), 0).unwrap();
    let amiri = system
        .register_sfnt_face(
            Arc::from(&include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf")[..]),
            0,
        )
        .unwrap();
    system.set_fallback_chain(lato, &[beh, amiri]).unwrap();
    system.enable_bidi_labels();
    let spec = LayoutSpec {
        font_id: lato,
        font_size_px: 20.0,
        line_height_px: 28.0,
        ..LayoutSpec::default()
    };
    let faces = |text: &str| -> Vec<_> {
        system
            .layout(text, &spec, None)
            .iter()
            .map(|run| run.font_id)
            .collect()
    };
    // Beh joins yeh, so both come from the face that has both.
    assert_eq!(faces("\u{628}\u{64a}"), [amiri]);
    // A mark does not end the joining.
    assert_eq!(faces("\u{628}\u{64e}\u{64a}"), [amiri]);
    // Nothing joins to the beh here: alef does not join what follows it.
    assert_eq!(faces("\u{627}\u{628}"), [beh, amiri]);
}
