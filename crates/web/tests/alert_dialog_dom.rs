#![cfg(target_arch = "wasm32")]
//! Browser regression tests for `render_alert_dialog_trigger` (#672
//! round 2, review finding #1: `AlertDialog` didn't exist on any
//! backend).
//!
//! Runs against the DOM, so it needs a real browser:
//! `wasm-pack test --headless --chrome crates/web` (or `--firefox`).

use mikui_core::components::Button;
use mikui_core::components::ContextMenu;
use mikui_core::components::Mikui as CoreMikui;
use mikui_core::components::TextField;
use mikui_core::components::{AlertDialog, AlertDialogSize, Icon, IconLabel};
use mikui_runtime::{AppTree, ButtonVariant, NodeId};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

/// Mounts a single `AlertDialog` and returns its trigger `<button>`
/// plus the tree it's backed by.
fn mount_alert_dialog(dialog: AlertDialog) -> (web_sys::HtmlButtonElement, Rc<RefCell<AppTree>>) {
    let core = CoreMikui::new().child(dialog);
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let trigger = wrapper
        .query_selector("button.alert-dialog-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");

    (trigger, tree_rc)
}

/// Same as [`mount_alert_dialog`], plus a sibling `Button` mounted
/// right after it — for proving an outside click never reaches that
/// sibling's own handler while the dialog is open (see
/// `render_alert_dialog_trigger`'s own doc on the capture-phase
/// swallow).
fn mount_alert_dialog_with_sibling_button(
    dialog: AlertDialog,
    sibling: Button,
) -> (
    web_sys::HtmlButtonElement,
    web_sys::HtmlButtonElement,
    Rc<RefCell<AppTree>>,
) {
    let core = CoreMikui::new().child(dialog).child(sibling);
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let trigger = wrapper
        .query_selector("button.alert-dialog-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");
    // `AlertDialog::lower_to_tree`'s own wrapper `View` (the trigger's
    // parent) is itself a direct child of the app's own top-level
    // element — the sibling `Button` mounted right after it is that
    // wrapper's own next sibling, not the trigger's (the trigger's own
    // next sibling is the dialog's *content* `View`).
    let sibling_button = trigger
        .parent_element()
        .expect("the AlertDialog's own wrapper View")
        .next_element_sibling()
        .expect("the sibling Button, mounted right after the dialog's own wrapper View")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("sibling is an HtmlButtonElement");

    (trigger, sibling_button, tree_rc)
}

/// Same as [`mount_alert_dialog`], plus a sibling `TextField` mounted
/// right after it — review (PR #672 round 3): a real `<input>` grabs
/// DOM focus on `mousedown` itself, as part of the browser's own
/// default action for that event, before the matching `click` ever
/// fires. [`mount_alert_dialog_with_sibling_button`]'s own `Button`
/// sibling can't exercise that: a `<button>`'s own focus-on-press
/// timing varies by browser, but an `<input>`'s doesn't — every
/// browser focuses it on `mousedown`, which is exactly the gap the
/// capture-phase `click` swallow alone couldn't close.
fn mount_alert_dialog_with_sibling_text_field(
    dialog: AlertDialog,
    sibling: TextField,
) -> (
    web_sys::HtmlButtonElement,
    web_sys::HtmlInputElement,
    Rc<RefCell<AppTree>>,
) {
    let core = CoreMikui::new().child(dialog).child(sibling);
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let trigger = wrapper
        .query_selector("button.alert-dialog-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");
    let sibling_input = wrapper
        .query_selector("input")
        .expect("query_selector")
        .expect("the sibling TextField's own <input>")
        .dyn_into::<web_sys::HtmlInputElement>()
        .expect("sibling is an HtmlInputElement");

    (trigger, sibling_input, tree_rc)
}

