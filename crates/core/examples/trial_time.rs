//! Time of one run, for the comparison trial. One case per process:
//! `trial_time <way A|B> <table T|M|S> <operation> <rows> [runs]`. Table S, with
//! row selection, is measured with way A only.
//!
//! Operations: `same` and `longer` change one cell to a text of the same length
//! or a longer one, `none` changes nothing, `sort` reverses the rows, `insert`
//! adds a row in the middle, `layout` times the layout after a change, `skip`
//! and `sleep` check the measurement itself, `equal` checks that both ways
//! mount the same tree and that their handlers of each kind do the same.
//!
//! Times are wall time. The standard library has no clock for one thread's CPU
//! time, and no dependency of this package offers one.

mod trial_common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::hint::black_box;
use std::rc::Rc;
use std::time::{Duration, Instant};

use mikui_core::components::trial::table::{DescribedTable, TableData};
use mikui_core::components::trial::{Compared, Trial, Update};
use mikui_core::components::{checkbox, Table};
use mikui_layout::{compute_layout, LeafMeasure, Measured, Size};
use mikui_runtime::reconcile::{reconcile, Ids};
use mikui_runtime::tree::Retired;
use mikui_runtime::{
    ActionId, AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TableSectionKind,
    TextVariant,
};

use trial_common::*;

const WARM_UP: usize = 20;

thread_local! {
    /// Data that way B's view hands over instead of making it, so that the
    /// view and the rest of its run can be timed apart.
    static PREPARED: RefCell<Option<TableData>> = const { RefCell::new(None) };
}

fn describe(input: &Input) -> TableData {
    PREPARED
        .with(|data| data.borrow_mut().take())
        .unwrap_or_else(|| view_b(input))
}

/// Text is 7 px a character on one 16 px line, wrapped at the given width. A
/// checkbox or another custom node is 16 px square.
struct FixedMeasure;

impl FixedMeasure {
    fn text(content: &str, max: Option<f32>) -> Measured {
        let width = 7.0 * content.len() as f32;
        match max {
            Some(max) if max > 0.0 && width > max => {
                Measured::new(max, 16.0 * (width / max).ceil())
            }
            _ => Measured::new(width, 16.0),
        }
    }
}

impl LeafMeasure for FixedMeasure {
    fn measure_text(
        &self,
        content: &str,
        _: TextVariant,
        _: &ResolvedStyle,
        max: Option<f32>,
    ) -> Measured {
        Self::text(content, max)
    }

    fn measure_button(
        &self,
        label: &str,
        _: ButtonVariant,
        _: &ResolvedStyle,
        max: Option<f32>,
    ) -> Measured {
        Self::text(label, max)
    }

    fn measure_text_field(
        &self,
        value: &str,
        _: &str,
        _: &ResolvedStyle,
        max: Option<f32>,
    ) -> Measured {
        Self::text(value, max)
    }

    fn measure_custom(
        &self,
        _: &str,
        _: &serde_json::Value,
        _: &ResolvedStyle,
        _: Option<f32>,
    ) -> Measured {
        Measured::new(16.0, 16.0)
    }
}

enum Way {
    A(Compared<Input, Table>),
    B(DescribedTable<Input>),
}

impl Way {
    fn new(name: &str) -> Self {
        match name {
            "A" => Self::A(Compared::new(view_a)),
            "B" => Self::B(DescribedTable::new(describe)),
            _ => panic!("the way is A or B"),
        }
    }

    fn update(&mut self, input: Input) {
        match self {
            Self::A(way) => way.update(input),
            Self::B(way) => way.update(input),
        }
        .expect("the run applies");
    }

    fn trial(&self) -> &Trial {
        match self {
            Self::A(way) => way.trial(),
            Self::B(way) => way.trial(),
        }
    }

    /// One run in parts: view and lowering, comparing with applying, drop.
    /// Way B's drop cannot be taken apart and is in the second part.
    fn parts(&mut self, input: &Input) -> (Duration, Duration, Option<Duration>) {
        match self {
            Self::A(way) => {
                let trial = way.trial();
                let root = trial.root();
                let start = Instant::now();
                let spare = trial.build(view_a(input));
                let built = Instant::now();
                let spare_root = spare.0.root();
                let mut retired = Retired::default();
                reconcile(
                    &mut trial.live.borrow_mut(),
                    root,
                    spare.0,
                    spare_root,
                    &mut retired,
                )
                .expect("the run applies");
                let applied = Instant::now();
                drop(retired);
                let dropped = Instant::now();
                (built - start, applied - built, Some(dropped - applied))
            }
            Self::B(way) => {
                let start = Instant::now();
                let data = view_b(input);
                let built = start.elapsed();
                PREPARED.with(|slot| *slot.borrow_mut() = Some(data));
                let input = input.clone();
                let start = Instant::now();
                way.update(input).expect("the run applies");
                (built, start.elapsed(), None)
            }
        }
    }
}

