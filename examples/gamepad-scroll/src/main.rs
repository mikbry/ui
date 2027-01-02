//! Gamepad-driven `ScrollArea` (#347) — built on `mikui-graphics`'s public API
//! only.
//!
//! Gamepad input is deliberately **not** part of mikui: no `mikui-*`
//! library crate reads a controller or depends on `gilrs`. This example
//! shows the host-side recipe instead:
//!
//! 1. Build the declarative app as usual (`mikui_graphics::Mikui`), then take
//!    the configured [`WgpuApp`] with [`Mikui::into_app`] instead of
//!    calling `.run()`.
//! 2. Own the winit event loop with a thin [`ApplicationHandler`] that
//!    forwards every callback to the `WgpuApp`, and in `about_to_wait`
//!    polls `gilrs`.
//! 3. Turn the controller state into scroll distance and apply it with
//!    [`WgpuApp::scroll_area_ids`] + [`WgpuApp::scroll_area_by`] — the
//!    generic, device-agnostic scroll seam (no cursor needed).
//!
//! Controls: left or right stick (vertical) scrolls continuously, faster
//! the further it is pushed; d-pad up/down steps one line per press and
//! repeats while held. The mouse wheel keeps working alongside.
//!
//! ## Running
//!
//! Gamepad support is an opt-in `game` cargo feature (off by default), so a
//! normal build never compiles or links `gilrs`:
//!
//! ```text
//! cargo run -p gamepad-scroll                    # window, mouse wheel only
//! cargo run -p gamepad-scroll --features game    # + gamepad scrolling
//! ```
//!
//! `--game` is accepted on the command line; it only means something in a
//! build with `--features game` and otherwise exits with an explanatory
//! message.
//!
//! `HEADLESS=1 cargo run -p gamepad-scroll` exits after a single walker
//! pass (no display server needed).

use mikui_core::components::{ScrollArea, Text, View};
use mikui_graphics::{Mikui, WgpuApp};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::WindowId;

/// Number of rows in the demo list.
const ROWS: usize = 80;

/// The page the example renders: a heading plus a long scrollable list.
fn demo_root() -> ScrollArea {
    let mut rows = View::new().class("flex-col gap-2 p-4");
    rows = rows.child(Text::new(
        "Scroll with the mouse wheel (or a gamepad, built with --features game)",
    ));
    for i in 1..=ROWS {
        rows = rows.child(Text::new(format!("Row {i}")));
    }
    ScrollArea::new().class("flex-1").child(rows)
}

/// The opt-in gamepad half (`--features game`): the only code that touches
/// `gilrs`.
#[cfg(feature = "game")]
mod game {
    use std::time::{Duration, Instant};

    use gilrs::ev::filter::{Filter, Repeat};
    use gilrs::{Axis, Button, EventType, Gilrs};
    use mikui_graphics::WgpuApp;

    /// Stick values at or below this magnitude are ignored (drift).
    pub const DEADZONE: f32 = 0.2;
    /// Scroll speed at full stick deflection, in logical px per second.
    pub const MAX_SPEED_PX_PER_SEC: f32 = 900.0;
    /// One d-pad press (or repeat), in logical px — about one text line.
    pub const DPAD_STEP_PX: f32 = 40.0;
    /// How often the loop wakes to poll the controller while idle (~60 Hz).
    pub const POLL_INTERVAL: Duration = Duration::from_millis(16);

    /// Logical px to scroll this frame for one stick axis in `[-1.0, 1.0]`
    /// (`gilrs` convention: pushing up is positive). Pushing up scrolls the
    /// content up the page, i.e. a negative delta. Speed ramps linearly from
    /// zero at the deadzone edge to [`MAX_SPEED_PX_PER_SEC`] at full
    /// deflection and scales with `dt_secs`, so it is frame-rate independent.
    pub fn stick_delta_px(axis: f32, dt_secs: f32) -> f32 {
        let magnitude = axis.abs();
        if !axis.is_finite() || magnitude <= DEADZONE {
            return 0.0;
        }
        let travel = (magnitude.min(1.0) - DEADZONE) / (1.0 - DEADZONE);
        -axis.signum() * travel * MAX_SPEED_PX_PER_SEC * dt_secs
    }