/// Same as [`mount_alert_dialog`], plus a sibling `ContextMenu` mounted
/// right after it — review (PR #672 round 3 adversarial self-review):
/// a right-click opens a `ContextMenu` via its own `"contextmenu"`
/// listener, a *separate* event from `mousedown`/`click` that neither
/// of this module's other two capture-phase swallows ever sees.
fn mount_alert_dialog_with_sibling_context_menu(
    dialog: AlertDialog,
    sibling: ContextMenu,
) -> (
    web_sys::HtmlButtonElement,
    web_sys::HtmlButtonElement,
    NodeId,
    Rc<RefCell<AppTree>>,
) {
    let core = CoreMikui::new().child(dialog).child(sibling);
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));

    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    let trigger = wrapper
        .query_selector("button.alert-dialog-trigger")
        .expect("query_selector")
        .expect("a trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("trigger is an HtmlButtonElement");
    let context_menu_trigger = wrapper
        .query_selector("button.context-menu-trigger")
        .expect("query_selector")
        .expect("the sibling ContextMenu's own trigger button")
        .dyn_into::<web_sys::HtmlButtonElement>()
        .expect("sibling is an HtmlButtonElement");
    let context_menu_trigger_id = {
        let tree_ref = tree_rc.borrow();
        let root = tree_ref.root();
        // Mirrors `trigger_node_id`'s own doc: the sibling `ContextMenu`
        // (root's second child) wraps itself in an outer `View` the
        // same way `AlertDialog` does — its trigger is that wrapper's
        // own first child, not the wrapper itself.
        let context_menu_wrapper_id = tree_ref.get(root).unwrap().children[1];
        tree_ref.get(context_menu_wrapper_id).unwrap().children[0]
    };

    (
        trigger,
        context_menu_trigger,
        context_menu_trigger_id,
        tree_rc,
    )
}

/// The trigger's own `NodeId` — `tree`'s root's only child is the
/// `AlertDialog`'s wrapper `View`, whose own first child is the
/// `"alert_dialog_trigger"` node (see `AlertDialog::lower_to_tree`).
fn trigger_node_id(tree: &Rc<RefCell<AppTree>>) -> NodeId {
    let tree_ref = tree.borrow();
    let root = tree_ref.root();
    let wrapper_id = tree_ref.get(root).unwrap().children[0];
    tree_ref.get(wrapper_id).unwrap().children[0]
}

/// `bubbles: true` — `render_alert_dialog_trigger`'s own document-level
/// listeners need the click to bubble (or, for the capture-phase one,
/// simply to be dispatched at all through the normal capture-then-
/// bubble flow) up from whatever was clicked, and `MouseEvent::new`'s
/// default is `bubbles: false`.
fn dispatch_click(target: &web_sys::EventTarget) {
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("click", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

fn dispatch_keydown(target: &web_sys::EventTarget, key: &str) {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(key);
    init.set_bubbles(true);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init)
        .expect("KeyboardEvent::new_with_keyboard_event_init_dict");
    target
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");
}

fn buttons_of(
    trigger: &web_sys::HtmlButtonElement,
) -> (web_sys::HtmlButtonElement, web_sys::HtmlButtonElement) {
    let content = trigger.next_element_sibling().expect("content sibling");
    let children = content.children();
    let mut buttons = Vec::new();
    for i in 0..children.length() {
        let child = children.item(i).unwrap();
        if child.tag_name().eq_ignore_ascii_case("button") {
            buttons.push(child.dyn_into::<web_sys::HtmlButtonElement>().unwrap());
        }
    }
    assert_eq!(buttons.len(), 2, "expected exactly Cancel and Action");
    let action = buttons.pop().unwrap();
    let cancel = buttons.pop().unwrap();
    (cancel, action)
}

fn computed_display(element: &web_sys::Element) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value("display")
        .unwrap()
}

#[wasm_bindgen_test]
fn a_balanced_description_is_left_to_the_stylesheet() {
    let (trigger, _tree) = mount_alert_dialog(
        AlertDialog::new("Delete")
            .size(AlertDialogSize::Default)
            .title("Delete?")
            .description("This cannot be undone."),
    );
    let overlay = trigger.next_element_sibling().unwrap();
    let description = overlay
        .query_selector("[data-slot=alert-dialog-description]")
        .unwrap()
        .expect("the stylesheet's hook");
    assert!(description
        .class_list()
        .contains("alert-dialog-description"));
    let inline = description.get_attribute("style").unwrap_or_default();
    assert!(!inline.contains("text-wrap"), "{inline}");
}

