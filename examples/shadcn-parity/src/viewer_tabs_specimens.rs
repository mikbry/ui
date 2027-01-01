//! Every combination of the Tabs for `measured/`, and one Tabs that the
//! positions and behaviour scripts size and drive. It is not an example: no
//! viewer list names it.
use mikui_core::components::{
    Button, ButtonIconPosition, TabItem, Tabs, TabsOrientation, TabsVariant, Text, View,
};
use mikui_core::layout::Direction;

// Icon "app-window": Lucide, ISC, as on the Tabs examples page.
const APP_WINDOW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/><path d="M10 4v4"/><path d="M2 8h20"/><path d="M6 4v4"/></svg>"#;

const ICONS: [&str; 4] = ["none", "plain", "inline-start", "inline-end"];

/// The labels of `tabs-placed`, and the widths of its boxes, which need no font.
const LABELS: [&str; 5] = [
    "One",
    "Settings and privacy",
    "Billing",
    "Notification preferences",
    "Go",
];
#[cfg(target_arch = "wasm32")]
const BOXES: [u32; 5] = [20, 60, 35, 50, 25];

/// The attributes of a specimen, in the order of the reference's page.
type Specimen = [(&'static str, &'static str); 5];

fn specimens() -> Vec<Specimen> {
    let flags = ["false", "true"];
    let mut list = Vec::new();
    for variant in ["default", "line"] {
        for orientation in ["horizontal", "vertical"] {
            for selected in flags {
                for disabled in flags {
                    for icon in ICONS {
                        list.push([
                            ("data-specimen-variant", variant),
                            ("data-specimen-orientation", orientation),
                            ("data-specimen-selected", selected),
                            ("data-specimen-disabled", disabled),
                            ("data-specimen-icon", icon),
                        ]);
                    }
                }
            }
        }
    }
    list
}

#[cfg(target_arch = "wasm32")]
fn query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    search.trim_start_matches('?').split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| value.to_owned())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn query(_: &str) -> Option<String> {
    None
}

fn is(name: &str, value: &str) -> bool {
    query(name).is_some_and(|found| found == value)
}

fn directed(view: View) -> View {
    let right_to_left = query("lang").is_some_and(|lang| lang != "en");
    view.direction(if right_to_left {
        Direction::Rtl
    } else {
        Direction::Ltr
    })
}

fn orientation(name: &str) -> TabsOrientation {
    if name == "vertical" {
        TabsOrientation::Vertical
    } else {
        TabsOrientation::Horizontal
    }
}

fn variant(name: &str) -> TabsVariant {
    if name == "line" {
        TabsVariant::Line
    } else {
        TabsVariant::Default
    }
}

fn specimen(axes: Specimen) -> Tabs {
    let [(_, look), (_, direction), (_, selected), (_, disabled), (_, icon)] = axes;
    let item = TabItem::new("Label")
        .disabled(disabled == "true")
        .content(Text::new("Panel"));
    let document = || mikui::parse_svg(APP_WINDOW).expect("a valid icon");
    let item = match icon {
        "plain" => item.icon(document()),
        "inline-start" => item.icon_at(ButtonIconPosition::Start, document()),
        "inline-end" => item.icon_at(ButtonIconPosition::End, document()),
        _ => item,
    };
    let tabs = Tabs::new()
        .variant(variant(look))
        .orientation(orientation(direction))
        .item(item);
    if selected == "true" {
        tabs.selected(0)
    } else {
        // A Tabs cannot be given no selection: a second, unseen tab takes it.
        tabs.item(TabItem::new("")).selected(1)
    }
}

pub(super) fn examples() -> View {
    let grid = specimens().into_iter().fold(View::new(), |grid, axes| {
        grid.child(View::new().child(specimen(axes)))
    });
    #[cfg(feature = "webgpu-canvas")]
    let grid = grid.class("flex flex-col gap-12 py-12 px-18");
    directed(grid)
}

/// The content of a panel of `tabs-placed`; the first holds something to focus.
fn panel(index: usize, boxed: bool) -> View {
    if index == 0 {
        // A Button without a handler is no Tab stop.
        let button = Button::new(if boxed { "" } else { "Inside" }).on_press(|| {});
        View::new().child(if boxed {
            button.class("w-20 h-10 p-0")
        } else {
            button
        })
    } else if boxed {
        View::new().child(View::new().class("w-20 h-10"))
    } else {
        View::new().child(Text::new("Only text"))
    }
}

