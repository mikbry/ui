#![cfg(target_arch = "wasm32")]
//! The public Custom component, default DOM dispatch and retained host together.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use mikui_core::components::{Menubar, MenubarMenu};
use mikui_runtime::NodeId;
use mikui_web::{
    document,
    toast::{ToastPlacement, ToastTarget, ToastVariant, ToastViewport, WebToastViewport},
    Button, DomMount, Mikui, Text, View,
};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{
    Element, HtmlElement, KeyboardEvent, KeyboardEventInit, ShadowRootInit, ShadowRootMode,
};

wasm_bindgen_test_configure!(run_in_browser);

// The viewport reads `performance.now` and arms `setTimeout`. While a `Host`
// exists both follow a clock that only `advance` moves: a busy machine that
// ran one real timer late moved every timer armed after it, too.
#[wasm_bindgen(inline_js = "
const real = [performance.now, window.setTimeout, window.clearTimeout];
let holders = 0, now = 0, last = 0, timers = new Map();
export function hold_clock() {
    if (holders++) return;
    // Whole milliseconds, so that sums of delays are exact.
    now = 1000;
    timers.clear();
    performance.now = () => now;
    window.setTimeout = (callback, delay = 0, ...args) => {
        timers.set(--last, { due: now + Math.max(0, delay), run: () => callback(...args) });
        return last;
    };
    window.clearTimeout = id => { if (!timers.delete(id)) real[2].call(window, id); };
}
export function release_clock() {
    if (--holders) return;
    delete performance.now;
    [, window.setTimeout, window.clearTimeout] = real;
}
export function advance(ms) {
    const end = now + ms;
    for (;;) {
        const [id, next] = [...timers].sort((a, b) => a[1].due - b[1].due)[0] ?? [];
        if (!next || next.due > end) break;
        timers.delete(id);
        now = next.due;
        next.run();
    }
    now = end;
}")]
extern "C" {
    fn hold_clock();
    fn release_clock();
    fn advance(ms: f64);
}

struct Host {
    surface: Element,
    button: HtmlElement,
}

impl Host {
    fn new() -> Self {
        hold_clock();
        let doc = document();
        let body = doc.body().unwrap();
        let surface = doc.create_element("div").unwrap();
        let button: HtmlElement = doc.create_element("button").unwrap().dyn_into().unwrap();
        body.append_child(&surface).unwrap();
        body.append_child(&button).unwrap();
        Self { surface, button }
    }

    fn mount(&self, placement: ToastPlacement) -> (DomMount, NodeId, WebToastViewport) {
        self.surface.set_id("toast-surface");
        let mount = Mikui::new_in("toast-surface")
            .unwrap()
            .child(
                View::new()
                    .child(Text::new("Status"))
                    .child(Button::new("Refresh"))
                    .child(ToastViewport::new(placement)),
            )
            .mount()
            .unwrap();
        self.surface.remove_attribute("id").unwrap();
        let id = {
            let tree = mount.tree();
            let mut nodes = tree.nodes();
            nodes
                .find(|node| ToastViewport::placement(&tree, node.id) == Some(placement))
                .map(|node| node.id)
                .unwrap()
        };
        let viewport = mount.bind_toast_viewport(id, self.button.clone()).unwrap();
        (mount, id, viewport)
    }

    fn find(&self, selector: &str) -> Element {
        self.surface.query_selector(selector).unwrap().unwrap()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.button.remove();
        self.surface.remove();
        release_clock();
    }
}

#[wasm_bindgen_test]
fn normal_mount_binds_once_and_preserves_survivors_and_live_entries() {
    let host = Host::new();
    let (mount, id, viewport) = host.mount(ToastPlacement::TopRight);
    assert!(mount.bind_toast_viewport(id, host.button.clone()).is_err());
    assert!(mount
        .bind_toast_viewport(mount.tree().root(), host.button.clone())
        .is_err());
    let log = host.find("[role=log]");
    assert_eq!(log.child_element_count(), 0);
    host.button.focus().unwrap();
    let first = viewport
        .push(ToastVariant::Success, "<b>Saved</b>", None)
        .unwrap();
    let row = host.find("li");
    let entry = log.first_element_child().unwrap();
    assert_eq!(entry.text_content().unwrap(), "Success: <b>Saved</b>");
    assert!(row.query_selector("b").unwrap().is_none());
    let next = viewport.push(ToastVariant::Warning, "Later", None).unwrap();
    assert_eq!(document().active_element().unwrap(), *host.button);
    assert_eq!(row, host.find("li:last-child"));
    assert!(viewport.apply(ToastTarget::ToggleMinimise(first)).unwrap());
    assert!(viewport.apply(ToastTarget::MarkRead(first)).unwrap());
    assert!(!viewport.apply(ToastTarget::MarkRead(first)).unwrap());
    assert_eq!(viewport.stack().unwrap().unread_count(), 1);
    let parent = mount.tree().get(id).unwrap().parent.unwrap();
    let siblings = mount.tree().get(parent).unwrap().children.clone();
    assert!(mount.set_text(siblings[0], "Updated").unwrap());
    assert!(mount
        .set_button_state(siblings[1], "Reload", false)
        .unwrap());
    assert_eq!(log.child_element_count(), 2);
    assert_eq!(log.first_element_child().unwrap(), entry);
    assert_eq!(row, host.find("li:last-child"));
    assert!(viewport.apply(ToastTarget::Dismiss(first)).unwrap());
    assert!(!viewport.apply(ToastTarget::Dismiss(first)).unwrap());
    let stack = viewport.stack().unwrap();
    assert_eq!(stack.active()[0].id, next);
    assert!(stack.history()[0].read && !stack.history()[0].minimised);
    assert_eq!(log.child_element_count(), 1);
}