#[wasm_bindgen_test]
fn a_text_balanced_at_any_width_says_so_inline() {
    let (mut tree, _) = CoreMikui::new()
        .child(mikui_core::components::Text::new("A hint"))
        .into_parts();
    let id = tree.get(tree.root()).unwrap().children[0];
    tree.set_presentation(id, mikui_style::element::BalancedText::ALWAYS);
    let tree = Rc::new(RefCell::new(tree));
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = render_tree(&tree.borrow(), &document(), &registry, "", &tree).unwrap();
    let balanced = wrapper.query_selector("[style*='text-wrap']").unwrap();
    let style = balanced.expect("balanced").get_attribute("style").unwrap();
    assert!(style.contains("balance"), "{style}");
}

#[wasm_bindgen_test]
fn popover_surfaces_fall_back_to_the_card_then_the_page() {
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(include_str!("../styles.css")));
    let body = document().body().unwrap();
    body.append_child(&style).unwrap();
    let host = document().create_element("div").unwrap();
    body.append_child(&host).unwrap();
    let page = "--background: rgb(1, 2, 3); --foreground: rgb(4, 5, 6)";
    let card = "--card: rgb(7, 8, 9); --card-foreground: rgb(10, 11, 12)";
    for (theme, background, color) in [
        (page.to_owned(), "rgb(1, 2, 3)", "rgb(4, 5, 6)"),
        (format!("{page}; {card}"), "rgb(7, 8, 9)", "rgb(10, 11, 12)"),
    ] {
        host.set_attribute("style", &theme).unwrap();
        for part in [
            "class=\"mikui-navigation-panel\"",
            "class=\"mikui-popover\"",
            "data-slot=\"alert-dialog-content\"",
        ] {
            host.set_inner_html(&format!("<div {part}></div>"));
            let surface = host.first_element_child().unwrap();
            let computed = web_sys::window()
                .unwrap()
                .get_computed_style(&surface)
                .unwrap()
                .unwrap();
            let value = |name: &str| computed.get_property_value(name).unwrap();
            assert_eq!(value("background-color"), background, "{part}");
            assert_eq!(value("color"), color, "{part}");
        }
    }
    host.remove();
    style.remove();
}

#[wasm_bindgen_test]
fn a_media_icon_keeps_the_size_it_was_given() {
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(include_str!("../styles.css")));
    document().body().unwrap().append_child(&style).unwrap();
    for (given, expected) in [(None, 24.0), (Some(20), 20.0), (Some(16), 16.0)] {
        let icon = Icon::from_document(
            mikui_core::components::icon::fixture::check_document(),
            IconLabel::Decorative,
        );
        let icon = match given {
            Some(size) => icon.size(size),
            None => icon,
        };
        let (trigger, _tree) = mount_alert_dialog(AlertDialog::new("Delete").media(icon));
        trigger.click();
        let svg = trigger
            .next_element_sibling()
            .unwrap()
            .query_selector("[data-slot=alert-dialog-media] svg")
            .unwrap()
            .unwrap();
        let bounds = svg.get_bounding_client_rect();
        assert_eq!((bounds.width(), bounds.height()), (expected, expected));
        trigger.next_element_sibling().unwrap().remove();
        trigger.remove();
    }
    style.remove();
}

