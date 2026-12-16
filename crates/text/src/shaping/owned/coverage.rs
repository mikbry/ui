//! Lookup coverage evidence: every lookup the plan can reach in the pinned
//! fixture fonts is of a kind the engine implements. Anything else would fail
//! the whole span rather than shape it partially.
use super::font::LayoutFont;
use super::{lookups_for, stages, Script, Stage};

type Case = (&'static str, &'static [u8], Script, bool);

const FONTS: &[Case] = &[
    (
        "Lato-Regular",
        include_bytes!("../../../tests/fixtures/lato/Lato-Regular.ttf"),
        Script::Latin,
        false,
    ),
    (
        "Lato-Italic",
        include_bytes!("../../../tests/fixtures/lato/Lato-Italic.ttf"),
        Script::Latin,
        false,
    ),
    (
        "Lato-Bold",
        include_bytes!("../../../tests/fixtures/lato/Lato-Bold.ttf"),
        Script::Latin,
        false,
    ),
    (
        "Lato-Medium",
        include_bytes!("../../../tests/fixtures/lato/Lato-Medium.ttf"),
        Script::Latin,
        false,
    ),
    (
        "Amiri-latn",
        include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf"),
        Script::Latin,
        false,
    ),
    (
        "Amiri-latn-rtl",
        include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf"),
        Script::Latin,
        true,
    ),
    (
        "Amiri-arab",
        include_bytes!("../../../tests/fixtures/amiri/Amiri-Regular.ttf"),
        Script::Arabic,
        true,
    ),
];

#[test]
fn every_reachable_lookup_kind_is_implemented() {
    let mut seen = std::collections::BTreeSet::new();
    for &(name, data, script, rtl) in FONTS {
        let font = LayoutFont::parse(data, 0).unwrap();
        let plan = stages(script, rtl);
        let all: Stage = plan.iter().flatten().copied().collect();
        for (is_gsub, table, supported) in [
            (true, font.gsub, &[1u16, 2, 4, 5, 6][..]),
            (false, font.gpos, &[1u16, 2, 3, 4, 6, 7, 8][..]),
        ] {
            let table = table.unwrap();
            let features = table.feature_indices(&[script.tag()]).unwrap();
            let stage_lists: Vec<&Stage> = if is_gsub {
                plan.iter().collect()
            } else {
                vec![&all]
            };
            for stage in stage_lists {
                for (index, _) in lookups_for(&table, &features, stage) {
                    let kind = table.lookup(index).unwrap().kind;
                    assert!(
                        supported.contains(&kind),
                        "{name} lookup {index} kind {kind}"
                    );
                    seen.insert((is_gsub, kind));
                }
            }
        }
    }
    // The fixtures genuinely exercise the contextual, ligature, cursive and
    // mark engines (not just single/pair lookups).
    for want in [
        (true, 4),
        (true, 5),
        (true, 6),
        (false, 2),
        (false, 3),
        (false, 4),
        (false, 6),
        (false, 8),
    ] {
        assert!(seen.contains(&want), "fixtures never reach {want:?}");
    }
}