struct Before {
    nodes: Vec<(NodeId, Option<u64>)>,
    root: u64,
    epoch: u64,
    len: usize,
    actions: usize,
    rows: Vec<NodeId>,
}

fn children(tree: &AppTree, id: NodeId) -> &[NodeId] {
    &tree.get(id).expect("a live node").children
}

/// The column of a row's first text.
fn first_text_column(shape: Shape) -> usize {
    usize::from(shape.has_controls())
}

/// The table and the section of its body rows.
fn rows_of(tree: &AppTree) -> (NodeId, NodeId) {
    let table = children(tree, tree.root())[0];
    let body = children(tree, table).iter().copied().find(|&section| {
        matches!(
            &tree.get(section).expect("a section").kind,
            NodeKind::TableSection(section) if section.kind == TableSectionKind::Body
        )
    });
    (table, body.expect("a body"))
}

fn snapshot(trial: &Trial) -> Before {
    let tree = trial.live.borrow();
    Before {
        nodes: tree
            .nodes()
            .map(|node| (node.id, tree.subtree_revision(node.id)))
            .collect(),
        root: tree.subtree_revision(tree.root()).expect("a root"),
        epoch: tree.epoch(),
        len: tree.len(),
        actions: tree.actions().len(),
        rows: children(&tree, rows_of(&tree).1).to_vec(),
    }
}

/// The nodes of `before` whose subtree moved.
fn moved(tree: &AppTree, before: &Before) -> Vec<NodeId> {
    let changed = before
        .nodes
        .iter()
        .filter(|(id, revision)| tree.subtree_revision(*id) != *revision);
    changed.map(|&(id, _)| id).collect()
}

/// One node's own revision moved, once: `target` and its ancestors and
/// nothing else, by one step of the tree's counter.
fn assert_one(tree: &AppTree, before: &Before, target: NodeId) {
    let mut path = vec![target];
    while let Some(parent) = tree.get(*path.last().unwrap()).unwrap().parent {
        path.push(parent);
    }
    let changed = moved(tree, before);
    assert_eq!(changed.len(), path.len(), "more than one path moved");
    assert!(path.iter().all(|id| changed.contains(id)));
    assert_eq!(tree.subtree_revision(tree.root()), Some(before.root + 1));
    assert_eq!(tree.epoch(), before.epoch);
    assert_eq!(tree.len(), before.len);
    assert_eq!(tree.actions().len(), before.actions);
}

#[derive(Clone, Copy, PartialEq)]
enum Operation {
    Same,
    Longer,
    None,
    Sort,
    Insert,
    Skip,
    Sleep,
}

/// The input of run number `run`, and the changed cell as row and column.
fn next(current: &Input, operation: Operation, run: usize) -> (Input, Option<(usize, usize)>) {
    let mut raw = (**current).clone();
    let mut target = None;
    match operation {
        Operation::Same | Operation::Longer | Operation::Sleep | Operation::Skip => {
            let columns = raw.rows[0].texts.len();
            // A prime step visits every cell before it repeats one.
            let at = run * 7919 % (raw.rows.len() * columns);
            let (row, column) = (at / columns, at % columns);
            let text = &mut raw.rows[row].texts[column];
            if operation == Operation::Longer {
                text.push_str(" and longer");
            } else {
                let last = text.pop().expect("a text");
                text.push(if last == 'a' { 'b' } else { 'a' });
            }
            target = Some((row, column + first_text_column(raw.shape)));
        }
        Operation::Sort => raw.rows.reverse(),
        Operation::Insert => {
            let key = 1_000_000 + run as u64;
            raw.rows.insert(raw.rows.len() / 2, raw_row(raw.shape, key));
        }
        Operation::None => {}
    }
    (Rc::new(raw), target)
}