#[wasm_bindgen_test]
fn styled_dialog_projects_its_media_links_and_buttons_and_honors_the_action_policy() {
    let choices = Rc::new(std::cell::Cell::new(0));
    let on_action = Rc::clone(&choices);
    let icon = mikui_core::components::icon::fixture::check_document();
    let (trigger, tree) = mount_alert_dialog(
        AlertDialog::new("Delete Chat")
            .size(AlertDialogSize::Sm)
            .title("Delete chat?")
            .description_link("Review ", "Settings", "#", " before deleting.")
            .trigger_variant(ButtonVariant::Destructive)
            .action_label("Delete")
            .action_variant(ButtonVariant::Destructive)
            .action_closes(false)
            .media(Icon::from_document(icon, IconLabel::Decorative).size(24))
            .media_destructive(true)
            .on_action(move || on_action.set(on_action.get() + 1)),
    );
    assert!(trigger.class_list().contains("btn-destructive"));
    let overlay = trigger.next_element_sibling().unwrap();
    assert_eq!(
        overlay.get_attribute("data-slot").as_deref(),
        Some("alert-dialog-overlay")
    );
    let panel = overlay.first_element_child().unwrap();
    assert_eq!(panel.get_attribute("data-size").as_deref(), Some("sm"));
    assert_eq!(panel.get_attribute("role").as_deref(), Some("alertdialog"));
    assert_eq!(panel.get_attribute("aria-modal").as_deref(), Some("true"));
    let title = document()
        .get_element_by_id(&panel.get_attribute("aria-labelledby").unwrap())
        .unwrap();
    let description = document()
        .get_element_by_id(&panel.get_attribute("aria-describedby").unwrap())
        .unwrap();
    assert_eq!(title.tag_name(), "H2");
    assert_eq!(
        description.text_content().as_deref(),
        Some("Review Settings before deleting.")
    );
    assert_eq!(overlay.query_selector_all("a[href]").unwrap().length(), 1);
    let link = description.query_selector("a").unwrap().unwrap();
    assert_eq!(link.get_attribute("href").as_deref(), Some("#"));
    let cancel = panel
        .query_selector("[data-slot=alert-dialog-cancel]")
        .unwrap()
        .unwrap();
    let action = panel
        .query_selector("[data-slot=alert-dialog-action]")
        .unwrap()
        .unwrap();
    let media = panel
        .query_selector("[data-slot=alert-dialog-media]")
        .unwrap()
        .unwrap();
    assert_eq!(
        media.get_attribute("data-variant").as_deref(),
        Some("destructive")
    );
    assert!(media.query_selector("svg").unwrap().is_some());

    trigger.click();
    assert_eq!(document().active_element(), Some(link.clone()));
    dispatch_keydown(link.as_ref(), "Tab");
    assert_eq!(document().active_element(), Some(cancel.clone()));
    dispatch_keydown(cancel.as_ref(), "Tab");
    assert_eq!(document().active_element(), Some(action.clone()));
    dispatch_keydown(action.as_ref(), "Tab");
    assert_eq!(document().active_element(), Some(link.clone()));
    dispatch_keydown(link.as_ref(), "Escape");
    assert_eq!(document().active_element().as_ref(), Some(trigger.as_ref()));
    assert_eq!(computed_display(&overlay), "none");
    trigger.click();
    dispatch_click(action.as_ref());
    assert_eq!(choices.get(), 1);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_node_id(&tree)
    ));
    dispatch_click(cancel.as_ref());
    assert_eq!(computed_display(&overlay), "none");
    assert_eq!(document().active_element().as_ref(), Some(trigger.as_ref()));
    trigger.parent_element().unwrap().remove();
}

#[wasm_bindgen_test]
fn opening_and_closing_actually_changes_the_contents_computed_display() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    let content = trigger.next_element_sibling().expect("content sibling");

    assert_eq!(
        computed_display(&content),
        "none",
        "closed by default — inline `display: none` must actually win, \
         not just be set and overridden by some other rule"
    );

    dispatch_click(&trigger);
    assert_ne!(
        computed_display(&content),
        "none",
        "open must make the content's computed display something other \
         than `none` — a class name matching `hidden` without a real \
         `display: none` rule behind it would make `sync_alert_dialog_\
         visibility`'s own inline override silently win for nothing"
    );

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
    assert_eq!(
        computed_display(&content),
        "none",
        "closed again after Escape"
    );

    let _ = trigger_id;
}

