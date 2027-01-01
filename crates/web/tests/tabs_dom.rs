#![cfg(target_arch = "wasm32")]
//! Tabs built from elements, in a browser. A script's key makes no native
//! click, so `tabs_dom.mjs` counts the reports with the browser's own input
//! and the functions exported here.

use mikui_core::components::{
    tabs, Button, ButtonIconPosition, Checkbox, Component, Item, Mikui as CoreMikui, Popover,
    Select, TabItem, Tabs, TabsOrientation, TabsVariant, Text, TextField, View,
};
use mikui_runtime::{NodeId, NodeKind};
use mikui_web::{utils::document, DomMount};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement, HtmlInputElement};

wasm_bindgen_test_configure!(run_in_browser);

type Log = Rc<RefCell<Vec<usize>>>;
type Slot = Rc<RefCell<Option<(Rc<DomMount>, NodeId)>>>;

/// Whether the browser's own default was prevented.
fn tabs_key(element: &Element, kind: &str, key: &str, repeat: bool) -> bool {
    let init = web_sys::KeyboardEventInit::new();
    init.set_key(key);
    init.set_repeat(repeat);
    init.set_bubbles(true);
    init.set_cancelable(true);
    let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(kind, &init).unwrap();
    !element.dispatch_event(&event).unwrap()
}

fn icon() -> mikui_vector::Document {
    mikui_svg::parse_svg(r#"<svg viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#).unwrap()
}

/// A mounted view, removed when dropped.
struct Page {
    mount: Rc<DomMount>,
    host: Element,
    style: Element,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.host.remove();
        self.style.remove();
    }
}

impl Page {
    fn new(view: impl Component + 'static) -> Self {
        Self::styled(view, "")
    }

    fn styled(view: impl Component + 'static, css: &str) -> Self {
        let doc = document();
        let host = doc.create_element("div").unwrap();
        host.set_id("app");
        let style = doc.create_element("style").unwrap();
        style.set_text_content(Some(css));
        doc.head().unwrap().append_child(&style).unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        let app = mikui_web::prelude::Mikui::from_core(CoreMikui::new().child(view)).unwrap();
        host.remove_attribute("id").unwrap();
        let mount = Rc::new(app.mount().unwrap());
        Self { mount, host, style }
    }

    fn top(&self) -> NodeId {
        let tree = self.mount.tree();
        tree.get(tree.root()).unwrap().children[0]
    }

    fn run(&self, view: Tabs) {
        self.mount.update_tabs(self.top(), view).unwrap();
    }

    fn all(&self, selector: &str) -> Vec<Element> {
        let found = self.mount.root().query_selector_all(selector).unwrap();
        (0..found.length())
            .map(|i| found.item(i).unwrap().unchecked_into())
            .collect()
    }

    fn one(&self, selector: &str) -> Element {
        let mut found = self.all(selector);
        assert_eq!(found.len(), 1, "{selector}");
        found.remove(0)
    }

    fn triggers(&self) -> Vec<HtmlElement> {
        let found = self.all("[role=tab]");
        found.into_iter().map(|at| at.unchecked_into()).collect()
    }

    fn panels(&self) -> Vec<Element> {
        self.all("[role=tabpanel]")
    }

    fn labels(&self) -> Vec<String> {
        let triggers = self.triggers();
        triggers
            .iter()
            .map(|at| at.text_content().unwrap())
            .collect()
    }

    /// Exactly one panel shows, and it is the one of tab `at`.
    fn assert_shown(&self, at: usize) {
        let trigger = &self.triggers()[at];
        let panels = self.panels();
        let shown: Vec<_> = panels
            .iter()
            .filter(|panel| !panel.has_attribute("hidden"))
            .collect();
        assert_eq!(shown.len(), 1, "tab {at}");
        assert_eq!(
            shown[0].get_attribute("aria-labelledby").unwrap(),
            trigger.id()
        );
        assert_eq!(
            trigger.get_attribute("aria-controls").unwrap(),
            shown[0].id()
        );
        for panel in &panels {
            assert_eq!(
                panel.has_attribute("hidden"),
                panel.class_list().contains("hidden")
            );
        }
    }

