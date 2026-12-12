//! Application-owned #272 proof. No shared store or DOM reconciliation API.
use mikui_core::components::{Button, Mikui, Text};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};

use super::worker_ingress_model::{decode, project, Inbox};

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