pub(super) fn placed_example() -> View {
    let number = |name: &str| query(name).and_then(|value| value.parse::<usize>().ok());
    let disabled: Vec<usize> = query("disabled")
        .unwrap_or_default()
        .replace("%2C", ",")
        .split(',')
        .filter_map(|value| value.parse().ok())
        .collect();
    let boxed = is("content", "box");
    let mut tabs = Tabs::new()
        .variant(variant(&query("variant").unwrap_or_default()))
        .orientation(orientation(&query("orientation").unwrap_or_default()))
        .activate_on_focus(is("activate", "true"));
    // A Tabs cannot be given no selection: a controlled one without a value
    // gets one that no tab has.
    if is("controlled", "true") {
        tabs = tabs.selected(number("selected").unwrap_or(usize::MAX));
    } else if let Some(selected) = number("selected") {
        tabs = tabs.default_selected(selected);
    }
    for index in 0..number("tabs").unwrap_or(3) {
        let mut item =
            TabItem::new(LABELS[index % LABELS.len()]).disabled(disabled.contains(&index));
        if !is("panels", "false") {
            item = item.content(panel(index, boxed));
        }
        tabs = tabs.item(item);
    }
    let placed = View::new();
    // The box that `mount` styles in the DOM pane. With no width it has the
    // 480 px that the reference's page leaves it.
    #[cfg(feature = "webgpu-canvas")]
    let (tabs, placed) = {
        // A spacing step of the class scale is 4px.
        let step = |pixels: usize| pixels as f32 / 4.0;
        let tabs = match number("height") {
            Some(height) => tabs.class(format!("h-{}", step(height))),
            None => tabs,
        };
        let width = step(number("width").unwrap_or(480));
        (tabs, placed.class(format!("flex flex-col w-{width}")))
    };
    let around = View::new()
        .child(Button::new("before").on_press(|| {}))
        .child(placed.child(tabs))
        .child(Button::new("after").on_press(|| {}));
    // Clear of the page's edges, where the DOM pane's fixed box is.
    #[cfg(feature = "webgpu-canvas")]
    let around = around.class("p-50");
    directed(around)
}

/// Gives the contents of `tabs-placed` the sizes of the reference's boxes.
#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn size_boxes(tree: &mut mikui_runtime::AppTree) {
    use mikui_core::components::tabs::{element, TabsPart};
    use mikui_runtime::view_geometry::{InlinePadding, ViewGeometry};
    use mikui_runtime::NodeKind;
    let boxed = is("content", "box");
    let labels: Vec<_> = tree
        .nodes()
        .filter(|_| boxed)
        .filter(|node| matches!(node.kind, NodeKind::Text { .. }))
        .filter_map(|node| {
            let parent = node.parent?;
            (element(tree, parent)?.part == TabsPart::Trigger).then_some((node.id, parent))
        })
        .collect();
    for (index, (label, trigger)) in labels.into_iter().enumerate() {
        tree.remove_node(label);
        let stand_in = tree
            .push_view(trigger, "h-5 shrink-0")
            .expect("a valid class");
        // Padding alone gives an empty View a width of any number of pixels.
        let width = InlinePadding {
            start: BOXES[index % BOXES.len()],
            end: 0,
        };
        tree.set_presentation(stand_in, width);
    }
    // A Button has a height of its own, whatever its class says. Without boxes
    // it is as high as its line of text.
    let buttons: Vec<_> = tree
        .nodes()
        .filter(|node| matches!(node.kind, NodeKind::Button { .. }))
        // Those inside the Tabs.
        .filter(|node| {
            std::iter::successors(node.parent, |&id| tree.get(id)?.parent)
                .any(|id| mikui_core::components::tabs::read(tree, id).is_some())
        })
        .map(|node| node.id)
        .collect();
    for id in buttons {
        let height = ViewGeometry {
            height: Some(if boxed { 40 } else { 20 }),
            ..Default::default()
        };
        tree.set_presentation(id, height);
    }
}

