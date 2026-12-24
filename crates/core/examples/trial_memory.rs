//! Memory of the comparison trial, counted in the bytes asked of the
//! allocator. `trial_memory <T|M> <A|B>` measures the 300 row table,
//! `trial_memory seven` runs a small view of all seven components.

mod trial_common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed};

use mikui_core::components::trial::table::{DescribedTable, TableData};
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

/// What `run` needed at most above what was live before it.
fn peak_of(run: impl FnOnce()) -> isize {
    let before = live();
    PEAK.store(before, Relaxed);
    run();
    PEAK.load(Relaxed) - before
}

trait Way: Sized {
    fn mount(input: &Input) -> Self;
    fn run(&mut self, input: &Input);
    /// A tree with nothing but what the way's first run lowers.
    fn bare(input: &Input) -> Trial;
    /// A run that is built and not applied.
    fn throw_away(&self, input: &Input);
}

impl Way for Compared<Input, Table> {
    fn mount(input: &Input) -> Self {
        let mut way = Compared::new(view_a);
        way.run(input);
        way
    }

    fn run(&mut self, input: &Input) {
        self.update(input.clone()).expect("the run applies");
    }

    fn bare(input: &Input) -> Trial {
        Trial::new(view_a(input))
    }

    fn throw_away(&self, input: &Input) {
        drop(self.trial().build(view_a(input)));
    }
}

impl Way for DescribedTable<Input> {
    fn mount(input: &Input) -> Self {
        let mut way = DescribedTable::new(view_b);
        way.run(input);
        way
    }

    fn run(&mut self, input: &Input) {
        self.update(input.clone()).expect("the run applies");
    }

    fn bare(input: &Input) -> Trial {
        let data: TableData = view_b(input);
        Trial::new(data.component())
    }

    fn throw_away(&self, input: &Input) {
        drop(view_b(input));
    }
}

/// The input, and the same input with one cell's text changed to another of
/// the same length.
fn inputs(mixed: bool) -> (Input, Input) {
    let a = raw(mixed, 300);
    let mut b = (*a).clone();
    let text = &mut b.rows[150].texts[1];
    text.pop();
    text.push('b');
    (a, std::rc::Rc::new(b))
}

fn table<W: Way>(name: &str, mixed: bool) {
    let (a, b) = inputs(mixed);
    // Once through everything, so that what is set up once is not counted.
    {
        let mut way = W::mount(&a);
        way.run(&b);
        way.throw_away(&b);
        drop(W::bare(&a));
    }
    println!("case {name}: 300 rows, bytes");
    let start = live();

    let bare = W::bare(&a);
    let alone = live() - start;
    drop(bare);
    assert_eq!(live(), start, "the bare table left memory behind");

    let mut way = W::mount(&a);
    let mounted = live() - start;
    let level = live();
    let mut retained = [0; 3];
    let mut peaks = [0; 2];
    for run in 1..=1000 {
        let input = if run % 2 == 1 { &b } else { &a };
        let peak = peak_of(|| way.run(input));
        match run {
            1 => (retained[0], peaks[0]) = (live() - level, peak),
            100 => retained[1] = live() - level,
            1000 => retained[2] = live() - level,
            _ => {}
        }
        peaks[1] = peaks[1].max(peak);
    }

    let before = live();
    let peak = peak_of(|| way.throw_away(&b));
    let after = live();
    drop(way);
    let end = live();

    println!("{name} table-alone {alone}");
    println!("{name} mounted-with-way {mounted}");
    println!("{name} kept-between-runs-above-table {}", mounted - alone);
    println!("{name} peak-above-during-first-run {}", peaks[0]);
    println!("{name} peak-above-during-any-run {}", peaks[1]);
    println!("{name} retained-after-1-run {}", retained[0]);
    println!("{name} retained-after-100-runs {}", retained[1]);
    println!("{name} retained-after-1000-runs {}", retained[2]);
    println!("{name} thrown-away-run-before {}", before - start);
    println!("{name} thrown-away-run-after {}", after - start);
    println!("{name} thrown-away-run-peak-above {peak}");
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
    assert_eq!(end, start, "memory was left behind");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["seven"] => seven_components(),
        [table_name @ ("T" | "M"), way @ ("A" | "B")] => {
            let name = format!("{way}-{table_name}");
            let mixed = table_name == "M";
            if way == "A" {
                table::<Compared<Input, Table>>(&name, mixed);
            } else {
                table::<DescribedTable<Input>>(&name, mixed);
            }
        }
        _ => panic!("usage: trial_memory <T|M> <A|B>, or trial_memory seven"),
    }
}
