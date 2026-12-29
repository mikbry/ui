#![cfg(target_arch = "wasm32")]

use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::Rc,
};

use mikui_core::components::{
    Accordion, AccordionItem, AlertDialog, Button, Collapsible, Drawer, HoverCard, Mikui,
    RadioGroup, ScrollArea, Table, TableCell, TableRow, Text, View,
};
use mikui_web::render::{
    dispose_windowed_collections, refresh_windowed_collections, render_tree, WebRendererRegistry,
};
use mikui_web::utils::{document, window};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;
use web_sys::{Event, HtmlElement, KeyboardEvent, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

async fn next_frame() {
    JsFuture::from(js_sys::Promise::new(&mut |resolve, _| {
        window().request_animation_frame(&resolve).unwrap();
    }))
    .await
    .unwrap();
}

#[wasm_bindgen_test]
async fn issue_275_browser_keeps_the_native_extent_and_reuses_dom_rows() {
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    let last_clicked = Rc::new(Cell::new(None));
    let clicks = Rc::clone(&last_clicked);
    let core = Mikui::new().child(ScrollArea::windowed(
        10_000,
        NonZeroU32::new(24).unwrap(),
        move |index| {
            count.set(count.get() + 1);
            let clicks = Rc::clone(&clicks);
            Button::new(format!("Row {index}"))
                .class("row")
                .on_press(move || clicks.set(Some(index)))
        },
    ));
    let (tree, _) = core.into_parts();
    let area_id = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    let area: HtmlElement = wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap()
        .dyn_into()
        .unwrap();
    area.set_attribute(
        "style",
        "box-sizing:border-box;height:100px;width:320px;overflow-y:auto;padding:4px 0",
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();

    next_frame().await;
    next_frame().await;
    assert_eq!(area.scroll_height(), 240_008);
    assert_eq!(calls.get(), 6);
    let initial_owners = Rc::strong_count(&owner);
    let retained = area.query_selector_all(".row").unwrap().item(2).unwrap();

    area.set_scroll_top(24);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert_eq!(calls.get(), 7);
    let next = area.query_selector_all(".row").unwrap().item(2).unwrap();
    assert!(retained.is_same_node(Some(&next)));
    next.dyn_into::<HtmlElement>().unwrap().click();
    assert_eq!(last_clicked.get(), Some(2));

    area.set_scroll_top(i32::MAX);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert_eq!(
        area.scroll_top(),
        area.scroll_height() - area.client_height()
    );
    let last = area.query_selector_all(".row").unwrap();
    assert_eq!(last.length(), 6);
    assert_eq!(
        last.item(5).unwrap().text_content().as_deref(),
        Some("Row 9999")
    );
    assert_eq!(calls.get(), 13);
    assert_eq!(Rc::strong_count(&owner), initial_owners);

    area.style().set_property("height", "148px").unwrap();
    next_frame().await;
    next_frame().await;
    assert_eq!(area.query_selector_all(".row").unwrap().length(), 8);
    assert_eq!(calls.get(), 15);

    owner.borrow_mut().set_windowed_count(area_id, 3);
    refresh_windowed_collections(&owner).unwrap();
    assert_eq!(area.scroll_top(), 0);
    assert_eq!(area.query_selector_all(".row").unwrap().length(), 3);
    assert_eq!(
        area.query_selector_all(".row")
            .unwrap()
            .item(2)
            .unwrap()
            .text_content()
            .as_deref(),
        Some("Row 2")
    );
    wrapper.remove();
}

#[wasm_bindgen_test]
fn issue_275_dispose_releases_a_never_mounted_collection() {
    let core = Mikui::new().child(ScrollArea::windowed(
        100,
        NonZeroU32::new(24).unwrap(),
        |_| Text::new("Row"),
    ));
    let (tree, _) = core.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    let weak = Rc::downgrade(&owner);
    drop(owner);
    assert!(!wrapper.is_connected());
    dispose_windowed_collections(&wrapper);
    drop(wrapper);
    assert!(weak.upgrade().is_none());
}

#[wasm_bindgen_test]
fn issue_275_dispose_releases_nested_tables_before_the_first_resize_callback() {
    let table = || Table::new().row(TableRow::new().cell(TableCell::text("Cell")));
    let core = Mikui::new().child(View::new().child(table()).child(
        ScrollArea::windowed(4, NonZeroU32::new(32).unwrap(), move |_| table()).class("h-24"),
    ));
    let (tree, _) = core.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();
    refresh_windowed_collections(&owner).unwrap();
    assert!(wrapper.query_selector_all("table").unwrap().length() > 1);
    wrapper.remove();
    let weak = Rc::downgrade(&owner);
    drop(owner);
    assert!(weak.upgrade().is_some());
    dispose_windowed_collections(&wrapper);
    assert!(weak.upgrade().is_none());
}

#[wasm_bindgen_test]
fn detached_shadow_host_releases_collection_and_table_subscriptions() {
    use web_sys::{ShadowRootInit, ShadowRootMode};

    let core = Mikui::new()
        .child(ScrollArea::windowed(
            4,
            NonZeroU32::new(32).unwrap(),
            |_| Text::new("Row"),
        ))
        .child(Table::new().row(TableRow::new().cell(TableCell::text("Cell"))));
    let (wrapper, owner) = mount_windowed(core);
    let host = document().create_element("div").unwrap();
    let shadow = host
        .attach_shadow(&ShadowRootInit::new(ShadowRootMode::Closed))
        .unwrap();
    shadow.append_child(&wrapper).unwrap();
    let weak = Rc::downgrade(&owner);
    drop(owner);
    assert!(weak.upgrade().is_some());
    dispose_windowed_collections(&host);
    assert!(weak.upgrade().is_none());
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn issue_275_mount_radios() -> web_sys::Element {
    let core = Mikui::new().child(
        ScrollArea::windowed(80, NonZeroU32::new(24).unwrap(), |index| {
            let row = View::new();
            if matches!(index, 0 | 79) {
                row.child(
                    RadioGroup::new()
                        .option("First")
                        .option(format!("Row {index}"))
                        .option("Last")
                        .selected(1),
                )
            } else {
                row.child(Text::new("Text only"))
            }
        })
        .with_focusable_rows([0, 79]),
    );
    let (tree, _) = core.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap()
        .set_attribute("style", "height:96px;width:320px;overflow-y:auto")
        .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();
    refresh_windowed_collections(&owner).unwrap();
    wrapper
}

#[cfg(feature = "webgpu")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn issue_275_mount_canvas(
    canvas: web_sys::HtmlCanvasElement,
) -> Result<(), wasm_bindgen::JsValue> {
    use mikui_core::components::{Checkbox, LowerToTree, LoweringRegistry};
    use mikui_graphics::{
        WgpuRenderCtx, WgpuRenderOutcome, WgpuRenderable, WgpuRendererRegistry, WgpuTheme,
    };
    use mikui_runtime::{Node, WindowedRows};

    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&info.to_string().into());
    }));

    struct HideChildren;
    impl WgpuRenderable for HideChildren {
        fn type_name(&self) -> &str {
            "hide_children"
        }

        fn render(
            &self,
            _: &Node,
            _: &serde_json::Value,
            _: &mut WgpuRenderCtx<'_>,
        ) -> Result<WgpuRenderOutcome, mikui_core::error::MikuiError> {
            Ok(WgpuRenderOutcome::ChildrenHandled)
        }
    }

    let mut core = Mikui::new().child(ScrollArea::new().class("h-24"));
    let tree = core.tree_mut();
    let area = tree.get(tree.root()).unwrap().children[0];
    // Keep the handle outside the row factory so the tree cannot own itself.
    thread_local! {
        static HANDLE: RefCell<Option<mikui_web::canvas::CanvasHandle>> = const { RefCell::new(None) };
    }
    struct ReadCanvas(web_sys::HtmlCanvasElement, usize);
    impl Drop for ReadCanvas {
        fn drop(&mut self) {
            HANDLE.with_borrow(|handle| {
                // This read panics if a probe or scene walk still borrows the app.
                let _ = handle.as_ref().unwrap().active_render_mode();
            });
            self.0
                .set_attribute(&format!("data-retired-{}", self.1), "yes")
                .unwrap();
        }
    }

    let marker = canvas.clone();
    let lowering = LoweringRegistry::with_defaults();
    tree.install_windowed_rows(
        area,
        WindowedRows {
            count: 120,
            row_height: NonZeroU32::new(32).unwrap(),
        },
        move |tree, row, index| {
            // Rows 10 and 11 are outside every painted window. The failed
            // probe must retire before the next candidate starts.
            if index == 11 {
                assert!(marker.has_attribute("data-retired-10"));
            }
            let capture = ReadCanvas(marker.clone(), index);
            tree.actions_mut().register_local(move |_| {
                let _ = &capture;
            });
            if index == 10 {
                return Err(mikui_runtime::ClassParseError::UnknownToken("probe".into()));
            }
            let parent = match index {
                0 | 76 => row,
                20 | 50 | 108 => {
                    tree.push_custom(row, "hide_children", serde_json::Value::Null, "")?
                }
                _ => return Ok(()),
            };
            let marker = marker.clone();
            Checkbox::new()
                .on_change(move |_| {
                    marker
                        .set_attribute("data-activated-row", &index.to_string())
                        .unwrap();
                })
                .lower_to_tree(tree, parent, &lowering)?;
            Ok(())
        },
    );
    tree.set_windowed_focusable_rows(area, [0, 10, 11, 20, 50, 76, 108]);
    let mut registry = WgpuRendererRegistry::with_defaults();
    registry.register(HideChildren);
    let handle = mikui_web::canvas::mount(
        canvas,
        core,
        registry,
        WgpuTheme::default(),
        Box::new(mikui_text::BitmapTextSystem::new()),
        None,
        None,
        None,
    )
    .await?;
    HANDLE.set(Some(handle));
    Ok(())
}