    /// Logical px to scroll for a d-pad button, if it is one that scrolls.
    pub fn dpad_delta_px(button: Button) -> Option<f32> {
        match button {
            Button::DPadUp => Some(-DPAD_STEP_PX),
            Button::DPadDown => Some(DPAD_STEP_PX),
            _ => None,
        }
    }

    pub struct Gamepad {
        gilrs: Gilrs,
        repeat: Repeat,
        last_poll: Instant,
    }

    impl Gamepad {
        /// `None` (with a message) when no gamepad backend is available.
        pub fn new() -> Option<Self> {
            match Gilrs::new() {
                Ok(gilrs) => Some(Self {
                    gilrs,
                    repeat: Repeat::new(),
                    last_poll: Instant::now(),
                }),
                Err(e) => {
                    eprintln!("gamepad support unavailable ({e}); the mouse wheel still scrolls");
                    None
                }
            }
        }

        /// Reads the controller and scrolls the page's `ScrollArea` through
        /// the public API; `scroll_area_by` already rebuilds and schedules
        /// the redraw.
        pub fn poll(&mut self, app: &mut WgpuApp) {
            let now = Instant::now();
            let dt = now.duration_since(self.last_poll).as_secs_f32();
            self.last_poll = now;

            let gilrs = &mut self.gilrs;
            let mut delta = 0.0;
            while let Some(event) = gilrs.next_event().filter_ev(&self.repeat, gilrs) {
                gilrs.update(&event);
                if let EventType::ButtonPressed(button, _) | EventType::ButtonRepeated(button, _) =
                    event.event
                {
                    delta += dpad_delta_px(button).unwrap_or(0.0);
                }
            }
            // Continuous stick scrolling: the strongest vertical deflection
            // across all connected pads, left or right stick.
            let mut axis = 0.0_f32;
            for (_, pad) in gilrs.gamepads() {
                for a in [Axis::LeftStickY, Axis::RightStickY] {
                    let v = pad.value(a);
                    if v.abs() > axis.abs() {
                        axis = v;
                    }
                }
            }
            delta += stick_delta_px(axis, dt);

            if delta != 0.0 {
                // The page has a single `ScrollArea`; the first id is it.
                if let Some(id) = app.scroll_area_ids().first().copied() {
                    app.scroll_area_by(id, delta);
                }
            }
        }
    }
}

/// Winit handler that forwards everything to the `WgpuApp`; with
/// `--features game` it also polls the gamepad once per loop iteration.
struct Host {
    app: WgpuApp,
    #[cfg(feature = "game")]
    pad: Option<game::Gamepad>,
}

impl Host {
    fn new(app: WgpuApp) -> Self {
        Self {
            app,
            #[cfg(feature = "game")]
            pad: game::Gamepad::new(),
        }
    }
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.app, event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        mikui_graphics::winit_loop::WinitLoop::window_event(
            &mut self.app,
            event_loop,
            window_id,
            event,
        );
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(feature = "game")]
        if let Some(pad) = self.pad.as_mut() {
            pad.poll(&mut self.app);
        }
        // Let the app consume its redraw flag (it also sets its own
        // control flow), then keep the loop waking to poll the pad.
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.app, event_loop);
        #[cfg(feature = "game")]
        if self.pad.is_some() {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                std::time::Instant::now() + game::POLL_INTERVAL,
            ));
        }
    }
}

/// `--game` is only meaningful in a `--features game` build.
fn check_args(args: impl Iterator<Item = String>) -> Result<(), String> {
    for arg in args {
        if arg == "--game" && !cfg!(feature = "game") {
            return Err("--game requires a build with the `game` feature: \
                 cargo run -p gamepad-scroll --features game -- --game"
                .into());
        }
    }
    Ok(())
}