fn check(
    trial: &Trial,
    before: &Before,
    operation: Operation,
    input: &Input,
    target: Option<(usize, usize)>,
) {
    let tree = trial.live.borrow();
    let (table, section) = rows_of(&tree);
    match operation {
        Operation::Same | Operation::Longer | Operation::Sleep => {
            let (row, column) = target.expect("a changed cell");
            let cell = children(&tree, children(&tree, section)[row])[column];
            let text = children(&tree, cell)[0];
            let NodeKind::Text(shown) = &tree.get(text).unwrap().kind else {
                panic!("not a text")
            };
            let wanted = &input.rows[row].texts[column - first_text_column(input.shape)];
            assert_eq!(&shown.content, wanted, "the change did not arrive");
            assert_one(&tree, before, text);
        }
        Operation::None | Operation::Skip => {
            assert!(moved(&tree, before).is_empty(), "something moved");
            assert_eq!(tree.epoch(), before.epoch);
            assert_eq!(tree.len(), before.len);
        }
        Operation::Sort => {
            let mut wanted = before.rows.clone();
            wanted.reverse();
            assert_eq!(children(&tree, section), wanted, "the rows did not move");
            assert_eq!(moved(&tree, before).len(), 3, "more than the order moved");
            assert!(moved(&tree, before).contains(&table));
            assert_one(&tree, before, section);
        }
        Operation::Insert => {
            let rows = children(&tree, section);
            let middle = before.rows.len() / 2;
            assert_eq!(rows.len(), before.rows.len() + 1);
            assert_eq!(rows[..middle], before.rows[..middle]);
            assert_eq!(rows[middle + 1..], before.rows[middle..]);
            // Only the section, the table and the root are above a change.
            let changed = moved(&tree, before);
            assert_eq!(changed.len(), 3, "an old row moved");
        }
    }
}

/// Median, 95th percentile and worst, in microseconds.
fn report(case: &str, part: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    let us = |at: usize| samples[at].as_secs_f64() * 1e6;
    let count = samples.len();
    println!(
        "{case} {part} {:.1} {:.1} {:.1}",
        us(count / 2),
        us((count * 95).div_ceil(100) - 1),
        us(count - 1),
    );
}

fn runs_of(way: &str, shape: Shape, operation: Operation, rows: usize, runs: usize, case: &str) {
    let mut current = raw(shape, rows);
    let mut way = Way::new(way);
    way.update(current.clone());
    let mut sums = Vec::new();
    let (mut builds, mut applies, mut drops) = (Vec::new(), Vec::new(), Vec::new());
    // Sum runs and part runs take turns, so that both see the same machine.
    for run in 0..2 * (WARM_UP + runs) {
        // A sum run and the part run after it change the same cell.
        let (input, target) = next(&current, operation, run / 2);
        let before = snapshot(way.trial());
        let measured = run >= 2 * WARM_UP;
        let in_parts = run % 2 == 1;
        if operation == Operation::Skip {
            // Build and drop, without the comparison.
            let start = Instant::now();
            match &way {
                Way::A(way) => drop(black_box(way.trial().build(view_a(&input)))),
                Way::B(_) => drop(black_box(view_b(&input))),
            }
            if measured && !in_parts {
                sums.push(start.elapsed());
            }
        } else if in_parts && operation != Operation::Sleep {
            let (build, apply, dropped) = way.parts(&input);
            if measured {
                builds.push(build);
                applies.push(apply);
                drops.extend(dropped);
            }
        } else {
            let given = input.clone();
            let start = Instant::now();
            way.update(given);
            if operation == Operation::Sleep {
                std::thread::sleep(Duration::from_millis(1));
            }
            if measured && !in_parts {
                sums.push(start.elapsed());
            }
        }
        check(way.trial(), &before, operation, &input, target);
        match operation {
            // Take the row out again, so that the size stays.
            Operation::Insert => way.update(current.clone()),
            // Nothing was applied.
            Operation::Skip => {}
            _ => current = input,
        }
    }
    assert_eq!(sums.len(), runs);
    report(case, "sum", sums);
    // Way B's drop cannot be taken apart from its second part.
    let second = if drops.is_empty() {
        "compare+apply+drop"
    } else {
        "compare+apply"
    };
    for (part, samples) in [("build", builds), (second, applies), ("drop", drops)] {
        if !samples.is_empty() {
            report(case, part, samples);
        }
    }
}

/// Layout of the table after a change of one cell. The change is not timed.
fn layout(way: &str, shape: Shape, rows: usize, runs: usize, case: &str) {
    let mut current = raw(shape, rows);
    let mut way = Way::new(way);
    way.update(current.clone());
    let mut samples = Vec::new();
    for run in 0..WARM_UP + runs {
        let (input, _) = next(&current, Operation::Same, run);
        way.update(input.clone());
        current = input;
        let tree = way.trial().live.borrow();
        let start = Instant::now();
        let result = compute_layout(&tree, Size::new(1200.0, 800.0), &FixedMeasure);
        let elapsed = start.elapsed();
        assert!(result.len() >= rows * 6, "the table was not laid out");
        drop(result);
        if run >= WARM_UP {
            samples.push(elapsed);
        }
    }
    report(case, "layout", samples);
}

