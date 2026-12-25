//! The four Resizable examples. The DOM host projects each split with the
//! shared `WebResizable`. The browser canvas host has no Resizable mount.
use super::{viewer_rows::Rows, viewer_rtl::localized};
use mikui_core::components::{Component, Text, View};
use mikui_core::headless::ResizableOrientation;

/// The authored box around the outer split.
const FRAME: &str = "w-full max-w-96 rounded-lg border";

fn pane(label: &str, height: &str) -> View {
    View::new()
        .class(format!("flex {height} items-center justify-center p-6"))
        .child(Text::new(label).class("font-semibold"))
}

/// Two panes and the initial share of the first. The class names are the
/// DOM host's description of the split it mounts.
fn split(
    orientation: ResizableOrientation,
    primary: u8,
    class: &str,
    first: impl Component + 'static,
    second: impl Component + 'static,
) -> View {
    let axis = match orientation {
        ResizableOrientation::Horizontal => "horizontal",
        ResizableOrientation::Vertical => "vertical",
    };
    View::new()
        .class(format!(
            "resizable-split resizable-{axis} resizable-at-{primary} flex {class}"
        ))
        .child(first)
        .child(second)
}

fn nested(labels: [&str; 3]) -> View {
    use ResizableOrientation::{Horizontal, Vertical};
    let [one, two, three] = labels;
    split(
        Horizontal,
        50,
        FRAME,
        pane(one, "h-50"),
        split(
            Vertical,
            25,
            "h-full flex-col",
            pane(two, "h-full"),
            pane(three, "h-full"),
        ),
    )
}

fn demo() -> View {
    nested(["One", "Two", "Three"])
}

fn vertical() -> View {
    split(
        ResizableOrientation::Vertical,
        25,
        "w-full max-w-96 rounded-lg border flex-col h-50",
        pane("Header", "h-full"),
        pane("Content", "h-full"),
    )
}

fn handle() -> View {
    split(
        ResizableOrientation::Horizontal,
        25,
        FRAME,
        pane("Sidebar", "h-50"),
        pane("Content", "h-full"),
    )
}

fn rtl() -> View {
    localized(|language| {
        nested(match language {
            "en" => ["One", "Two", "Three"],
            "he" => ["אחד", "שניים", "שלושה"],
            _ => ["واحد", "اثنان", "ثلاثة"],
        })
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-resizable-rows.json"))
        .sample("demo", demo())
        .sample("vertical", vertical())
        .sample("handle", handle())
        .sample("rtl", rtl())
        .finish()
}

/// The one value `prefix` introduces. A missing or repeated token is an error.
#[cfg(any(test, all(target_arch = "wasm32", not(feature = "webgpu-canvas"))))]
fn authored<'a>(classes: &'a str, prefix: &str) -> Result<&'a str, String> {
    let mut values = classes
        .split_whitespace()
        .filter_map(|class| class.strip_prefix(prefix));
    match (values.next(), values.next()) {
        (Some(value), None) => Ok(value),
        _ => Err(format!("a split needs one {prefix}* class: {classes}")),
    }
}

/// The axis and first pane's percentage that `split` wrote.
#[cfg(any(test, all(target_arch = "wasm32", not(feature = "webgpu-canvas"))))]
fn split_config(classes: &str) -> Result<(ResizableOrientation, f64), String> {
    let has = |name: &str| classes.split_whitespace().any(|class| class == name);
    let orientation = match (has("resizable-horizontal"), has("resizable-vertical")) {
        (true, false) => ResizableOrientation::Horizontal,
        (false, true) => ResizableOrientation::Vertical,
        _ => return Err(format!("a split needs one axis class: {classes}")),
    };
    let value = authored(classes, "resizable-at-")?;
    let primary = value
        .parse::<u8>()
        .ok()
        .filter(|percent| *percent <= 100)
        .ok_or_else(|| format!("invalid split percentage: {value}"))?;
    Ok((orientation, f64::from(primary)))
}

/// Replace each authored split with a `WebResizable` around its two panes.
/// Inner splits come later in document order, so mount in reverse.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_splits() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_core::headless::{PanelLimits, Resizable};
    use mikui_web::resizable::WebResizable;
    use wasm_bindgen::JsValue;

    thread_local! {
        static SPLITS: std::cell::RefCell<Vec<WebResizable>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Resizable document unavailable"))?;
    let splits = document.query_selector_all(".resizable-split")?;
    for index in (0..splits.length()).rev() {
        let authored: web_sys::Element = wasm_bindgen::JsCast::dyn_into(
            splits
                .item(index)
                .ok_or_else(|| JsValue::from_str("Missing split"))?,
        )?;
        let classes = authored.class_name();
        let (orientation, primary) =
            split_config(&classes).map_err(|error| JsValue::from_str(&error))?;
        let model = Resizable::new(
            orientation,
            primary,
            PanelLimits::default(),
            PanelLimits::default(),
        )
        .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let (Some(first), Some(second)) = (
            authored.first_element_child(),
            authored.last_element_child(),
        ) else {
            return Err(JsValue::from_str("A split needs two panes"));
        };
        let label = first.text_content().unwrap_or_default();
        let host = WebResizable::new(&document, &label, model, [first, second])?;
        let root = host.element();
        root.set_class_name(&format!("{} {classes}", root.class_name()));
        authored.replace_with_with_node_1(&root)?;
        SPLITS.with_borrow_mut(|splits| splits.push(host));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;

    #[test]
    fn split_configuration_is_read_in_full_or_rejected() {
        use ResizableOrientation::{Horizontal, Vertical};
        assert_eq!(
            split_config("resizable-split resizable-vertical resizable-at-37 flex"),
            Ok((Vertical, 37.0))
        );
        assert_eq!(
            split_config("resizable-horizontal resizable-at-0"),
            Ok((Horizontal, 0.0))
        );
        for bad in [
            "resizable-horizontal",
            "resizable-at-25",
            "resizable-horizontal resizable-vertical resizable-at-25",
            "resizable-horizontal resizable-at-25 resizable-at-50",
            "resizable-horizontal resizable-at-101",
            "resizable-horizontal resizable-at-half",
            "resizable-horizontal resizable-at-",
        ] {
            assert!(split_config(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn six_splits_each_hold_two_panes() {
        let app = Mikui::new().child(examples());
        let tree = app.tree();
        let splits: Vec<_> = tree
            .nodes()
            .filter(|node| node.class.raw().contains("resizable-split"))
            .collect();
        assert_eq!(splits.len(), 6);
        assert!(splits.iter().all(|node| node.children.len() == 2));
        for (axis, expected) in [("horizontal", 3), ("vertical", 3)] {
            let count = splits
                .iter()
                .filter(|node| node.class.raw().contains(&format!("resizable-{axis} ")))
                .count();
            assert_eq!(count, expected, "{axis}");
        }
    }
}