    fn assert_elements(&self, count: usize) {
        assert_eq!(self.triggers().len(), count);
        assert_eq!(self.panels().len(), count);
        assert_eq!(
            self.one("[role=tablist]").child_element_count(),
            count as u32
        );
        let wrapper = self.one("[data-slot=tabs]");
        assert_eq!(wrapper.child_element_count(), count as u32 + 1);
        self.assert_hooks();
        // In the order of the tree.
        let reading = tabs::read(&self.mount.tree(), self.top()).unwrap();
        for (at, (element, id)) in self.triggers().iter().zip(reading.triggers).enumerate() {
            let ends = format!("-trigger-{}-{}-", id.index(), id.generation());
            assert!(element.id().contains(&ends), "trigger {at}");
        }
    }

    fn assert_hooks(&self) {
        assert!(self.one("[data-slot=tabs]").class_list().contains("tabs"));
        assert_eq!(self.one("[role=tablist]").class_name(), "tabs-list");
        for trigger in self.triggers() {
            assert_eq!(trigger.class_name(), "tabs-trigger");
        }
        for element in self.all("[data-slot^=tabs]") {
            let style = element.get_attribute("style").unwrap_or_default();
            assert!(matches!(style.as_str(), "" | "display: none;"), "{style}");
        }
        assert!(self
            .all("[data-mikui-tabpanel], .tabs-trigger-active")
            .is_empty());
    }
}

fn named(labels: &[&str]) -> Tabs {
    labels.iter().fold(Tabs::new(), |tabs, &label| {
        tabs.tab(
            label,
            View::new().child(Text::new(format!("{label} panel"))),
        )
    })
}

fn counted(tabs: Tabs, log: &Log) -> Tabs {
    let log = Rc::clone(log);
    tabs.on_change(move |index| log.borrow_mut().push(index))
}

fn focused() -> Option<Element> {
    document().active_element()
}

#[wasm_bindgen_test]
fn a_trigger_is_a_button_with_its_icon_and_label_in_it() {
    let page = Page::styled(
        Tabs::new()
            .item(TabItem::new("one").icon(icon()))
            .item(TabItem::new("two").icon_at(ButtonIconPosition::Start, icon()))
            .item(TabItem::new("three").icon_at(ButtonIconPosition::End, icon()))
            .item(TabItem::new("four").disabled(true)),
        "button{color:rgb(1, 2, 3)}",
    );
    let triggers = page.triggers();
    for trigger in &triggers {
        assert_eq!(trigger.tag_name(), "BUTTON");
        assert_eq!(trigger.get_attribute("type").as_deref(), Some("button"));
        assert!(!trigger.has_attribute("disabled"));
        let label = trigger.query_selector(":scope > span").unwrap().unwrap();
        assert!(!label.has_attribute("tabindex") && !label.has_attribute("class"));
        let style = web_sys::window().unwrap().get_computed_style(&label);
        let color = style.unwrap().unwrap().get_property_value("color").unwrap();
        assert_eq!(color, "rgb(1, 2, 3)");
    }
    assert_eq!(
        triggers[3].get_attribute("aria-disabled").as_deref(),
        Some("true")
    );
    for (at, selector, first) in [
        (0, ":scope > svg:not([data-icon])", true),
        (1, ":scope > svg[data-icon=inline-start]", true),
        (2, ":scope > svg[data-icon=inline-end]", false),
    ] {
        let svg = triggers[at].query_selector(selector).unwrap().unwrap();
        assert_eq!(svg.get_attribute("aria-hidden").as_deref(), Some("true"));
        let edge = if first {
            triggers[at].first_element_child()
        } else {
            triggers[at].last_element_child()
        };
        assert_eq!(edge, Some(svg));
    }
    // A tab without content has no panel; the parts have no inline size.
    assert!(page.panels().is_empty());
    page.assert_hooks();
}

