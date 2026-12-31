//! How long one redraw of `live_table`'s view keeps the interface thread busy,
//! without a window. On macOS:
//!
//! `cargo run --release -p mikui --example table_redraw
//! --no-default-features --features wgpu,macos-winit,slug`
//!
//! It runs the view through the application's loop on a test platform, then
//! walks and draws the window as a redraw does, with the default faces and the
//! system's fonts. Each round changes one of:
//!
//! - every row, as `live_table` does;
//! - 10 cells: the price of the first 10 rows;
//! - 10 cells to values never seen before, which do not widen their column;
//! - one price that changes the width of its column.
//!
//! - `view`: apply the change, run the view, compare and rebuild the tree.
//! - `walk`: styles, measure, place and list what to paint.
//! - `draw`: glyphs, triangles and GPU buffers, over a texture.
//! - `submit`: handing the commands to the GPU.
//! - `free`: releasing the frame's buffers once the GPU is done, which a
//!   window pays in a later frame.
//!
//! `whole` is `view`, `walk` and `draw`: what runs before the GPU call.
//!
//! Then the text layouts really done in each redraw, the different texts among
//! them, and what the text system keeps after the last one.
//!
//! Left out: the event loop of the system and what the shell does around a
//! redraw, waiting for a drawable, presenting and the GPU's own work.
//!
//! `SCALE` is the window's scale factor (2), `ROUNDS` the rounds kept after 30
//! to warm up (300), and `PACE_MS` a sleep before each change (0), for a
//! thread that is idle between redraws as under `live_table`'s feed.

// wasm32 has no Graphics renderer.
#![cfg_attr(target_arch = "wasm32", no_main)]
#![cfg(not(target_arch = "wasm32"))]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mikui_core::application::{Application, EventContext, Window};
use mikui_core::platform::{PlatformEvent, TestPlatform};
use mikui_graphics::{DebugFrame, WgpuApp};

#[allow(dead_code)]
#[path = "live_table.rs"]
mod live_table;

use live_table::{change, records, table_view, Record};

const WARM_UP: usize = 30;

// A state of a `Vec` is updated through `&mut Vec`.
#[allow(clippy::ptr_arg)]
fn change_ten(records: &mut Vec<Record>) {
    for record in records.iter_mut().take(10) {
        record.price += 1;
    }
}

/// Prices of four digits, each used once. A row further down keeps a longer
/// price, so the column is as wide as before.
#[allow(clippy::ptr_arg)]
fn change_to_new(records: &mut Vec<Record>) {
    static NEXT: AtomicU64 = AtomicU64::new(1000);
    records[20].price = 10_000_000;
    for record in records.iter_mut().take(10) {
        record.price = NEXT.fetch_add(1, Ordering::Relaxed);
    }
}

/// One price of 5 to 18 digits, the widest of its column. A width comes back
/// only 14 rounds later.
#[allow(clippy::ptr_arg)]
fn widen_column(records: &mut Vec<Record>) {
    static ROUND: AtomicU64 = AtomicU64::new(0);
    let digits = 5 + ROUND.fetch_add(1, Ordering::Relaxed) % 14;
    records[0].price = 10u64.pow(digits as u32 - 1);
}

fn setting<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

/// Swap the window's tree with the host's, as the winit shell does for an event.
fn swap(app: &WgpuApp, context: &mut EventContext<'_>) {
    let id = context.shared.window_ids()[0];
    let window = context.windows.get_mut(id).expect("the window");
    let core = app.core().expect("a core");
    std::mem::swap(&mut window.tree, core.borrow_mut().tree_mut());
}