/// Every property of every node, parents first, with ids written alike.
fn properties(tree: &AppTree) -> Vec<(NodeId, String)> {
    fn without_ids(value: &mut serde_json::Value) {
        use serde_json::Value;
        match value {
            Value::Object(map) if map.len() == 2 && map.contains_key("generation") => {
                *value = Value::from("id");
            }
            Value::Object(map) => map.values_mut().for_each(without_ids),
            Value::Array(items) => items.iter_mut().for_each(without_ids),
            _ => {}
        }
    }
    let mut found = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let node = tree.get(id).expect("a live node");
        pending.extend(node.children.iter().rev());
        let mut kind = node.kind.clone();
        match &mut kind {
            NodeKind::Button(button) => {
                if let Some(action) = &mut button.on_press {
                    *action = ActionId::from_raw(0, 0);
                }
            }
            NodeKind::Custom { props, .. } => without_ids(props),
            _ => {}
        }
        let described = format!(
            "{kind:?} class={:?} resolved={:?} direction={:?} field={:?} decided={} children={}",
            node.class.raw(),
            node.resolved,
            tree.local_direction(id),
            tree.field_slot(id),
            tree.is_decided(id),
            node.children.len(),
        );
        found.push((id, described));
    }
    found
}

/// Press the checkbox of the second row, whose key is 1, twice, to check and
/// uncheck it, and its button once. Return what each handler added.
fn press_each_kind(trial: &Trial, input: &Input) -> Vec<u64> {
    let cells: Vec<NodeId> = {
        let tree = trial.live.borrow();
        let row = children(&tree, rows_of(&tree).1)[1];
        let cells = children(&tree, row).iter();
        cells.map(|&cell| children(&tree, cell)[0]).collect()
    };
    let mut added = Vec::new();
    for node in cells {
        let is_checkbox = matches!(
            &trial.live.borrow().get(node).expect("a node").kind,
            NodeKind::Custom { type_name, .. } if type_name == "checkbox"
        );
        for _ in 0..if is_checkbox { 2 } else { 1 } {
            let action = if is_checkbox {
                checkbox::activate(&mut trial.live.borrow_mut(), node)
            } else {
                match &trial.live.borrow().get(node).expect("a node").kind {
                    NodeKind::Button(button) => button.on_press,
                    _ => None,
                }
            };
            if let Some(action) = action {
                input.presses.set(0);
                trial.live.borrow_mut().fire_action(action);
                added.push(input.presses.get());
            }
        }
    }
    added
}

/// Both ways mount the same nodes with the same handlers, so their times are of
/// the same table.
fn equal(shape: Shape, rows: usize) {
    let mount = |name: &str| {
        let input = raw(shape, rows);
        let mut way = Way::new(name);
        way.update(input.clone());
        (way, input)
    };
    let ((a, input_a), (b, input_b)) = (mount("A"), mount("B"));
    let (nodes, actions) = {
        let (left, right) = (a.trial().live.borrow(), b.trial().live.borrow());
        let (ours, theirs) = (properties(&left), properties(&right));
        assert_eq!(ours.len(), theirs.len(), "node counts");
        let map = theirs.iter().zip(&ours).map(|(from, to)| (from.0, to.0));
        let ids = Ids::new(map.collect::<HashMap<_, _>>(), HashMap::new());
        for ((id, mine), (other, its)) in ours.iter().zip(&theirs) {
            assert_eq!(mine, its, "the ways mount different nodes");
            assert!(left.attachments_match(*id, &right, *other, &ids));
        }
        assert_eq!(left.actions().len(), right.actions().len());
        (ours.len(), left.actions().len())
    };
    let pressed = press_each_kind(a.trial(), &input_a);
    assert_eq!(pressed, press_each_kind(b.trial(), &input_b));
    let expected: &[u64] = if shape.has_controls() {
        &[1, 1001, 1]
    } else {
        &[]
    };
    assert_eq!(pressed, expected, "check, uncheck, press");
    println!(
        "equal: {rows} rows, {nodes} nodes, {actions} actions, {} handlers fired, both ways",
        pressed.len()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [way, table, operation, rows, rest @ ..] = &args[..] else {
        panic!("usage: trial_time <A|B> <T|M> <operation> <rows> [runs]");
    };
    let shape = Shape::named(table);
    let rows: usize = rows.parse().expect("a number of rows");
    let runs = rest.first().map_or(200, |n| n.parse().expect("runs"));
    let case = format!("{way}-{table}-{operation}-{rows}");
    let operation = match operation.as_str() {
        "same" => Operation::Same,
        "longer" => Operation::Longer,
        "none" => Operation::None,
        "sort" => Operation::Sort,
        "insert" => Operation::Insert,
        "skip" => Operation::Skip,
        "sleep" => Operation::Sleep,
        "layout" => return layout(way, shape, rows, runs, &case),
        "equal" => return equal(shape, rows),
        _ => panic!("an unknown operation"),
    };
    runs_of(way, shape, operation, rows, runs, &case);
}
