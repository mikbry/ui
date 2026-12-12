//! Application-specific progress state, not an ordered command transport.
//! Trees, NodeIds, projection and output stay on the owner thread. The only
//! producer payload is owned data. A successful publish accepts state into a
//! replaceable slot; it does not acknowledge output. Sequence numbers are
//! application versions, so older/duplicate publications are ignored.

use std::io::{self, IsTerminal, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Condvar, Mutex,
};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::style::Stylize;
use mikui_console::components::{walk_tree_with_width, Line, ScrollWindow};
use mikui_console::renderer::RetainedPresenter;
use mikui_console::ConsoleRenderer;
use mikui_core::components::{Mikui, Text};
use mikui_runtime::{AppTree, NodeId, NodeKind};

const BATCH: u32 = 16;
const TOTAL: u32 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot(u32);

impl Snapshot {
    fn title(self) -> String {
        format!("Worker: {}/{TOTAL}", self.0)
    }
}

#[derive(Clone, Copy, Debug)]
enum Notice {
    Ready,
    Disconnected,
}

struct Slot {
    pending: Option<Snapshot>,
    high_water: u32,
    acknowledged: u32,
    publishers: usize,
    closed: bool,
}

struct Shared {
    slot: Mutex<Slot>,
    changed: Condvar,
    // Must only enqueue a notification: called under the publication lock.
    wake: Box<dyn Fn(Notice) -> Result<(), Closed> + Send + Sync>,
}

struct Publisher(Arc<Shared>);
struct Inbox(Arc<Shared>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Closed;

fn mailbox(
    wake: impl Fn(Notice) -> Result<(), Closed> + Send + Sync + 'static,
) -> (Publisher, Inbox) {
    let shared = Arc::new(Shared {
        slot: Mutex::new(Slot {
            pending: None,
            high_water: 0,
            acknowledged: 0,
            publishers: 1,
            closed: false,
        }),
        changed: Condvar::new(),
        wake: Box::new(wake),
    });
    (Publisher(Arc::clone(&shared)), Inbox(shared))
}

impl Publisher {
    fn publish(&self, snapshot: Snapshot) -> Result<(), Closed> {
        let mut slot = self.0.slot.lock().unwrap();
        if slot.closed {
            return Err(Closed);
        }
        if snapshot.0 <= slot.high_water {
            return Ok(());
        }
        let notify = slot.pending.is_none();
        slot.high_water = snapshot.0;
        slot.pending = Some(snapshot);
        if notify && (self.0.wake)(Notice::Ready).is_err() {
            slot.closed = true;
            slot.pending = None;
            self.0.changed.notify_all();
            return Err(Closed);
        }
        Ok(())
    }

    fn wait_ack(&self, sequence: u32) -> Result<(), Closed> {
        let mut slot = self.0.slot.lock().unwrap();
        while slot.acknowledged < sequence && !slot.closed {
            slot = self.0.changed.wait(slot).unwrap();
        }
        if slot.acknowledged >= sequence {
            Ok(())
        } else {
            Err(Closed)
        }
    }
}

impl Clone for Publisher {
    fn clone(&self) -> Self {
        self.0.slot.lock().unwrap().publishers += 1;
        Self(Arc::clone(&self.0))
    }
}

impl Drop for Publisher {
    fn drop(&mut self) {
        let mut slot = self.0.slot.lock().unwrap();
        slot.publishers -= 1;
        if slot.publishers == 0 && !slot.closed {
            // Wake the owner even when no further progress can arrive.
            if (self.0.wake)(Notice::Disconnected).is_err() {
                slot.closed = true;
                slot.pending = None;
            }
            self.0.changed.notify_all();
        }
    }
}

impl Inbox {
    fn take(&self) -> Option<Snapshot> {
        // Re-arm before projection/output, so publication during either
        // phase gets its own wake and cannot be erased by the earlier ack.
        self.0.slot.lock().unwrap().pending.take()
    }

    fn acknowledge(&self, snapshot: Snapshot) {
        let mut slot = self.0.slot.lock().unwrap();
        slot.acknowledged = slot.acknowledged.max(snapshot.0);
        self.0.changed.notify_all();
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        let mut slot = self.0.slot.lock().unwrap();
        slot.closed = true;
        slot.pending = None;
        self.0.changed.notify_all();
    }
}

struct Owner<W> {
    tree: AppTree,
    title: NodeId,
    inbox: Inbox,
    presenter: RetainedPresenter<W>,
    in_flight: Option<Snapshot>,
    applied: u32,
    draws: u32,
}

impl<W: Write> Owner<W> {
    fn new(inbox: Inbox, writer: W) -> Self {
        let (tree, _) = Mikui::new()
            .child(Text::new(Snapshot(0).title()))
            .child(Text::new("Unrelated sibling"))
            .into_parts();
        let title = tree.get(tree.root()).unwrap().children[0];
        Self {
            tree,
            title,
            inbox,
            presenter: RetainedPresenter::new(writer),
            in_flight: None,
            applied: 0,
            draws: 0,
        }
    }

    fn receive(&mut self) -> io::Result<()> {
        if let Some(snapshot) = self.inbox.take() {
            // Generation validation belongs to this mount's local tree.
            if !matches!(
                self.tree.get(self.title).map(|node| &node.kind),
                Some(NodeKind::Text(_))
            ) {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "worker title removed",
                ));
            }
            self.tree.set_text(self.title, &snapshot.title());
            self.applied = snapshot.0;
            self.in_flight = Some(snapshot);
        }
        Ok(())
    }

    fn present(&mut self, size: (u16, u16)) -> io::Result<usize> {
        if size.0 == 0 || size.1 == 0 {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "zero viewport"));
        }
        let mut layout = Vec::new();
        let mut selectables = Vec::new();
        walk_tree_with_width(
            &self.tree,
            &mut layout,
            &mut selectables,
            ScrollWindow::default(),
            usize::from(size.0),
        );
        // This isolated adapter deliberately supports only plain body Text.
        let rows: Vec<_> = layout
            .into_iter()
            .map(|line| match line {
                Line::Body(text) => Ok(text.white()),
                Line::Spacer => Ok(String::new().white()),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected body Text",
                )),
            })
            .collect::<io::Result<_>>()?;
        let changed = self.presenter.present(size, &rows)?;
        self.draws += 1;
        self.tree.clear_dirty();
        if let Some(snapshot) = self.in_flight.take() {
            self.inbox.acknowledge(snapshot);
        }
        Ok(changed)
    }
}

