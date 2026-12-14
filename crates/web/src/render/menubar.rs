//! Default DOM projection of the retained Menubar Custom node.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use mikui_core::{
    components::menubar,
    geometry::{Point, Rect, Size},
    headless::{Menubar, MenubarFocus, MenubarKeyResult, MenubarSelection},
    input::Key,
    overlay::{place_anchored, Anchor, Side},
};
use mikui_runtime::{AppTree, NodeId, RuntimeCtx};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{
    Document, Element, Event, FocusEvent, HtmlElement, KeyboardEvent, Node, PointerEvent,
    ShadowRoot, ShadowRootMode,
};

use super::windowed::{listen_for_element, AttachedListener};
use crate::{dialog::claim_popup_backdrop, utils::event_path};

thread_local! { static NEXT_ID: Cell<u64> = const { Cell::new(0) }; }

struct Menu {
    trigger: HtmlElement,
    popup: HtmlElement,
    rows: Vec<HtmlElement>,
}

struct Projection {
    model: Menubar,
    menus: Vec<Menu>,
    pending_hosts: Vec<HostPress>,
}

struct HostPress {
    pointer: PointerEvent,
    listener: AttachedListener,
    window: web_sys::Window,
    handle: i32,
    _callback: Closure<dyn FnMut()>,
}

impl HostPress {
    fn hits_bar(root: &Element, pointer: &PointerEvent) -> Result<bool, JsValue> {
        let shadow = root.get_root_node().dyn_into::<ShadowRoot>()?;
        // Stable web-sys exposes integer MouseEvent getters. Pass the original
        // JS numbers straight through so a fractional hit cannot change sides.
        let hit_test = js_sys::Reflect::get(&shadow, &"elementFromPoint".into())?
            .dyn_into::<js_sys::Function>()?;
        let x = js_sys::Reflect::get(pointer, &"clientX".into())?;
        let y = js_sys::Reflect::get(pointer, &"clientY".into())?;
        let hit = hit_test.call2(&shadow, &x, &y)?;
        Ok(hit
            .dyn_ref::<Node>()
            .is_some_and(|node| root.contains(Some(node))))
    }

    fn schedule(
        root: &Element,
        projection: &Rc<RefCell<Projection>>,
        pointer: &PointerEvent,
        listener: AttachedListener,
        open: bool,
    ) -> Result<Self, JsValue> {
        // Classify once, before host handlers can move the popup. Synthetic
        // events have no reliable hit point and must use their actual path.
        let dismiss = open && pointer.is_trusted() && !Self::hits_bar(root, pointer)?;
        let window = root
            .owner_document()
            .and_then(|doc| doc.default_view())
            .ok_or_else(|| JsValue::from_str("document has no window"))?;
        let projection = Rc::downgrade(projection);
        let original = pointer.clone();
        let callback = Closure::<dyn FnMut()>::new(move || {
            let Some(projection) = projection.upgrade() else {
                return;
            };
            let mut state = projection.borrow_mut();
            if !dismiss {
                state
                    .pending_hosts
                    .retain(|press| press.pointer != original);
                return;
            }
            state.pending_hosts.clear();
            state.model.close();
            if let Err(error) = state.sync(false) {
                web_sys::console::error_1(&error);
            }
        });
        let handle = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.as_ref().unchecked_ref(),
            0,
        )?;
        Ok(Self {
            pointer: pointer.clone(),
            listener,
            window,
            handle,
            _callback: callback,
        })
    }
}

impl Drop for HostPress {
    fn drop(&mut self) {
        self.window.clear_timeout_with_handle(self.handle);
    }
}

impl Projection {
    fn sync(&mut self, focus: bool) -> Result<(), JsValue> {
        let open = self.model.open_menu();
        for (index, menu) in self.menus.iter().enumerate() {
            let expanded = open == Some(index);
            menu.trigger
                .set_tab_index(if self.model.active_menu() == Some(index) {
                    0
                } else {
                    -1
                });
            menu.trigger
                .set_attribute("aria-expanded", if expanded { "true" } else { "false" })?;
            menu.popup.set_hidden(!expanded);
        }
        self.place()?;
        if focus {
            let target = match self.model.focus_target() {
                Some(MenubarFocus::Trigger(menu)) => &self.menus[menu].trigger,
                Some(MenubarFocus::Popup(menu)) => &self.menus[menu].popup,
                Some(MenubarFocus::Item(row)) => &self.menus[row.menu].rows[row.item],
                None => return Ok(()),
            };
            target.focus()?;
        }
        Ok(())
    }