fn redraw(app: &mut WgpuApp, frame: &mut DebugFrame, context: &mut EventContext<'_>) -> [f64; 4] {
    swap(app, context);
    let start = Instant::now();
    app.rebuild_scene_from_tree();
    let walk = start.elapsed();
    let text = app.text_draw_scope();
    let [draw, submit, free] = frame.draw(app.scene(), app.text_system().as_ref());
    drop(text);
    swap(app, context);
    [millis(walk), millis(draw), millis(submit), millis(free)]
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// The times of each round, its layouts and different texts, and the entries
/// and bytes kept after the last.
struct Measured {
    times: Vec<[f64; 5]>,
    layouts: Vec<[f64; 2]>,
    kept: (usize, usize),
}

fn measure(edit: fn(&mut Vec<Record>), rounds: usize, scale: f32) -> Measured {
    let application = Application::new();
    let state = application.state(records());
    let remote = state.remote();
    let application = application.window(Window::new().view(move |cx| table_view(cx, state)));

    let host = mikui_graphics::Mikui::from_core(mikui_core::components::Mikui::new());
    let mut app = host.expect("a host").into_app();
    let size = app.scene().viewport;
    let [width, height] = [size.width, size.height].map(|side| (side * scale) as u32);
    app.set_surface_size(width, height, scale);
    let mut frame = DebugFrame::new(width, height).expect("a GPU");
    let system = app.text_system().clone();
    let store = Arc::clone(system.layout_store().expect("a store"));

    let pace = Duration::from_millis(setting("PACE_MS", 0));
    let times = Rc::new(RefCell::new(Vec::with_capacity(rounds)));
    let kept = Rc::clone(&times);
    let counts = Rc::new(RefCell::new(Vec::with_capacity(rounds)));
    let counted = Rc::clone(&counts);
    let size_after = Rc::new(Cell::new((0, 0)));
    let last_size = Rc::clone(&size_after);
    let mut posted = Instant::now();
    let mut done = 0;
    application
        .run_on(&mut TestPlatform::new(), move |mut context| {
            match context.event {
                PlatformEvent::Started => {
                    redraw(&mut app, &mut frame, &mut context);
                }
                PlatformEvent::Wake => {
                    let view = millis(posted.elapsed());
                    // The loop also wakes for nothing: count the runs only.
                    let id = context.shared.window_ids()[0];
                    let window = context.windows.get_mut(id).expect("the window");
                    if !window.take_views_ran() {
                        return;
                    }
                    store.count_layouts();
                    let [walk, draw, submit, free] = redraw(&mut app, &mut frame, &mut context);
                    if done >= WARM_UP {
                        kept.borrow_mut().push([view, walk, draw, submit, free]);
                        let (layouts, texts) = store.counted();
                        counted.borrow_mut().push([layouts as f64, texts as f64]);
                        last_size.set(store.size());
                    }
                    done += 1;
                }
                _ => return,
            }
            if done < WARM_UP + rounds {
                std::thread::sleep(pace);
                posted = Instant::now();
                remote.update(edit).expect("the loop takes the change");
            }
        })
        .expect("the loop runs");
    Measured {
        times: times.take(),
        layouts: counts.take(),
        kept: size_after.get(),
    }
}

/// Median, 95th and 99th percentile.
fn spread(mut values: Vec<f64>) -> String {
    values.sort_by(f64::total_cmp);
    let at = |percent: usize| values[(values.len() * percent).div_ceil(100) - 1];
    format!("{:8.2} {:8.2} {:8.2}", at(50), at(95), at(99))
}

fn main() {
    let rounds = setting("ROUNDS", 300).max(1);
    let scale = setting("SCALE", 2.0);
    for (name, edit) in [
        ("all rows", change as fn(&mut Vec<Record>)),
        ("10 cells", change_ten),
        ("10 cells, values never seen", change_to_new),
        ("one column widens", widen_column),
    ] {
        let Measured {
            times,
            layouts,
            kept,
        } = measure(edit, rounds, scale);
        assert_eq!(times.len(), rounds, "every change ran the view once");
        println!("{name}, scale {scale}, {rounds} rounds (ms: median p95 p99)");
        for (phase, column) in [
            ("view", 0),
            ("walk", 1),
            ("draw", 2),
            ("submit", 3),
            ("free", 4),
        ] {
            let values = times.iter().map(|time| time[column]).collect();
            println!("  {phase:6} {}", spread(values));
        }
        let whole = times.iter().map(|time| time[..3].iter().sum()).collect();
        println!("  {:6} {}", "whole", spread(whole));
        for (what, column) in [("layouts", 0), ("texts", 1)] {
            let values = layouts.iter().map(|round| round[column]).collect();
            println!("  {what:7}{}", spread(values));
        }
        println!("  kept   {} entries, {} bytes", kept.0, kept.1);
    }
}