#[wasm_bindgen_test]
fn bounded_overflow_reveals_older_rows_without_reannouncing() {
    let host = Host::new();
    let (_mount, _, viewport) = host.mount(ToastPlacement::BottomRight);
    let ids: Vec<_> = (0..9)
        .map(|i| {
            viewport
                .push(ToastVariant::Info, format!("Row {i}"), None)
                .unwrap()
        })
        .collect();
    let stack = viewport.stack().unwrap();
    assert_eq!(stack.active().len(), 8);
    assert_eq!(stack.history()[0].id, ids[0]);
    assert!(!viewport.apply(ToastTarget::Dismiss(ids[0])).unwrap());
    let list = host.find("ol");
    let log = host.find("[role=log]");
    assert_eq!(list.child_element_count(), 3);
    assert_eq!(log.child_element_count(), 8);
    let entry = log.children().item(4).unwrap();
    assert_eq!(entry.text_content().unwrap(), "Information: Row 5");
    let survivor = host.find("li:nth-child(2)");
    assert!(viewport.apply(ToastTarget::Dismiss(ids[8])).unwrap());
    assert_eq!(host.find("li"), survivor);
    assert_eq!(
        host.find("li:last-child p").text_content().unwrap(),
        "Row 5"
    );
    assert_eq!(log.child_element_count(), 7);
    assert_eq!(log.children().item(4).unwrap(), entry);
}

#[wasm_bindgen_test]
fn same_ids_are_isolated_across_mounts_and_replacement_disposes_old_handles() {
    let a = Host::new();
    let b = Host::new();
    let (old, id, first) = a.mount(ToastPlacement::TopRight);
    let (_other, other_id, second) = b.mount(ToastPlacement::BottomRight);
    assert_eq!(id, other_id);
    let saved = first
        .push(ToastVariant::Info, "Old", Some(Duration::from_secs(60)))
        .unwrap();
    let list = a.find("ol");
    let log = a.find("[role=log]");
    let dismiss: HtmlElement = a.find("li button:last-child").unchecked_into();
    dismiss.focus().unwrap();
    let (replacement, _, fresh) = a.mount(ToastPlacement::TopRight);
    assert_eq!(document().active_element().unwrap(), *a.button);
    assert!(!list.is_connected() && !log.is_connected());
    assert_eq!(saved, fresh.push(ToastVariant::Info, "New", None).unwrap());
    assert!(first.apply(ToastTarget::Dismiss(saved)).is_err());
    assert!(old.bind_toast_viewport(id, a.button.clone()).is_err());
    drop(old);
    a.surface.append_child(&list).unwrap();
    dismiss.click();
    assert_eq!(list.child_element_count(), 1);
    assert_eq!(fresh.stack().unwrap().unread_count(), 1);
    assert_eq!(second.stack().unwrap().unread_count(), 0);
    drop(replacement);
    assert!(fresh.push(ToastVariant::Info, "Late", None).is_err());
    assert!(second.push(ToastVariant::Info, "Other", None).is_ok());
}

