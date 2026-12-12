use super::*;

fn capture(name: &str, bytes: &[u8]) {
    if let Some(directory) = std::env::var_os("MIKUI_CONSOLE_WORKER_CAPTURE_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(name), bytes).unwrap();
    }
}

fn channel() -> (Publisher, Inbox, mpsc::Receiver<Notice>) {
    let (sender, receiver) = mpsc::channel();
    let (publisher, inbox) = mailbox(move |notice| sender.send(notice).map_err(|_| Closed));
    (publisher, inbox, receiver)
}

#[test]
fn real_worker_burst_coalesces_and_tracked_projection_leaves_sibling_unchanged() {
    let (publisher, inbox, notices) = channel();
    let mut owner = Owner::new(inbox, Vec::new());
    owner.present((80, 24)).unwrap();
    let sibling = owner.tree.get(owner.tree.root()).unwrap().children[1];
    let revision = owner.tree.subtree_revision(sibling);
    let worker = std::thread::spawn(move || {
        for sequence in 1..=TOTAL {
            publisher.publish(Snapshot(sequence)).unwrap();
        }
        publisher // keep sender connected until assertions finish
    });
    let publisher = worker.join().unwrap();
    assert!(matches!(notices.try_recv(), Ok(Notice::Ready)));
    assert!(notices.try_recv().is_err(), "one wake for a pending burst");
    owner.receive().unwrap();
    assert_eq!(owner.applied, TOTAL);
    assert!(owner.tree.is_dirty());
    assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, 0);
    assert_eq!(owner.present((80, 24)).unwrap(), 1);
    assert_eq!(owner.tree.subtree_revision(sibling), revision);
    assert!(!owner.tree.is_dirty());
    assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, TOTAL);
    let size = owner.presenter.get_ref().len();
    assert_eq!(owner.present((80, 24)).unwrap(), 0);
    assert_eq!(owner.presenter.get_ref().len(), size);
    publisher.publish(Snapshot(1)).unwrap();
    publisher.publish(Snapshot(TOTAL)).unwrap();
    assert!(owner.inbox.take().is_none());
    assert!(notices.try_recv().is_err());
}

#[test]
fn publication_during_output_rearms_and_old_ack_does_not_erase_newer_state() {
    struct DuringOutput {
        publish: Option<Publisher>,
    }
    impl Write for DuringOutput {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if let Some(publisher) = self.publish.take() {
                std::thread::spawn(move || publisher.publish(Snapshot(2)).unwrap())
                    .join()
                    .unwrap();
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let (publisher, inbox, notices) = channel();
    publisher.publish(Snapshot(1)).unwrap();
    let mut owner = Owner::new(
        inbox,
        DuringOutput {
            publish: Some(publisher.clone()),
        },
    );
    owner.receive().unwrap();
    owner.present((80, 24)).unwrap();
    {
        let slot = owner.inbox.0.slot.lock().unwrap();
        assert_eq!(slot.acknowledged, 1);
        assert_eq!(slot.pending, Some(Snapshot(2)));
    }
    assert_eq!(notices.try_iter().count(), 2);
    owner.receive().unwrap();
    owner.present((80, 24)).unwrap();
    assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, 2);
}

#[derive(Default)]
struct FaultOutput {
    bytes: Vec<u8>,
    partial: bool,
    flush: bool,
}
impl Write for FaultOutput {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.partial {
            if self.bytes.is_empty() {
                self.bytes.extend_from_slice(&bytes[..3]);
                return Ok(3);
            }
            self.partial = false;
            return Err(io::Error::other("partial write"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.flush) {
            Err(io::Error::other("flush"))
        } else {
            Ok(())
        }
    }
}

#[test]
fn partial_write_flush_and_zero_viewport_never_ack_and_retry_without_input() {
    for (partial, flush, size) in [
        (true, false, (80, 24)),
        (false, true, (80, 24)),
        (false, false, (0, 0)),
    ] {
        let (sender, inbox, _notices) = channel();
        sender.publish(Snapshot(1)).unwrap();
        let mut owner = Owner::new(
            inbox,
            FaultOutput {
                partial,
                flush,
                ..Default::default()
            },
        );
        owner.receive().unwrap();
        assert!(owner.present(size).is_err());
        assert!(owner.tree.is_dirty());
        assert_eq!(owner.in_flight, Some(Snapshot(1)));
        assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, 0);
        owner.present((80, 24)).unwrap();
        assert!(!owner.tree.is_dirty());
        assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, 1);
        assert!(String::from_utf8_lossy(&owner.presenter.get_ref().bytes).contains("Worker: 1/48"));
        sender.wait_ack(1).unwrap();
    }
}