#[wasm_bindgen_test]
fn a_callers_class_wins_over_cores_layout_tokens() {
    // The order of Tailwind's sheet, where the larger gap comes later.
    let css = ".gap-1{gap:4px}.gap-2{gap:8px}";
    for orientation in [TabsOrientation::Horizontal, TabsOrientation::Vertical] {
        let view = || {
            named(&["a", "b"])
                .orientation(orientation)
                .class("gap-1 flex mine")
        };
        let page = Page::styled(view(), css);
        let wrapper = page.one("[data-slot=tabs]");
        let check = |class: &str| {
            assert_eq!(wrapper.class_name(), class);
            let style = web_sys::window().unwrap().get_computed_style(&wrapper);
            let gap = style.unwrap().unwrap().get_property_value("row-gap");
            assert_eq!(gap.unwrap(), "4px");
        };
        check("tabs gap-1 flex mine");
        page.triggers()[1].click();
        page.run(view());
        check("tabs gap-1 flex mine");
        page.run(view().class("gap-1"));
        check("tabs gap-1");
        assert_eq!(page.panels()[0].class_name(), "hidden");
        assert_eq!(page.panels()[1].class_name(), "");
        page.assert_hooks();
    }
}

#[wasm_bindgen_test]
fn panels_are_tab_stops_and_hidden_until_selected() {
    let page = Page::new(
        Tabs::new()
            .tab("a", View::new().child(Text::new("plain")))
            .tab(
                "b",
                View::new().child(Button::new("control").on_press(|| {})),
            )
            .tab(
                "c",
                View::new().child(Button::new("unseen").class("hidden").on_press(|| {})),
            ),
    );
    for at in [0, 1, 2, 0] {
        page.triggers()[at].click();
        page.assert_shown(at);
        for panel in page.panels() {
            assert_eq!(
                panel.get_attribute("tabindex").as_deref(),
                Some("0"),
                "{}",
                panel.outer_html()
            );
        }
        page.assert_hooks();
    }
}

#[wasm_bindgen_test]
fn a_disabled_tabs_in_a_panel_leaves_the_panel_as_the_tab_stop() {
    let inner = named(&["x", "y"]).disabled(true);
    let page = Page::new(
        Tabs::new()
            .tab("a", View::new().child(inner))
            .tab("b", View::new()),
    );
    let outer = &page.panels()[0];
    assert_eq!(outer.get_attribute("tabindex").as_deref(), Some("0"));
    let found = outer.query_selector_all("[role=tab]").unwrap();
    let inner: [HtmlElement; 2] = [0, 1].map(|i| found.item(i).unwrap().unchecked_into());
    for trigger in &inner {
        assert!(!trigger.has_attribute("disabled"));
        let disabled = trigger.get_attribute("aria-disabled");
        assert_eq!(disabled.as_deref(), Some("true"));
    }
    // A disabled group has no stop of its own: the panel around it is one.
    for trigger in &inner {
        assert_eq!(trigger.get_attribute("tabindex").as_deref(), Some("-1"));
    }
    inner[1].click();
    let selected = inner[0].get_attribute("aria-selected");
    assert_eq!(selected.as_deref(), Some("true"));
    assert!(!outer.has_attribute("hidden"));
}

#[wasm_bindgen_test]
fn two_mounts_keep_their_ids_apart_after_a_selection() {
    let pages = [
        Page::new(named(&["a", "b", "c"])),
        Page::new(named(&["a", "b", "c"])),
    ];
    pages[0].triggers()[1].click();
    pages[1].triggers()[2].click();
    pages[0].run(named(&["a", "b", "c", "d"]));
    let ids = document().query_selector_all("[id^=mikui-tabs-]").unwrap();
    let mut seen = std::collections::HashSet::new();
    for i in 0..ids.length() {
        let element: Element = ids.item(i).unwrap().unchecked_into();
        assert!(seen.insert(element.id()), "{} twice", element.id());
    }
    assert_eq!(seen.len(), 14);
    for (page, at) in pages.iter().zip([1, 2]) {
        page.assert_shown(at);
        for element in page.all("[aria-controls], [aria-labelledby]") {
            let name = element
                .get_attribute("aria-controls")
                .or_else(|| element.get_attribute("aria-labelledby"))
                .unwrap();
            page.one(&format!("[id='{name}']"));
        }
    }
}

#[wasm_bindgen_test]
fn a_handled_key_prevents_the_browsers_click_and_reports_once() {
    let log = Log::default();
    let page = Page::new(counted(named(&["a", "b", "c"]).selected(0), &log));
    let trigger = page.triggers()[1].clone();
    trigger.focus().unwrap();
    for key in ["Enter", " "] {
        log.borrow_mut().clear();
        assert!(tabs_key(&trigger, "keydown", key, false));
        for _ in 0..3 {
            assert!(tabs_key(&trigger, "keydown", key, true), "held {key:?}");
        }
        assert_eq!(tabs_key(&trigger, "keyup", key, false), key == " ");
        assert_eq!(*log.borrow(), [1], "{key:?}");
        // The application decides.
        page.assert_shown(0);
    }
    log.borrow_mut().clear();
    assert!(tabs_key(&trigger, "keydown", "ArrowRight", false));
    assert_eq!(focused(), Some(page.triggers()[2].clone().into()));
    assert!(log.borrow().is_empty());
    page.triggers()[2].click();
    assert_eq!(*log.borrow(), [2]);
}