#[wasm_bindgen_test]
fn timed_rows_expire_by_id_and_recover_focus_without_polling() -> Result<(), JsValue> {
    let host = Host::new();
    let (_mount, _, viewport) = host.mount(ToastPlacement::TopRight);
    let long = viewport.push(ToastVariant::Info, "Long", Some(Duration::from_secs(60)))?;
    let short = viewport.push(ToastVariant::Info, "Short", Some(Duration::from_millis(50)))?;
    viewport.apply(ToastTarget::ToggleMinimise(short))?;
    host.find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .focus()?;
    advance(150.);
    assert_eq!(
        document().active_element().unwrap(),
        host.find("li button:last-child")
    );
    let stack = viewport.stack()?;
    assert_eq!(stack.history()[0].id, short);
    assert!(stack.history()[0].read && !stack.history()[0].minimised);
    assert_eq!(stack.active()[0].id, long);
    host.find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .click();
    assert_eq!(document().active_element().unwrap(), *host.button);
    assert!(viewport.stack()?.active().is_empty());
    assert_eq!(host.find("[role=log]").child_element_count(), 0);
    Ok(())
}

#[wasm_bindgen_test]
fn disposing_a_shadow_menubar_leaves_its_sibling_viewport_live() -> Result<(), JsValue> {
    let host = Host::new();
    host.surface.set_id("toast-surface");
    let mount = Mikui::new_in("toast-surface")?
        .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")))
        .child(ToastViewport::default())
        .mount()?;
    let id = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children[1]
    };
    let viewport = mount.bind_toast_viewport(id, host.button.clone())?;
    viewport.push(ToastVariant::Info, "Saved", None)?;
    let dismiss: HtmlElement = host.find("li button:last-child").dyn_into()?;
    let bar = host.find("[role=menubar]");
    let trigger: HtmlElement = host.find(".mikui-menubar-trigger").dyn_into()?;
    let popup: HtmlElement = host.find("[role=menu]").dyn_into()?;
    let panel = document().create_element("div")?;
    mount.root().append_child(&panel)?;
    panel
        .attach_shadow(&ShadowRootInit::new(ShadowRootMode::Closed))?
        .append_child(&bar)?;

    // Only the bar moved. Its outside-press listener still targets the document.
    let outside = web_sys::PointerEvent::new("pointerdown")?;
    trigger.click();
    assert!(!popup.hidden());
    dismiss.dispatch_event(&outside)?;
    assert!(popup.hidden());
    trigger.click();
    assert!(!popup.hidden());
    mikui_web::render::dispose_windowed_collections(&panel);
    dismiss.dispatch_event(&outside)?;
    assert!(!popup.hidden(), "document capture was removed");
    mikui_web::utils::window().dispatch_event(&web_sys::Event::new("blur")?)?;
    assert!(!popup.hidden(), "window listener was removed");
    trigger.click();
    assert!(!popup.hidden(), "retained trigger is inert");
    dismiss.click();
    assert!(viewport.stack()?.active().is_empty());
    Ok(())
}

#[wasm_bindgen_test]
fn two_viewports_in_one_mount_use_exact_nodes_and_independent_clocks() -> Result<(), JsValue> {
    let host = Host::new();
    host.surface.set_id("toast-surface");
    let mount = Mikui::new_in("toast-surface")?
        .child(ToastViewport::default())
        .child(ToastViewport::new(ToastPlacement::BottomRight))
        .mount()?;
    let ids = {
        let tree = mount.tree();
        tree.get(tree.root()).unwrap().children.clone()
    };
    let detached = document().create_element("button")?.dyn_into()?;
    assert!(mount.bind_toast_viewport(ids[0], detached).is_err());
    let top = mount.bind_toast_viewport(ids[0], host.button.clone())?;
    let bottom = mount.bind_toast_viewport(ids[1], host.button.clone())?;
    let saved = bottom.push(ToastVariant::Success, "Saved", None)?;
    let due = top.push(ToastVariant::Info, "Due", Some(Duration::ZERO))?;
    assert_eq!(saved, due);
    // No browser wake has run yet. The host checks expiry before routing.
    assert!(!top.apply(ToastTarget::ToggleMinimise(due))?);
    assert_eq!(top.stack()?.history()[0].id, due);
    assert!(bottom.apply(ToastTarget::ToggleMinimise(saved))?);
    assert!(bottom.stack()?.active()[0].minimised);
    assert_eq!(
        host.find(".mikui-toast-viewport:first-child ol")
            .child_element_count(),
        0
    );
    assert_eq!(
        host.find(".mikui-toast-viewport:last-child ol")
            .child_element_count(),
        1
    );
    host.surface.remove();
    assert!(bottom.apply(ToastTarget::Dismiss(saved)).is_err());
    Ok(())
}

