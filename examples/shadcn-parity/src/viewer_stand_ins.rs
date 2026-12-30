//! `viewer-stand-ins.json` against what the examples mount (#1367). An entry
//! goes away only with the real component: removing it while the substitute is
//! still there fails, and so does keeping it once the substitute is gone.
use std::collections::BTreeSet;

use mikui_core::components::{
    select::is_native, slider, Mikui, Select, SelectOption, Slider, SliderOrientation, View,
};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId, NodeKind};
use serde_json::Value;

const LIST: &str = include_str!("../viewer-stand-ins.json");

/// Example, part, renderer.
type Entry = (String, String, String);

const DOM: &[&str] = &["dom"];
const WEBGPU: &[&str] = &["webgpu"];
const BOTH: &[&str] = &["dom", "webgpu"];

fn add(found: &mut BTreeSet<Entry>, key: &str, part: &str, renderers: &[&str]) {
    for renderer in renderers {
        found.insert((key.into(), part.into(), (*renderer).into()));
    }
}

/// Pages with a row descriptor, and so with single examples.
fn pages() -> Vec<String> {
    let catalogue: Vec<Value> =
        serde_json::from_str(include_str!("../viewer-catalogue.json")).unwrap();
    let ids = catalogue
        .iter()
        .map(|page| page["id"].as_str().unwrap().to_owned());
    ids.filter(|id| read(&format!("examples/shadcn-parity/viewer-{id}-rows.json")).is_some())
        .collect()
}

fn examples_of(page: &str) -> Vec<String> {
    let rows = read(&format!("examples/shadcn-parity/viewer-{page}-rows.json"))
        .unwrap_or_else(|| panic!("{page} has no examples"));
    let rows: Vec<Value> = serde_json::from_str(&rows).unwrap();
    rows.iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect()
}

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR"))).ok()
}

/// Every entry on the list, once per renderer.
fn listed() -> BTreeSet<Entry> {
    let list: Value = serde_json::from_str(LIST).unwrap();
    let mut all = BTreeSet::new();
    for (key, entries) in list["examples"].as_object().unwrap() {
        for entry in entries.as_array().unwrap() {
            let part = entry["part"].as_str().unwrap();
            for renderer in entry["renderers"].as_array().unwrap() {
                let renderer = renderer.as_str().unwrap().to_owned();
                assert!(
                    all.insert((key.clone(), part.to_owned(), renderer)),
                    "{key} lists {part} twice"
                );
            }
        }
    }
    all
}

fn subtree(tree: &AppTree, id: NodeId, visit: &mut impl FnMut(&str, &Value)) {
    let node = tree.get(id).unwrap();
    if let NodeKind::Custom { type_name, props } = &node.kind {
        visit(type_name, props);
    }
    for &child in &node.children {
        subtree(tree, child, visit);
    }
}

fn reference_of(page: &str, example: &str) -> Option<String> {
    let path = format!("examples/shadcn-parity/viewer-reference/examples/{page}-{example}.tsx");
    // A few references have another file name. They count as without one.
    read(&path)
}

/// Fewer switches than the reference's example mounts. `Toggle` without
/// `pressed` lowers to the same node as `Switch`, and is one.
fn lacks_a_switch(reference: &str, toggles: usize) -> bool {
    let wanted = reference
        .split("<Switch")
        .skip(1)
        .filter(|rest| rest.starts_with(char::is_whitespace))
        .count();
    toggles < wanted
}

/// The thumbs and direction of a Slider.
type Shape = (usize, SliderOrientation);

/// Each Slider below `id`, `id` included.
fn sliders_below(tree: &AppTree, id: NodeId) -> Vec<Shape> {
    let mut seen = Vec::new();
    let mut shapes = Vec::new();
    let mut ids = vec![id];
    while let Some(id) = ids.pop() {
        ids.extend(&tree.get(id).unwrap().children);
        let Some(read) = slider::read(tree, id) else {
            // The Message Scroller's rail is a Slider of its own, which `read`
            // does not know: one thumb, horizontal.
            let attributes = tree.presentation::<ElementAttributes>(id);
            let thumb = ("data-slot", "slider-thumb".to_owned());
            if attributes.is_some_and(|a| a.0.contains(&thumb)) {
                shapes.push((1, SliderOrientation::Horizontal));
            }
            continue;
        };
        // A thumb and a RangeSlider's group answer too. A custom node has no
        // thumbs, and each one counts.
        if read.thumbs.is_empty() || !seen.contains(&read.thumbs) {
            shapes.push((read.values.len(), read.orientation));
            seen.push(read.thumbs);
        }
    }
    shapes
}