#[test]
fn mounts_with_colliding_node_ids_are_isolated_and_stale_generation_is_rejected() {
    let (a, inbox_a, _notices_a) = channel();
    let (b, inbox_b, notices_b) = channel();
    let mut owner_a = Owner::new(inbox_a, Vec::new());
    let mut owner_b = Owner::new(inbox_b, Vec::new());
    assert_eq!(owner_a.title, owner_b.title);
    owner_a.present((80, 24)).unwrap();
    owner_b.present((80, 24)).unwrap();
    a.publish(Snapshot(1)).unwrap();
    owner_a.receive().unwrap();
    owner_a.present((80, 24)).unwrap();
    assert_eq!(owner_b.applied, 0);
    assert!(owner_b.inbox.take().is_none());
    assert!(notices_b.try_recv().is_err());
    owner_a.tree.remove_node(owner_a.title).unwrap();
    let replacement = owner_a
        .tree
        .push_text(
            owner_a.tree.root(),
            "replacement",
            mikui_runtime::TextVariant::Body,
            "",
        )
        .unwrap();
    assert_eq!(replacement.index(), owner_a.title.index());
    assert_ne!(replacement.generation(), owner_a.title.generation());
    a.publish(Snapshot(2)).unwrap();
    assert_eq!(
        owner_a.receive().unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert!(
        matches!(&owner_a.tree.get(replacement).unwrap().kind, NodeKind::Text(text) if text.content == "replacement")
    );
    assert_eq!(owner_a.inbox.0.slot.lock().unwrap().acknowledged, 1);
    drop(owner_a);
    assert_eq!(a.publish(Snapshot(3)), Err(Closed));
    b.publish(Snapshot(1)).unwrap();
    owner_b.receive().unwrap();
    owner_b.present((80, 24)).unwrap();
    assert_eq!(owner_b.applied, 1);
}

#[test]
fn drop_closes_pending_unblocks_ack_waiter_and_rejects_late_send() {
    let (publisher, inbox, _notices) = channel();
    publisher.publish(Snapshot(1)).unwrap();
    let waiter = publisher.clone();
    let worker = std::thread::spawn(move || waiter.wait_ack(1));
    drop(inbox);
    assert_eq!(worker.join().unwrap(), Err(Closed));
    assert_eq!(publisher.publish(Snapshot(2)), Err(Closed));
    let slot = publisher.0.slot.lock().unwrap();
    assert!(slot.pending.is_none());
    assert!(slot.closed);
}

#[test]
fn failed_wake_closes_slot_and_final_sender_disconnect_wakes_owner_once() {
    let (publisher, inbox) = mailbox(|_| Err(Closed));
    assert_eq!(publisher.publish(Snapshot(1)), Err(Closed));
    assert!(inbox.take().is_none());
    assert_eq!(publisher.publish(Snapshot(2)), Err(Closed));
    let (publisher, inbox, notices) = channel();
    let clone = publisher.clone();
    drop(publisher);
    assert!(notices.try_recv().is_err());
    clone.publish(Snapshot(1)).unwrap();
    drop(clone);
    assert!(matches!(notices.try_recv(), Ok(Notice::Ready)));
    assert!(matches!(notices.try_recv(), Ok(Notice::Disconnected)));
    assert!(notices.try_recv().is_err());
    assert_eq!(
        inbox.take(),
        Some(Snapshot(1)),
        "disconnect keeps accepted state drainable"
    );
}

#[test]
fn suppressed_notification_keeps_pending_out_of_idle_owner_tree() {
    let (publisher, inbox) = mailbox(|_| Ok(()));
    let mut owner = Owner::new(inbox, Vec::new());
    owner.present((80, 24)).unwrap();
    let initial_bytes = owner.presenter.get_ref().clone();
    let (published, publication) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        for sequence in 1..=BATCH {
            publisher.publish(Snapshot(sequence)).unwrap();
        }
        published.send(()).unwrap();
        publisher.wait_ack(BATCH)
    });
    publication.recv().unwrap();
    assert_eq!(owner.applied, 0);
    assert!(!owner.tree.is_dirty());
    assert_eq!(owner.draws, 1);
    assert_eq!(owner.presenter.get_ref(), &initial_bytes);
    {
        let slot = owner.inbox.0.slot.lock().unwrap();
        assert_eq!(slot.high_water, BATCH);
        assert_eq!(slot.pending, Some(Snapshot(BATCH)));
        assert_eq!(slot.acknowledged, 0);
    }
    drop(owner);
    assert_eq!(worker.join().unwrap(), Err(Closed));
}