#[wasm_bindgen_test]
fn blur_can_read_and_push_during_dismissal_and_expiry() -> Result<(), JsValue> {
    for expire in [false, true] {
        let host = Host::new();
        let (_mount, _, viewport) = host.mount(ToastPlacement::TopRight);
        let survivor = viewport.push(
            ToastVariant::Info,
            "Survivor",
            Some(Duration::from_secs(60)),
        )?;
        let dismiss = host.find("li button:last-child");
        let entry = host.find("[role=log] div");
        let removed = viewport.push(
            ToastVariant::Info,
            "Remove",
            expire.then_some(Duration::from_millis(50)),
        )?;
        let focused: HtmlElement = host.find("li button:last-child").unchecked_into();
        let pushed = Rc::new(Cell::new(None));
        let result = pushed.clone();
        let nested = viewport.clone();
        let blur = Closure::once(move || {
            assert_eq!(nested.stack().unwrap().history()[0].id, removed);
            assert!(!nested.apply(ToastTarget::Dismiss(removed)).unwrap());
            let short = Some(Duration::from_millis(80));
            let id = nested.push(ToastVariant::Info, "From blur", short).unwrap();
            assert!(nested.apply(ToastTarget::MarkRead(id)).unwrap());
            result.set(Some(id));
        });
        focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
        focused.focus()?;
        if expire {
            advance(150.);
        } else {
            focused.click();
            assert_eq!(host.find("li p").text_content().unwrap(), "From blur");
            assert_eq!(host.find("[role=log]").child_element_count(), 2);
        }
        let pushed = pushed.get().expect("blur pushed a new toast");
        advance(150.);
        let stack = viewport.stack()?;
        assert_eq!(stack.history().len(), 2);
        assert_eq!(stack.history()[0].id, pushed);
        assert_eq!(stack.history()[1].id, removed);
        assert_eq!(stack.active().len(), 1);
        assert_eq!(stack.active()[0].id, survivor);
        assert_eq!(host.find("[role=log] div"), entry);
        assert_eq!(document().active_element().unwrap(), dismiss);
        assert!(viewport.apply(ToastTarget::Dismiss(survivor))?);
    }
    Ok(())
}

#[wasm_bindgen_test]
fn blur_can_dispose_the_mount_during_a_delegated_action() -> Result<(), JsValue> {
    let host = Host::new();
    let (mount, _, viewport) = host.mount(ToastPlacement::TopRight);
    viewport.push(ToastVariant::Info, "Pending", Some(Duration::from_secs(3)))?;
    let list = host.find("ol");
    let log = host.find("[role=log]");
    let read: HtmlElement = host.find("li button").unchecked_into();
    let nested = viewport.clone();
    let blur = Closure::once(move || {
        assert_eq!(nested.stack().unwrap().unread_count(), 0);
        drop(mount);
    });
    read.set_onblur(Some(blur.as_ref().unchecked_ref()));
    read.focus()?;
    read.click();
    assert!(viewport.stack().is_err());
    assert!(!list.is_connected() && !log.is_connected());
    assert_eq!(host.surface.child_element_count(), 0);
    assert_ne!(document().active_element().unwrap(), *host.button);
    Ok(())
}

#[wasm_bindgen_test]
fn replacing_a_mount_disposes_a_viewport_created_during_focus_return() -> Result<(), JsValue> {
    let host = Rc::new(Host::new());
    let (_old, _, first) = host.mount(ToastPlacement::TopRight);
    first.push(ToastVariant::Info, "Old", None)?;
    host.find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .focus()?;
    let replacement = Rc::new(RefCell::new(None));
    let nested = replacement.clone();
    let inner = host.clone();
    let focus = Closure::once(move || {
        let (mount, _, viewport) = inner.mount(ToastPlacement::BottomRight);
        viewport
            .push(ToastVariant::Info, "Nested", Some(Duration::from_secs(3)))
            .unwrap();
        nested.replace(Some((mount, viewport, inner.find("ol"))));
    });
    host.button
        .set_onfocus(Some(focus.as_ref().unchecked_ref()));
    let (outer, _, fresh) = host.mount(ToastPlacement::TopRight);
    host.button.set_onfocus(None);
    let (mount, viewport, list) = replacement.take().unwrap();
    assert_eq!(host.surface.child_element_count(), 1);
    assert_eq!(host.surface.first_element_child().unwrap(), *outer.root());
    assert!(first.stack().is_err());
    assert!(!list.is_connected());
    // Reconnect saved DOM while retaining the inner DomMount. Disconnection
    // alone would mask leaked listeners and a still-upgradable viewport.
    host.surface.append_child(mount.root())?;
    host.surface.append_child(&list)?;
    assert!(viewport.stack().is_err());
    list.query_selector("button:last-child")?
        .unwrap()
        .unchecked_into::<HtmlElement>()
        .click();
    assert_eq!(list.child_element_count(), 1);
    drop(mount);
    assert!(fresh.push(ToastVariant::Info, "Fresh", None).is_ok());
    Ok(())
}

