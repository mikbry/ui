use super::*;
use crate::canonical::{Fixed16_16, OpenTypeTag, VariationAxis};
use crate::{CompositeTextSystem, FontId, FontIdAllocator};

fn system() -> CompositeTextSystem {
    let system = CompositeTextSystem::new();
    system.layout_store().unwrap().count_layouts();
    system
}

fn lay(system: &CompositeTextSystem, text: &str) -> Vec<LayoutRun> {
    system.layout(text, &LayoutSpec::default(), Some(100.0))
}

fn layouts(system: &CompositeTextSystem) -> u64 {
    system.layout_store().unwrap().counted().0
}

fn entries(system: &CompositeTextSystem) -> usize {
    system.layout_store().unwrap().size().0
}

/// One walk of `owner` that shows `texts`.
fn walk(system: &CompositeTextSystem, owner: &mut LayoutOwner, texts: &[&str]) {
    let scope = owner.walk(system);
    for text in texts {
        lay(system, text);
    }
    scope.finish();
}

#[test]
fn a_second_layout_is_the_first_one() {
    let system = system();
    let first = lay(&system, "Item 001");
    assert_eq!(lay(&system, "Item 001"), first);
    assert_eq!(layouts(&system), 1);
}

#[test]
fn each_thing_a_layout_depends_on_lays_out_again() {
    let system = system();
    let base = LayoutSpec::default();
    let variations = VariationSettings::new([VariationAxis {
        tag: OpenTypeTag(*b"wght"),
        value: Fixed16_16::from_f32(500.0).unwrap(),
    }])
    .unwrap();
    let changed: [(&str, LayoutSpec); 9] = [
        (
            "font",
            LayoutSpec {
                font_id: FontIdAllocator::new().allocate().unwrap(),
                ..base.clone()
            },
        ),
        (
            "generation",
            LayoutSpec {
                font_generation: 1,
                ..base.clone()
            },
        ),
        (
            "size",
            LayoutSpec {
                font_size_px: 11.0,
                ..base.clone()
            },
        ),
        (
            "line height",
            LayoutSpec {
                line_height_px: 15.0,
                ..base.clone()
            },
        ),
        (
            "align",
            LayoutSpec {
                align: TextAlign::End,
                ..base.clone()
            },
        ),
        (
            "max lines",
            LayoutSpec {
                max_lines: Some(1),
                ..base.clone()
            },
        ),
        (
            "hinting",
            LayoutSpec {
                hinting: HintingMode::Light,
                ..base.clone()
            },
        ),
        (
            "variations",
            LayoutSpec {
                variations,
                ..base.clone()
            },
        ),
        (
            "synthesis",
            LayoutSpec {
                synthesis_flags: 1,
                ..base.clone()
            },
        ),
    ];
    assert_ne!(changed[0].1.font_id, FontId::BITMAP);
    system.layout("text", &base, Some(100.0));
    let mut expected = 1;
    for (what, spec) in &changed {
        system.layout("text", spec, Some(100.0));
        expected += 1;
        assert_eq!(layouts(&system), expected, "{what}");
    }
    system.layout("other", &base, Some(100.0));
    system.layout("text", &base, Some(101.0));
    system.layout("text", &base, None);
    assert_eq!(layouts(&system), expected + 3, "text and width");
}

#[test]
fn widths_that_do_not_wrap_are_one() {
    let system = system();
    let centred = LayoutSpec {
        align: TextAlign::Center,
        ..LayoutSpec::default()
    };
    let unbounded = system.layout("a b c", &centred, None);
    for width in [f32::INFINITY, f32::NAN, 0.0, -3.0] {
        assert_eq!(system.layout("a b c", &centred, Some(width)), unbounded);
    }
    assert_eq!(layouts(&system), 1);
}

#[test]
fn a_new_revision_empties_the_store() {
    let system = system();
    lay(&system, "a");
    lay(&system, "b");
    system.set_language(Some("ja"));
    lay(&system, "a");
    assert_eq!(entries(&system), 1);
    assert_eq!(layouts(&system), 3);
}

#[test]
fn a_result_of_a_revision_that_has_gone_is_not_kept() {
    let store = LayoutStore::default();
    let revision = AtomicU64::new(1);
    store.get_or_lay(
        "a",
        &LayoutSpec::default(),
        None,
        || revision.load(Ordering::Relaxed),
        |_| {
            revision.store(2, Ordering::Relaxed);
            (Vec::new(), None)
        },
    );
    assert_eq!(store.size(), (0, 0));
}

#[test]
fn a_use_goes_once_it_is_older_than_two_walks() {
    let system = system();
    let mut owner = LayoutOwner::default();
    walk(&system, &mut owner, &["stays", "goes"]);
    walk(&system, &mut owner, &["stays"]);
    walk(&system, &mut owner, &["stays"]);
    assert_eq!(entries(&system), 2);
    walk(&system, &mut owner, &["stays"]);
    assert_eq!(entries(&system), 1);
    assert_eq!(layouts(&system), 2);
}

#[test]
fn a_draw_counts_as_a_use_and_not_as_a_walk() {
    let system = system();
    let mut owner = LayoutOwner::default();
    walk(&system, &mut owner, &["measured"]);
    for _ in 0..5 {
        let _scope = owner.draw(&system);
        lay(&system, "drawn");
    }
    assert_eq!(entries(&system), 2, "no draw aged the measured text");
    for _ in 0..3 {
        walk(&system, &mut owner, &[]);
    }
    assert_eq!(entries(&system), 0);
}