fn dispatch_tab(reverse: bool) -> bool {
    let options = KeyboardEventInit::new();
    options.set_key("Tab");
    options.set_shift_key(reverse);
    options.set_bubbles(true);
    options.set_cancelable(true);
    let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &options).unwrap();
    document()
        .active_element()
        .unwrap()
        .dispatch_event(&event)
        .unwrap();
    event.default_prevented()
}

fn mount_windowed(core: Mikui) -> (web_sys::Element, Rc<RefCell<mikui_runtime::AppTree>>) {
    let (tree, _) = core.into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let wrapper = render_tree(
        &owner.borrow(),
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap()
        .set_attribute("style", "height:96px;width:320px;overflow-y:auto")
        .unwrap();
    document().body().unwrap().append_child(&wrapper).unwrap();
    refresh_windowed_collections(&owner).unwrap();
    (wrapper, owner)
}

#[wasm_bindgen_test]
fn windowed_empty_releases_failed_and_evicted_handlers_after_the_tree_borrow() {
    use mikui_core::components::{Combobox, Component, Empty};
    use mikui_runtime::AppTree;
    use std::rc::Weak;

    struct Unsupported;
    impl Component for Unsupported {}

    struct Probe(Weak<RefCell<AppTree>>, Rc<Cell<usize>>);
    impl Drop for Probe {
        fn drop(&mut self) {
            let owner = self.0.upgrade().unwrap();
            let tree = owner.borrow();
            let area = tree.get(tree.root()).unwrap().children[0];
            assert!(tree.mounted_windowed_rows(area).is_empty());
            self.1.set(self.1.get() + 1);
        }
    }

    let tree = Rc::new(RefCell::new(Weak::new()));
    let drops = Rc::new(Cell::new(0));
    let selections = Rc::new(RefCell::new(Vec::new()));
    let rows = {
        let tree = tree.clone();
        let drops = drops.clone();
        let selections = selections.clone();
        ScrollArea::windowed(0, NonZeroU32::new(96).unwrap(), move |_| {
            let probe = Probe(tree.borrow().clone(), drops.clone());
            let selections = selections.clone();
            let combo = Combobox::new("Filter")
                .item_disabled("Unavailable")
                .item("Available")
                .on_select(move |index| {
                    let _keep = &probe;
                    selections.borrow_mut().push(index);
                });
            let row = Empty::new("No results").content(combo);
            if drops.get() == 0 {
                row.content(Unsupported)
            } else {
                row
            }
        })
    };
    let (wrapper, owner) = mount_windowed(Mikui::new().child(rows));
    *tree.borrow_mut() = Rc::downgrade(&owner);
    let area = {
        let tree = owner.borrow();
        tree.get(tree.root()).unwrap().children[0]
    };
    owner.borrow_mut().set_windowed_count(area, 1);
    assert!(refresh_windowed_collections(&owner).is_err());
    assert_eq!(drops.get(), 1);
    assert!(owner.borrow().actions().is_empty());
    assert!(owner.borrow().mounted_windowed_rows(area).is_empty());

    refresh_windowed_collections(&owner).unwrap();
    let input = wrapper.query_selector("input").unwrap().unwrap();
    input.unchecked_ref::<HtmlElement>().focus().unwrap();
    for key in ["ArrowDown", "Enter"] {
        let init = KeyboardEventInit::new();
        init.set_key(key);
        init.set_bubbles(true);
        let event = KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        input.dispatch_event(&event).unwrap();
    }
    assert_eq!(*selections.borrow(), [1]);
    assert_eq!(drops.get(), 1);
    owner.borrow_mut().set_windowed_count(area, 0);
    refresh_windowed_collections(&owner).unwrap();
    assert_eq!(drops.get(), 2);
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

thread_local! {
    static HOVER_OWNER: RefCell<std::rc::Weak<RefCell<mikui_runtime::AppTree>>> = RefCell::default();
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn issue_275_mount_hover_cards(windowed: bool) -> web_sys::Element {
    let card = || HoverCard::new("Hover").content("Content");
    let core = if windowed {
        Mikui::new().child(ScrollArea::windowed(
            80,
            NonZeroU32::new(96).unwrap(),
            move |_| card(),
        ))
    } else {
        Mikui::new().child(card())
    };
    let (wrapper, owner) = mount_windowed(core);
    HOVER_OWNER.with(|slot| *slot.borrow_mut() = Rc::downgrade(&owner));
    wrapper
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn issue_275_hover_tree_alive() -> bool {
    HOVER_OWNER.with(|slot| slot.borrow().upgrade().is_some())
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn issue_275_dispose(root: &web_sys::Element) {
    dispose_windowed_collections(root);
}

#[wasm_bindgen_test]
fn issue_275_lazy_hover_listeners_release_on_eviction_and_scope_disposal() {
    for windowed in [true, false] {
        for focus in [false, true] {
            let wrapper = issue_275_mount_hover_cards(windowed);
            let owner = HOVER_OWNER.with(|slot| slot.borrow().upgrade().unwrap());
            let baseline = Rc::strong_count(&owner);
            let interact = || {
                let trigger = wrapper
                    .query_selector(".hover-card-trigger")
                    .unwrap()
                    .unwrap();
                if focus {
                    trigger.unchecked_ref::<HtmlElement>().focus().unwrap();
                } else {
                    trigger
                        .dispatch_event(&Event::new("mouseenter").unwrap())
                        .unwrap();
                }
                let content = trigger.next_element_sibling().unwrap();
                content
                    .dispatch_event(&Event::new("mouseenter").unwrap())
                    .unwrap();
                content
                    .dispatch_event(&Event::new("mouseleave").unwrap())
                    .unwrap();
                trigger
            };
            if windowed {
                let area = wrapper
                    .first_element_child()
                    .unwrap()
                    .first_element_child()
                    .unwrap();
                for top in [4000, 0, 4000, 0] {
                    let trigger = interact();
                    area.unchecked_ref::<HtmlElement>().set_scroll_top(top);
                    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
                    assert!(!trigger.is_connected());
                    // Pending timers and both lazily attached handlers must
                    // disappear with the evicted row, without another event.
                    if top == 0 {
                        assert_eq!(Rc::strong_count(&owner), baseline);
                    }
                }
            }
            interact();
            let weak = Rc::downgrade(&owner);
            drop(owner);
            dispose_windowed_collections(&wrapper);
            assert!(weak.upgrade().is_none());
            wrapper.remove();
        }
    }
}

#[wasm_bindgen::prelude::wasm_bindgen]
pub fn issue_275_mount_dialogs() -> web_sys::Element {
    mount_windowed(Mikui::new().child(ScrollArea::windowed(
        80,
        NonZeroU32::new(48).unwrap(),
        |index| AlertDialog::new(format!("Row {index}")),
    )))
    .0
}

#[wasm_bindgen_test]
fn issue_275_last_mounted_dialog_owns_tab_and_survives_scroll() {
    let wrapper = issue_275_mount_dialogs();
    let area = wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap();
    let triggers = area.query_selector_all(".alert-dialog-trigger").unwrap();
    let trigger = triggers
        .item(triggers.length() - 1)
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    trigger.click();
    let cancel = document().active_element().unwrap();
    let dialog = cancel.closest("[role=alertdialog]").unwrap().unwrap();
    let action = dialog
        .query_selector_all("button")
        .unwrap()
        .item(1)
        .unwrap()
        .dyn_into::<HtmlElement>()
        .unwrap();
    // The trigger was rendered after the collection's document listener.
    // Starting at Action makes the forward collection gap immediately next.
    action.focus().unwrap();
    for reverse in [false, true, false, true] {
        assert!(dispatch_tab(reverse));
        assert!(dialog.contains(document().active_element().as_ref().map(AsRef::as_ref)));
        assert!(trigger.is_connected());
        assert_eq!(
            area.query_selector_all(".alert-dialog-trigger")
                .unwrap()
                .length(),
            triggers.length()
        );
    }
    area.unchecked_ref::<HtmlElement>().set_scroll_top(3000);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert!(trigger.is_connected());
    assert!(dialog.contains(document().active_element().as_ref().map(AsRef::as_ref)));
    cancel.unchecked_ref::<HtmlElement>().click();
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
    area.unchecked_ref::<HtmlElement>().set_scroll_top(3000);
    area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    assert!(!trigger.is_connected());
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn issue_275_common_controls_release_rows_on_eviction_disposal_and_remount() {
    for _ in 0..3 {
        let (wrapper, owner) = mount_windowed(Mikui::new().child(ScrollArea::windowed(
            80,
            NonZeroU32::new(96).unwrap(),
            |_| {
                View::new()
                    .child(Collapsible::new("Section").child(Text::new("Content")))
                    .child(
                        Accordion::new()
                            .item(AccordionItem::new("One").child(Text::new("One")))
                            .item(AccordionItem::new("Two").child(Text::new("Two"))),
                    )
                    .child(AlertDialog::new("Delete"))
            },
        )));
        let area = wrapper
            .first_element_child()
            .unwrap()
            .first_element_child()
            .unwrap();
        let original = area.query_selector(".disclosure-trigger").unwrap().unwrap();
        original.unchecked_ref::<HtmlElement>().click();
        assert_eq!(
            original.get_attribute("aria-expanded").as_deref(),
            Some("true")
        );
        let owners = Rc::strong_count(&owner);
        for top in [4000, 0, 4000, 0] {
            area.unchecked_ref::<HtmlElement>().set_scroll_top(top);
            area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
        }
        let remounted = area.query_selector(".disclosure-trigger").unwrap().unwrap();
        assert!(!remounted.is_same_node(Some(&original)));
        assert_eq!(Rc::strong_count(&owner), owners);
        remounted.unchecked_ref::<HtmlElement>().click();
        assert_eq!(
            remounted.get_attribute("aria-expanded").as_deref(),
            Some("true")
        );
        let weak = Rc::downgrade(&owner);
        drop(owner);
        // Explicit disposal must work immediately, without a document event
        // to make the self-detaching listeners notice their missing anchor.
        dispose_windowed_collections(&wrapper);
        assert!(weak.upgrade().is_none());
        wrapper.remove();
    }
}

#[wasm_bindgen_test]
fn issue_1279_windowed_drawer_registers_on_mount_and_releases_on_eviction() {
    use mikui_core::components::overlay::{self, Bounds};

    let (wrapper, owner) = mount_windowed(Mikui::new().child(ScrollArea::windowed(
        80,
        NonZeroU32::new(48).unwrap(),
        |index| {
            Drawer::new(
                Button::new(format!("Open {index}")),
                format!("Details {index}"),
            )
            .modal(index == 0)
            .close(Button::new("Close"))
        },
    )));
    let area = wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap();
    let scroll = |offset| {
        area.unchecked_ref::<HtmlElement>().set_scroll_top(offset);
        area.dispatch_event(&Event::new("scroll").unwrap()).unwrap();
    };
    let trigger = |label: &str| {
        let nodes = area
            .query_selector_all("[data-slot=drawer-trigger]")
            .unwrap();
        (0..nodes.length())
            .filter_map(|index| nodes.item(index)?.dyn_into::<HtmlElement>().ok())
            .find(|element| element.text_content().as_deref() == Some(label))
    };

    assert!(trigger("Open 79").is_none());
    scroll(i32::MAX);
    let original = trigger("Open 79").unwrap();
    original.click();
    let popup = area.query_selector("dialog:popover-open").unwrap().unwrap();
    assert_eq!(
        popup.get_attribute("aria-label").as_deref(),
        Some("Details 79")
    );

    scroll(0);
    assert!(!original.is_connected());
    assert!(!popup.matches(":popover-open").unwrap());
    assert!(!overlay::reconcile(
        &mut owner.borrow_mut(),
        Bounds {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0
        },
    ));

    let first = trigger("Open 0").unwrap();
    first.click();
    let modal = area.query_selector("dialog:modal").unwrap().unwrap();
    scroll(i32::MAX);
    assert!(first.is_connected());
    assert!(modal.contains(document().active_element().as_ref().map(AsRef::as_ref)));
    modal
        .query_selector("button")
        .unwrap()
        .unwrap()
        .unchecked_ref::<HtmlElement>()
        .click();
    assert_eq!(document().active_element().as_ref(), Some(first.as_ref()));

    scroll(i32::MAX);
    let remounted = trigger("Open 79").unwrap();
    assert!(!remounted.is_same_node(Some(&original)));
    remounted.click();
    assert!(area
        .query_selector("dialog:popover-open")
        .unwrap()
        .is_some());
    let weak = Rc::downgrade(&owner);
    drop(owner);
    dispose_windowed_collections(&wrapper);
    assert!(weak.upgrade().is_none());
    assert!(area
        .query_selector("dialog:popover-open")
        .unwrap()
        .is_none());
    wrapper.remove();
}

#[wasm_bindgen_test]
fn issue_1279_viewport_refresh_closes_a_hidden_modal_and_restores_visible_focus() {
    let core = Mikui::new()
        .child(
            View::new().child(Drawer::new(Button::new("Open"), "Details").dismiss_outside(false)),
        )
        .child(Button::new("Continue").on_press(|| {}));
    let (tree, _) = core.into_parts();
    let group = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();

    let group_element = wrapper.first_element_child().unwrap();
    group_element
        .query_selector("button")
        .unwrap()
        .unwrap()
        .unchecked_ref::<HtmlElement>()
        .click();
    assert!(wrapper.query_selector("dialog:modal").unwrap().is_some());

    owner.borrow_mut().set_class(group, "hidden").unwrap();
    group_element.set_attribute("hidden", "").unwrap();
    window()
        .dispatch_event(&Event::new("resize").unwrap())
        .unwrap();
    assert!(wrapper.query_selector("dialog:modal").unwrap().is_none());
    assert_eq!(document.active_element(), wrapper.last_element_child());

    owner.borrow_mut().set_class(group, "").unwrap();
    group_element.remove_attribute("hidden").unwrap();
    window()
        .dispatch_event(&Event::new("resize").unwrap())
        .unwrap();
    assert!(wrapper.query_selector("dialog:modal").unwrap().is_none());
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn issue_275_dom_radio_group_is_one_tab_stop_across_the_window() {
    let wrapper = issue_275_mount_radios();
    wrapper
        .query_selector("input:checked")
        .unwrap()
        .unwrap()
        .unchecked_ref::<HtmlElement>()
        .focus()
        .unwrap();
    for (reverse, label) in [(false, "Row 79"), (true, "Row 0"), (false, "Row 79")] {
        assert!(dispatch_tab(reverse));
        let active = document().active_element().unwrap();
        assert!(active.matches("input:checked").unwrap());
        assert_eq!(
            active.parent_element().unwrap().text_content().as_deref(),
            Some(label)
        );
    }
    assert!(!dispatch_tab(false));
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn issue_275_tab_crosses_the_dom_window_in_both_directions() {
    let core = Mikui::new()
        .child(ScrollArea::windowed(
            80,
            NonZeroU32::new(24).unwrap(),
            |index| {
                let row = View::new();
                match index {
                    0 | 79 => row.child(Button::new(format!("Row {index}")).on_press(|| {})),
                    15 => row.child(Button::new("Disabled").disabled(true).on_press(|| {})),
                    40 => row.child(Button::new("Hidden").class("hidden").on_press(|| {})),
                    _ => row.child(Text::new("Text only")),
                }
            },
        ))
        .child(Button::new("Sibling").on_press(|| {}));
    let (tree, _) = core.into_parts();
    let area_id = tree.get(tree.root()).unwrap().children[0];
    let owner = Rc::new(RefCell::new(tree));
    let document = document();
    let wrapper = render_tree(
        &owner.borrow(),
        &document,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    let area = wrapper
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap();
    area.set_attribute("style", "height:96px;width:320px;overflow-y:auto")
        .unwrap();
    document.body().unwrap().append_child(&wrapper).unwrap();
    refresh_windowed_collections(&owner).unwrap();
    area.query_selector("button")
        .unwrap()
        .unwrap()
        .unchecked_ref::<HtmlElement>()
        .focus()
        .unwrap();

    for (reverse, label) in [(false, "Row 79"), (true, "Row 0"), (false, "Row 79")] {
        assert!(dispatch_tab(reverse));
        assert_eq!(
            document.active_element().unwrap().text_content().as_deref(),
            Some(label)
        );
        assert!(owner.borrow().mounted_windowed_rows(area_id).len() <= 7);
    }
    // With no logical row between the active button and its sibling,
    // the browser retains control of the next Tab.
    assert!(!dispatch_tab(false));
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn windowed_drop_can_refresh_on_rollback_success_eviction_and_tab() {
    use mikui_core::components::{Component, Empty, Tabs};
    use mikui_runtime::AppTree;
    use std::rc::Weak;

    struct Unsupported;
    impl Component for Unsupported {}

    struct Refresh(Weak<RefCell<AppTree>>, Rc<Cell<usize>>);
    impl Drop for Refresh {
        fn drop(&mut self) {
            let Some(owner) = self.0.upgrade() else {
                return;
            };
            self.1.set(self.1.get() + 1);
            refresh_windowed_collections(&owner).unwrap();
        }
    }

    let link = Rc::new(RefCell::new(Weak::new()));
    let drops = Rc::new(Cell::new(0));
    let rows = {
        let link = Rc::clone(&link);
        let drops = Rc::clone(&drops);
        ScrollArea::windowed(0, NonZeroU32::new(96).unwrap(), move |index| {
            let probe = Refresh(link.borrow().clone(), Rc::clone(&drops));
            let row = Empty::new("Row");
            if drops.get() == 0 || (5..995).contains(&index) {
                return row
                    .content(Button::new("Failed").on_press(move || {
                        let _ = &probe;
                    }))
                    .content(Unsupported);
            }
            if index == 0 || index == 999 {
                row.action(Button::new(format!("Go {index}")).on_press(move || {
                    let _ = &probe;
                }))
            } else {
                row.content(Tabs::new().on_change(move |_| {
                    let _ = &probe;
                }))
            }
        })
    };
    let (wrapper, owner) = mount_windowed(Mikui::new().child(rows));
    *link.borrow_mut() = Rc::downgrade(&owner);
    let area = {
        let tree = owner.borrow();
        tree.get(tree.root()).unwrap().children[0]
    };
    owner.borrow_mut().set_windowed_count(area, 1000);
    // The failed row's destructor retries the refresh after rollback.
    assert!(refresh_windowed_collections(&owner).is_err());
    assert_eq!(drops.get(), 3);
    wrapper
        .query_selector("button")
        .unwrap()
        .unwrap()
        .unchecked_ref::<HtmlElement>()
        .focus()
        .unwrap();
    assert!(dispatch_tab(false));
    assert_eq!(
        document().active_element().unwrap().text_content().unwrap(),
        "Go 999"
    );
    assert_eq!(drops.get(), 1003);
    owner.borrow_mut().set_windowed_count(area, 0);
    refresh_windowed_collections(&owner).unwrap();
    assert_eq!(drops.get(), 1004);
    dispose_windowed_collections(&wrapper);
    wrapper.remove();
}

#[wasm_bindgen_test]
fn reverse_tab_rechecks_the_mounted_row_after_eviction() {
    use mikui_core::components::Empty;
    use mikui_runtime::AppTree;
    use std::rc::Weak;

    struct Shrink(Rc<RefCell<Weak<RefCell<AppTree>>>>, usize);
    impl Drop for Shrink {
        fn drop(&mut self) {
            let Some(owner) = self.0.borrow().upgrade() else {
                return;
            };
            let area = {
                let tree = owner.borrow();
                tree.get(tree.root()).unwrap().children[0]
            };
            if owner.borrow_mut().set_windowed_count(area, self.1) {
                refresh_windowed_collections(&owner).unwrap();
            }
        }
    }

    for count in [15, 10] {
        let link = Rc::new(RefCell::new(Weak::new()));
        let callback = link.clone();
        let rows = ScrollArea::windowed(40, NonZeroU32::new(96).unwrap(), move |index| {
            let shrink = (index == 0).then(|| Shrink(callback.clone(), count));
            Empty::new("Row").action(
                Button::new(format!("Go {index}"))
                    .disabled(!matches!(index, 10 | 30))
                    .on_press(move || {
                        let _ = &shrink;
                    }),
            )
        })
        .with_focusable_rows([10, 30]);
        let (wrapper, owner) = mount_windowed(
            Mikui::new()
                .child(rows)
                .child(Button::new("After").on_press(|| {})),
        );
        *link.borrow_mut() = Rc::downgrade(&owner);
        let after = wrapper.last_element_child().unwrap();
        after.unchecked_ref::<HtmlElement>().focus().unwrap();
        let intercepted = dispatch_tab(true);
        let active = document().active_element().unwrap();
        dispose_windowed_collections(&wrapper);
        wrapper.remove();
        if count == 15 {
            assert!(intercepted);
            assert_eq!(active.text_content().unwrap(), "Go 10");
        } else {
            // With no remaining row, the browser still owns Shift+Tab.
            assert!(!intercepted);
            assert_eq!(active, after);
        }
    }
}
