//! Application-owned #272 proof. No shared store or DOM reconciliation API.
use mikui_core::components::{Button, Mikui, Text};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    completed: u32,
    checksum: u32,
}

impl Snapshot {
    fn title(self) -> String {
        format!("Worker: {}/48 ({:08x})", self.completed, self.checksum)
    }
}

/// Portable latest-value slot; the host serializes calls on the owner thread.
/// `true` from publish means schedule one drain, after publication. Take re-arms
/// before projection. A scheduling/projection failure closes the session.
#[derive(Default)]
struct Inbox {
    pending: Option<Snapshot>,
    high_water: u32,
    closed: bool,
}

impl Inbox {
    fn publish(&mut self, snapshot: Snapshot) -> Result<bool, &'static str> {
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

    fn take(&mut self) -> Option<Snapshot> {
        self.pending.take()
    }

    fn close(&mut self) {
        self.closed = true;
        self.pending = None;
    }
}

fn decode(payload: &str) -> Result<Vec<Snapshot>, &'static str> {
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

fn project(tree: &mut AppTree, title: NodeId, snapshot: Snapshot) -> Result<String, &'static str> {
    if !tree.set_text(title, &snapshot.title()) {
        return Err("missing or stale title");
    }
    let NodeKind::Text(text) = &tree.get(title).ok_or("missing title")?.kind else {
        return Err("expected text");
    };
    Ok(text.content.clone())
}

struct Session {
    inbox: Inbox,
    owner: Rc<RefCell<AppTree>>,
    title: NodeId,
    output: web_sys::Element,
    mounted: web_sys::Element,
    button: web_sys::HtmlElement,
    applied: u32,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.inbox.close();
        // The current Button renderer installs a property handler. Clear this
        // known fixture's handler before the render scope drops its Closure.
        self.button.set_onclick(None);
        // render_tree registers an owned render scope, including the button
        // listener. Release it using the existing public disposal hook.
        mikui_web::render::dispose_windowed_collections(&self.mounted);
        // Invalidate nodes AND actions before detaching output. Even a retained
        // old DOM button cannot dispatch into this disposed tree's registry.
        let mut tree = self.owner.borrow_mut();
        let children = tree.get(tree.root()).unwrap().children.clone();
        for child in children {
            tree.remove_node(child);
        }
        self.mounted.remove();
    }
}

thread_local! {
    static SESSIONS: RefCell<HashMap<u32, Session>> = RefCell::new(HashMap::new());
    static NEXT: RefCell<u32> = const { RefCell::new(0) };
}

/// Opaque main-thread session number. It is never a pointer and is not sent
/// to the worker. A remount gets a fresh number so late deliveries stay closed.
#[wasm_bindgen]
pub fn worker_ingress_mount(host_id: &str) -> Result<u32, JsValue> {
    let id = NEXT.with(|next| {
        let mut next = next.borrow_mut();
        *next = next.checked_add(1).ok_or("session numbers exhausted")?;
        Ok::<_, JsValue>(*next)
    })?;
    let document = web_sys::window().unwrap().document().unwrap();
    let host = document.get_element_by_id(host_id).ok_or("missing host")?;
    let action_host = host.clone();
    let (tree, _) = Mikui::new()
        .child(Text::new("Worker: idle").class("progress"))
        .child(Button::new("Record action").on_press(move || {
            let count = action_host
                .get_attribute("data-clicks")
                .unwrap_or_default()
                .parse::<u32>()
                .unwrap_or(0);
            action_host
                .set_attribute("data-clicks", &(count + 1).to_string())
                .unwrap();
        }))
        .into_parts();
    let title = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let mounted = mikui_web::render::render_tree(
        &owner.borrow(),
        &document,
        &mikui_web::WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )?;
    let output = mounted
        .query_selector(".progress")?
        .ok_or("missing output")?;
    let button = mounted
        .query_selector("button")?
        .ok_or("missing button")?
        .dyn_into::<web_sys::HtmlElement>()?;
    host.append_child(&mounted)?;
    owner.borrow_mut().clear_dirty();
    SESSIONS.with(|sessions| {
        sessions.borrow_mut().insert(
            id,
            Session {
                inbox: Inbox::default(),
                owner,
                title,
                output,
                mounted,
                button,
                applied: 0,
            },
        )
    });
    Ok(id)
}

#[wasm_bindgen]
pub fn worker_ingress_receive(id: u32, payload: &str) -> Result<bool, JsValue> {
    let batch = decode(payload).map_err(JsValue::from_str)?;
    SESSIONS.with(|sessions| {
        let mut sessions = sessions.borrow_mut();
        let session = sessions.get_mut(&id).ok_or("ingress closed")?;
        let mut wake = false;
        for snapshot in batch {
            wake |= session.inbox.publish(snapshot).map_err(JsValue::from_str)?;
        }
        Ok(wake)
    })
}

#[wasm_bindgen]
pub fn worker_ingress_drain(id: u32) -> Result<(), JsValue> {
    SESSIONS.with(|sessions| {
        let mut sessions = sessions.borrow_mut();
        let session = sessions.get_mut(&id).ok_or("ingress closed")?;
        if let Some(snapshot) = session.inbox.take() {
            // A narrow plain-text projection over one known rendered element.
            // This does not claim general retained DOM reconciliation (#296).
            let text = project(&mut session.owner.borrow_mut(), session.title, snapshot)
                .map_err(JsValue::from_str)?;
            session.output.set_text_content(Some(&text));
            // This fixture has exactly one tree mutation path. Acknowledge
            // only after its complete plain-text output has been applied.
            session.owner.borrow_mut().clear_dirty();
            session.applied += 1;
        }
        Ok(())
    })
}

/// Read the live Rust tree for browser assertions, independently of DOM output.
#[wasm_bindgen]
pub fn worker_ingress_state(id: u32) -> Result<String, JsValue> {
    SESSIONS.with(|sessions| {
        let sessions = sessions.borrow();
        let session = sessions.get(&id).ok_or("ingress closed")?;
        let tree = session.owner.borrow();
        let NodeKind::Text(text) = &tree.get(session.title).ok_or("missing title")?.kind else {
            return Err("expected text".into());
        };
        let action = tree
            .nodes()
            .find_map(|node| match &node.kind {
                NodeKind::Button(button) => button.on_press,
                _ => None,
            })
            .ok_or("missing action")?;
        Ok(
            serde_json::json!({"title": text.content, "applied":session.applied,
            "pending":session.inbox.pending.is_some(), "highWater":session.inbox.high_water,
            "action":[action.index(), action.generation()], "dirty":tree.is_dirty()})
            .to_string(),
        )
    })
}

#[wasm_bindgen]
pub fn worker_ingress_dispose(id: u32) {
    SESSIONS.with(|sessions| sessions.borrow_mut().remove(&id));
}

#[cfg(test)]
mod tests {
    use super::*;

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
