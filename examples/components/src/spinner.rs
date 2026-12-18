//! Exercise the real window's wake policy without supplying animation ticks.
use std::error::Error;
use std::time::{Duration, Instant};

use mikui_graphics::{Primitive, WgpuApp};
use mikui_runtime::set_reduced_motion;
use winit::event_loop::{ActiveEventLoop, ControlFlow};

use crate::catalogue::{self, Catalogue};

pub struct WindowSmoke {
    timeout: Instant,
    last_present: u64,
    phase: Phase,
}

enum Phase {
    Start,
    Running(Instant, f32),
    Reduced,
    Resumed,
    Removed,
}

impl WindowSmoke {
    pub fn new() -> Self {
        Self {
            timeout: Instant::now() + Duration::from_secs(15),
            last_present: 0,
            phase: Phase::Start,
        }
    }

    pub fn check(
        &mut self,
        app: &mut WgpuApp,
        catalogue: &mut Catalogue,
        events: &ActiveEventLoop,
    ) -> Result<bool, Box<dyn Error>> {
        let now = Instant::now();
        if now >= self.timeout {
            return Err("Spinner presentation timed out".into());
        }
        let flow = events.control_flow();
        if flow == ControlFlow::Wait {
            // Only a failure timeout. Never drive the next animation frame.
            events.set_control_flow(ControlFlow::WaitUntil(self.timeout));
        }
        let presented = app.presented_frame_count();
        if presented == self.last_present || app.core().unwrap().borrow().tree().is_dirty() {
            return Ok(false);
        }
        self.last_present = presented;
        let angles: Vec<_> = app
            .scene()
            .primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::PushTransform(transform) => Some(transform.rotation),
                _ => None,
            })
            .collect();
        if matches!(self.phase, Phase::Removed) {
            if !angles.is_empty() || flow != ControlFlow::Wait {
                return Err("Spinner motion survived preview replacement".into());
            }
            println!("Spinner removed, window idle after {presented} presents");
            return Ok(true);
        }
        let [angle, second] = angles.as_slice() else {
            return Err("expected two Spinner transforms".into());
        };
        if angle != second {
            return Err("Spinner phases differ".into());
        }
        match self.phase {
            Phase::Start => self.phase = Phase::Running(now, *angle),
            Phase::Running(start, first)
                if now.duration_since(start) >= Duration::from_millis(250) =>
            {
                let elapsed = now.duration_since(start).as_secs_f32();
                let turns =
                    (angle - first).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
                if !matches!(flow, ControlFlow::WaitUntil(_)) || (turns - elapsed).abs() > 0.1 {
                    return Err("unexpected Spinner timing or missing frame deadline".into());
                }
                println!("Spinner rotated {turns:.3} turns in {elapsed:.3}s");
                set_reduced_motion(true);
                app.request_redraw();
                winit::application::ApplicationHandler::about_to_wait(app, events);
                self.phase = Phase::Reduced;
            }
            Phase::Reduced => {
                if *angle != 0.0 || flow != ControlFlow::Wait {
                    return Err("reduced Spinner still turning or requesting frames".into());
                }
                println!("Reduced motion kept the status visible with no deadline");
                set_reduced_motion(false);
                app.request_redraw();
                winit::application::ApplicationHandler::about_to_wait(app, events);
                self.phase = Phase::Resumed;
            }
            Phase::Resumed if *angle != 0.0 && matches!(flow, ControlFlow::WaitUntil(_)) => {
                // Indeterminate Progress must stay static after Spinner unmounts.
                catalogue.select(app, catalogue::find("progress").unwrap())?;
                app.request_redraw();
                winit::application::ApplicationHandler::about_to_wait(app, events);
                self.phase = Phase::Removed;
            }
            _ => {}
        }
        Ok(false)
    }
}
