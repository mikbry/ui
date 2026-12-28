//! How long one redraw of `live_table`'s view keeps the interface thread busy,
//! without a window. On macOS:
//!
//! `cargo run --release -p mikui --example table_redraw
//! --no-default-features --features wgpu,macos-winit,slug`
//!
//! It runs the view through the application's loop on a test platform, then
//! walks and draws the window as a redraw does, with the default faces and the
//! system's fonts. Each round changes either every row, as `live_table` does,
//! or 10 cells: the price of the first 10 rows.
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
//! Left out: the event loop of the system and what the shell does around a
//! redraw, waiting for a drawable, presenting and the GPU's own work.
//!
//! `SCALE` is the window's scale factor (2), `ROUNDS` the rounds kept after 30
//! to warm up (300), and `PACE_MS` a sleep before each change (0), for a
//! thread that is idle between redraws as under `live_table`'s feed.

use std::cell::RefCell;
use std::rc::Rc;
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
    let [draw, submit, free] = frame.draw(app.scene(), app.text_system().as_ref());
    swap(app, context);
    [millis(walk), millis(draw), millis(submit), millis(free)]
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn measure(edit: fn(&mut Vec<Record>), rounds: usize, scale: f32) -> Vec<[f64; 5]> {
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

    let pace = Duration::from_millis(setting("PACE_MS", 0));
    let times = Rc::new(RefCell::new(Vec::with_capacity(rounds)));
    let kept = Rc::clone(&times);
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
                    let [walk, draw, submit, free] = redraw(&mut app, &mut frame, &mut context);
                    if done >= WARM_UP {
                        kept.borrow_mut().push([view, walk, draw, submit, free]);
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
    times.take()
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
    ] {
        let times = measure(edit, rounds, scale);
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
    }
}
