//! Memory of the comparison trial, counted in the bytes asked of the
//! allocator. `trial_memory <T|M> <A|B>` measures the 300 row table,
//! `trial_memory seven` runs a small view of all seven components. It fails
//! when a run leaves memory behind that it should not.
//!
//! Both ways are counted above one baseline: the bare table that way A lowers
//! from the raw input. A peak is the largest count above it, so it includes
//! what a way keeps between runs.

mod trial_common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed};

use mikui_core::components::trial::table::DescribedTable;
use mikui_core::components::trial::{Compared, Trial, Update};
use mikui_core::components::{
    Accordion, AccordionItem, Button, Checkbox, Collapsible, DropdownMenu, MenuEntry, Table,
    TableCell, TableRow, Text, TextField, View,
};

use trial_common::*;

static LIVE: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);

struct Counting;

fn count(bytes: isize) {
    let live = LIVE.fetch_add(bytes, Relaxed) + bytes;
    PEAK.fetch_max(live, Relaxed);
}

// SAFETY: every call goes to the system allocator unchanged; only sizes are
// counted beside it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let at = System.alloc(layout);
        if !at.is_null() {
            count(layout.size() as isize);
        }
        at
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        System.dealloc(at, layout);
        count(-(layout.size() as isize));
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = System.realloc(at, layout, size);
        if !new.is_null() {
            count(size as isize - layout.size() as isize);
        }
        new
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live() -> isize {
    LIVE.load(Relaxed)
}

/// The largest count above `floor` while `run` ran.
fn peak_above(floor: isize, run: impl FnOnce()) -> isize {
    PEAK.store(live(), Relaxed);
    run();
    PEAK.load(Relaxed) - floor
}

trait Way: Sized {
    fn new() -> Self;
    fn run(&mut self, input: &Input);
    /// A run that is built and not applied.
    fn throw_away(&self, input: &Input);
}

impl Way for Compared<Input, Table> {
    fn new() -> Self {
        Compared::new(view_a)
    }

    fn run(&mut self, input: &Input) {
        self.update(input.clone()).expect("the run applies");
    }

    fn throw_away(&self, input: &Input) {
        drop(self.trial().build(view_a(input)));
    }
}

impl Way for DescribedTable<Input> {
    fn new() -> Self {
        DescribedTable::new(view_b)
    }

    fn run(&mut self, input: &Input) {
        self.update(input.clone()).expect("the run applies");
    }

    fn throw_away(&self, input: &Input) {
        drop(view_b(input));
    }
}

/// The input, and the same input with one cell's text changed to another of
/// the same length.
fn inputs(shape: Shape) -> (Input, Input) {
    let a = raw(shape, 300);
    let mut b = (*a).clone();
    let text = &mut b.rows[150].texts[1];
    text.pop();
    text.push('b');
    (a, std::rc::Rc::new(b))
}

fn table<W: Way>(name: &str, shape: Shape) {
    let (a, b) = inputs(shape);
    // Once through everything, so that what is set up once is not counted.
    {
        let mut way = W::new();
        way.run(&a);
        way.run(&b);
        way.throw_away(&b);
        drop(Trial::new(view_a(&a)));
    }
    println!("case {name}: 300 rows, bytes");
    let start = live();

    let bare = Trial::new(view_a(&a));
    let alone = live() - start;
    drop(bare);
    assert_eq!(live(), start, "the bare table left memory behind");
    let floor = start + alone;

    let mut way = None;
    let mounting = peak_above(floor, || {
        let mounted = way.insert(W::new());
        mounted.run(&a);
    });
    let mut way = way.expect("mounted");
    let level = live();
    let mut retained = [0; 3];
    let mut peaks = [0; 2];
    for run in 1..=1000 {
        let input = if run % 2 == 1 { &b } else { &a };
        let peak = peak_above(floor, || way.run(input));
        match run {
            1 => (retained[0], peaks[0]) = (live() - level, peak),
            100 => retained[1] = live() - level,
            1000 => retained[2] = live() - level,
            _ => {}
        }
        peaks[1] = peaks[1].max(peak);
    }

    let before = live();
    let thrown = peak_above(floor, || way.throw_away(&b));
    let after = live();
    assert_eq!(after, before, "a thrown away run left memory behind");
    drop(way);
    let end = live();

    println!("{name} table-alone {alone}");
    println!("{name} kept-between-runs-above-table {}", level - floor);
    println!("{name} peak-above-table-at-mount {mounting}");
    println!("{name} peak-above-table-first-run {}", peaks[0]);
    println!("{name} peak-above-table-any-run {}", peaks[1]);
    println!("{name} peak-above-table-thrown-away-run {thrown}");
    let largest = mounting.max(peaks[1]).max(thrown);
    println!("{name} peak-above-table-largest {largest}");
    println!("{name} retained-after-1-run {}", retained[0]);
    println!("{name} retained-after-100-runs {}", retained[1]);
    println!("{name} retained-after-1000-runs {}", retained[2]);
    println!("{name} thrown-away-run-left {}", after - before);
    println!("{name} left-after-drop-of-everything {}", end - start);
    assert_eq!(end, start, "memory was left behind");
}

