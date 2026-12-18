use std::error::Error;
use std::time::{Duration, Instant};

use mikui_graphics::{ToastTarget, WgpuApp};
use mikui_runtime::NodeId;
use winit::event_loop::ControlFlow;

use crate::catalogue::{self, Catalogue};

#[derive(Debug, PartialEq, Eq)]
enum Awaiting {
    Visible,
    Expiry,
    Unmount,
}

pub struct WindowSmoke {
    mount: NodeId,
    deadline: Instant,
    last_present: u64,
    awaiting: Awaiting,
}

impl WindowSmoke {
    pub fn start(
        app: &WgpuApp,
        catalogue: &Catalogue,
        flow: ControlFlow,
    ) -> Result<Self, &'static str> {
        let mount = catalogue.toast_mount.ok_or("missing Toast mount")?;
        let deadline = app
            .toast_stack(mount)
            .and_then(|owner| owner.next_deadline())
            .ok_or("missing Toast deadline")?;
        if flow != ControlFlow::WaitUntil(deadline) {
            return Err("Toast deadline was not armed");
        }
        Ok(Self {
            mount,
            deadline,
            // A startup frame before selection cannot prove Toast visibility.
            last_present: app.presented_frame_count(),
            awaiting: Awaiting::Visible,
        })
    }

    // Bound a stalled surface without driving redraws or replacing an earlier
    // app wake (in particular the actual expiry and skipped-frame retries).
    pub fn next_wake(&self, flow: ControlFlow, now: Instant) -> Result<ControlFlow, &'static str> {
        let timeout = self.deadline + Duration::from_secs(5);
        if self.awaiting == Awaiting::Visible && now >= self.deadline {
            return Err("no visible Toast presentation before expiry");
        }
        if now >= timeout {
            return Err("timed out waiting for Toast expiry or unmount presentation");
        }
        Ok(match flow {
            ControlFlow::Wait => ControlFlow::WaitUntil(timeout),
            ControlFlow::WaitUntil(at) => ControlFlow::WaitUntil(at.min(timeout)),
            ControlFlow::Poll => flow,
        })
    }

    pub fn redraw(
        &mut self,
        app: &mut WgpuApp,
        catalogue: &mut Catalogue,
        presented: u64,
    ) -> Result<bool, Box<dyn Error>> {
        if presented <= self.last_present {
            return Ok(false);
        }
        self.last_present = presented;
        if app.scene().primitives.is_empty() || app.core().unwrap().borrow().tree().is_dirty() {
            return Err("empty or stale component scene".into());
        }
        if self.awaiting == Awaiting::Unmount {
            if catalogue.toast_mount.is_some() || app.toast_stack(self.mount).is_some() {
                return Err("Toast preview still mounted".into());
            }
            println!("Toast unmounted on presented frame {presented}");
            return Ok(true);
        }

        let owner = app.toast_stack(self.mount).ok_or("lost Toast mount")?;
        let active = owner.stack().active();
        let history = owner.stack().history();
        // Row bodies are emitted by the paint pass only for rows that fit.
        let painted = |id| {
            owner
                .layout()
                .hit_regions
                .iter()
                .any(|hit| hit.target == ToastTarget::MarkRead(id))
        };
        match (active, history) {
            ([persistent, timed], [])
                if owner.next_deadline() == Some(self.deadline)
                    && painted(persistent.id)
                    && painted(timed.id) =>
            {
                if self.awaiting == Awaiting::Visible {
                    println!(
                        "Toast deadline armed, both rows visible on presented frame {presented}"
                    );
                    self.awaiting = Awaiting::Expiry;
                }
            }
            ([persistent], [expired])
                if self.awaiting == Awaiting::Expiry
                    && Instant::now() >= self.deadline
                    && owner.next_deadline().is_none()
                    && painted(persistent.id)
                    && !painted(expired.id) =>
            {
                println!("Toast expired on presented frame {presented}");
                catalogue.select(app, catalogue::find("button").unwrap())?;
                app.request_redraw();
                self.awaiting = Awaiting::Unmount;
            }
            _ => return Err("unexpected Toast rows on presented frame".into()),
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (WgpuApp, Catalogue, WindowSmoke) {
        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = mikui_graphics::Mikui::from_core(core).unwrap().into_app();
        catalogue
            .select(&mut app, catalogue::find("toast").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let owner = app.toast_stack(catalogue.toast_mount.unwrap()).unwrap();
        let flow = ControlFlow::WaitUntil(owner.next_deadline().unwrap());
        let smoke = WindowSmoke::start(&app, &catalogue, flow).unwrap();
        (app, catalogue, smoke)
    }

    #[test]
    fn skipped_redraws_with_painted_rows_and_zero_presents_fail_at_expiry() {
        let (mut app, mut catalogue, mut smoke) = fixture();
        assert!(!app.scene().primitives.is_empty());
        assert!(!app
            .toast_stack(smoke.mount)
            .unwrap()
            .layout()
            .hit_regions
            .is_empty());
        for _ in 0..10 {
            let count = app.presented_frame_count();
            assert_eq!(count, 0);
            assert!(!smoke.redraw(&mut app, &mut catalogue, count).unwrap());
        }
        assert_eq!(smoke.awaiting, Awaiting::Visible);
        assert!(smoke.next_wake(ControlFlow::Wait, smoke.deadline).is_err());
    }

    #[test]
    fn expiry_and_unmount_each_require_a_new_present() {
        let (mut app, mut catalogue, mut smoke) = fixture();
        assert!(WindowSmoke::start(&app, &catalogue, ControlFlow::Wait).is_err());

        // Simulate the counter transitions and timer without sleeping or a GPU.
        assert!(!smoke.redraw(&mut app, &mut catalogue, 1).unwrap());
        assert_eq!(smoke.awaiting, Awaiting::Expiry);
        let owner = app.toast_stack(smoke.mount).unwrap();
        let timed = owner.stack().active()[1].id;
        assert!(app.apply_toast(owner.action(ToastTarget::Dismiss(timed))));
        smoke.deadline = Instant::now();
        assert!(app.update_frame());
        assert!(!smoke.redraw(&mut app, &mut catalogue, 1).unwrap());
        assert_eq!(catalogue.toast_mount, Some(smoke.mount));
        assert!(!smoke.redraw(&mut app, &mut catalogue, 2).unwrap());
        assert_eq!(smoke.awaiting, Awaiting::Unmount);
        assert!(catalogue.toast_mount.is_none());
        assert!(app.update_frame());
        assert!(!smoke.redraw(&mut app, &mut catalogue, 2).unwrap());
        assert!(smoke.redraw(&mut app, &mut catalogue, 3).unwrap());
    }

    #[test]
    fn watchdog_preserves_retry_wakes_and_bounds_a_stalled_surface() {
        let (mut app, mut catalogue, mut smoke) = fixture();
        assert!(!smoke.redraw(&mut app, &mut catalogue, 1).unwrap());
        let retry = ControlFlow::WaitUntil(smoke.deadline + Duration::from_millis(16));
        assert_eq!(smoke.next_wake(retry, smoke.deadline).unwrap(), retry);
        let ControlFlow::WaitUntil(timeout) =
            smoke.next_wake(ControlFlow::Wait, smoke.deadline).unwrap()
        else {
            panic!("missing smoke timeout");
        };
        assert!(smoke.next_wake(ControlFlow::Wait, timeout).is_err());
    }
}