#[wasm_bindgen_test]
fn blur_mounts_survive_only_on_the_live_surface() -> Result<(), JsValue> {
    for (at_root, drop_owner) in [(false, false), (true, false), (false, true)] {
        let outer = Rc::new(Host::new());
        let child = Rc::new(Host::new());
        outer.surface.set_id("clear-host");
        let renderer = mikui_web::WebRenderer::new("clear-host")?;
        let owner = drop_owner.then(|| outer.mount(ToastPlacement::TopRight).0);
        let parent = owner.as_ref().map_or(&outer.surface, DomMount::root);
        parent.append_child(&child.surface)?;
        let focused: HtmlElement = document().create_element("button")?.dyn_into()?;
        child.surface.append_child(&focused)?;
        let surface = if at_root {
            outer.clone()
        } else {
            child.clone()
        };
        let saved = Rc::new(RefCell::new(None));
        let result = saved.clone();
        let blur = Closure::once(move || {
            let (mount, id, viewport) = surface.mount(ToastPlacement::TopRight);
            viewport
                .push(ToastVariant::Info, "Timed", Some(Duration::from_millis(50)))
                .unwrap();
            let list = surface.find("ol");
            let log = surface.find("[role=log]");
            result.replace(Some((mount, id, viewport, list, log)));
        });
        focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
        focused.focus()?;
        if let Some(owner) = owner {
            drop(owner);
        } else {
            renderer.clear();
        }
        let (mount, id, viewport, list, log) = saved.take().expect("removeChild dispatched blur");
        assert!(!child.surface.is_connected());
        assert_eq!(list.is_connected(), at_root);
        assert_eq!(log.is_connected(), at_root);
        advance(150.);
        if at_root {
            assert_eq!(viewport.stack()?.history().len(), 1);
            viewport.push(ToastVariant::Success, "Live", None)?;
            outer
                .find("li button:last-child")
                .unchecked_into::<HtmlElement>()
                .click();
            assert!(viewport.stack()?.active().is_empty());
        } else {
            // A leaked timeout mutates even detached rows. Reconnect everything
            // while retaining the mount to expose stale handles and listeners.
            assert_eq!(list.child_element_count(), 1);
            assert!(list.parent_element().is_none() && log.parent_element().is_none());
            outer.surface.append_child(&child.surface)?;
            child.surface.append_child(&list)?;
            child.surface.append_child(&log)?;
            assert!(mount.root().is_connected());
            assert!(viewport.stack().is_err());
            assert!(viewport.push(ToastVariant::Info, "Stale", None).is_err());
            assert!(mount.bind_toast_viewport(id, child.button.clone()).is_err());
            child
                .find("li button:last-child")
                .unchecked_into::<HtmlElement>()
                .click();
            assert_eq!(list.child_element_count(), 1);
            assert_eq!(log.child_element_count(), 1);
        }
    }
    Ok(())
}

#[wasm_bindgen_test]
fn clear_retires_a_later_child_detached_by_blur() -> Result<(), JsValue> {
    let outer = Host::new();
    outer.surface.set_id("clear-host");
    let renderer = mikui_web::WebRenderer::new("clear-host")?;
    let focused: HtmlElement = document().create_element("button")?.dyn_into()?;
    outer.surface.append_child(&focused)?;
    let child = Host::new();
    outer.surface.append_child(&child.surface)?;
    let (mount, _, viewport) = child.mount(ToastPlacement::TopRight);
    let list = child.find("ol");
    let departing = child.surface.clone();
    let detached = document().create_element("div")?;
    let target = detached.clone();
    let blur = Closure::once(move |event: web_sys::FocusEvent| {
        assert!(event.is_trusted());
        target.append_child(&departing).unwrap();
    });
    focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
    focused.focus()?;
    renderer.clear();

    assert!(detached.contains(Some(&child.surface)));
    outer.surface.append_child(&detached)?;
    assert!(mount.root().is_connected());
    assert!(!list.is_connected());
    assert!(viewport.stack().is_err());
    Ok(())
}

