#![cfg(target_arch = "wasm32")]
//! Tabs with only `styles.css`, against the reference's measured styles and boxes.

use mikui_core::components::{
    ButtonIconPosition, Component, Mikui as CoreMikui, TabItem, Tabs, TabsOrientation, TabsVariant,
    Text, View,
};
use mikui_web::{utils::document, DomMount};
use serde_json::Value;
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_test::*;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

const SHEET: &str = include_str!("../styles.css");
const ROOT: &str = include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/tabs.json");
const TRIGGER: &str =
    include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/tabs-trigger.json");
const ICON: &str =
    include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/tabs-icon.json");
const POSITIONS: &str =
    include_str!("../../../examples/shadcn-parity/measured/shadcn-nova/tabs-positions.json");
/// The page that `tabs-positions.json` was read from, for what it puts in the parts.
const PLACED: &str =
    include_str!("../../../examples/shadcn-parity/viewer-reference/tabs-placed.tsx");

/// Compares every measured property of the parts found under `root` with the
/// computed one, and returns the differences.
#[wasm_bindgen(inline_js = r#"
const parsed = new Map();
const read = json => parsed.get(json) ?? parsed.set(json, JSON.parse(json)).get(json);

function names(part) {
    return new Set(Object.values(part.cells).flatMap(cell => [cell.differs, cell.target]
        .flatMap(list => Array.isArray(list) ? list : list?.add ?? [])));
}

function expected(probe, property, value, pseudo) {
    const color = c => !c.token ? c : c.alpha === 1 ? `var(${c.token})`
        : `color-mix(in oklab, var(${c.token}) ${c.alpha * 100}%, transparent)`;
    const resolve = (name, css) => {
        probe.style.cssText = '';
        probe.style.setProperty(name, css);
        return getComputedStyle(probe).getPropertyValue(name);
    };
    if (property === 'box-shadow') {
        const drawn = value === 'none' ? [] : value.filter(l => [l.x, l.y, l.blur, l.spread].some(n => parseFloat(n) !== 0));
        return resolve(property, drawn.map(l =>
            `${l.x} ${l.y} ${l.blur} ${l.spread} ${color(l.color)}${l.inset ? ' inset' : ''}`).join(', ') || 'none');
    }
    if (value.token) return resolve('color', color(value));
    if (value.factor !== undefined) {
        const length = `calc(var(--radius) * ${value.factor})`;
        return resolve('border-top-left-radius', value.max ? `min(${length}, ${value.max})` : length);
    }
    if (value === 'full') return resolve('border-top-left-radius', 'calc(infinity * 1px)');
    if (property === 'content' && value === 'normal' && pseudo) return '""';
    return value;
}

export function tabs_settle() {
    for (const animation of document.getAnimations()) animation.finish();
}

export function tabs_tokens(element, json, theme) {
    for (const [name, value] of Object.entries(read(json).variables[theme])) element.style.setProperty(name, value);
}

export function tabs_differences(root, json, id, selector, pseudo, key) {
    const part = read(json).parts[id];
    const cell = part.cells[key];
    if (!cell) return [`no cell ${id} ${key}`];
    const theme = /theme=(\w+)/.exec(key)[1];
    const style = { ...part.cells[part.base[theme]].style, ...cell.style };
    const element = root.querySelector(selector);
    if (!element) return [`no element ${selector}`];
    tabs_settle();
    const probe = root.appendChild(document.createElement('div'));
    const found = [];
    const properties = names(part);
    if (style['transition-duration'] !== '0s') properties.add('transition-property');
    for (const property of properties) {
        const value = style[property];
        // A value that layout, the parent or the instance decides.
        if (value === undefined || value.result !== undefined || value.inherited !== undefined
            || value.instance !== undefined || value.auto) continue;
        const want = expected(probe, property, value, pseudo);
        const got = getComputedStyle(element, pseudo || null).getPropertyValue(property);
        if (got !== want) found.push(`${id} ${property}: ${got} instead of ${want} (${key})`);
    }
    probe.remove();
    return found;
}
"#)]
extern "C" {
    fn tabs_settle();
    fn tabs_tokens(element: &Element, json: &str, theme: &str);
    fn tabs_differences(
        root: &Element,
        json: &str,
        id: &str,
        selector: &str,
        pseudo: &str,
        key: &str,
    ) -> Vec<String>;
}

/// A view mounted in an element of its own, removed when dropped.
struct Page {
    mount: DomMount,
    host: HtmlElement,
    style: Element,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.host.remove();
        self.style.remove();
    }
}