/// Lays the specimens out as the reference's page does, and names their
/// wrappers, or places the one Tabs.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount(placed: bool) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Tabs specimen missing");
    let all = |selector: &str| -> Result<Vec<web_sys::Element>, JsValue> {
        let found = document.query_selector_all(selector)?;
        Ok((0..found.length())
            .filter_map(|i| wasm_bindgen::JsCast::dyn_into(found.item(i)?).ok())
            .collect())
    };
    let roots = all("[data-slot=tabs]")?;
    if placed {
        return mount_placed(&all, roots.first().ok_or_else(missing)?);
    }
    let specimens = specimens();
    if roots.len() != specimens.len() {
        return Err(missing());
    }
    let mut grid = None;
    for (root, axes) in roots.iter().zip(specimens) {
        let wrapper = root.parent_element().ok_or_else(missing)?;
        for (name, value) in axes {
            wrapper.set_attribute(name, value)?;
        }
        // The reference's only trigger takes the Tab key, selected or not.
        if let Some(trigger) = root.query_selector("[role=tab]")? {
            trigger.set_attribute("tabindex", "0")?;
        }
        if let Some(unseen) = root.query_selector("[role=tab] + [role=tab]")? {
            unseen.set_attribute("style", "display:none")?;
        }
        grid = wrapper.parent_element();
    }
    for text in all("[data-slot=tabs-content] p")? {
        text.set_attribute("style", "margin:0;font:inherit")?;
    }
    // One column, 72 px in from each side, as the reference's page lays them out.
    grid.ok_or_else(missing)?
        .set_attribute("style", "display:grid;gap:48px;padding:48px 72px")
}

/// Names and sizes the parts of `tabs-placed` as the reference's page does.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
fn mount_placed(
    all: &dyn Fn(&str) -> Result<Vec<web_sys::Element>, wasm_bindgen::JsValue>,
    root: &web_sys::Element,
) -> Result<(), wasm_bindgen::JsValue> {
    let wrapper = root
        .parent_element()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("Tabs wrapper missing"))?;
    let width = query("width").map_or("right:400px".into(), |width| format!("width:{width}px"));
    let height = query("height").map_or(String::new(), |height| {
        format!("height:{height}px;grid-template-rows:minmax(0,1fr)")
    });
    wrapper.set_attribute("data-placed", "")?;
    wrapper.set_attribute(
        "style",
        &format!(
            "position:fixed;top:200px;left:400px;display:grid;grid-template-columns:minmax(0,1fr);{width};{height}"
        ),
    )?;
    if let Some(around) = wrapper.parent_element() {
        for (name, stop) in [("before", "top:0"), ("after", "top:40px")] {
            let selector = if name == "before" {
                ":scope > :first-child"
            } else {
                ":scope > :last-child"
            };
            if let Some(button) = around.query_selector(selector)? {
                button.set_attribute("data-stop", name)?;
                button.set_attribute("style", &format!("position:fixed;right:0;{stop}"))?;
            }
        }
    }
    let boxed = is("content", "box");
    for (index, trigger) in all("[data-slot=tabs-trigger]")?.iter().enumerate() {
        trigger.set_attribute("data-tab", &index.to_string())?;
        if let Some(label) = trigger.query_selector(":scope > span")?.filter(|_| boxed) {
            let width = BOXES[index % BOXES.len()];
            label.set_attribute(
                "style",
                &format!(
                    "display:inline-block;width:{width}px;height:20px;overflow:hidden;font-size:0"
                ),
            )?;
        }
    }
    for (index, panel) in all("[data-slot=tabs-content]")?.iter().enumerate() {
        panel.set_attribute("data-panel", &index.to_string())?;
        // The content is the panel's own, without the view around it.
        let Some(around) = panel.query_selector(":scope > *")? else {
            continue;
        };
        around.set_attribute("style", "display:contents")?;
        let Some(content) = around.query_selector(":scope > *")? else {
            continue;
        };
        if index == 0 {
            content.set_attribute("data-inside", "")?;
        }
        let style = match (boxed, index) {
            (true, 0) => "display:block;width:80px;height:40px;padding:0;border:0",
            (true, _) => "width:80px;height:40px",
            // As the reference's bare button: the text of the panel, no box of its own.
            (false, 0) => "height:auto;padding:0;border:0;font:inherit",
            (false, _) => "margin:0;font:inherit",
        };
        content.set_attribute("style", style)?;
    }
    Ok(())
}
