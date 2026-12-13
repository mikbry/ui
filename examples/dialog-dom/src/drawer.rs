use mikui_core::overlay::Side;
use mikui_web::drawer::{WebDrawer, WebDrawerClosed};

use super::*;

struct Drawers {
    owners: Vec<WebDrawer>,
    dialog: WebDialog,
    stack: Rc<RefCell<OverlayStack>>,
}

thread_local! {
    static DRAWERS: RefCell<Option<Drawers>> = const { RefCell::new(None) };
    static LAST_CLOSE: Cell<Option<WebDrawerClosed>> = const { Cell::new(None) };
    static CLOSE_COUNT: Cell<u32> = const { Cell::new(0) };
}

#[wasm_bindgen]
pub fn mount_drawers() -> Result<(), JsValue> {
    let document = web_sys::window().unwrap().document().unwrap();
    let stack = Rc::new(RefCell::new(OverlayStack::new()));
    let mut next = 100;
    let layer = WebDialogLayer::new(&document, stack.clone(), move |_| {
        next += 1;
        NodeId::from_raw(next, 1)
    })?;
    let mut owners = Vec::new();
    for (name, side) in [
        ("bottom", Side::Bottom),
        ("top", Side::Top),
        ("left", Side::Left),
        ("right", Side::Right),
    ] {
        let owner = WebDrawer::new(
            &layer,
            &format!("{name} drawer"),
            Some("Drawer test content"),
            document
                .get_element_by_id(&format!("content-{name}"))
                .unwrap(),
            Some(
                document
                    .get_element_by_id(&format!("trigger-{name}"))
                    .unwrap()
                    .dyn_into()?,
            ),
            side,
            if side == Side::Left { 10_000.0 } else { 200.0 },
        )?;
        owner.on_close(|closed| {
            CLOSE_COUNT.set(CLOSE_COUNT.get() + 1);
            LAST_CLOSE.set(Some(closed));
        });
        owners.push(owner);
    }
    let dialog = WebDialog::new(
        &layer,
        "Covering dialog",
        None,
        document.create_element("div")?,
        Some(
            document
                .get_element_by_id("cover-drawer")
                .unwrap()
                .dyn_into()?,
        ),
    )?;
    dialog.element().set_attribute("data-covering-dialog", "")?;
    DRAWERS.with(|slot| {
        *slot.borrow_mut() = Some(Drawers {
            owners,
            dialog,
            stack,
        });
    });
    Ok(())
}

#[wasm_bindgen]
pub fn close_drawer(index: usize) -> bool {
    DRAWERS.with(|s| s.borrow().as_ref().unwrap().owners[index].close())
}

#[wasm_bindgen]
pub fn open_drawer(index: usize) -> Result<bool, JsValue> {
    DRAWERS.with(|s| s.borrow().as_ref().unwrap().owners[index].open())
}

#[wasm_bindgen]
pub fn open_covering_dialog() -> Result<bool, JsValue> {
    DRAWERS.with(|s| {
        let s = s.borrow();
        let drawers = s.as_ref().unwrap();
        let trigger = drawers.owners[0]
            .element()
            .query_selector("#cover-drawer")?
            .unwrap()
            .dyn_into()?;
        drawers.dialog.open_from(&trigger)
    })
}

#[wasm_bindgen]
pub fn drawer_stack_len() -> usize {
    DRAWERS.with(|s| s.borrow().as_ref().unwrap().stack.borrow().len())
}

#[wasm_bindgen]
pub fn transient_drawer_coverage() {
    DRAWERS.with(|s| {
        let s = s.borrow();
        let mut stack = s.as_ref().unwrap().stack.borrow_mut();
        let node = NodeId::from_raw(500, 0);
        stack.push(OverlayEntry {
            node,
            trigger: None,
            rect: Rect::new(Point::ZERO, Size::ZERO),
            owned: vec![],
            modal: true,
            dismiss: DismissOn::modal(),
        });
        stack.remove(node);
    });
}

#[wasm_bindgen]
pub fn drawer_closed_by_drag() -> bool {
    matches!(LAST_CLOSE.get(), Some(WebDrawerClosed::Drag { .. }))
}

#[wasm_bindgen]
pub fn drawer_close_count() -> u32 {
    CLOSE_COUNT.get()
}

#[wasm_bindgen]
pub fn drawer_close_kind() -> String {
    match LAST_CLOSE.get() {
        Some(WebDrawerClosed::Dialog(closed))
            if closed.reason == mikui_core::headless::DialogCloseReason::Programmatic =>
        {
            "programmatic"
        }
        Some(WebDrawerClosed::Dialog(closed))
            if closed.reason == mikui_core::headless::DialogCloseReason::Unmount =>
        {
            "unmount"
        }
        _ => "other",
    }
    .to_owned()
}

#[wasm_bindgen]
pub fn unmount_drawers() {
    let old = DRAWERS.with(|s| s.borrow_mut().take());
    drop(old);
}