#[derive(Debug)]
enum Message {
    Worker(Notice),
    Input(Event),
    InputError(io::Error),
    Stop,
}

/// The input pump's timeout only bounds its shutdown latency. It never
/// sends a tick, reads worker state, applies a snapshot, or requests a draw.
fn input_pump(sender: mpsc::Sender<Message>, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !stop.load(Ordering::Acquire) {
            let result = event::poll(Duration::from_millis(25)).and_then(|ready| {
                if ready {
                    event::read().map(Some)
                } else {
                    Ok(None)
                }
            });
            let message = match result {
                Ok(Some(input)) => Message::Input(input),
                Ok(None) => continue,
                Err(error) => {
                    let _ = sender.send(Message::InputError(error));
                    break;
                }
            };
            if sender.send(message).is_err() {
                break;
            }
        }
    })
}

struct Terminal(bool);
impl Terminal {
    fn restore(&mut self) -> io::Result<()> {
        self.0 = false;
        ConsoleRenderer::new().leave_alt_screen()
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        if self.0 {
            let _ = self.restore();
        }
    }
}

#[derive(Default)]
struct DeliveryStats {
    wakes: u32,
    idle_wakes: u32,
    keys: u32,
    resizes: u32,
    retries: u32,
}

// The same blocking owner loop is used by the terminal recipe and headless
// lifecycle tests. Geometry is a host hook, never a polling source.
fn drive<W: Write>(
    owner: &mut Owner<W>,
    receiver: &mpsc::Receiver<Message>,
    terminal_size: impl Fn() -> (u16, u16),
    permit: &mpsc::Sender<()>,
    stats: &mut DeliveryStats,
) -> io::Result<()> {
    owner.present(terminal_size())?;
    // Keep diagnostics from overwriting the owned frame during manual use.
    if !io::stderr().is_terminal() {
        eprintln!("{{\"event\":\"waiting\"}}");
    }
    permit
        .send(())
        .map_err(|_| io::Error::other("worker disconnected"))?;
    loop {
        // Sole owner wait: no timeout, idle redraw, or dirty polling.
        let waiting_since = Instant::now();
        match receiver
            .recv()
            .map_err(|_| io::Error::other("owner disconnected"))?
        {
            Message::Worker(Notice::Ready) => {
                stats.wakes += 1;
                stats.idle_wakes += u32::from(waiting_since.elapsed() >= Duration::from_millis(50));
                owner.receive()?;
                if owner.in_flight.is_some() {
                    // Retain in-flight state/dirty on failure. Bounded immediate
                    // retries need neither input nor an unrelated later wake.
                    let mut attempt = 0;
                    loop {
                        match owner.present(terminal_size()) {
                            Ok(_) => break,
                            Err(_) if attempt < 2 => {
                                attempt += 1;
                                stats.retries += 1;
                            }
                            Err(error) => return Err(error),
                        }
                    }
                }
            }
            Message::Worker(Notice::Disconnected) => {
                owner.receive()?;
                if owner.in_flight.is_some() {
                    owner.present(terminal_size())?;
                }
                break;
            }
            Message::Input(Event::Key(key)) => {
                stats.keys += 1;
                if key.kind != KeyEventKind::Release
                    && matches!(key.code, KeyCode::Esc | KeyCode::Char('q'))
                {
                    break;
                }
            }
            Message::Input(Event::Resize(columns, rows)) => {
                stats.resizes += 1;
                // Resize projects existing owner state; it never drains workers.
                owner.present((columns, rows))?;
            }
            Message::Input(_) => {}
            Message::InputError(error) => return Err(error),
            Message::Stop => break,
        }
    }
    Ok(())
}