impl Page {
    fn new(view: impl Component + 'static, css: &str) -> Self {
        let doc = document();
        let host: HtmlElement = doc.create_element("div").unwrap().unchecked_into();
        host.set_id("app");
        let style = doc.create_element("style").unwrap();
        style.set_text_content(Some(css));
        doc.head().unwrap().append_child(&style).unwrap();
        doc.body().unwrap().append_child(&host).unwrap();
        let app = mikui_web::prelude::Mikui::from_core(CoreMikui::new().child(view)).unwrap();
        host.remove_attribute("id").unwrap();
        let mount = app.mount().unwrap();
        Self { mount, host, style }
    }

    fn all(&self, selector: &str) -> Vec<Element> {
        let found = self.mount.root().query_selector_all(selector).unwrap();
        (0..found.length())
            .map(|i| found.item(i).unwrap().unchecked_into())
            .collect()
    }

    fn one(&self, selector: &str) -> Element {
        self.all(selector).remove(0)
    }
}

const ICONS: [&str; 4] = ["none", "plain", "inline-start", "inline-end"];
const VARIANTS: [(&str, TabsVariant); 2] = [
    ("default", TabsVariant::Default),
    ("line", TabsVariant::Line),
];
const ORIENTATIONS: [(&str, TabsOrientation); 2] = [
    ("horizontal", TabsOrientation::Horizontal),
    ("vertical", TabsOrientation::Vertical),
];