#[wasm_bindgen_test]
fn clicking_the_trigger_opens_it_and_focuses_cancel() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);

    dispatch_click(&trigger);

    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    let (cancel, _action) = buttons_of(&trigger);
    assert_eq!(
        document().active_element().unwrap().tag_name(),
        cancel.tag_name()
    );
    assert!(cancel.is_same_node(document().active_element().as_deref()));

    // Every test in this file shares one `document` for the whole
    // binary's run (wasm-bindgen-test never reloads the page between
    // tests) — leaving a dialog open here would leave its capture-
    // phase listener live too, silently swallowing every later test's
    // own trigger click (see `render_alert_dialog_trigger`'s own doc
    // on that listener). Close it before returning, same convention
    // `render_context_menu_trigger`'s own DOM tests already follow.
    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn escape_closes_it_and_refocuses_the_trigger() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");

    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(trigger.is_same_node(document().active_element().as_deref()));
}

#[wasm_bindgen_test]
fn tab_wraps_between_cancel_and_action_only() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    dispatch_click(&trigger);
    let (cancel, action) = buttons_of(&trigger);

    assert!(cancel.is_same_node(document().active_element().as_deref()));

    dispatch_keydown(&cancel, "Tab");
    assert!(action.is_same_node(document().active_element().as_deref()));

    dispatch_keydown(&action, "Tab");
    assert!(cancel.is_same_node(document().active_element().as_deref()));

    // See `clicking_the_trigger_opens_it_and_focuses_cancel`'s own
    // cleanup comment — must not leave this dialog open for later
    // tests in the same shared `document`.
    dispatch_keydown(&cancel, "Escape");
    let _ = tree;
}

#[wasm_bindgen_test]
fn clicking_action_fires_on_action_and_closes_it() {
    let fired = Rc::new(RefCell::new(false));
    let fired_in = Rc::clone(&fired);
    let (trigger, tree) = mount_alert_dialog(
        AlertDialog::new("Delete").on_action(move || *fired_in.borrow_mut() = true),
    );
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);

    let (_cancel, action) = buttons_of(&trigger);
    dispatch_click(&action);

    assert!(*fired.borrow());
    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(
        trigger.is_same_node(document().active_element().as_deref()),
        "review (PR #672 round 3): closing via Action must restore focus \
         to the trigger, same as Escape's own keydown handler already does"
    );
}

#[wasm_bindgen_test]
fn clicking_cancel_closes_it_even_with_no_caller_supplied_handler() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_click(&cancel);

    assert!(!mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));
    assert!(
        trigger.is_same_node(document().active_element().as_deref()),
        "review (PR #672 round 3): closing via Cancel must restore focus \
         to the trigger too, same as Action's own equivalent test"
    );
}

#[wasm_bindgen_test]
fn an_outside_click_is_swallowed_entirely_and_the_dialog_stays_open() {
    let clicked = Rc::new(RefCell::new(0u32));
    let clicked_in = Rc::clone(&clicked);
    let (trigger, sibling, tree) = mount_alert_dialog_with_sibling_button(
        AlertDialog::new("Delete"),
        Button::new("Elsewhere").on_press(move || *clicked_in.borrow_mut() += 1),
    );
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    dispatch_click(&sibling);

    assert_eq!(
        *clicked.borrow(),
        0,
        "the capture-phase listener must swallow the click before the \
         sibling's own handler ever runs — a real modal block, not \
         just a close-on-outside-click"
    );
    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "an outside click must not close the dialog either"
    );

    // See `clicking_the_trigger_opens_it_and_focuses_cancel`'s own
    // cleanup comment — this test's dialog must end up open for its
    // own assertions above, but still must not stay open past this
    // test's return.
    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn a_detached_triggers_document_listeners_stop_touching_tree_state() {
    let (trigger, tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    trigger.remove();

    // Escape, not a click: the close-on-click listener only reacts to
    // Cancel/Action now (see `render_alert_dialog_trigger`'s own doc),
    // so a bare document click would prove nothing either way here —
    // Escape is the listener that still unconditionally acts on
    // `is_alert_dialog_open` state, same as `render_context_menu_
    // trigger`'s own equivalent regression test.
    dispatch_keydown(&document(), "Escape");

    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "a disconnected trigger's document listener must not keep acting \
         on tree state — it should have detached itself instead"
    );
}