#[wasm_bindgen_test]
fn clear_preserves_toasts_in_the_root_shadow_tree() -> Result<(), JsValue> {
    for mode in [ShadowRootMode::Open, ShadowRootMode::Closed] {
        let outer = Host::new();
        outer.surface.set_id("shadow-outer");
        let renderer = mikui_web::WebRenderer::new("shadow-outer")?;
        let (departing, _, old) = outer.mount(ToastPlacement::TopRight);
        let shadow = outer.surface.attach_shadow(&ShadowRootInit::new(mode))?;
        let child = Host::new();
        let (mount, _, viewport) = child.mount(ToastPlacement::BottomRight);
        shadow.append_child(&child.surface)?;
        let list: HtmlElement = child.find("ol").unchecked_into();
        list.show_popover()?;
        let log = child.find("[role=log]");
        viewport.push(ToastVariant::Info, "Persistent", None)?;
        let dismiss: HtmlElement = child.find("li button:last-child").unchecked_into();
        let timed = viewport.push(ToastVariant::Info, "Timed", Some(Duration::from_millis(50)))?;
        dismiss.focus()?;

        renderer.clear();
        assert!(!departing.root().is_connected());
        assert!(old.stack().is_err());
        assert!(mount.root().is_connected());
        assert!(list.is_connected() && log.is_connected() && dismiss.is_connected());
        assert_eq!(shadow.active_element().unwrap(), *dismiss);
        assert_eq!(viewport.stack()?.active().len(), 2);

        advance(150.);
        assert_eq!(viewport.stack()?.history()[0].id, timed);
        assert_eq!(list.child_element_count(), 1);
        assert_eq!(log.child_element_count(), 1);
        dismiss.click();
        assert!(viewport.stack()?.active().is_empty());
        assert_eq!(list.child_element_count(), 0);
        assert_eq!(log.child_element_count(), 0);
    }
    Ok(())
}

// Resolve by ID while the surface is still visible to document lookup.
fn prepare_shadow_mount(child: &Host) -> impl FnOnce() -> (DomMount, NodeId, WebToastViewport) {
    child.surface.set_id("shadow-child");
    let app = Mikui::new_in("shadow-child")
        .unwrap()
        .child(ToastViewport::default());
    let button = child.button.clone();
    move || {
        let mount = app.mount().unwrap();
        let id = {
            let tree = mount.tree();
            tree.get(tree.root()).unwrap().children[0]
        };
        let viewport = mount.bind_toast_viewport(id, button).unwrap();
        (mount, id, viewport)
    }
}

enum BlurSource {
    EarlierRemoval,
    EarlierDisposal,
    OwnDisposal,
}

fn check_reparented_toast(mode: ShadowRootMode, source: BlurSource) -> Result<(), JsValue> {
    let outer = Host::new();
    outer.surface.set_id("clear-host");
    let renderer = mikui_web::WebRenderer::new("clear-host")?;
    let shadow = outer.surface.attach_shadow(&ShadowRootInit::new(mode))?;
    shadow.append_child(&document().create_element("slot")?.into())?;
    let child = Host::new();
    let mount_toast = prepare_shadow_mount(&child);
    let owner = match source {
        BlurSource::EarlierRemoval => None,
        _ => Some(outer.mount(ToastPlacement::TopRight)),
    };
    let focused: HtmlElement = if let Some((_, _, old)) = &owner {
        old.push(ToastVariant::Info, "Departing", None)?;
        outer.find("li button:last-child").unchecked_into()
    } else {
        let button = document().create_element("button")?;
        outer.surface.append_child(&button)?;
        button.unchecked_into()
    };
    let moving = if matches!(source, BlurSource::OwnDisposal) {
        let wrapper = owner.as_ref().unwrap().0.root();
        wrapper.append_child(&child.surface)?;
        wrapper.clone()
    } else {
        outer.surface.append_child(&child.surface)?;
        child.surface.clone()
    };
    let saved = Rc::new(RefCell::new(None));
    let result = saved.clone();
    let destination = shadow.clone();
    let blur = Closure::once(move |event: web_sys::FocusEvent| {
        assert!(event.is_trusted());
        destination.append_child(&moving).unwrap();
        let (mount, _, viewport) = mount_toast();
        viewport
            .push(ToastVariant::Info, "Persistent", None)
            .unwrap();
        let timed = viewport
            .push(ToastVariant::Info, "Timed", Some(Duration::from_millis(50)))
            .unwrap();
        result.replace(Some((mount, viewport, timed)));
    });
    focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
    focused.focus()?;
    renderer.clear();

    let (mount, viewport, timed) = saved.take().expect("clear dispatched blur");
    assert!(!outer.surface.has_child_nodes());
    assert!(shadow.contains(Some(mount.root())) && mount.root().is_connected());
    assert_eq!(viewport.stack()?.active().len(), 2);
    let log = child.find("[role=log]");
    let minimise: HtmlElement = child
        .find("li:last-child button:nth-of-type(2)")
        .unchecked_into();
    let dismiss: HtmlElement = child
        .find("li:last-child button:last-child")
        .unchecked_into();
    child
        .find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .focus()?;
    advance(150.);
    assert_eq!(viewport.stack()?.history()[0].id, timed);
    assert_eq!(log.child_element_count(), 1);
    assert_eq!(shadow.active_element().unwrap(), *dismiss);
    minimise.click();
    assert!(viewport.stack()?.active()[0].minimised);
    let init = KeyboardEventInit::new();
    init.set_key("Escape");
    init.set_bubbles(true);
    init.set_cancelable(true);
    let escape = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)?;
    dismiss.dispatch_event(&escape)?;
    assert!(escape.default_prevented());
    assert!(viewport.stack()?.active().is_empty());
    assert_eq!(document().active_element().unwrap(), *child.button);
    assert_eq!(log.child_element_count(), 0);
    Ok(())
}