#[test]
fn what_is_drawn_outlasts_two_walks_with_no_draw_between() {
    let system = system();
    let mut owner = LayoutOwner::default();
    walk(&system, &mut owner, &[]);
    let draw = |owner: &LayoutOwner| {
        let _scope = owner.draw(&system);
        lay(&system, "drawn");
    };
    draw(&owner);
    walk(&system, &mut owner, &[]);
    walk(&system, &mut owner, &[]);
    draw(&owner);
    assert_eq!(layouts(&system), 1);
}

#[test]
fn an_owner_that_only_draws_frees_on_drop() {
    let system = system();
    let owner = LayoutOwner::default();
    {
        let _scope = owner.draw(&system);
        lay(&system, "drawn");
    }
    drop(owner);
    assert_eq!(system.layout_store().unwrap().size(), (0, 0));
}

#[test]
fn a_walk_that_is_not_finished_frees_nothing() {
    let system = system();
    let mut owner = LayoutOwner::default();
    walk(&system, &mut owner, &["a"]);
    for _ in 0..3 {
        drop(owner.walk(&system));
    }
    assert_eq!(entries(&system), 1);
}

#[test]
fn owners_do_not_age_each_other() {
    let system = system();
    let mut first = LayoutOwner::default();
    let mut second = LayoutOwner::default();
    walk(&system, &mut first, &["mine", "both"]);
    for _ in 0..4 {
        walk(&system, &mut second, &["both", "theirs"]);
    }
    assert_eq!(entries(&system), 3);
    drop(second);
    assert_eq!(entries(&system), 2, "dropping an owner frees at once");
    drop(first);
    assert_eq!(system.layout_store().unwrap().size(), (0, 0));
}

#[test]
fn text_of_no_scope_stays_until_a_scope_takes_it() {
    let system = system();
    let mut owner = LayoutOwner::default();
    lay(&system, "loose");
    walk(&system, &mut owner, &["owned"]);
    for _ in 0..4 {
        walk(&system, &mut owner, &[]);
        // Asking outside a scope keeps nothing for an owner.
        lay(&system, "owned");
    }
    assert_eq!(entries(&system), 2, "`owned` was laid out again, loosely");
    assert_eq!(layouts(&system), 3);
    walk(&system, &mut owner, &["loose"]);
    drop(owner);
    assert_eq!(entries(&system), 1, "`loose` had become the owner's");
}

#[test]
fn a_scope_gives_the_thread_back_to_the_one_around_it() {
    let system = system();
    let outer = LayoutOwner::default();
    let inner = LayoutOwner::default();
    let _outer = outer.draw(&system);
    {
        let _inner = inner.draw(&system);
        assert_eq!(OWNER.get(), Some(inner.id));
    }
    assert_eq!(OWNER.get(), Some(outer.id));
}

#[test]
fn rows_scrolled_through_stay_under_a_bound() {
    const SHOWN: usize = 30;
    let system = system();
    let mut owner = LayoutOwner::default();
    let mut most = 0;
    for first in (0..100_000).step_by(SHOWN) {
        let scope = owner.walk(&system);
        for row in first..first + SHOWN {
            lay(&system, &format!("Item {row}"));
        }
        scope.finish();
        most = most.max(entries(&system));
    }
    assert_eq!(most, 3 * SHOWN);
}

#[test]
fn the_byte_limit_takes_the_least_recently_used() {
    let system = system();
    let text = |n: usize| format!("{n:08}").repeat(40);
    let kept = text(0);
    lay(&system, &kept);
    let one = system.layout_store().unwrap().size().1;
    assert!(one > 40 * 8 * size_of::<LayoutGlyph>(), "{one}");
    for n in 1..=2 * MAX_BYTES / one {
        lay(&system, &text(n));
        lay(&system, &kept);
        assert!(system.layout_store().unwrap().size().1 <= MAX_BYTES);
    }
    let before = layouts(&system);
    lay(&system, &kept);
    assert_eq!(layouts(&system), before, "used all along");
    lay(&system, &text(1));
    assert_eq!(layouts(&system), before + 1, "pushed out");
}

#[test]
fn a_very_large_result_is_not_kept() {
    let system = system();
    let long = "a".repeat(MAX_RESULT_BYTES / size_of::<LayoutGlyph>() + 1);
    lay(&system, &long);
    lay(&system, &long);
    assert_eq!(system.layout_store().unwrap().size(), (0, 0));
    assert_eq!(layouts(&system), 2);
}

#[test]
fn threads_that_lay_out_one_text_leave_one_result() {
    let system = system();
    let together = std::sync::Barrier::new(4);
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                together.wait();
                lay(&system, "shared");
            });
        }
    });
    assert_eq!(entries(&system), 1);
}

#[test]
fn switched_off_it_lays_out_each_time() {
    let system = system();
    system.layout_store().unwrap().set_enabled(false);
    let first = lay(&system, "a");
    assert_eq!(lay(&system, "a"), first);
    assert_eq!(layouts(&system), 2);
    assert_eq!(entries(&system), 0);
}