#[wasm_bindgen_test]
fn a_disabled_tab_and_a_disabled_group_select_nothing() {
    let log = Log::default();
    let view = || {
        Tabs::new()
            .tab("a", Text::new("a"))
            .item(TabItem::new("b").disabled(true).content(Text::new("b")))
    };
    let page = Page::new(counted(view(), &log));
    let trigger = page.triggers()[1].clone();
    trigger.click();
    tabs_key(&trigger, "keydown", "Enter", false);
    page.run(counted(view().disabled(true), &log));
    for trigger in page.triggers() {
        assert_eq!(
            trigger.get_attribute("aria-disabled").as_deref(),
            Some("true")
        );
        trigger.click();
    }
    assert!(log.borrow().is_empty());
    page.assert_shown(0);
}

#[wasm_bindgen_test]
fn a_run_adds_removes_and_moves_tabs() {
    let page = Page::new(named(&["a", "b", "c"]));
    let runs: [&[&str]; 6] = [
        &["a", "b", "c", "d"],
        &["a", "c", "d"],
        &["d", "a", "c"],
        &["x", "d", "a", "c"],
        &["c"],
        &["c", "a", "b"],
    ];
    page.triggers()[2].click();
    page.triggers()[2].focus().unwrap();
    for labels in runs {
        page.run(named(labels));
        page.assert_elements(labels.len());
        assert_eq!(page.labels(), labels);
        let c = labels.iter().position(|&l| l == "c").unwrap();
        assert_eq!(focused(), Some(page.triggers()[c].clone().into()));
        page.assert_shown(c);
        for (panel, label) in page.panels().iter().zip(labels) {
            assert_eq!(panel.text_content().unwrap(), format!("{label} panel"));
        }
    }
    // Every trigger, added ones too, and the arrows from them.
    for at in [1, 2, 0] {
        page.triggers()[at].click();
        page.assert_shown(at);
    }
    page.triggers()[1].focus().unwrap();
    assert!(tabs_key(
        &page.triggers()[1],
        "keydown",
        "ArrowRight",
        false
    ));
    assert_eq!(focused(), Some(page.triggers()[2].clone().into()));
    // The focused tab goes: the last one takes its place.
    page.run(named(&["c", "a"]));
    assert_eq!(focused(), Some(page.triggers()[1].clone().into()));
    page.assert_elements(2);
}

#[wasm_bindgen_test]
fn a_run_changes_disabled_variant_and_orientation() {
    let page = Page::new(named(&["a", "b"]));
    let trigger = page.triggers()[1].clone();
    trigger.focus().unwrap();
    let disabled = Tabs::new()
        .tab("a", View::new().child(Text::new("a panel")))
        .item(
            TabItem::new("b")
                .disabled(true)
                .content(View::new().child(Text::new("b panel"))),
        );
    page.run(disabled);
    assert_eq!(page.triggers()[1], trigger, "kept, not made anew");
    assert_eq!(focused(), Some(trigger.clone().into()));
    assert_eq!(
        trigger.get_attribute("aria-disabled").as_deref(),
        Some("true")
    );
    page.assert_elements(2);
    page.run(
        named(&["a", "b"])
            .variant(TabsVariant::Line)
            .orientation(TabsOrientation::Vertical),
    );
    assert_eq!(
        trigger.get_attribute("aria-disabled").as_deref(),
        Some("false")
    );
    assert_eq!(focused(), Some(trigger.clone().into()));
    let list = page.one("[role=tablist]");
    assert_eq!(list.get_attribute("data-variant").as_deref(), Some("line"));
    for element in page.all("[data-slot=tabs], [role=tablist], [role=tab]") {
        assert_eq!(
            element.get_attribute("data-orientation").as_deref(),
            Some("vertical")
        );
    }
    page.assert_elements(2);
    trigger.click();
    page.assert_shown(1);
}