pub fn run(no_wake: bool) -> io::Result<()> {
    let renderer = ConsoleRenderer::new();
    renderer.enter_alt_screen()?;
    let mut terminal = Terminal(true);
    let (sender, receiver) = mpsc::channel();
    let wake_sender = sender.clone();
    let (publisher, inbox) = mailbox(move |notice| {
        if no_wake && matches!(notice, Notice::Ready) {
            return Ok(());
        }
        wake_sender
            .send(Message::Worker(notice))
            .map_err(|_| Closed)
    });
    let mut owner = Owner::new(inbox, io::stdout());
    let stop_input = Arc::new(AtomicBool::new(false));
    let input = input_pump(sender.clone(), Arc::clone(&stop_input));
    let (permit, permitted) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        if permitted.recv().is_err() {
            return;
        }
        for batch in 1..=TOTAL / BATCH {
            std::thread::sleep(Duration::from_millis(120));
            for sequence in ((batch - 1) * BATCH + 1)..=batch * BATCH {
                if publisher.publish(Snapshot(sequence)).is_err() {
                    return;
                }
            }
            if publisher.wait_ack(batch * BATCH).is_err() {
                return;
            }
        }
    });
    // A one-shot watchdog exits the negative control. It never drains or draws.
    let (cancel, cancelled) = mpsc::channel();
    let watchdog = std::thread::spawn(move || {
        if cancelled.recv_timeout(Duration::from_millis(if no_wake { 700 } else { 5000 }))
            == Err(mpsc::RecvTimeoutError::Timeout)
        {
            let _ = sender.send(Message::Stop);
        }
    });
    let mut stats = DeliveryStats::default();
    let result = drive(
        &mut owner,
        &receiver,
        || renderer.size(),
        &permit,
        &mut stats,
    );
    let report = {
        let slot = owner.inbox.0.slot.lock().unwrap();
        serde_json::json!({"event": "result", "no_wake": no_wake, "accepted": slot.high_water,
            "pending": slot.pending.map(|snapshot| snapshot.0), "acknowledged": slot.acknowledged,
            "applied": owner.applied, "dirty": owner.tree.is_dirty(), "draws": owner.draws,
            "worker_wakes": stats.wakes, "idle_wakes": stats.idle_wakes, "keys": stats.keys, "resizes": stats.resizes, "retries": stats.retries})
    };
    drop(permit);
    // Close before joining: releases a worker blocked awaiting acknowledgement.
    let lifecycle = Arc::clone(&owner.inbox.0);
    drop(owner);
    stop_input.store(true, Ordering::Release);
    let _ = cancel.send(());
    let worker_joined = worker.join().is_ok();
    let input_joined = input.join().is_ok();
    let watchdog_joined = watchdog.join().is_ok();
    let closed = lifecycle.slot.lock().unwrap();
    let cleanup = terminal.restore();
    eprintln!("{report}");
    eprintln!(
        "{}",
        serde_json::json!({"event": "teardown", "worker_joined": worker_joined,
        "input_joined": input_joined, "watchdog_joined": watchdog_joined,
        "closed": closed.closed, "pending_cleared": closed.pending.is_none(),
        "publishers": closed.publishers})
    );
    result.and(cleanup)?;
    if !(worker_joined && input_joined && watchdog_joined) {
        return Err(io::Error::other("thread panicked"));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