/// Display-free smoke path (`HEADLESS=1`): walks the tree once and returns
/// how many `ScrollArea`s it laid out. Deliberately never touches winit —
/// `EventLoop::new()` fails on Linux without a display server, so the
/// event loop must not even be constructed in this mode.
fn run_headless(app: &mut WgpuApp) -> usize {
    app.rebuild_scene_from_tree();
    app.scroll_area_ids().len()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Err(msg) = check_args(std::env::args().skip(1)) {
        eprintln!("{msg}");
        std::process::exit(2);
    }
    let mut app = Mikui::new()?.child(demo_root()).into_app();
    if std::env::var_os("HEADLESS").is_some() {
        let areas = run_headless(&mut app);
        println!("headless: walked the demo tree, {areas} ScrollArea(s)");
        return Ok(());
    }
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut Host::new(app))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_walks_the_demo_without_an_event_loop() {
        let mut app = Mikui::new().unwrap().child(demo_root()).into_app();
        assert_eq!(run_headless(&mut app), 1, "the demo's single ScrollArea");
        let id = app.scroll_area_ids()[0];
        assert!(app.scroll_area_by(id, 40.0), "80-row demo must overflow");
    }

    #[test]
    fn game_flag_is_gated_on_the_feature() {
        let args = || ["--game".to_string()].into_iter();
        assert_eq!(check_args(args()).is_ok(), cfg!(feature = "game"));
        assert!(check_args(std::iter::empty()).is_ok());
    }

    #[cfg(feature = "game")]
    mod game_tests {
        use super::super::game::*;
        use super::super::*;
        use gilrs::Button;

        #[test]
        fn stick_inside_deadzone_does_not_scroll() {
            assert_eq!(stick_delta_px(0.0, 0.016), 0.0);
            assert_eq!(stick_delta_px(DEADZONE, 0.016), 0.0);
            assert_eq!(stick_delta_px(-DEADZONE, 0.016), 0.0);
            assert_eq!(stick_delta_px(f32::NAN, 0.016), 0.0);
        }

        #[test]
        fn stick_down_scrolls_down_and_up_scrolls_up() {
            assert!(stick_delta_px(-1.0, 0.016) > 0.0, "down is negative Y");
            assert!(stick_delta_px(1.0, 0.016) < 0.0, "up is positive Y");
        }

        #[test]
        fn stick_speed_ramps_and_is_frame_rate_independent() {
            let half = stick_delta_px(-0.6, 0.1);
            let full = stick_delta_px(-1.0, 0.1);
            assert!(full > half && half > 0.0);
            assert!((full - MAX_SPEED_PX_PER_SEC * 0.1).abs() < 1e-3);
            let two = stick_delta_px(-1.0, 0.05) * 2.0;
            assert!((two - full).abs() < 1e-3);
            assert_eq!(stick_delta_px(-5.0, 0.1), full);
        }

        #[test]
        fn dpad_steps_one_line_and_other_buttons_are_ignored() {
            assert_eq!(dpad_delta_px(Button::DPadDown), Some(DPAD_STEP_PX));
            assert_eq!(dpad_delta_px(Button::DPadUp), Some(-DPAD_STEP_PX));
            assert_eq!(dpad_delta_px(Button::South), None);
            assert_eq!(dpad_delta_px(Button::DPadLeft), None);
        }

        #[test]
        fn gamepad_deltas_drive_a_real_scroll_area_through_the_public_api() {
            let core = mikui_core::components::Mikui::new().child(
                ScrollArea::new().class("h-9").child(
                    View::new()
                        .child(Text::new("a"))
                        .child(Text::new("b"))
                        .child(Text::new("c"))
                        .child(Text::new("d")),
                ),
            );
            let mut app = WgpuApp::with_app_tree(
                core,
                mikui_graphics::bridge::WgpuRendererRegistry::with_defaults(),
            );
            app.rebuild_scene_from_tree();
            let id = *app.scroll_area_ids().first().expect("one ScrollArea");
            assert!(app.scroll_area_by(id, dpad_delta_px(Button::DPadDown).unwrap()));
            assert!(app.scroll_area_by(id, dpad_delta_px(Button::DPadUp).unwrap()));
        }
    }
}