fn form(labels: &[&str]) -> Tabs {
    labels.iter().fold(Tabs::new(), |tabs, &label| {
        tabs.tab(
            label,
            View::new().child(TextField::new("").placeholder(label)),
        )
    })
}

fn input(page: &Page, at: usize) -> HtmlInputElement {
    let input = page.panels()[at].query_selector("input").unwrap().unwrap();
    input.unchecked_into()
}

#[wasm_bindgen_test]
fn a_run_keeps_typed_text_and_the_focus_in_a_panel() {
    let page = Page::new(form(&["a", "b"]));
    let typed = input(&page, 0);
    typed.focus().unwrap();
    typed.set_value("typed");
    let event = web_sys::Event::new("input").unwrap();
    typed.dispatch_event(&event).unwrap();
    page.run(form(&["a", "b", "c"]));
    page.assert_elements(3);
    assert_eq!(input(&page, 0), typed, "an unchanged panel stays");
    assert_eq!(typed.value(), "typed");
    assert_eq!(focused(), Some(typed.clone().into()));
    // What the tree has after a move, the elements have.
    page.run(form(&["c", "a", "b"]));
    page.assert_elements(3);
    let tree = page.mount.tree();
    let reading = tabs::read(&tree, page.top()).unwrap();
    for (at, panel) in reading.panels.iter().enumerate() {
        let view = tree.get(panel.unwrap()).unwrap().children[0];
        let field = tree.get(view).unwrap().children[0];
        let NodeKind::TextField(field) = &tree.get(field).unwrap().kind else {
            panic!("a field");
        };
        assert_eq!(input(&page, at).value(), field.value);
        assert_eq!(input(&page, at).placeholder(), field.placeholder);
    }
}

#[wasm_bindgen_test]
fn live_writes_reach_what_a_run_made() {
    let page = Page::new(named(&["a"]));
    page.run(named(&["a", "b"]));
    page.run(named(&["b", "a"]));
    let tree = page.mount.tree();
    let reading = tabs::read(&tree, page.top()).unwrap();
    let texts: Vec<_> = reading
        .panels
        .iter()
        .map(|panel| {
            let view = tree.get(panel.unwrap()).unwrap().children[0];
            tree.get(view).unwrap().children[0]
        })
        .collect();
    drop(tree);
    for (at, id) in texts.into_iter().enumerate() {
        assert!(page.mount.set_text(id, "new").unwrap());
        assert_eq!(page.panels()[at].text_content().unwrap(), "new");
    }
}

#[wasm_bindgen_test]
fn a_handler_can_run_the_view_again() {
    let slot = Slot::default();
    fn view(at: usize, slot: Slot) -> Tabs {
        named(&["a", "b"]).selected(at).on_change(move |next| {
            let found = slot.borrow().clone();
            let (mount, id) = found.unwrap();
            mount.update_tabs(id, view(next, slot.clone())).unwrap();
        })
    }
    let page = Page::new(view(0, slot.clone()));
    *slot.borrow_mut() = Some((page.mount.clone(), page.top()));
    for at in [1, 0, 1] {
        page.triggers()[at].click();
        page.assert_shown(at);
    }
    slot.borrow_mut().take();
}

#[wasm_bindgen_test]
fn a_callers_hidden_class_with_a_way_back_still_shows_the_tabs() {
    let view = || named(&["a", "b"]).class("hidden md:flex");
    let page = Page::styled(view(), ".md\\:flex{display:flex}");
    let wrapper: HtmlElement = page.one("[data-slot=tabs]").unchecked_into();
    let shown = || {
        assert_eq!(wrapper.style().get_property_value("display").unwrap(), "");
        assert!(wrapper.offset_height() > 0);
    };
    shown();
    page.triggers()[1].click();
    shown();
    page.run(view());
    shown();
    page.run(named(&["a", "b"]));
    assert!(!wrapper.has_attribute("hidden"));
    shown();
}

fn controls(labels: &[&str], beside: &str) -> Tabs {
    let beside = beside.to_owned();
    labels.iter().fold(Tabs::new(), |tabs, &label| {
        let content = View::new()
            .child(Text::new(beside.clone()))
            .child(Checkbox::new())
            .child(Select::new().option("one").option("two"))
            .child(Popover::new("more", "title"));
        tabs.tab(label, content)
    })
}