    fn place(&self) -> Result<(), JsValue> {
        let Some(index) = self.model.open_menu() else {
            return Ok(());
        };
        let menu = &self.menus[index];
        let viewport = menu
            .trigger
            .owner_document()
            .and_then(|document| document.document_element());
        let Some(viewport) = viewport else {
            return Ok(());
        };
        let anchor = menu.trigger.get_bounding_client_rect();
        let popup = menu.popup.get_bounding_client_rect();
        let size = Size::new(popup.width() as f32, popup.height() as f32);
        let width = viewport.client_width() as f32;
        let x = if menu.trigger.matches(":dir(rtl)")? {
            anchor.right() as f32 - size.width
        } else {
            anchor.left() as f32
        };
        // A virtual anchor aligns the popup's leading edge to the trigger.
        // Shared placement still handles viewport flipping and clamping.
        let rect = place_anchored(
            Anchor::Element(Rect::new(
                Point::new(x, anchor.y() as f32),
                Size::new(size.width, anchor.height() as f32),
            )),
            size,
            Side::Bottom,
            4.0,
            Size::new(width, viewport.client_height() as f32),
        );
        menu.popup
            .style()
            .set_property("left", &format!("{}px", rect.origin.x))?;
        menu.popup
            .style()
            .set_property("top", &format!("{}px", rect.origin.y))?;
        Ok(())
    }

    fn target(&self, node: &Node) -> Option<MenubarFocus> {
        for (menu, dom) in self.menus.iter().enumerate() {
            if dom.trigger.contains(Some(node)) {
                return Some(MenubarFocus::Trigger(menu));
            }
            if dom.popup.contains(Some(node)) {
                return Some(
                    match dom.rows.iter().position(|row| row.contains(Some(node))) {
                        Some(item) => MenubarFocus::Item(MenubarSelection { menu, item }),
                        None => MenubarFocus::Popup(menu),
                    },
                );
            }
        }
        None
    }

    fn handle(
        &mut self,
        root: &Element,
        event: &Event,
    ) -> Result<Option<MenubarSelection>, JsValue> {
        let target = event_path(event).find_map(|node| self.target(&node));
        let previous = self.model.open_menu();
        let mut selected = None;
        let focus = match event.type_().as_str() {
            "keydown" => {
                let Some(event) = event.dyn_ref::<KeyboardEvent>() else {
                    return Ok(None);
                };
                if target.is_none()
                    || event.is_composing()
                    || event.alt_key()
                    || event.ctrl_key()
                    || event.meta_key()
                    || event.default_prevented()
                {
                    return Ok(None);
                }
                let Some(mut key) = crate::overlay::from_dom_key_str(&event.key()) else {
                    return Ok(None);
                };
                if root.matches(":dir(rtl)")? {
                    key = match key {
                        Key::Left => Key::Right,
                        Key::Right => Key::Left,
                        key => key,
                    };
                }
                if key.is_activation() && event.repeat() {
                    event.prevent_default();
                    return Ok(None);
                }
                match self.model.key_down(&key) {
                    MenubarKeyResult::Ignored => return Ok(None),
                    MenubarKeyResult::Tab => true,
                    result => {
                        event.prevent_default();
                        event.stop_propagation();
                        if let MenubarKeyResult::Selected(selection) = result {
                            selected = Some(selection);
                        }
                        true
                    }
                }
            }
            "click" if event.default_prevented() => return Ok(None),
            "click" => match target {
                Some(MenubarFocus::Trigger(menu)) => self.model.press_trigger(menu),
                Some(MenubarFocus::Item(item)) => {
                    selected = self.model.press_item(item);
                    selected.is_some()
                }
                _ => return Ok(None),
            },
            "pointerover" => {
                if !event
                    .dyn_ref::<PointerEvent>()
                    .is_some_and(|event| event.pointer_type() == "mouse")
                {
                    return Ok(None);
                }
                match target {
                    Some(MenubarFocus::Trigger(menu)) => self.model.hover_trigger(menu),
                    Some(MenubarFocus::Item(item)) => self.model.focus_item(item),
                    _ => return Ok(None),
                }
            }
            "focusin" => {
                match target {
                    Some(MenubarFocus::Trigger(menu)) => self.model.focus_trigger(menu),
                    Some(MenubarFocus::Item(item)) => {
                        self.model.focus_item(item);
                    }
                    _ => return Ok(None),
                }
                false
            }
            "focusout" => {
                let related = event
                    .dyn_ref::<FocusEvent>()
                    .and_then(FocusEvent::related_target)
                    .and_then(|target| target.dyn_into::<Node>().ok());
                if related
                    .as_ref()
                    .is_some_and(|node| root.contains(Some(node)))
                {
                    return Ok(None);
                }
                self.model.close();
                false
            }
            "pointerdown" => {
                if target.is_some() {
                    // Click owns the focus transition. Native pointer focus on
                    // the trigger would close the active popup before click.
                    if matches!(
                        target,
                        Some(MenubarFocus::Trigger(_) | MenubarFocus::Item(_))
                    ) {
                        event.prevent_default();
                    }
                    return Ok(None);
                }
                if self.model.open_menu().is_none()
                    || event_path(event).any(|node| node.is_same_node(Some(root)))
                {
                    return Ok(None);
                }
                let backdrop = claim_popup_backdrop(event, root);
                self.model.close();
                backdrop
            }
            "blur" => {
                if self.model.open_menu().is_none() {
                    return Ok(None);
                }
                self.model.close();
                false
            }
            "scroll" | "resize" => {
                self.place()?;
                return Ok(None);
            }
            _ => return Ok(None),
        };
        // A pending dismissal belongs only to the popup that saw the press.
        if self.model.open_menu() != previous {
            self.pending_hosts.clear();
        }
        self.sync(focus)?;
        Ok(selected)
    }
}

