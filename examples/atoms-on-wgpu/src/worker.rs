//! One native application recipe for #272, after #703's audit.
//!
//! Workers publish owned snapshots into a single replaceable slot. Only the
//! empty-to-pending transition sends a winit event. Taking the slot re-arms
//! it under the same lock, before any UI work: delivery during projection
//! therefore schedules another event. This is progress state, not an ordered
//! command queue; superseded snapshots are deliberately discarded.

use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use mikui_core::components::Mikui as CoreMikui;
use mikui_graphics::{Mikui, Primitive, WgpuApp};
use mikui_runtime::{NodeId, NodeKind};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

const BATCH: u32 = 16;
const TOTAL: u32 = 3 * BATCH;
const SEED: u64 = 0x272_703;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    completed: u32,
    checksum: u64,
}

impl Snapshot {
    fn initial() -> Self {
        Self {
            completed: 0,
            checksum: SEED,
        }
    }

    fn advance(&mut self) {
        self.completed += 1;
        self.checksum = self.checksum.rotate_left(7) ^ u64::from(self.completed);
    }

    fn title(self) -> String {
        format!(
            "Worker: {}/{TOTAL} ({:016x})",
            self.completed, self.checksum
        )
    }
}

#[derive(Default)]
struct Slot {
    pending: Option<Snapshot>,
    high_water: u32,
    closed: bool,
}

#[derive(Clone)]
struct Publisher {
    slot: Arc<Mutex<Slot>>,
    wake: Arc<dyn Fn() -> Result<(), ()> + Send + Sync>,
}

struct Inbox(Arc<Mutex<Slot>>);

#[derive(Debug, PartialEq, Eq)]
struct Closed;

fn mailbox(wake: impl Fn() -> Result<(), ()> + Send + Sync + 'static) -> (Publisher, Inbox) {
    let slot = Arc::new(Mutex::new(Slot::default()));
    (
        Publisher {
            slot: Arc::clone(&slot),
            wake: Arc::new(wake),
        },
        Inbox(slot),
    )
}

impl Publisher {
    fn publish(&self, snapshot: Snapshot) -> Result<(), Closed> {
        let mut slot = self.slot.lock().unwrap();
        if slot.closed {
            return Err(Closed);
        }
        // A late/duplicate progress result must not overwrite newer state,
        // even if the newer snapshot has already been consumed.
        if snapshot.completed <= slot.high_water {
            return Ok(());
        }
        let needs_wake = slot.pending.is_none();
        slot.high_water = snapshot.completed;
        slot.pending = Some(snapshot);
        // Publication and notification are serialized with take/disposal.
        // The notifier only queues a winit event, never calls local UI code.
        if needs_wake && (self.wake)().is_err() {
            slot.pending = None;
            slot.closed = true;
            return Err(Closed);
        }
        Ok(())
    }
}

impl Inbox {
    fn take(&self) -> Option<Snapshot> {
        self.0.lock().unwrap().pending.take()
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        let mut slot = self.0.lock().unwrap();
        slot.closed = true;
        slot.pending = None;
    }
}

struct Projection {
    app: WgpuApp,
    title: NodeId,
    latest: Snapshot,
}

impl Projection {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let tree = crate::build_tree();
        let title = tree.get(tree.root()).unwrap().children[0];
        let app = Mikui::from_core(CoreMikui::with_tree(tree))?.into_app();
        Ok(Self {
            app,
            title,
            latest: Snapshot::initial(),
        })
    }

    fn apply(&mut self, snapshot: Snapshot) -> bool {
        if snapshot.completed <= self.latest.completed {
            return false;
        }
        // The NodeId and tree never leave the owner. A removed/recycled
        // title is rejected by the tracked setter's generation check.
        let changed = self
            .app
            .core()
            .unwrap()
            .borrow_mut()
            .tree_mut()
            .set_text(self.title, &snapshot.title());
        if changed {
            self.latest = snapshot;
            self.app.request_redraw();
        }
        changed
    }

    fn scene_is_current(&self) -> bool {
        let title = self.latest.title();
        self.app
            .scene()
            .primitives
            .iter()
            .any(|primitive| matches!(primitive, Primitive::Text(text) if text.content == title))
    }
}

#[derive(Debug)]
enum Wake {
    Progress,
    Timeout,
}

struct Host {
    projection: Projection,
    inbox: Inbox,
    permit: Option<mpsc::Sender<()>>,
    batches_started: u32,
    rendered: Option<u32>,
    from_wait: bool,
    worker_idle_wakes: u32,
    idle_batches: u8,
    verify: bool,
    finished: bool,
    timed_out: bool,
}