fn item(label: &str, icon: &str, disabled: bool) -> TabItem {
    let svg = mikui_svg::parse_svg(r#"<svg viewBox="0 0 16 16"><path d="M2 2h12v12H2z"/></svg>"#);
    let item = TabItem::new(label)
        .disabled(disabled)
        .content(Text::new("panel"));
    match icon {
        "plain" => item.icon(svg.unwrap()),
        "inline-start" => item.icon_at(ButtonIconPosition::Start, svg.unwrap()),
        "inline-end" => item.icon_at(ButtonIconPosition::End, svg.unwrap()),
        _ => item,
    }
}

fn computed(element: &Element, property: &str) -> String {
    let style = web_sys::window().unwrap().get_computed_style(element);
    style
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn focus_visibly(element: &Element) {
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"focusVisible".into(), &true.into()).unwrap();
    let focus: js_sys::Function = js_sys::Reflect::get(element, &"focus".into())
        .unwrap()
        .unchecked_into();
    focus.call1(element, &options).unwrap();
    assert!(element.matches(":focus-visible").unwrap());
}

/// One first tab as the specimen, and a second that takes the selection when
/// the specimen has not got it.
fn specimen(
    variant: TabsVariant,
    orientation: TabsOrientation,
    selected: bool,
    disabled: bool,
    icon: &str,
) -> Tabs {
    Tabs::new()
        .variant(variant)
        .orientation(orientation)
        .item(item("Label", icon, disabled))
        .item(item("Other", "none", false))
        .selected(usize::from(!selected))
}

fn assert_measured(theme: &str) {
    let mut found = Vec::new();
    let class = if theme == "dark" { "dark" } else { "" };
    for dir in ["ltr", "rtl"] {
        for (variant_name, variant) in VARIANTS {
            for (orientation_name, orientation) in ORIENTATIONS {
                for (icon, disabled, selected) in ICONS.into_iter().flat_map(|icon| {
                    [(false, false), (false, true), (true, false), (true, true)]
                        .map(|(disabled, selected)| (icon, disabled, selected))
                }) {
                    let page = Page::new(
                        specimen(variant, orientation, selected, disabled, icon),
                        SHEET,
                    );
                    page.host.set_class_name(class);
                    page.host.set_attribute("dir", dir).unwrap();
                    tabs_tokens(&page.host, TRIGGER, theme);
                    let root = page.mount.root().clone();
                    let trigger = "[role=tab]";
                    let at = |state: &str| {
                        format!("theme={theme},dir={dir},state={state},variant={variant_name},orientation={orientation_name}")
                    };
                    for state in ["rest", "focus"] {
                        if state == "focus" {
                            focus_visibly(&page.one(trigger));
                        }
                        let key = format!(
                            "{},selected={selected},disabled={disabled},icon={icon}",
                            at(state)
                        );
                        found.extend(tabs_differences(
                            &root,
                            TRIGGER,
                            "tabs-trigger/root",
                            trigger,
                            "",
                            &key,
                        ));
                        if icon == "none" {
                            let key = format!(
                                "{},selected={selected},disabled={disabled},icon=none",
                                at(state)
                            );
                            found.extend(tabs_differences(
                                &root,
                                TRIGGER,
                                "tabs-trigger/underline",
                                trigger,
                                "::after",
                                &key,
                            ));
                        }
                    }
                    if disabled || !selected {
                        continue;
                    }
                    if icon == "none" {
                        for (id, selector) in [
                            ("tabs/root", ".tabs"),
                            ("tabs/list", "[role=tablist]"),
                            ("tabs/panel", "[role=tabpanel]:not([hidden])"),
                        ] {
                            found.extend(tabs_differences(
                                &root,
                                ROOT,
                                id,
                                selector,
                                "",
                                &at("rest"),
                            ));
                        }
                    } else if variant_name == "default" && orientation_name == "horizontal" {
                        let key = format!("theme={theme},dir={dir},state=rest,icon={icon}");
                        found.extend(tabs_differences(
                            &root,
                            ICON,
                            "tabs-icon/root",
                            "[role=tab] > svg",
                            "",
                            &key,
                        ));
                    }
                }
            }
        }
    }
    let count = found.len();
    // One example of each part and property is enough to read.
    let mut seen = std::collections::HashSet::new();
    found.retain(|line| seen.insert(line.split(':').next().unwrap().to_owned()));
    assert!(
        found.is_empty(),
        "{count} differences:\n{}",
        found.join("\n")
    );
}

#[wasm_bindgen_test]
fn light_styles_are_the_measured_ones() {
    assert_measured("light");
}

#[wasm_bindgen_test]
fn dark_styles_are_the_measured_ones() {
    assert_measured("dark");
}

/// A list of values of `tabs-placed.tsx`.
fn placed(name: &str) -> Vec<Value> {
    let from = PLACED.split(&format!("const {name} = ")).nth(1).unwrap();
    serde_json::from_str(from.lines().next().unwrap()).unwrap()
}

#[wasm_bindgen_test]
fn boxes_are_where_the_reference_has_them() {
    let positions: Value = serde_json::from_str(POSITIONS).unwrap();
    let (labels, widths) = (placed("labels"), placed("boxes"));
    let mut found = Vec::new();
    for case in positions["cases"].as_array().unwrap() {
        let is = |key: &str, value: &str| case[key].as_str() == Some(value);
        let number =
            |key: &str| -> Option<usize> { case[key].as_str().map(|n| n.parse().unwrap()) };
        let (boxed, rtl) = (is("content", "box"), is("dir", "rtl"));
        let panels = !is("panels", "false");
        let count = number("tabs").unwrap();
        let mut view = Tabs::new()
            .variant(VARIANTS[usize::from(is("variant", "line"))].1)
            .orientation(ORIENTATIONS[usize::from(is("orientation", "vertical"))].1)
            .selected(number("selected").unwrap());
        for i in 0..count {
            let item = TabItem::new(labels[i % labels.len()].as_str().unwrap());
            view = view.item(match panels {
                true if boxed => item.content(View::new().class("filler")),
                true => item.content(Text::new("Only text")),
                false => item,
            });
        }
        // The reference's content that needs no font, in the labels' place.
        let mut css = format!("{SHEET} [data-mikui-root] {{ display: contents !important; }} .filler {{ width: 80px; height: 40px; }} [role=tabpanel] p {{ margin: 0; }}");
        if boxed {
            for i in 0..count {
                css += &format!(
                    "[role=tab]:nth-child({}) > span {{ display: inline-block; width: {}px; height: 20px; overflow: hidden; font-size: 0; }}",
                    i + 1,
                    widths[i % widths.len()]
                );
            }
        }
        let page = Page::new(view, &css);
        let style = page.host.style();
        let rows = number("height").map(|_| "minmax(0, 1fr)").unwrap_or("none");
        let height = number("height").map(|h| format!("height: {h}px;"));
        style.set_css_text(&format!(
            "position: fixed; top: 0; left: 0; display: grid; grid-template-columns: minmax(0, 1fr); grid-template-rows: {rows}; width: {}px; {}",
            case["root"]["width"],
            height.unwrap_or_default()
        ));
        page.host
            .set_attribute("dir", if rtl { "rtl" } else { "ltr" })
            .unwrap();
        let origin = page.one(".tabs").get_bounding_client_rect();
        let mut check = |what: String, element: Element, want: &Value| {
            let got = element.get_bounding_client_rect();
            let at = |key: &str| want[key].as_f64().unwrap();
            let mut pairs = vec![
                (
                    "y",
                    got.y() - origin.y(),
                    at("y") - case["root"]["y"].as_f64().unwrap(),
                ),
                ("height", got.height(), at("height")),
            ];
            // Without the boxes, widths and what follows them depend on the font.
            if boxed {
                let x = at("x") - case["root"]["x"].as_f64().unwrap();
                pairs.push(("x", got.x() - origin.x(), x));
                pairs.push(("width", got.width(), at("width")));
            }
            for (side, got, want) in pairs {
                if (got - want).abs() > 0.02 {
                    found.push(format!("{what} {side}: {got} instead of {want} in {case}"));
                }
            }
        };
        check("root".into(), page.one(".tabs"), &case["root"]);
        check("list".into(), page.one("[role=tablist]"), &case["list"]);
        let triggers = case["triggers"].as_array().unwrap();
        assert_eq!(page.all("[role=tab]").len(), triggers.len());
        for (i, (element, want)) in page.all("[role=tab]").into_iter().zip(triggers).enumerate() {
            check(format!("trigger {i}"), element, want);
        }
        let shown = page.all("[role=tabpanel]:not([hidden])");
        assert_eq!(shown.len(), usize::from(panels));
        for element in shown {
            check("panel".into(), element, &case["panel"]);
        }
    }
    assert!(
        found.is_empty(),
        "{} differences:\n{}",
        found.len(),
        found[..found.len().min(30)].join("\n")
    );
}

#[wasm_bindgen_test]
fn a_press_passes_a_disabled_trigger_which_still_shows_its_focus() {
    let page = Page::new(
        specimen(
            TabsVariant::Default,
            TabsOrientation::Horizontal,
            false,
            true,
            "none",
        ),
        SHEET,
    );
    page.host
        .set_attribute("style", "position: fixed; top: 0; left: 0; z-index: 9999")
        .unwrap();
    let triggers = page.all("[role=tab]");
    let hit = |element: &Element| {
        let rect = element.get_bounding_client_rect();
        let at = document().element_from_point(
            (rect.x() + rect.width() / 2.0) as f32,
            (rect.y() + rect.height() / 2.0) as f32,
        );
        element.contains(at.as_deref())
    };
    assert!(!hit(&triggers[0]));
    assert!(hit(&triggers[1]));
    assert_eq!(computed(&triggers[0], "box-shadow"), "none");
    focus_visibly(&triggers[0]);
    tabs_settle();
    assert_ne!(computed(&triggers[0], "box-shadow"), "none");
    assert_eq!(computed(&triggers[0], "outline-style"), "solid");
}

#[wasm_bindgen_test]
fn a_page_without_a_reset_gives_the_trigger_its_font() {
    let page = Page::new(
        Tabs::new().tab("a", Text::new("a")),
        &format!("{SHEET} #box {{ font-family: serif; letter-spacing: 2px; font-style: italic; }}"),
    );
    page.host.set_id("box");
    let trigger = page.one("[role=tab]");
    for (property, value) in [
        ("font-family", "serif"),
        ("letter-spacing", "2px"),
        ("font-style", "italic"),
        ("margin-top", "0px"),
        ("margin-left", "0px"),
    ] {
        assert_eq!(computed(&trigger, property), value, "{property}");
    }
}

#[wasm_bindgen_test]
fn a_callers_classes_win_over_the_measured_rules() {
    let page = Page::new(
        Tabs::new().tab("a", Text::new("a")).class("gap-1 narrow"),
        &format!("{SHEET} .gap-1 {{ gap: 4px; }} .narrow {{ width: 123px; }}"),
    );
    let wrapper = page.one(".tabs");
    assert_eq!(computed(&wrapper, "row-gap"), "4px");
    assert_eq!(computed(&wrapper, "width"), "123px");
    let page = Page::new(Tabs::new().tab("a", Text::new("a")).class("hidden"), SHEET);
    assert_eq!(computed(&page.one(".tabs"), "display"), "none");
}

#[wasm_bindgen_test]
fn a_shadow_root_has_bare_buttons_until_it_has_the_stylesheet() {
    let page = Page::new(
        Tabs::new()
            .tab("a", Text::new("a"))
            .tab("b", Text::new("b")),
        SHEET,
    );
    let shadow_host = document().create_element("div").unwrap();
    document()
        .body()
        .unwrap()
        .append_child(&shadow_host)
        .unwrap();
    let init = web_sys::ShadowRootInit::new(web_sys::ShadowRootMode::Open);
    let shadow = shadow_host.attach_shadow(&init).unwrap();
    shadow.append_child(&page.host).unwrap();
    let trigger = page.one("[role=tab]");
    let hidden = page.one("[role=tabpanel][hidden]");
    assert_eq!(computed(&trigger, "display"), "inline-block");
    assert_eq!(computed(&hidden, "display"), "none");
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(SHEET));
    shadow.append_child(&style).unwrap();
    assert_eq!(computed(&trigger, "display"), "flex");
    assert_eq!(computed(&hidden, "display"), "none");
    shadow_host.remove();
}