// Document capture sees the host as the origin of a press in a closed tree.
// Follow that dispatch into the tree before deciding whether it was outside.
// The bar is detached at render time and can move between roots after mount.
fn capture_pointer(
    root: &Element,
    projection: &Rc<RefCell<Projection>>,
    event: &Event,
) -> Result<(), JsValue> {
    let Some(pointer) = event.dyn_ref::<PointerEvent>().filter(|p| p.button() == 0) else {
        return Ok(());
    };
    let Ok(mut state) = projection.try_borrow_mut() else {
        return Ok(());
    };
    let origin = event_path(event).next();
    let hidden = super::ancestor_tree_roots(root)
        .filter_map(|node| node.dyn_into::<ShadowRoot>().ok())
        .find(|shadow| {
            shadow.mode() == ShadowRootMode::Closed && shadow.host().is_same_node(origin.as_ref())
        });
    let Some(shadow) = hidden else {
        state
            .pending_hosts
            .retain(|press| press.pointer != *pointer);
        state.handle(root, event)?;
        return Ok(());
    };

    // Host capture can stop dispatch before either shadow capture or host
    // bubble. Keep a task per dispatch: Chrome can run microtasks between
    // trusted listeners, and host code can synchronously dispatch another press.
    let original = event.clone();
    let bar = root.clone();
    let owner = Rc::downgrade(projection);
    let capture = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        if event != original {
            return;
        }
        if let Some(owner) = owner.upgrade() {
            if let Err(error) = capture_pointer(&bar, &owner, &event) {
                web_sys::console::error_1(&error);
            }
        }
    });
    let listener = AttachedListener::attach(shadow.as_ref(), "pointerdown", true, capture)?;
    if let Some(press) = state
        .pending_hosts
        .iter_mut()
        .find(|press| press.pointer == *pointer)
    {
        // Another closed boundary on the same path. Keep the original hit.
        press.listener = listener;
    } else {
        let open = state.model.open_menu().is_some();
        let press = HostPress::schedule(root, projection, pointer, listener, open)?;
        state.pending_hosts.push(press);
    }
    Ok(())
}