/// Each `<Slider>` of a reference's source.
fn reference_sliders(source: &str) -> Vec<Shape> {
    let tags = source
        .split("<Slider")
        .skip(1)
        .filter(|rest| rest.starts_with(char::is_whitespace));
    tags.map(|rest| {
        let tag = &rest[..rest.find("/>").expect("a self-closing Slider")];
        let value = [
            " value={",
            "\nvalue={",
            " defaultValue={",
            "\ndefaultValue={",
        ]
        .iter()
        .find_map(|name| Some(tag.split_once(name)?.1))
        .expect("a Slider with a value");
        let list = if let Some(list) = value.strip_prefix('[') {
            list
        } else {
            let name = &value[..value.find('}').unwrap()];
            let declared = [
                format!("const {name} = ["),
                format!(
                    "[{name}, set{}{}] = React.useState([",
                    name[..1].to_uppercase(),
                    &name[1..]
                ),
            ];
            let declared = declared
                .iter()
                .find_map(|start| Some(source.split_once(start.as_str())?.1));
            declared.unwrap_or_else(|| panic!("the thumbs of {name} are not known"))
        };
        let thumbs = list[..list.find(']').unwrap()].split(',').count();
        let way = if tag.contains("orientation=\"vertical\"") {
            SliderOrientation::Vertical
        } else {
            SliderOrientation::Horizontal
        };
        (thumbs, way)
    })
    .collect()
}

/// Whether a Slider of the reference's has none of its own here, with as many
/// thumbs and the same direction.
fn lacks_a_slider(reference: &str, mut shown: Vec<Shape>) -> bool {
    let mut wanted = reference_sliders(reference);
    wanted.sort_by_key(|&(thumbs, _)| std::cmp::Reverse(thumbs));
    shown.sort_by_key(|&(thumbs, _)| thumbs);
    wanted.iter().any(|&(thumbs, way)| {
        let found = shown.iter().position(|&(n, o)| n >= thumbs && o == way);
        found.map(|at| shown.remove(at)).is_none()
    })
}

/// The reference itself uses the browser's menu: Native Select, or the month
/// and year of a Calendar. Ours is then the real component.
fn reference_has_a_browser_select(page: &str, example: &str) -> bool {
    // Without a file, a browser select of ours has to be on the list.
    reference_of(page, example).is_some_and(|source| {
        source.contains("<NativeSelect") || source.contains("captionLayout=\"dropdown\"")
    })
}

/// The renderers that show a page's examples. The WebGPU pane of a page without
/// a canvas host shows a message, so nothing stands in for anything there.
fn renderers_of(page: &str) -> &'static [&'static str] {
    let pane = include_str!("../viewer-pane.mjs");
    let start = pane.find("const noCanvasHost = new Map([").unwrap();
    let list = &pane[start..start + pane[start..].find("]);").unwrap()];
    if list.contains(&format!("['{page}',")) {
        DOM
    } else {
        BOTH
    }
}

/// The part that a `"select"` node stands in for, if it does. The real Select
/// never does. `browser` is whether the reference uses the browser's menu in
/// this example too.
fn select_stand_in(props: &Value, browser: bool) -> Option<&'static str> {
    if !is_native(props) {
        return None;
    }
    match props["id"].as_str().unwrap_or_default() {
        // The reference's picker is its own Select, on every page.
        "language-selector" | "button-language-selector" => Some("Select, as language picker"),
        _ if browser => None,
        _ => Some("Select"),
    }
}