// ---- #672 round 3 review: the capture-phase `click` swallow alone ran
// too late — a real `mousedown` moves DOM focus to a background
// `<input>` as part of the browser's own default action for that
// event, before the matching `click` ever fires. The fix adds a
// capture-phase `mousedown` listener that calls `prevent_default()` to
// cancel that default focus-shift. Empirically, a synthetic
// `dispatchEvent(new MouseEvent('mousedown'))` never actually triggers
// a real browser's default focus-shift action in the first place
// (confirmed directly against headless Chrome while writing this test
// — untrusted events don't drive it), so these tests can't observe
// focus actually failing to move the way a real press would prove it.
// What they *can* observe, and what the fix's own mechanism actually
// is, is whether the listener calls `prevent_default()` at all —
// exactly the one thing a real trusted `mousedown` needs cancelled to
// stop the browser's own default action from running.

#[wasm_bindgen_test]
fn a_mousedown_outside_the_open_dialog_has_its_default_action_prevented() {
    let (trigger, sibling, tree) = mount_alert_dialog_with_sibling_text_field(
        AlertDialog::new("Delete"),
        TextField::new("background"),
    );
    let trigger_id = trigger_node_id(&tree);
    dispatch_click(&trigger);
    assert!(mikui_core::components::alert_dialog::is_alert_dialog_open(
        &tree.borrow(),
        trigger_id
    ));

    // `cancelable: true` matches a real `mousedown`'s own default —
    // `MouseEventInit`'s own default is `false`, which would make
    // `prevent_default()` a silent no-op and this assertion vacuous.
    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("mousedown", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    sibling
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");

    assert!(
        event.default_prevented(),
        "a mousedown outside the open dialog's own trigger-plus-content \
         subtree must have its default action prevented — the actual \
         mechanism a real browser needs cancelled to stop it shifting \
         focus onto this background <input> before the matching click \
         ever fires"
    );
    assert!(
        mikui_core::components::alert_dialog::is_alert_dialog_open(&tree.borrow(), trigger_id),
        "swallowing the press must not itself close the dialog"
    );

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn a_mousedown_on_the_dialogs_own_cancel_button_is_left_alone() {
    let (trigger, _tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    dispatch_click(&trigger);
    let (cancel, _action) = buttons_of(&trigger);

    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("mousedown", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    cancel
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");

    assert!(
        !event.default_prevented(),
        "a mousedown landing on the dialog's own Cancel button is inside \
         the modal subtree and must be left alone, same as the click \
         capture listener's own equivalent case"
    );

    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn a_background_context_menu_trigger_does_not_open_by_pointer_or_keyboard() {
    let (trigger, context_menu_trigger, context_menu_trigger_id, tree) =
        mount_alert_dialog_with_sibling_context_menu(
            AlertDialog::new("Delete"),
            ContextMenu::new("Options").item("Copy"),
        );
    dispatch_click(&trigger);

    let init = web_sys::MouseEventInit::new();
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = web_sys::MouseEvent::new_with_mouse_event_init_dict("contextmenu", &init)
        .expect("MouseEvent::new_with_mouse_event_init_dict");
    context_menu_trigger
        .dispatch_event(&event)
        .expect("dispatch_event should succeed");

    assert!(
        !mikui_core::components::is_context_menu_open(&tree.borrow(), context_menu_trigger_id),
        "a right-click on a background ContextMenu trigger must not open \
         it while the AlertDialog is modally open — contextmenu is a \
         separate event from mousedown/click that neither of this \
         function's other two capture-phase swallows ever sees"
    );
    context_menu_trigger.focus().unwrap();
    dispatch_keydown(&context_menu_trigger, "ContextMenu");
    assert!(!mikui_core::components::is_context_menu_open(
        &tree.borrow(),
        context_menu_trigger_id
    ));

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn open_content_has_role_alertdialog_aria_modal_and_text_associations() {
    // Review round 4: the content `View` had no dialog semantics at all
    // — a screen reader could land on Cancel without ever having
    // announced the dialog's own title/description.
    let (trigger, _tree) = mount_alert_dialog(
        AlertDialog::new("Delete")
            .title("Are you sure?")
            .description("This cannot be undone."),
    );
    dispatch_click(&trigger);

    let content = trigger.next_element_sibling().expect("content sibling");
    assert_eq!(
        content.get_attribute("role").as_deref(),
        Some("alertdialog")
    );
    assert_eq!(content.get_attribute("aria-modal").as_deref(), Some("true"));

    let labelledby = content
        .get_attribute("aria-labelledby")
        .expect("aria-labelledby must be set");
    let title_element = document()
        .get_element_by_id(&labelledby)
        .expect("aria-labelledby must resolve to a real element");
    assert_eq!(
        title_element.text_content(),
        Some("Are you sure?".to_string())
    );

    let describedby = content
        .get_attribute("aria-describedby")
        .expect("aria-describedby must be set");
    let description_element = document()
        .get_element_by_id(&describedby)
        .expect("aria-describedby must resolve to a real element");
    assert_eq!(
        description_element.text_content(),
        Some("This cannot be undone.".to_string())
    );

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
}

#[wasm_bindgen_test]
fn two_alert_dialogs_on_the_same_page_get_distinct_title_and_description_ids() {
    let core = CoreMikui::new()
        .child(
            AlertDialog::new("Delete A")
                .title("Title A")
                .description("Description A"),
        )
        .child(
            AlertDialog::new("Delete B")
                .title("Title B")
                .description("Description B"),
        );
    let (tree, _unused_registry) = core.into_parts();
    let tree_rc = Rc::new(RefCell::new(tree));
    let doc = document();
    let registry = WebRendererRegistry::with_defaults();
    let wrapper = {
        let tree_ref = tree_rc.borrow();
        render_tree(&tree_ref, &doc, &registry, "", &tree_rc).expect("render_tree")
    };
    doc.body()
        .expect("document body")
        .append_child(&wrapper)
        .expect("append wrapper");

    // Each `AlertDialog` lowers to its own top-level wrapper `View` —
    // `wrapper`'s direct children here — so finding each trigger inside
    // its own wrapper (rather than `query_selector_all`, a `web-sys`
    // feature this crate doesn't otherwise need) still unambiguously
    // picks out one trigger per dialog.
    let dialog_wrappers = wrapper.children();
    assert_eq!(dialog_wrappers.length(), 2);
    let find_trigger = |wrapper: web_sys::Element| {
        wrapper
            .query_selector("button.alert-dialog-trigger")
            .unwrap()
            .unwrap()
            .dyn_into::<web_sys::HtmlButtonElement>()
            .unwrap()
    };
    let trigger_a = find_trigger(dialog_wrappers.item(0).unwrap());
    let trigger_b = find_trigger(dialog_wrappers.item(1).unwrap());

    // Neither dialog is ever opened here: `apply_alert_dialog_content_
    // aria` stamps every `id` at render/mount time, unconditionally of
    // open state (same reasoning `role`/`aria-modal` don't depend on it
    // either) — and opening both at once would violate `AlertDialog`'s
    // own documented "at most one open at a time" scope decision, which
    // every backend's input handling assumes (the DOM capture-phase
    // listeners this crate's own test-isolation convention relies on
    // included — see `mount_alert_dialog`'s sibling tests' own comment
    // on why a dialog left open leaks into every later test in this
    // file).
    let labelledby_a = trigger_a
        .next_element_sibling()
        .unwrap()
        .get_attribute("aria-labelledby")
        .unwrap();
    let labelledby_b = trigger_b
        .next_element_sibling()
        .unwrap()
        .get_attribute("aria-labelledby")
        .unwrap();
    assert_ne!(
        labelledby_a, labelledby_b,
        "two AlertDialogs on the same page must not collide on the same id"
    );
}

#[wasm_bindgen_test]
fn trigger_advertises_haspopup_dialog_and_tracks_aria_expanded() {
    let (trigger, _tree) = mount_alert_dialog(AlertDialog::new("Delete"));
    assert_eq!(
        trigger.get_attribute("aria-haspopup").as_deref(),
        Some("dialog")
    );
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );

    dispatch_click(&trigger);
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );

    let (cancel, _action) = buttons_of(&trigger);
    dispatch_keydown(&cancel, "Escape");
    assert_eq!(
        trigger.get_attribute("aria-expanded").as_deref(),
        Some("false")
    );
}