pub(super) fn render(
    document: &Document,
    class: &str,
    id: NodeId,
    props: &serde_json::Value,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let root = document.create_element("div")?;
    root.set_class_name(&format!("mikui-menubar {class}"));
    root.set_attribute("role", "menubar")?;
    root.set_attribute("aria-label", props["label"].as_str().unwrap_or_default())?;

    let serial = NEXT_ID.with(|next| {
        let serial = next.get();
        next.set(serial + 1);
        serial
    });
    let model = menubar::model(props);
    let mut menus = Vec::new();
    for (index, menu) in model.menus().iter().enumerate() {
        let trigger: HtmlElement = document.create_element("button")?.dyn_into()?;
        trigger.set_id(&format!("mikui-menubar-{serial}-{index}-trigger"));
        trigger.set_class_name("mikui-menubar-trigger");
        trigger.set_attribute("type", "button")?;
        trigger.set_attribute("role", "menuitem")?;
        trigger.set_attribute("aria-haspopup", "menu")?;
        trigger.set_text_content(Some(menu.label()));
        if menu.is_disabled() {
            trigger.set_attribute("disabled", "")?;
            trigger.set_attribute("aria-disabled", "true")?;
        }

        let popup: HtmlElement = document.create_element("div")?.dyn_into()?;
        popup.set_id(&format!("mikui-menubar-{serial}-{index}-popup"));
        popup.set_class_name("mikui-menubar-popup");
        popup.set_attribute("role", "menu")?;
        popup.set_attribute("aria-labelledby", &trigger.id())?;
        popup.set_tab_index(-1);
        popup.style().set_property("position", "fixed")?;
        popup.style().set_property("z-index", "1000")?;
        trigger.set_attribute("aria-controls", &popup.id())?;
        root.append_child(&trigger)?;
        root.append_child(&popup)?;

        let mut rows = Vec::new();
        for item in menu.items() {
            let row: HtmlElement = document.create_element("button")?.dyn_into()?;
            row.set_class_name("mikui-menubar-item");
            row.set_attribute("type", "button")?;
            row.set_attribute("role", "menuitem")?;
            row.set_tab_index(-1);
            if item.is_disabled() {
                row.set_attribute("disabled", "")?;
                row.set_attribute("aria-disabled", "true")?;
            }
            row.set_text_content(Some(item.label()));
            popup.append_child(&row)?;
            rows.push(row);
        }
        menus.push(Menu {
            trigger,
            popup,
            rows,
        });
    }

    let mut projection = Projection {
        model,
        menus,
        pending_hosts: Vec::new(),
    };
    projection.sync(false)?;
    let projection = Rc::new(RefCell::new(projection));
    let window = document
        .default_view()
        .ok_or_else(|| JsValue::from_str("document has no window"))?;
    let pointer_root = root.clone();
    let pointer_projection = Rc::clone(&projection);
    let pointer = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        if let Err(error) = capture_pointer(&pointer_root, &pointer_projection, &event) {
            web_sys::console::error_1(&error);
        }
    });
    listen_for_element(&root, document.as_ref(), "pointerdown", true, pointer)?;
    for (target, event, capture) in [
        (root.as_ref(), "keydown", false),
        (root.as_ref(), "click", false),
        (root.as_ref(), "pointerover", false),
        (root.as_ref(), "focusin", false),
        (root.as_ref(), "focusout", false),
        (document.as_ref(), "scroll", true),
        (window.as_ref(), "resize", false),
        (window.as_ref(), "blur", false),
    ] {
        let root_target = root.clone();
        let projection = Rc::clone(&projection);
        // The eager run path drops its mount handle. Action listeners own
        // the live tree until their render scope is disposed.
        let owner = matches!(event, "click" | "keydown").then(|| Rc::clone(owner));
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let selection = {
                // Programmatic focus during projection can synchronously re-enter.
                let Ok(mut projection) = projection.try_borrow_mut() else {
                    return;
                };
                match projection.handle(&root_target, &event) {
                    Ok(selection) => selection,
                    Err(error) => {
                        web_sys::console::error_1(&error);
                        return;
                    }
                }
            };
            if let (Some(selection), Some(owner)) = (selection, owner.as_ref()) {
                dispatch(owner, id, selection);
            }
        });
        listen_for_element(&root, target, event, capture, listener)?;
    }
    Ok(root)
}

fn dispatch(owner: &RefCell<AppTree>, id: NodeId, selection: MenubarSelection) {
    let action = {
        let Ok(tree) = owner.try_borrow() else { return };
        menubar::action(&tree, id, selection).and_then(|id| tree.actions().get(id).cloned())
    };
    let Some(action) = action else { return };
    let mut ctx = RuntimeCtx::default();
    if let Ok(mut handler) = action.try_borrow_mut() {
        handler(&mut ctx);
    }
    if ctx.is_dirty() {
        if let Ok(mut tree) = owner.try_borrow_mut() {
            tree.mark_dirty();
        }
    }
    ctx.drain_emitted();
}