#[wasm_bindgen_test]
fn clear_preserves_toasts_moved_by_removal_blur() -> Result<(), JsValue> {
    for mode in [ShadowRootMode::Open, ShadowRootMode::Closed] {
        check_reparented_toast(mode, BlurSource::EarlierRemoval)?;
    }
    Ok(())
}

#[wasm_bindgen_test]
fn clear_preserves_toasts_moved_by_disposal_blur() -> Result<(), JsValue> {
    for mode in [ShadowRootMode::Open, ShadowRootMode::Closed] {
        check_reparented_toast(mode, BlurSource::EarlierDisposal)?;
        check_reparented_toast(mode, BlurSource::OwnDisposal)?;
    }
    Ok(())
}

fn check_shadow_retirement(
    modes: &[ShadowRootMode],
    during_blur: bool,
    drop_owner: bool,
) -> Result<(), JsValue> {
    let outer = Host::new();
    outer.surface.set_id("shadow-outer");
    let renderer = mikui_web::WebRenderer::new("shadow-outer")?;
    let owner = drop_owner.then(|| outer.mount(ToastPlacement::TopRight).0);
    let container = document().create_element("div")?;
    owner
        .as_ref()
        .map_or(&outer.surface, DomMount::root)
        .append_child(&container)?;

    let child = Rc::new(Host::new());
    let prepare = prepare_shadow_mount(&child);
    let mut parent = container.clone();
    for &mode in modes {
        let shadow = parent.attach_shadow(&ShadowRootInit::new(mode))?;
        parent = document().create_element("div")?;
        shadow.append_child(&parent)?;
    }
    parent.append_child(&child.surface)?;
    let surface = child.clone();
    let mount_toast = move || {
        let (mount, id, viewport) = prepare();
        let timed = viewport
            .push(ToastVariant::Info, "Timed", Some(Duration::from_millis(50)))
            .unwrap();
        (
            mount,
            id,
            viewport,
            timed,
            surface.find("ol"),
            surface.find("[role=log]"),
        )
    };
    let remove = || {
        if let Some(owner) = owner {
            drop(owner);
        } else {
            renderer.clear();
        }
    };
    let (mount, id, viewport, timed, list, log) = if during_blur {
        let focused: HtmlElement = document().create_element("button")?.dyn_into()?;
        parent.append_child(&focused)?;
        let saved = Rc::new(RefCell::new(None));
        let result = saved.clone();
        let blur = Closure::once(move |event: web_sys::FocusEvent| {
            assert!(event.is_trusted());
            result.replace(Some(mount_toast()));
        });
        focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
        focused.focus()?;
        remove();
        saved
            .take()
            .expect("removing the shadow host dispatched blur")
    } else {
        let saved = mount_toast();
        child
            .find("li button:last-child")
            .unchecked_into::<HtmlElement>()
            .focus()?;
        remove();
        // The original scope must release focus before its host disconnects.
        assert_eq!(document().active_element().unwrap(), *child.button);
        saved
    };
    assert!(!container.is_connected());
    advance(150.);
    assert_eq!(list.child_element_count(), 1, "detached timer fired");
    assert!(list.parent_element().is_none() && log.parent_element().is_none());

    // Reconnect the original mount and controls so connectivity checks alone
    // cannot hide a retained scope or delegated listener.
    outer.surface.append_child(&container)?;
    let slot = child.find(".mikui-toast-viewport");
    slot.append_child(&list)?;
    slot.append_child(&log)?;
    assert!(mount.root().is_connected() && list.is_connected());
    child
        .find("li button:last-child")
        .unchecked_into::<HtmlElement>()
        .click();
    assert_eq!(list.child_element_count(), 1);
    assert_eq!(log.child_element_count(), 1);
    assert!(viewport.stack().is_err());
    assert!(viewport.apply(ToastTarget::Dismiss(timed)).is_err());
    assert!(viewport.push(ToastVariant::Info, "Stale", None).is_err());
    assert!(mount.bind_toast_viewport(id, child.button.clone()).is_err());
    Ok(())
}