/// Open or toggle each control of panel `at`.
fn use_controls(page: &Page, at: usize) {
    page.triggers()[at].click();
    let panel = &page.panels()[at];
    let find = |selector: &str| -> HtmlElement {
        let found = panel.query_selector(selector).unwrap();
        found
            .unwrap_or_else(|| panic!("{selector}"))
            .unchecked_into()
    };
    let checkbox: HtmlInputElement = find("input[type=checkbox]").unchecked_into();
    let was = checkbox.checked();
    checkbox.click();
    assert_ne!(checkbox.checked(), was, "{}", panel.outer_html());
    let select = find("[role=combobox]");
    select.click();
    assert_eq!(
        select.get_attribute("aria-expanded").as_deref(),
        Some("true")
    );
    select.click();
    let popover = find("[data-slot=popover-trigger]");
    popover.click();
    assert!(
        panel.query_selector("dialog[open]").unwrap().is_some() || {
            let open = find("[data-slot=popover-content]");
            open.matches(":popover-open").unwrap_or(false)
        }
    );
    popover.click();
}

#[wasm_bindgen_test]
fn controls_work_in_an_added_and_in_a_rebuilt_panel() {
    // The control group: the first render.
    use_controls(&Page::new(controls(&["a"], "before")), 0);
    let page = Page::new(controls(&["a"], "before"));
    page.run(controls(&["a", "b"], "before"));
    use_controls(&page, 1);
    page.run(controls(&["a", "b"], "after"));
    for at in [0, 1] {
        assert!(page.panels()[at].text_content().unwrap().contains("after"));
        use_controls(&page, at);
    }
    let checkbox = {
        let tree = page.mount.tree();
        let panel = tabs::read(&tree, page.top()).unwrap().panels[1].unwrap();
        let view = tree.get(panel).unwrap().children[0];
        tree.get(view).unwrap().children[1]
    };
    let off = serde_json::json!({"checked": false});
    let mut props = match &page.mount.tree().get(checkbox).unwrap().kind {
        NodeKind::Custom { props, .. } => props.clone(),
        other => panic!("{other:?}"),
    };
    props["checked"] = off["checked"].clone();
    page.mount.set_checkbox_props(checkbox, &props).unwrap();
}

#[wasm_bindgen_test]
fn a_run_that_changes_only_a_link_reaches_its_element() {
    let view = |href: &str| {
        let item = Item::new("go").link(href);
        Tabs::new().tab("a", View::new().child(item))
    };
    let page = Page::new(view("#one"));
    for href in ["#two", "#three"] {
        page.run(view(href));
        assert_eq!(page.one("a").get_attribute("href").as_deref(), Some(href));
    }
}

thread_local! {
    static SHOWN: RefCell<Option<(Page, Log)>> = const { RefCell::new(None) };
}

/// The runner passes a canvas of its own, which is not used. Decided tabs
/// `a`, `b`, `c`, with `a` selected.
#[wasm_bindgen]
pub fn tabs_dom_mount(canvas: Element, activate_on_focus: bool) {
    canvas.remove();
    let log = Log::default();
    let tabs = named(&["a", "b", "c"])
        .selected(0)
        .activate_on_focus(activate_on_focus);
    let page = Page::new(counted(tabs, &log));
    SHOWN.set(Some((page, log)));
}

/// `[focused label, what the view heard since the last call]`.
#[wasm_bindgen]
pub fn tabs_dom_state() -> String {
    SHOWN.with_borrow(|shown| {
        let (_, log) = shown.as_ref().unwrap();
        let heard = std::mem::take(&mut *log.borrow_mut());
        let focused = focused()
            .filter(|at| at.get_attribute("role").as_deref() == Some("tab"))
            .and_then(|at| at.text_content());
        serde_json::json!([focused, heard]).to_string()
    })
}

#[wasm_bindgen]
pub fn tabs_dom_center(at: usize) -> Vec<f64> {
    SHOWN.with_borrow(|shown| {
        let rect = shown.as_ref().unwrap().0.triggers()[at].get_bounding_client_rect();
        vec![
            rect.left() + rect.width() / 2.,
            rect.top() + rect.height() / 2.,
        ]
    })
}