impl ApplicationHandler<Wake> for Host {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        self.from_wait = matches!(
            cause,
            StartCause::WaitCancelled {
                requested_resume: None,
                ..
            }
        );
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::resumed(&mut self.projection.app, event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        match event {
            Wake::Progress => {
                self.worker_idle_wakes += u32::from(self.from_wait);
                if let Some(snapshot) = self.inbox.take() {
                    if self.from_wait {
                        self.idle_batches |= 1 << ((snapshot.completed - 1) / BATCH);
                    }
                    self.projection.apply(snapshot);
                }
            }
            Wake::Timeout => {
                self.timed_out = true;
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        mikui_graphics::winit_loop::WinitLoop::window_event(
            &mut self.projection.app,
            event_loop,
            id,
            event,
        );
        if redraw && (self.projection.latest.completed == 0 || self.projection.scene_is_current()) {
            self.rendered = Some(self.projection.latest.completed);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        mikui_graphics::winit_loop::WinitLoop::about_to_wait(&mut self.projection.app, event_loop);
        // No polling or timer drives delivery. The worker starts each batch
        // only after the previous state reached the backend redraw callback.
        if event_loop.control_flow() == ControlFlow::Wait
            && self.rendered == Some(self.batches_started * BATCH)
        {
            if self.batches_started < TOTAL / BATCH {
                if self.permit.as_ref().unwrap().send(()).is_ok() {
                    self.batches_started += 1;
                }
            } else if !self
                .projection
                .app
                .core()
                .unwrap()
                .borrow()
                .tree()
                .is_dirty()
            {
                self.finished = true;
                if self.verify {
                    event_loop.exit();
                }
            }
        }
    }
}

/// Open the existing atom scene and replace its title as a seeded worker
/// completes three batches. `verify` exits after the final redraw and checks
/// real idle wakeups; intended for the feature-gated main-thread test.
/// It requires a working native display and GPU adapter, even under HEADLESS.
pub fn run(verify: bool) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<Wake>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let (publisher, inbox) = mailbox(move || proxy.send_event(Wake::Progress).map_err(|_| ()));
    let (permit, receiver) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut snapshot = Snapshot::initial();
        for _ in 0..TOTAL / BATCH {
            if receiver.recv().is_err() {
                break;
            }
            // Simulated background latency also makes the demonstration
            // visible. Acceptance checks winit's actual WaitCancelled cause.
            std::thread::sleep(Duration::from_millis(150));
            for _ in 0..BATCH {
                snapshot.advance();
                if publisher.publish(snapshot).is_err() {
                    return;
                }
            }
        }
    });
    let (stop, stopped) = mpsc::channel();
    let timeout_proxy = event_loop.create_proxy();
    let watchdog = verify.then(|| {
        std::thread::spawn(move || {
            if stopped.recv_timeout(Duration::from_secs(15)) == Err(mpsc::RecvTimeoutError::Timeout)
            {
                let _ = timeout_proxy.send_event(Wake::Timeout);
            }
        })
    });
    let mut host = Host {
        projection: Projection::new()?,
        inbox,
        permit: Some(permit),
        batches_started: 0,
        rendered: None,
        from_wait: false,
        worker_idle_wakes: 0,
        idle_batches: 0,
        verify,
        finished: false,
        timed_out: false,
    };
    let result = event_loop.run_app(&mut host);
    drop(host.permit.take());
    let _ = stop.send(());
    worker.join().expect("seed worker panicked");
    if let Some(watchdog) = watchdog {
        watchdog.join().expect("watchdog panicked");
    }
    result?;
    if verify {
        assert!(
            !host.timed_out,
            "no worker-triggered final redraw before deadline"
        );
        assert!(host.finished, "closed before the final clean Wait");
        assert_eq!(
            host.idle_batches, 0b111,
            "each batch must wake an idle loop"
        );
        assert_eq!(host.projection.latest.completed, TOTAL);
        assert_eq!(host.projection.latest.checksum, 0x5b9a_55d5_3a6f_4e96);
        assert!(host.projection.scene_is_current());
        let core = host.projection.app.core().unwrap().borrow();
        assert!(!core.tree().is_dirty());
        assert!(
            matches!(&core.tree().get(host.projection.title).unwrap().kind,
            NodeKind::Text(text) if text.content == host.projection.latest.title())
        );
        println!(
            "worker ingress: {} idle wakes, final title {:?}, clean Wait",
            host.worker_idle_wakes,
            host.projection.latest.title()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counting_mailbox() -> (Publisher, Inbox, mpsc::Receiver<()>) {
        let (wake, wakes) = mpsc::channel();
        let (publisher, inbox) = mailbox(move || wake.send(()).map_err(|_| ()));
        (publisher, inbox, wakes)
    }

    #[test]
    fn worker_burst_coalesces_to_fresh_state_and_then_goes_quiet() {
        let mut projection = Projection::new().unwrap();
        assert!(projection.app.update_frame());
        let owner = std::rc::Rc::clone(projection.app.core().unwrap());
        let sibling = {
            let core = owner.borrow();
            core.tree().get(core.tree().root()).unwrap().children[1]
        };
        let sibling_revision = owner.borrow().tree().subtree_revision(sibling);
        let (publisher, inbox, wakes) = counting_mailbox();
        let expected = std::thread::spawn(move || {
            let mut snapshot = Snapshot::initial();
            for _ in 0..TOTAL {
                snapshot.advance();
                publisher.publish(snapshot).unwrap();
            }
            snapshot
        })
        .join()
        .unwrap();
        assert_eq!(wakes.try_iter().count(), 1);
        assert!(projection.apply(inbox.take().unwrap()));
        assert_eq!(projection.latest, expected);
        assert_eq!(expected.checksum, 0x5b9a_55d5_3a6f_4e96);
        assert!(std::rc::Rc::ptr_eq(&owner, projection.app.core().unwrap()));
        assert_eq!(
            owner.borrow().tree().subtree_revision(sibling),
            sibling_revision
        );
        assert!(projection.app.update_frame());
        assert!(projection.scene_is_current());
        assert!(inbox.take().is_none());
        assert!(!projection.app.update_frame());
    }

    #[test]
    fn publish_during_projection_rearms_and_stale_results_cannot_replace_fresh_state() {
        let (publisher, inbox, wakes) = counting_mailbox();
        let mut snapshot = Snapshot::initial();
        snapshot.advance();
        publisher.publish(snapshot).unwrap();
        let first = inbox.take().unwrap(); // lock released before projection
        let next = publisher.clone();
        let second = std::thread::spawn(move || {
            let mut second = first;
            second.advance();
            next.publish(second).unwrap();
            next.publish(first).unwrap(); // late result must not win
            second
        })
        .join()
        .unwrap();
        let mut projection = Projection::new().unwrap();
        assert!(projection.apply(first));
        assert!(projection.apply(inbox.take().unwrap()));
        assert_eq!(projection.latest, second);
        assert_eq!(wakes.try_iter().count(), 2);
        publisher.publish(first).unwrap(); // high-water survives take
        assert!(inbox.take().is_none());
        assert_eq!(wakes.try_iter().count(), 0);
    }

    #[test]
    fn disposal_and_failed_wake_close_the_mailbox_and_apps_are_isolated() {
        let (a, inbox_a, wakes_a) = counting_mailbox();
        let (b, inbox_b, wakes_b) = counting_mailbox();
        let mut snapshot = Snapshot::initial();
        snapshot.advance();
        drop(inbox_a);
        assert_eq!(a.publish(snapshot), Err(Closed));
        assert_eq!(wakes_a.try_iter().count(), 0);
        b.publish(snapshot).unwrap();
        assert_eq!(inbox_b.take(), Some(snapshot));
        assert_eq!(wakes_b.try_iter().count(), 1);
        let (failed, inbox) = mailbox(|| Err(()));
        assert_eq!(failed.publish(snapshot), Err(Closed));
        assert!(inbox.take().is_none());
        assert_eq!(failed.publish(snapshot), Err(Closed));
    }

    #[test]
    fn stale_title_does_not_update_a_recycled_node_or_request_a_new_frame() {
        let mut projection = Projection::new().unwrap();
        {
            let mut core = projection.app.core().unwrap().borrow_mut();
            core.tree_mut().remove_node(projection.title).unwrap();
            let root = core.tree().root();
            let replacement = core
                .tree_mut()
                .push_text(root, "replacement", mikui_runtime::TextVariant::Body, "")
                .unwrap();
            assert_eq!(replacement.index(), projection.title.index());
            assert_ne!(replacement.generation(), projection.title.generation());
        }
        assert!(projection.app.update_frame());
        let mut snapshot = Snapshot::initial();
        snapshot.advance();
        assert!(!projection.apply(snapshot));
        assert!(!projection.app.update_frame());
    }
}
