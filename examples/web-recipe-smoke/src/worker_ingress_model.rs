//! Shared application-owned owner-thread reducer for the DOM and canvas recipes.
use mikui_runtime::{AppTree, NodeId, NodeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) completed: u32,
    pub(super) checksum: u32,
}

impl Snapshot {
    pub(super) fn title(self) -> String {
        format!("Worker: {}/48 ({:08x})", self.completed, self.checksum)
    }
}

/// Portable latest-value slot; the host serializes calls on the owner thread.
/// `true` from publish means schedule one drain, after publication. Take re-arms
/// before projection. A scheduling/projection failure closes the session.
#[derive(Default)]
pub(super) struct Inbox {
    pub(super) pending: Option<Snapshot>,
    pub(super) high_water: u32,
    closed: bool,
}

impl Inbox {
    pub(super) fn publish(&mut self, snapshot: Snapshot) -> Result<bool, &'static str> {
        if self.closed {
            return Err("ingress closed");
        }
        if snapshot.completed <= self.high_water {
            return Ok(false);
        }
        let wake = self.pending.is_none();
        self.pending = Some(snapshot);
        self.high_water = snapshot.completed;
        Ok(wake)
    }

    pub(super) fn take(&mut self) -> Option<Snapshot> {
        self.pending.take()
    }

    pub(super) fn close(&mut self) {
        self.closed = true;
        self.pending = None;
    }
}

pub(super) fn decode(payload: &str) -> Result<Vec<Snapshot>, &'static str> {
    // Both message size and batch count are bounded. The worker sends JSON
    // values, never WASM addresses, NodeIds, callbacks or shared memory.
    if payload.len() > 1024 {
        return Err("oversized progress batch");
    }
    let value: serde_json::Value = serde_json::from_str(payload).map_err(|_| "invalid JSON")?;
    let batch = value.as_array().ok_or("expected progress batch")?;
    if batch.is_empty() || batch.len() > 17 {
        return Err("invalid batch length");
    }
    batch
        .iter()
        .map(|value| {
            let pair = value
                .as_array()
                .filter(|v| v.len() == 2)
                .ok_or("expected pair")?;
            let completed = pair[0]
                .as_u64()
                .filter(|n| (1..=48).contains(n))
                .ok_or("invalid progress")?;
            let checksum = pair[1]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("invalid checksum")?;
            Ok(Snapshot {
                completed: completed as u32,
                checksum,
            })
        })
        .collect()
}

pub(super) fn project(
    tree: &mut AppTree,
    title: NodeId,
    snapshot: Snapshot,
) -> Result<String, &'static str> {
    if !tree.set_text(title, &snapshot.title()) {
        return Err("missing or stale title");
    }
    let NodeKind::Text(text) = &tree.get(title).ok_or("missing title")?.kind else {
        return Err("expected text");
    };
    Ok(text.content.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Mikui, Text};

    fn snapshot(completed: u32) -> Snapshot {
        Snapshot {
            completed,
            checksum: completed * 7,
        }
    }

    #[test]
    fn latest_value_one_wake_and_stale_rejection_after_drain() {
        let mut inbox = Inbox::default();
        for n in 1..=48 {
            assert_eq!(inbox.publish(snapshot(n)), Ok(n == 1));
        }
        assert_eq!(inbox.take(), Some(snapshot(48)));
        assert_eq!(inbox.publish(snapshot(47)), Ok(false));
        assert_eq!(inbox.publish(snapshot(48)), Ok(false));
        assert_eq!(inbox.take(), None);
    }

    #[test]
    fn take_rearms_before_projection_and_apps_are_independent() {
        let (mut a, mut b) = (Inbox::default(), Inbox::default());
        assert_eq!(a.publish(snapshot(1)), Ok(true));
        let projecting = a.take().unwrap();
        assert_eq!(a.publish(snapshot(2)), Ok(true));
        assert_eq!(a.publish(snapshot(3)), Ok(false));
        assert_eq!(b.publish(snapshot(1)), Ok(true));
        assert_eq!(projecting.completed, 1);
        assert_eq!(a.take(), Some(snapshot(3)));
        assert_eq!(b.take(), Some(snapshot(1)));
    }

    #[test]
    fn teardown_or_failed_wake_clears_pending_and_rejects_late_sends() {
        let mut inbox = Inbox::default();
        inbox.publish(snapshot(1)).unwrap();
        inbox.close();
        inbox.close();
        assert_eq!(inbox.take(), None);
        assert_eq!(inbox.publish(snapshot(2)), Err("ingress closed"));
    }

    #[test]
    fn malformed_batches_are_rejected_before_publication() {
        for invalid in [
            "null",
            "[]",
            "[[0,1]]",
            "[[49,1]]",
            "[[1,-1]]",
            "[[1,1.5]]",
            "[[1,4294967296]]",
            "[[1,2,3]]",
            "[[1,2],[2]]",
        ] {
            assert!(decode(invalid).is_err(), "{invalid}");
        }
        assert!(decode(&" ".repeat(1025)).is_err());
        assert!(decode(&format!("[{}]", vec!["[1,2]"; 18].join(","))).is_err());
        assert_eq!(decode("[[16,42],[1,7]]").unwrap().len(), 2);
    }

    #[test]
    fn projection_rejects_recycled_node_generation() {
        let (mut tree, _) = Mikui::new().child(Text::new("old")).into_parts();
        let title = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(
            project(&mut tree, title, snapshot(1)).unwrap(),
            snapshot(1).title()
        );
        tree.remove_node(title).unwrap();
        let replacement = tree
            .push_text(
                tree.root(),
                "replacement",
                mikui_runtime::TextVariant::Body,
                "",
            )
            .unwrap();
        assert_eq!(title.index(), replacement.index());
        assert_ne!(title.generation(), replacement.generation());
        assert_eq!(
            project(&mut tree, title, snapshot(2)),
            Err("missing or stale title")
        );
        let NodeKind::Text(text) = &tree.get(replacement).unwrap().kind else {
            panic!()
        };
        assert_eq!(text.content, "replacement");
    }
}
