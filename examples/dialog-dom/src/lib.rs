//! Standalone host demonstrating explicit application actions and reentry.
mod drawer;

use mikui_core::{
    components::{Combobox, Menubar, MenubarMenu, Mikui, Popover, TextField},
    geometry::{Point, Rect, Size},
    headless::DialogCloseReason,
    overlay::{DismissOn, OverlayEntry, OverlayStack},
};
use mikui_runtime::NodeId;
use mikui_web::{
    dialog::{WebDialog, WebDialogCloseRequest, WebDialogLayer},
    render::{dispose_windowed_collections, render_tree, WebRendererRegistry},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::Element;

#[wasm_bindgen]
pub fn mount_popover(parent: &Element) -> Result<Element, JsValue> {
    mount_popup(
        parent,
        Mikui::new().child(
            Popover::new("Show settings", "Settings")
                .child(TextField::new("Sample"))
                .child(Combobox::new("Fruit").item("Apple").item("Pear")),
        ),
    )
}

#[wasm_bindgen]
pub fn mount_menubar(parent: &Element) -> Result<Element, JsValue> {
    let destination = parent.clone();
    let app = Mikui::new().child(
        Menubar::new("Fixture commands")
            .menu(MenubarMenu::new("File").item("Open"))
            .on_select(move |_| {
                let count = destination
                    .get_attribute("data-command-count")
                    .and_then(|value| value.parse::<u32>().ok())
                    .unwrap_or(0);
                destination
                    .set_attribute("data-command-count", &(count + 1).to_string())
                    .unwrap();
            }),
    );
    mount_popup(parent, app)
}

#[wasm_bindgen]
pub fn mount_combobox(parent: &Element) -> Result<Element, JsValue> {
    let destination = parent.clone();
    let app = Mikui::new().child(
        Combobox::new("Fruit")
            .item("Apple")
            .item("Pear")
            .value(0)
            .on_select(move |index| {
                destination
                    .set_attribute("data-selection", &index.to_string())
                    .unwrap();
            }),
    );
    mount_popup(parent, app)
}

fn mount_popup(parent: &Element, app: Mikui) -> Result<Element, JsValue> {
    let (tree, _) = app.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let root = render_tree(
        &owner.borrow(),
        &parent.owner_document().unwrap(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )?;
    parent.append_child(&root)?;
    Ok(root)
}

#[wasm_bindgen]
pub fn unmount_popup(root: &Element) {
    dispose_windowed_collections(root);
    root.remove();
}

struct Recipe {
    owners: Vec<Rc<WebDialog>>,
    stack: Rc<RefCell<OverlayStack>>,
    reasons: Rc<RefCell<Vec<String>>>,
    reenter: Rc<Cell<bool>>,
}
thread_local! { static OWNER: RefCell<Option<Recipe>> = const { RefCell::new(None) }; }
#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let stack = Rc::new(RefCell::new(OverlayStack::new()));
    let mut next = 100;
    let layer = WebDialogLayer::new(&document, stack.clone(), move |_| {
        next += 1;
        NodeId::from_raw(next, 1)
    })?;
    let reasons = Rc::new(RefCell::new(Vec::new()));
    let reenter = Rc::new(Cell::new(false));
    let mut owners = Vec::new();
    for i in 0..2 {
        let content = document.get_element_by_id(&format!("content-{i}")).unwrap();
        let trigger = document
            .get_element_by_id(&format!("trigger-{i}"))
            .unwrap()
            .dyn_into()?;
        let owner = Rc::new(WebDialog::new(
            &layer,
            &format!("Edit profile {}", i + 1),
            Some("Changes stay local until you confirm."),
            content,
            Some(trigger),
        )?);
        owner
            .element()
            .set_attribute("data-fixture", &i.to_string())?;
        let weak = Rc::downgrade(&owner);
        let reasons = reasons.clone();
        let reenter = reenter.clone();
        owner.on_close(move |closed| {
            reasons.borrow_mut().push(
                match closed.reason {
                    DialogCloseReason::CloseControl(_) => "close",
                    DialogCloseReason::Cancel(_) => "cancel",
                    DialogCloseReason::Confirm(_) => "confirm",
                    DialogCloseReason::Escape => "escape",
                    DialogCloseReason::OutsidePress => "outside",
                    DialogCloseReason::Programmatic => "programmatic",
                    DialogCloseReason::Unmount => "unmount",
                }
                .into(),
            );
            if reenter.replace(false) {
                if let Some(owner) = weak.upgrade() {
                    owner.open().unwrap();
                }
            }
        });
        owners.push(owner);
    }
    OWNER.with(|slot| {
        *slot.borrow_mut() = Some(Recipe {
            owners,
            stack,
            reasons,
            reenter,
        })
    });
    Ok(())
}
fn owner(index: usize) -> Rc<WebDialog> {
    OWNER.with(|s| s.borrow().as_ref().unwrap().owners[index].clone())
}
#[wasm_bindgen]
pub fn open(index: usize) -> Result<bool, JsValue> {
    owner(index).open()
}
#[wasm_bindgen]
pub fn open_from(index: usize, id: &str) -> Result<bool, JsValue> {
    let element = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .get_element_by_id(id)
        .unwrap()
        .dyn_into()?;
    owner(index).open_from(&element)
}
#[wasm_bindgen]
pub fn close(index: usize) -> bool {
    owner(index).close()
}
#[wasm_bindgen]
pub fn generation(index: usize) -> u64 {
    owner(index).generation().unwrap_or(0)
}
#[wasm_bindgen]
pub fn is_open(index: usize) -> bool {
    owner(index).is_open()
}
#[wasm_bindgen]
pub fn request(index: usize, generation: u64, kind: &str, id: &str) -> bool {
    let request = if kind == "programmatic" {
        WebDialogCloseRequest::Programmatic
    } else {
        let element = web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .get_element_by_id(id)
            .unwrap()
            .dyn_into()
            .unwrap();
        match kind {
            "cancel" => WebDialogCloseRequest::Cancel(element),
            "confirm" => WebDialogCloseRequest::Confirm(element),
            _ => WebDialogCloseRequest::CloseControl(element),
        }
    };
    owner(index).request_close(generation, request)
}
#[wasm_bindgen]
pub fn reenter() {
    OWNER.with(|s| s.borrow().as_ref().unwrap().reenter.set(true));
}
#[wasm_bindgen]
pub fn reasons() -> String {
    OWNER.with(|s| s.borrow().as_ref().unwrap().reasons.borrow().join(","))
}
#[wasm_bindgen]
pub fn stack_len() -> usize {
    OWNER.with(|s| s.borrow().as_ref().unwrap().stack.borrow().len())
}
#[wasm_bindgen]
pub fn foreign(open: bool) {
    OWNER.with(|s| {
        let s = s.borrow();
        let r = s.as_ref().unwrap();
        let node = NodeId::from_raw(500, 0);
        if open {
            r.stack.borrow_mut().push(OverlayEntry {
                node,
                trigger: None,
                rect: Rect::new(Point::ZERO, Size::ZERO),
                owned: vec![],
                modal: true,
                dismiss: DismissOn::modal(),
            });
        } else {
            r.stack.borrow_mut().remove(node);
        }
    });
}
#[wasm_bindgen]
pub fn dispose_last() {
    let removed = OWNER.with(|s| s.borrow_mut().as_mut().unwrap().owners.pop());
    drop(removed);
}
#[wasm_bindgen]
pub fn unmount() {
    let removed = OWNER.with(|s| s.borrow_mut().take());
    drop(removed);
}