/// The substitutes that show in the mounted tree, on any page. Both renderers
/// draw this one tree.
fn mounted() -> BTreeSet<Entry> {
    let mut found = BTreeSet::new();
    for page in pages() {
        let app = Mikui::new().child(super::viewer::content(&page));
        let tree = app.tree();
        let renderers = renderers_of(&page);
        for example in examples_of(&page) {
            // The Button page has rows of its own.
            let classes = [
                format!("sample-id-{example}"),
                format!("button-sample-{example}"),
            ];
            let is_row = |class: &str| classes.iter().any(|name| name == class);
            let row = tree
                .nodes()
                .find(|node| node.class.raw().split_whitespace().any(is_row))
                .unwrap_or_else(|| panic!("{page}/{example} is not in the mounted page"));
            let key = format!("{page}/{example}");
            let native = reference_has_a_browser_select(&page, &example);
            let mut toggles = 0;
            subtree(tree, row.id, &mut |type_name, props| match type_name {
                "select" => {
                    if let Some(part) = select_stand_in(props, native) {
                        add(&mut found, &key, part, renderers);
                    }
                }
                "toggle" => toggles += 1,
                _ => {}
            });
            let Some(source) = reference_of(&page, &example) else {
                continue;
            };
            if lacks_a_switch(&source, toggles) {
                add(&mut found, &key, "Switch", renderers);
            }
            if lacks_a_slider(&source, sliders_below(tree, row.id)) {
                add(&mut found, &key, "Slider", renderers);
            }
        }
    }
    found
}

/// Substitutes that the tree does not tell apart, by the code that makes each
/// one. When that code moves or gets another name, change it here too.
/// Examples, part, renderers, file, code.
type Written = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
);