#[wasm_bindgen_test]
fn shadow_host_removal_retires_existing_toast_scopes() -> Result<(), JsValue> {
    use ShadowRootMode::{Closed, Open};
    check_shadow_retirement(&[Open], false, false)?;
    check_shadow_retirement(&[Closed, Open], false, true)
}

#[wasm_bindgen_test]
fn shadow_host_removal_retires_toast_scopes_created_by_blur() -> Result<(), JsValue> {
    use ShadowRootMode::{Closed, Open};
    check_shadow_retirement(&[Closed], true, false)?;
    check_shadow_retirement(&[Open, Closed], true, true)
}

#[wasm_bindgen_test]
fn shadow_blur_reenters_dismissal_and_expiry_and_recovers_focus() -> Result<(), JsValue> {
    for mode in [ShadowRootMode::Open, ShadowRootMode::Closed] {
        let host = Host::new();
        let (_mount, _, viewport) = host.mount(ToastPlacement::TopRight);
        let container = document().create_element("div")?;
        document().body().unwrap().append_child(&container)?;
        let shadow = container.attach_shadow(&ShadowRootInit::new(mode))?;
        shadow.append_child(&host.surface)?;
        host.find("ol")
            .unchecked_into::<HtmlElement>()
            .show_popover()?;
        let survivor = viewport.push(ToastVariant::Info, "Survivor", None)?;
        let dismiss: HtmlElement = host.find("li button:last-child").unchecked_into();
        let expire = mode == ShadowRootMode::Closed;
        let removed = viewport.push(
            ToastVariant::Info,
            "Remove",
            expire.then_some(Duration::from_millis(50)),
        )?;
        let focused: HtmlElement = host.find("li button:last-child").unchecked_into();
        let nested = viewport.clone();
        let blur = Closure::once(move || {
            assert_eq!(nested.stack().unwrap().history()[0].id, removed);
            nested
                .push(ToastVariant::Info, "Blur", Some(Duration::from_millis(50)))
                .unwrap();
        });
        focused.set_onblur(Some(blur.as_ref().unchecked_ref()));
        focused.focus()?;
        assert_eq!(document().active_element().unwrap(), container);
        assert_eq!(shadow.active_element().unwrap(), *focused);
        if expire {
            advance(49.);
            assert!(viewport.stack()?.history().is_empty());
            advance(1.);
        } else {
            focused.click();
        }
        // The blur of the removed row pushed one that expires 50 ms later.
        assert_eq!(viewport.stack()?.history().len(), 1);
        assert_eq!(viewport.stack()?.active().len(), 2);
        advance(49.);
        assert_eq!(viewport.stack()?.history().len(), 1);
        advance(1.);
        assert_eq!(viewport.stack()?.history().len(), 2);
        assert_eq!(shadow.active_element().unwrap(), *dismiss);
        assert!(!focused.is_connected());
        focused.click();
        assert_eq!(viewport.stack()?.active()[0].id, survivor);
        dismiss.click();
        assert_eq!(document().active_element().unwrap(), *host.button);
        container.remove();
    }
    Ok(())
}

#[wasm_bindgen_test]
fn unfocused_removals_allow_synchronous_host_callbacks() -> Result<(), JsValue> {
    js_sys::Function::new_no_args(
        "customElements.define('toast-removal-probe', class extends HTMLElement {
            disconnectedCallback() { this.dispatchEvent(new Event('retired')); }
        });",
    )
    .call0(&JsValue::UNDEFINED)?;
    for selector in ["li", "[role=log] div"] {
        let host = Host::new();
        let (_mount, _, viewport) = host.mount(ToastPlacement::TopRight);
        let id = viewport.push(ToastVariant::Info, "Remove", None)?;
        let probe = document().create_element("toast-removal-probe")?;
        host.find(selector).append_child(&probe)?;
        let nested = viewport.clone();
        let retired = Closure::once(move || {
            assert!(nested.stack().unwrap().active().is_empty());
            nested
                .push(ToastVariant::Info, "Replacement", None)
                .unwrap();
        });
        probe.add_event_listener_with_callback("retired", retired.as_ref().unchecked_ref())?;
        host.button.focus()?;
        assert!(viewport.apply(ToastTarget::Dismiss(id))?);
        assert_eq!(host.find("li p").text_content().unwrap(), "Replacement");
        assert_eq!(host.find("[role=log]").child_element_count(), 1);
        assert_eq!(document().active_element().unwrap(), *host.button);
    }
    Ok(())
}
