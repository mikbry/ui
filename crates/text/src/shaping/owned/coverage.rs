//! Prints the lookup kinds reachable from the default features of the pinned
//! fixture fonts, so the engine implements exactly the covered set.
use super::font::LayoutFont;

const FONTS: &[(&str, &[u8], &[[u8; 4]])] = &[
    ("Lato-Regular", include_bytes!("../../../tests/fixtures/lato/Lato-Regular.ttf"), &[*b"latn"]),
    ("Lato-Italic", include_bytes!("../../../tests/fixtures/lato/Lato-Italic.ttf"), &[*b"latn"]),
    ("Amiri-latn", include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf"), &[*b"latn"]),
    ("Amiri-arab", include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf"), &[*b"arab"]),
];

#[test]
fn dump() {
    for (name, data, script) in FONTS {
        let f = LayoutFont::parse(data, 0).unwrap();
        for (tn, t) in [("GSUB", f.gsub), ("GPOS", f.gpos)] {
            let Some(t) = t else { continue };
            let feats = t.feature_indices(script).unwrap_or_default();
            let mut rows = std::collections::BTreeMap::new();
            for fi in feats {
                let tag = String::from_utf8_lossy(&t.feature_tag(fi).unwrap()).to_string();
                for li in t.feature_lookups(fi).unwrap() {
                    let l = t.lookup(li).unwrap();
                    rows.entry((li, tag.clone())).or_insert((l.kind, l.flags, l.subtables.len()));
                }
            }
            for ((li, tag), (k, fl, n)) in rows {
                println!("{name} {tn} {tag} lookup{li} type{k} flags{fl:#x} subtables{n}");
            }
        }
    }
}