const WRITTEN: &[Written] = &[
    ("attachment/trigger", "Dialog", WEBGPU, "viewer_attachment", ".attach_browser_dialog("),
    ("button/button-group", "Button Group around three groups", BOTH, "viewer_button", "fn grouped() -> View"),
    ("code-block/chat", "Message", BOTH, "viewer_code_block", r#".child(question("How do I stream a response?"))"#),
    ("code-block/markdown", "Message with Markdown", BOTH, "viewer_code_block", r#".child(words("Wrap the value"#),
    ("code-block/trace", "Trace", BOTH, "viewer_code_block", r#"Collapsible::new("Ran node --version")"#),
    ("code-block/typeset", "Typeset prose", BOTH, "viewer_code_block", r#"words("Create a route handler that calls streamText"#),
    ("collapsible/settings", "Field", BOTH, "viewer_collapsible", r#"Label::new(label).for_id(id).class("sr-only")"#),
    ("combobox/rtl", "Field", BOTH, "viewer_combobox", r#"Text::new(label).class("text-sm leading-snug font-medium")"#),
    ("command/basic command/shortcuts command/groups command/scrollable", "Command in a Dialog", WEBGPU, "viewer_command", ".attach_browser_dialog("),
    ("data-table/demo data-table/rtl", "Dropdown Menu with checkboxes, for the columns", BOTH, "viewer_data_table", "Popover::new(t.columns"),
    ("date-picker/basic date-picker/range date-picker/dob date-picker/time", "Field", BOTH, "viewer_date_picker", "fn column(class: &str, label: &str, button: Button) -> View"),
    ("date-picker/input date-picker/natural-language", "Field", BOTH, "viewer_date_picker", "fn editor(kind: Example, label: &str, value: &str, placeholder: &str, class: &str) -> View"),
    ("date-picker/demo date-picker/basic date-picker/range date-picker/dob date-picker/input date-picker/time date-picker/natural-language date-picker/rtl", "Popover with Calendar", WEBGPU, "viewer_date_picker", ".attach_browser_date_picker("),
    ("drawer/demo", "Radio Group with choice cards", BOTH, "viewer_drawer", "RadioCards::new("),
    ("drawer/dialog", "Dialog on a wide screen", BOTH, "viewer_drawer", ".wide_side(Edge::Center)"),
    ("field/choice-card", "Radio Group with choice cards", BOTH, "viewer_field", "RadioCards::new("),
    ("message-scroller/anchoring", "Toggle Group", BOTH, "message_scroller/turns", r#"("data-slot", "toggle-group".into())"#),
    ("message-scroller/animation", "Select", BOTH, "message_scroller/motion", "DropdownMenu::new(trigger)"),
    ("message-scroller/demo message-scroller/streaming message-scroller/previous-context", "Input Group", BOTH, "message_scroller/chat", r#"("data-slot", "input-group".into())"#),
    ("message-scroller/load-history", "Toast", BOTH, "message_scroller/controls", "pub(super) fn notice("),
    ("message-scroller/opening-position", "Tabs", BOTH, "message_scroller/controls", r#"("data-slot", "tabs-list".into())"#),
    ("questionnaire/dialog", "Dialog", BOTH, "viewer_questionnaire", "fn dialog() -> Questionnaire"),
    ("sheet/demo sheet/side sheet/rtl", "Sheet header and footer", DOM, "viewer_sheet", r#"Text::new(title).class("sheet-title")"#),
    ("sheet/no-close-button", "Sheet header", DOM, "viewer_sheet", r#"Text::new(title).class("sheet-title")"#),
    ("sidebar/demo", "Sidebar parts", DOM, "viewer_sidebar", "fn item(label: &str, icon: Option<&str>) -> Button"),
    (
        "bubble/link-button bubble/reactions drawer/demo marker/link-button questionnaire/demo questionnaire/multiple questionnaire/freeform questionnaire/skip questionnaire/shortcuts questionnaire/validation questionnaire/controlled questionnaire/resume questionnaire/conditional questionnaire/navigation-state questionnaire/progress questionnaire/animated questionnaire/card questionnaire/dialog",
        "Toast",
        WEBGPU,
        "viewer_toast",
        "ToastViewport::new(",
    ),
    ("input-otp/pattern input-otp/form input-otp/rtl", "Field", BOTH, "viewer_input_otp", "fn otp_label(id: &str, name: &str) -> Label"),
    ("message-scroller/demo message-scroller/anchoring message-scroller/group-chat message-scroller/previous-context message-scroller/streaming message-scroller/opening-position message-scroller/load-history message-scroller/animation message-scroller/commands message-scroller/visibility message-scroller/scrollable", "Card", BOTH, "message_scroller", "tree.push_view(parent, recipe::HEADER)"),
    ("questionnaire/card questionnaire/validation", "Card", BOTH, "questionnaire/parts", "tree.set_presentation(form, style::CARD_SURFACE)"),
    ("skeleton/card", "Card header", BOTH, "viewer_skeleton", r#".class("flex flex-col gap-1")"#),
    ("collapsible/file-tree", "Card header", BOTH, "viewer_collapsible", "CardContent::new().child(\n                Tabs::new()"),
    ("carousel/demo carousel/size carousel/spacing carousel/api carousel/plugin carousel/rtl", "Card content", BOTH, "viewer_carousel", "Card::new().class(\"flex flex-col py-4\").child(\n                AspectRatio::new()"),
    ("carousel/orientation", "Card content", BOTH, "viewer_carousel", ".class(\"flex items-center justify-center\")\n                .child(text)\n        } else {"),
    ("input/inline", "Field", BOTH, "viewer_input", "fn inline() -> FieldGroup"),
    ("chart/demo", "Card", BOTH, "viewer_chart", "summary: Some("),
];

fn written() -> BTreeSet<Entry> {
    let mut found = BTreeSet::new();
    for (examples, part, renderers, file, code) in WRITTEN {
        let path = if file.starts_with("viewer_") {
            format!("examples/shadcn-parity/src/{file}.rs")
        } else {
            format!("crates/core/src/components/{file}.rs")
        };
        if read(&path).is_some_and(|source| source.contains(code)) {
            for key in examples.split(' ') {
                add(&mut found, key, part, renderers);
            }
        }
    }
    found
}

/// What the list lacks and what it has too much. Empty when they agree.
fn disagreements(listed: &BTreeSet<Entry>, shown: &BTreeSet<Entry>) -> Vec<String> {
    let missing = shown.difference(listed).map(|(key, part, renderer)| {
        format!("{key} still shows a substitute for {part} on {renderer}: keep it in viewer-stand-ins.json")
    });
    let extra = listed.difference(shown).map(|(key, part, renderer)| {
        format!("{key}: no substitute for {part} was found on {renderer}. If the real component is there, take the entry off viewer-stand-ins.json. If the code of the substitute only moved, change WRITTEN in viewer_stand_ins.rs")
    });
    missing.chain(extra).collect()
}

fn shown() -> BTreeSet<Entry> {
    mounted().union(&written()).cloned().collect()
}

#[test]
fn the_list_is_what_the_examples_show() {
    let problems = disagreements(&listed(), &shown());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn an_entry_cannot_go_while_its_substitute_stays() {
    let (listed, shown) = (listed(), shown());
    for entry in &listed {
        let mut without = listed.clone();
        without.remove(entry);
        assert_eq!(disagreements(&without, &shown).len(), 1, "{entry:?}");
        // The other way: the substitute is gone and the entry stays.
        let mut replaced = shown.clone();
        replaced.remove(entry);
        assert_eq!(disagreements(&listed, &replaced).len(), 1, "{entry:?}");
    }
}

/// A Switch replaced by something else is still found, on the references that
/// the examples are built from.
#[test]
fn a_new_substitute_for_a_switch_is_found() {
    for (page, example, count) in [
        ("switch", "demo", 1),
        ("switch", "choice-card", 2),
        ("field", "switch", 1),
        ("select", "align-item", 1),
    ] {
        let source = reference_of(page, example).unwrap();
        assert!(lacks_a_switch(&source, count - 1), "{page}/{example}");
        assert!(!lacks_a_switch(&source, count), "{page}/{example}");
    }
}

/// The substitutes that the Slider page showed before are still found.
#[test]
fn a_new_substitute_for_a_slider_is_found() {
    let shapes = |view: View| {
        let app = Mikui::new().child(view);
        sliders_below(app.tree(), app.tree().root())
    };
    let column = |sliders: Vec<Slider>| sliders.into_iter().fold(View::new(), View::child);
    let single = |value| Slider::new().max(100.0).value(value);
    let vertical = || single(50.0).orientation(SliderOrientation::Vertical);
    for (example, substitute, real) in [
        (
            "multiple",
            column([10.0, 20.0, 70.0].map(single).into()),
            column(vec![single(0.0).values([10.0, 20.0, 70.0])]),
        ),
        (
            "vertical",
            column(vec![single(50.0), single(25.0)]),
            column(vec![vertical(), vertical()]),
        ),
        (
            "range",
            column(vec![single(25.0)]),
            column(vec![single(0.0).values([25.0, 50.0])]),
        ),
    ] {
        let source = reference_of("slider", example).unwrap();
        assert!(lacks_a_slider(&source, shapes(substitute)), "{example}");
        assert!(!lacks_a_slider(&source, shapes(real)), "{example}");
    }
}

/// A native Select put where the reference has the real one is still found.
#[test]
fn a_native_select_in_place_of_the_real_one_is_found() {
    let found = |select: Select, browser| {
        let item = SelectOption::new("apple", "Apple");
        let app = Mikui::new().child(select.item(item));
        let tree = app.tree();
        let found = tree.nodes().find_map(|node| match &node.kind {
            NodeKind::Custom { type_name, props } if type_name == "select" => {
                Some(select_stand_in(props, browser))
            }
            _ => None,
        });
        found
    };
    assert_eq!(found(Select::native("Fruit"), false), Some(Some("Select")));
    assert_eq!(found(Select::native("Fruit"), true), Some(None));
    assert_eq!(found(Select::new(), false), Some(None));
    assert_eq!(
        found(Select::native("Language").id("language-selector"), true),
        Some(Some("Select, as language picker"))
    );
}

#[test]
fn every_entry_names_an_example_of_the_viewer() {
    for (key, _, _) in listed() {
        let (page, example) = key.split_once('/').unwrap();
        assert!(examples_of(page).iter().any(|id| id == example), "{key}");
    }
}
