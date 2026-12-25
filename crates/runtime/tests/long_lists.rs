//! Reversing or removing a long list costs in proportion to its length.

use std::time::{Duration, Instant};

use mikui_runtime::reconcile::reconcile;
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId};

/// `time` of `large` items over `time` of `small`, from the best of up to three
/// runs of each, the sizes taking turns. In proportion is `large / small`
/// times, the square is that squared.
fn assert_in_proportion(small: u32, large: u32, limit: f64, time: impl Fn(u32) -> Duration) {
    let mut best = [Duration::MAX; 2];
    let mut ratio = f64::MAX;
    for _ in 0..3 {
        for (best, items) in best.iter_mut().zip([small, large]) {
            *best = (*best).min(time(items));
        }
        ratio = best[1].as_secs_f64() / best[0].as_secs_f64();
        if ratio < limit {
            return;
        }
    }
    panic!("{best:?} for {small} and {large} items: {ratio:.1} times");
}

fn list(count: u32) -> (AppTree, Vec<NodeId>) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let items = (0..count)
        .map(|_| tree.push_view(root, "").expect("a view"))
        .collect();
    (tree, items)
}

#[test]
fn reversing_a_long_list_is_in_proportion() {
    assert_in_proportion(5_000, 40_000, 24.0, |count| {
        let (mut tree, mut items) = list(count);
        items.reverse();
        let root = tree.root();
        let start = Instant::now();
        assert!(tree.reorder_children(root, &items));
        start.elapsed()
    });
}

#[test]
fn a_comparison_removes_a_long_list_in_proportion() {
    assert_in_proportion(5_000, 40_000, 24.0, |count| {
        let (mut live, _) = list(count);
        let spare = AppTree::new();
        let (root, from) = (live.root(), spare.root());
        let mut retired = Retired::default();
        let start = Instant::now();
        reconcile(&mut live, root, spare, from, &mut retired).expect("applies");
        let took = start.elapsed();
        assert!(live.get(root).expect("the root").children.is_empty());
        took
    });
}