static MADE: AtomicUsize = AtomicUsize::new(0);
static DROPPED: AtomicUsize = AtomicUsize::new(0);

/// Held by one handler, to count when it is dropped.
struct Held;

impl Held {
    fn new() -> Self {
        MADE.fetch_add(1, Relaxed);
        Self
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        DROPPED.fetch_add(1, Relaxed);
    }
}

fn handler<T>() -> impl Fn(T) {
    let held = Held::new();
    move |_| {
        let _keep = &held;
    }
}

fn press() -> impl Fn() {
    let call = handler::<()>();
    move || call(())
}

/// All seven components. `odd` changes one text in each of them.
fn seven(odd: bool) -> View {
    let text = if odd { "one" } else { "two" };
    let row = |key: u64| {
        TableRow::new()
            .key(key)
            .cell(TableCell::new().child(Checkbox::new().on_change(handler())))
            .cell(TableCell::text(format!("{text} {key}")))
            .cell(TableCell::new().child(Button::new("Edit").on_press(press())))
    };
    View::new()
        .child(Button::new(text).on_press(press()))
        .child(
            TextField::new("Ada")
                .placeholder(text)
                .accessible_name("Name")
                .on_change(handler()),
        )
        .child(Checkbox::new().on_change(handler()))
        .child(
            Collapsible::new("More")
                .child(Text::new(text))
                .on_toggle(press()),
        )
        .child(
            Accordion::new()
                .item(
                    AccordionItem::new("First")
                        .trial_key("first")
                        .child(Text::new(text)),
                )
                .on_toggle(handler()),
        )
        .child(
            DropdownMenu::new(Button::new("Open")).entries([
                MenuEntry::new(text).trial_key("action").on_select(press()),
                MenuEntry::new("Grid")
                    .trial_key("check")
                    .checkbox(false)
                    .on_checked_change(handler()),
            ]),
        )
        .child(Table::new().row(row(1)).row(row(2)))
}

fn seven_components() {
    drop(Trial::new(seven(false)));
    println!("case seven: a small view of all seven components");
    // Made before the start is taken, so that it is not counted.
    let mut marks = Vec::with_capacity(2);
    let start = live();
    let made_before = MADE.load(Relaxed);
    let dropped_before = DROPPED.load(Relaxed);
    let trial = Trial::new(seven(false));
    for run in 1..=10_000 {
        trial.run(seven(run % 2 == 1)).expect("the run applies");
        if run == 100 || run == 10_000 {
            let bytes = live() - start;
            let tree = trial.live.borrow();
            marks.push((
                run,
                tree.actions().len(),
                tree.len(),
                tree.node_slots(),
                bytes,
                MADE.load(Relaxed) - made_before,
                DROPPED.load(Relaxed) - dropped_before,
            ));
        }
    }
    drop(trial);
    let end = live();
    for &(run, actions, nodes, slots, bytes, made, dropped) in &marks {
        println!(
            "seven run {run}: action-slots {actions} nodes {nodes} node-slots {slots} \
             bytes {bytes} handlers-made {made} dropped {dropped} held {}",
            made - dropped
        );
    }
    println!(
        "seven after drop: handlers-made {} dropped {} bytes-left {}",
        MADE.load(Relaxed) - made_before,
        DROPPED.load(Relaxed) - dropped_before,
        end - start,
    );
    let grown = |mark: &(i32, usize, usize, usize, isize, usize, usize)| {
        let &(_, actions, nodes, slots, bytes, made, dropped) = mark;
        (actions, nodes, slots, bytes, made - dropped)
    };
    assert_eq!(
        grown(&marks[0]),
        grown(&marks[1]),
        "the tree, its memory or its handlers grew between run 100 and run 10000"
    );
    assert_eq!(
        MADE.load(Relaxed) - made_before,
        DROPPED.load(Relaxed) - dropped_before,
        "a handler was not dropped"
    );
    assert_eq!(end, start, "memory was left behind");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["seven"] => seven_components(),
        [table_name @ ("T" | "M"), way @ ("A" | "B")] => {
            let name = format!("{way}-{table_name}");
            let shape = Shape::named(table_name);
            if way == "A" {
                table::<Compared<Input, Table>>(&name, shape);
            } else {
                table::<DescribedTable<Input>>(&name, shape);
            }
        }
        _ => panic!("usage: trial_memory <T|M> <A|B>, or trial_memory seven"),
    }
}