#[test]
fn actual_blocking_owner_loop_wakes_from_worker_and_retries_failed_output_without_input() {
    struct Output {
        bytes: Vec<u8>,
        flushes: u32,
        fail_flush: Option<u32>,
    }
    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushes += 1;
            if self.fail_flush == Some(self.flushes) {
                Err(io::Error::other("transient flush"))
            } else {
                Ok(())
            }
        }
    }
    for fail_flush in [None, Some(2)] {
        let (sender, receiver) = mpsc::channel();
        let (publisher, inbox) =
            mailbox(move |notice| sender.send(Message::Worker(notice)).map_err(|_| Closed));
        let mut owner = Owner::new(
            inbox,
            Output {
                bytes: Vec::new(),
                flushes: 0,
                fail_flush,
            },
        );
        let (permit, permitted) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            permitted.recv().unwrap();
            for sequence in [16, 32, 48] {
                std::thread::sleep(Duration::from_millis(120));
                publisher.publish(Snapshot(sequence)).unwrap();
                publisher.wait_ack(sequence).unwrap();
            }
        });
        let mut stats = DeliveryStats::default();
        drive(&mut owner, &receiver, || (80, 24), &permit, &mut stats).unwrap();
        worker.join().unwrap();
        assert_eq!(owner.applied, TOTAL);
        assert_eq!(owner.inbox.0.slot.lock().unwrap().acknowledged, TOTAL);
        assert_eq!(stats.wakes, 3);
        assert_eq!(stats.idle_wakes, 3);
        assert_eq!(stats.keys + stats.resizes, 0);
        assert_eq!(stats.retries, u32::from(fail_flush.is_some()));
        assert_eq!(owner.draws, 4);
        assert!(!owner.tree.is_dirty());
        assert!(String::from_utf8_lossy(&owner.presenter.get_ref().bytes).contains("Worker: 48/48"));
        eprintln!("headless owner loop: wakes={}, idle={}, draws={}, retries={}, bytes={}, ack=48, worker joined",
            stats.wakes, stats.idle_wakes, owner.draws, stats.retries, owner.presenter.get_ref().bytes.len());
        capture(
            if fail_flush.is_some() {
                "retry.ansi"
            } else {
                "normal.ansi"
            },
            &owner.presenter.get_ref().bytes,
        );
    }
}

#[test]
fn actual_blocking_owner_loop_no_wake_control_exits_without_draining_or_drawing() {
    let (sender, receiver) = mpsc::channel();
    let shutdown = sender.clone();
    let (publisher, inbox) = mailbox(move |notice| {
        if matches!(notice, Notice::Ready) {
            Ok(())
        } else {
            sender.send(Message::Worker(notice)).map_err(|_| Closed)
        }
    });
    let mut owner = Owner::new(inbox, Vec::new());
    let (permit, permitted) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        permitted.recv().unwrap();
        for sequence in 1..=16 {
            publisher.publish(Snapshot(sequence)).unwrap();
        }
        std::thread::sleep(Duration::from_millis(120));
        shutdown.send(Message::Stop).unwrap();
        publisher.wait_ack(16)
    });
    let mut stats = DeliveryStats::default();
    drive(&mut owner, &receiver, || (80, 24), &permit, &mut stats).unwrap();
    assert_eq!(owner.applied, 0);
    assert_eq!(owner.draws, 1);
    assert_eq!(stats.wakes + stats.keys + stats.resizes + stats.retries, 0);
    {
        let slot = owner.inbox.0.slot.lock().unwrap();
        assert_eq!(slot.high_water, 16);
        assert_eq!(slot.pending, Some(Snapshot(16)));
        assert_eq!(slot.acknowledged, 0);
    }
    let lifecycle = Arc::clone(&owner.inbox.0);
    eprintln!("headless no-wake loop: accepted=16, pending=16, applied=0, ack=0, wakes=0, draws=1, initial_bytes={}", owner.presenter.get_ref().len());
    capture("no-wake.ansi", owner.presenter.get_ref());
    drop(owner);
    assert_eq!(worker.join().unwrap(), Err(Closed));
    let closed = lifecycle.slot.lock().unwrap();
    assert!(closed.closed);
    assert!(closed.pending.is_none());
    assert_eq!(closed.publishers, 0);
}
