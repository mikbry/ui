//! Gamepad-driven `ScrollArea` (#347) — built on `mikui-wgpu`'s public API
//! only.
//!
//! Gamepad input is deliberately **not** part of mikui: no `mikui-*`
//! library crate reads a controller or depends on `gilrs`. This example
//! shows the host-side recipe instead:
//!
//! 1. Build the declarative app as usual (`mikui_wgpu::Mikui`), then take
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
//! `HEADLESS=1 cargo run -p gamepad-scroll` exits after a single walker
//! pass (no display server needed).

use std::time::{Duration, Instant};

use gilrs::ev::filter::{Filter, Repeat};
use gilrs::{Axis, Button, EventType, Gilrs};
use mikui_core::components::{ScrollArea, Text, View};
use mikui_wgpu::{Mikui, WgpuApp};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

/// Stick values at or below this magnitude are ignored (drift).
const DEADZONE: f32 = 0.2;
/// Scroll speed at full stick deflection, in logical px per second.
const MAX_SPEED_PX_PER_SEC: f32 = 900.0;
/// One d-pad press (or repeat), in logical px — about one text line.
const DPAD_STEP_PX: f32 = 40.0;
/// How often the loop wakes to poll the controller while idle (~60 Hz).
const POLL_INTERVAL: Duration = Duration::from_millis(16);
/// Number of rows in the demo list.
const ROWS: usize = 80;

/// Logical px to scroll this frame for one stick axis in `[-1.0, 1.0]`
/// (`gilrs` convention: pushing up is positive). Pushing up scrolls the
/// content up the page, i.e. a negative delta. Speed ramps linearly from
/// zero at the deadzone edge to [`MAX_SPEED_PX_PER_SEC`] at full
/// deflection and scales with `dt_secs`, so it is frame-rate independent.
fn stick_delta_px(axis: f32, dt_secs: f32) -> f32 {
    let magnitude = axis.abs();
    if !axis.is_finite() || magnitude <= DEADZONE {
        return 0.0;
    }
    let travel = (magnitude.min(1.0) - DEADZONE) / (1.0 - DEADZONE);
    -axis.signum() * travel * MAX_SPEED_PX_PER_SEC * dt_secs
}

/// Logical px to scroll for a d-pad button, if it is one that scrolls.
fn dpad_delta_px(button: Button) -> Option<f32> {
    match button {
        Button::DPadUp => Some(-DPAD_STEP_PX),
        Button::DPadDown => Some(DPAD_STEP_PX),
        _ => None,
    }
}

/// The page the example renders: a heading plus a long scrollable list.
fn demo_root() -> ScrollArea {
    let mut rows = View::new().class("flex-col gap-2 p-4");
    rows = rows.child(Text::new(
        "Gamepad scroll — push a stick or press the d-pad up/down",
    ));
    for i in 1..=ROWS {
        rows = rows.child(Text::new(format!("Row {i}")));
    }
    ScrollArea::new().class("flex-1").child(rows)
}

/// Winit handler that forwards everything to the `WgpuApp` and polls the
/// gamepad once per loop iteration.
struct GamepadHost {
    app: WgpuApp,
    gilrs: Option<Gilrs>,
    repeat: Repeat,
    last_poll: Instant,
}

impl GamepadHost {
    fn new(app: WgpuApp) -> Self {
        let gilrs = match Gilrs::new() {
            Ok(gilrs) => Some(gilrs),
            Err(e) => {
                eprintln!("gamepad support unavailable ({e}); the mouse wheel still scrolls");
                None
            }
        };
        Self {
            app,
            gilrs,
            repeat: Repeat::new(),
            last_poll: Instant::now(),
        }
    }

    /// Reads the controller and scrolls the page's `ScrollArea` through
    /// the public API. Returns nothing: `scroll_area_by` already rebuilds
    /// and schedules the redraw.
    fn poll_gamepad(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_poll).as_secs_f32();
        self.last_poll = now;

        let Some(gilrs) = self.gilrs.as_mut() else {
            return;
        };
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
            if let Some(id) = self.app.scroll_area_ids().first().copied() {
                self.app.scroll_area_by(id, delta);
            }
        }
    }
}

impl ApplicationHandler for GamepadHost {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.app.resumed(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        self.app.window_event(event_loop, window_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.poll_gamepad();
        // Let the app consume its redraw flag (it also sets its own
        // control flow), then keep the loop waking to poll the pad.
        self.app.about_to_wait(event_loop);
        if self.gilrs.is_some() {
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + POLL_INTERVAL));
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = Mikui::new()?.child(demo_root()).into_app();
    if std::env::var_os("HEADLESS").is_some() {
        app = app.with_headless(true);
    }
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut GamepadHost::new(app))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // Two half-length frames cover the same distance as one full one.
        let two = stick_delta_px(-1.0, 0.05) * 2.0;
        assert!((two - full).abs() < 1e-3);
        // Over-range input is clamped to full deflection.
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
            mikui_wgpu::bridge::WgpuRendererRegistry::with_defaults(),
        );
        app.rebuild_scene_from_tree();
        let id = *app.scroll_area_ids().first().expect("one ScrollArea");
        assert!(app.scroll_area_by(id, dpad_delta_px(Button::DPadDown).unwrap()));
        // Up past the top floors at zero but still counts as a scroll.
        assert!(app.scroll_area_by(id, dpad_delta_px(Button::DPadUp).unwrap()));
    }
}
