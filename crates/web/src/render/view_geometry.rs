use mikui_core::components::slider::SliderPart;
use mikui_runtime::{
    view_geometry::{
        Along, ElementAttributes, FollowChildVisibility, OnTop, ReverseRow, ShownAt,
        TextContentHeight, ViewGeometry,
    },
    AppTree, NodeId, NodeKind, BREAKPOINT_MD_PX, BREAKPOINT_SM_PX,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use wasm_bindgen::{closure::Closure, JsValue};
use web_sys::Element;

const LAYOUT_HIDDEN: &str = "data-mikui-layout-hidden";

#[derive(Clone, Copy, PartialEq, Eq)]
struct LayoutFrame {
    hidden: bool,
    direction: Option<&'static str>,
}

#[derive(Clone)]
struct ViewportLayout {
    frames: [LayoutFrame; 3],
    display: String,
    /// Kept apart from the frames: its width is any width, theirs are the
    /// stylesheet's two.
    shown: Option<ShownAt>,
}

struct ResizeBinding {
    key: u32,
    element: Element,
}

impl ResizeBinding {
    fn apply(&self, window: &web_sys::Window) {
        let layout = RESIZE_LAYOUTS.with_borrow(|layouts| layouts.get(&self.key).cloned());
        if let Some(layout) = layout {
            let _ = layout.apply(&self.element, super::viewport_width_px(Some(window)));
        }
    }
}

impl Drop for ResizeBinding {
    fn drop(&mut self) {
        RESIZE_KEYS.with(|keys| keys.delete(&self.element));
        RESIZE_LAYOUTS.with_borrow_mut(|layouts| layouts.remove(&self.key));
    }
}

thread_local! {
    static RESIZE_KEYS: js_sys::WeakMap<Element, JsValue> = js_sys::WeakMap::new_typed();
    static RESIZE_LAYOUTS: RefCell<HashMap<u32, ViewportLayout>> = RefCell::new(HashMap::new());
    static NEXT_RESIZE_KEY: Cell<u32> = const { Cell::new(0) };
}

impl ViewportLayout {
    fn apply(&self, element: &Element, width: f32) -> Result<(), JsValue> {
        let frame = self.frames
            [usize::from(width >= BREAKPOINT_SM_PX) + usize::from(width >= BREAKPOINT_MD_PX)];
        let style = super::table_element_style(element)?;
        if let Some(direction) = frame.direction {
            style.set_property("flex-direction", direction)?;
        }
        let hidden = frame.hidden || self.shown.is_some_and(|shown| !shown.at(width));
        let managed_hidden = element.has_attribute(LAYOUT_HIDDEN);
        // A structural wrapper only owns the visibility it added. Allow a
        // surrounding host to hide it independently.
        if frame.direction.is_none() && element.has_attribute("hidden") && !managed_hidden {
            return Ok(());
        }
        if hidden {
            for name in [LAYOUT_HIDDEN, "hidden"] {
                if !element.has_attribute(name) {
                    element.set_attribute(name, "")?;
                }
            }
            style.set_property("display", "none")?;
        } else if managed_hidden || frame.direction.is_some() {
            element.remove_attribute(LAYOUT_HIDDEN)?;
            element.remove_attribute("hidden")?;
            if frame.direction.is_some() {
                style.set_property("display", "flex")?;
            } else if self.display.is_empty() {
                style.remove_property("display")?;
            } else {
                style.set_property("display", &self.display)?;
            }
        }
        Ok(())
    }
}

fn project_viewport(tree: &AppTree, id: NodeId, element: &Element) -> Result<(), JsValue> {
    let node = tree.get(id).expect("projection uses a live node");
    let geometry = matches!(node.kind, NodeKind::View(_))
        && tree.presentation::<ViewGeometry>(id).is_some()
        && !super::slider::styled(tree, id)
        && !super::tabs::styled(tree, id);
    let followed = FollowChildVisibility::source(tree, id);
    let shown = tree.presentation::<ShownAt>(id).copied();
    if !geometry && followed.is_none() && shown.is_none() {
        return Ok(());
    }
    let delegated = node
        .parent
        .is_some_and(|parent| FollowChildVisibility::source(tree, parent).is_some());
    let reverse = tree.presentation::<ReverseRow>(id).is_some();
    let frames = [0., BREAKPOINT_SM_PX, BREAKPOINT_MD_PX].map(|width| {
        let style = node.resolved.at_viewport(width);
        let direction = geometry.then_some(if style.flex_column {
            "column"
        } else if reverse {
            "row-reverse"
        } else {
            "row"
        });
        LayoutFrame {
            hidden: (!delegated && style.hidden)
                || followed.is_some_and(|child| child.at_viewport(width).hidden),
            direction,
        }
    });
    let style = super::table_element_style(element)?;
    if followed.is_some() {
        style.set_property("box-sizing", "border-box")?;
    }
    let key = RESIZE_KEYS
        .with(|keys| keys.get_checked(element))
        .and_then(|key| key.as_f64())
        .map(|key| key as u32);
    let saved_display = key.and_then(|key| {
        RESIZE_LAYOUTS.with_borrow(|layouts| layouts.get(&key).map(|layout| layout.display.clone()))
    });
    let layout = ViewportLayout {
        frames,
        display: match saved_display {
            Some(display) => display,
            None => style.get_property_value("display")?,
        },
        shown,
    };
    let window = element.owner_document().and_then(|doc| doc.default_view());
    layout.apply(element, super::viewport_width_px(window.as_ref()))?;
    if let Some(key) = key {
        RESIZE_LAYOUTS.with_borrow_mut(|layouts| layouts.insert(key, layout));
    } else if let Some(window) = window.filter(|_| {
        shown.is_some() || followed.is_some() || frames[0] != frames[1] || frames[1] != frames[2]
    }) {
        install_resize(element, &window, layout)?;
    }
    Ok(())
}

fn install_resize(
    element: &Element,
    window: &web_sys::Window,
    layout: ViewportLayout,
) -> Result<(), JsValue> {
    let key = NEXT_RESIZE_KEY.with(|next| {
        let key = next.get();
        next.set(key.wrapping_add(1));
        key
    });
    let register = || {
        let binding = ResizeBinding {
            key,
            element: element.clone(),
        };
        let window_for_resize = window.clone();
        let resize = Closure::<dyn FnMut()>::new(move || binding.apply(&window_for_resize));
        super::windowed::listen_for_element(element, window, "resize", false, resize)
    };
    if element.is_connected() {
        // A retained output can first acquire responsive rules after mount.
        // Attach it to a render scope so removal still disposes its handler.
        super::windowed::render_scope(|| {
            register()?;
            Ok(element.clone())
        })?;
    } else {
        register()?;
    }
    RESIZE_KEYS.with(|keys| keys.set(element, &key.into()));
    RESIZE_LAYOUTS.with_borrow_mut(|layouts| layouts.insert(key, layout));
    Ok(())
}

/// Bring an element that is, or was, shown on only some widths up to date with
/// the tree.
pub(super) fn project_visibility(
    tree: &AppTree,
    id: NodeId,
    element: &Element,
) -> Result<(), JsValue> {
    let managed = || RESIZE_KEYS.with(|keys| keys.has(element));
    if tree.presentation::<ShownAt>(id).is_some() || managed() {
        project_viewport(tree, id, element)?;
    }
    Ok(())
}

thread_local! {
    // What the tree last gave each element, by attribute name.
    static PROJECTED: js_sys::WeakMap<Element, js_sys::Map> = js_sys::WeakMap::new_typed();
}

/// Write the attributes that the tree has changed since it last wrote this
/// element, and remove those it dropped. A value that the renderer or the
/// browser changed stays until the tree has another one.
pub(super) fn project_attributes(
    tree: &AppTree,
    id: NodeId,
    element: &Element,
) -> Result<(), JsValue> {
    let current = tree
        .presentation::<ElementAttributes>(id)
        .map_or(&[][..], |attributes| attributes.0.as_slice());
    if super::tabs::styled(tree, id) {
        return write_attributes(&super::tabs::attributes(tree, current), element);
    }
    if super::slider::part(tree, id) != Some(SliderPart::Thumb) {
        return write_attributes(current, element);
    }
    // The div keeps its `data-*`. The input has the role by its type, and the
    // tab stop and the disabled state by native means.
    let (own, mut rest): (Vec<_>, Vec<_>) = current
        .iter()
        .cloned()
        .partition(|(name, _)| name.starts_with("data-"));
    rest.retain(|(name, _)| !matches!(*name, "role" | "tabindex" | "aria-disabled"));
    write_attributes(&own, element)?;
    if let Some(input) = super::slider::input_of(element) {
        write_attributes(&rest, &input)?;
        super::slider::project_input(tree, id, &input)?;
    }
    Ok(())
}

fn write_attributes(current: &[(&str, String)], element: &Element) -> Result<(), JsValue> {
    let previous = PROJECTED.with(|map| map.get_checked(element));
    if current.is_empty() && previous.is_none() {
        return Ok(());
    }
    let next = js_sys::Map::new();
    for (name, value) in current {
        let (name, value) = (JsValue::from_str(name), JsValue::from_str(value));
        next.set(&name, &value);
    }
    for (name, value) in current {
        let key = JsValue::from_str(name);
        if previous.as_ref().map(|map| map.get(&key)) != Some(next.get(&key)) {
            element.set_attribute(name, value)?;
        }
    }
    if let Some(previous) = previous {
        for key in previous.keys() {
            let key = key?;
            if let Some(name) = key.as_string().filter(|_| !next.has(&key)) {
                element.remove_attribute(&name)?;
            }
        }
    }
    PROJECTED.with(|map| map.set(element, &next));
    Ok(())
}

/// Apply geometry and semantics at the ordinary element boundary.
pub(super) fn project(tree: &AppTree, id: NodeId, element: &Element) -> Result<(), JsValue> {
    if tree
        .presentation::<mikui_core::components::view_input::PointerTransparent>(id)
        .is_some()
    {
        super::table_element_style(element)?.set_property("pointer-events", "none")?;
    }
    project_attributes(tree, id, element)?;
    if let Some(frame) = tree.presentation::<mikui_style::element::PaintMotion>(id) {
        let style = super::table_element_style(element)?;
        let base = tree.get(id).map_or(1., |node| node.transform.opacity);
        super::set_node_opacity(&style, base * frame.opacity)?;
        if *frame == Default::default() {
            for prop in ["translate", "scale", "transform-origin", "filter"] {
                style.remove_property(prop)?;
            }
        } else {
            style.set_property("translate", &format!("{}px {}px", frame.x, frame.y))?;
            style.set_property("scale", &frame.scale.to_string())?;
            style.set_property(
                "transform-origin",
                &format!("{}% {}%", frame.origin[0] * 100., frame.origin[1] * 100.),
            )?;
            if frame.blur > 0. {
                style.set_property("filter", &format!("blur({}px)", frame.blur))?;
            } else {
                style.remove_property("filter")?;
            }
        }
    }
    if let Some(radii) = tree.presentation::<mikui_style::element::InlineRadii>(id) {
        let style = super::table_element_style(element)?;
        for (edge, radius) in [("start", radii.start), ("end", radii.end)] {
            for side in ["start", "end"] {
                style.set_property(
                    &format!("border-{side}-{edge}-radius"),
                    &format!("{radius}px"),
                )?;
            }
        }
    }
    if let Some(outline) = tree.presentation::<mikui_style::element::Outline>(id) {
        let color = super::element_presentation::paint(outline.color);
        super::table_element_style(element)?
            .set_property("outline", &format!("{}px solid {color}", outline.width))?;
    }
    if let Some(sizing) = tree.presentation::<TextContentHeight>(id) {
        let explicit = tree
            .get(id)
            .is_some_and(|node| mikui_layout::explicit_height_px(&node.resolved).is_some());
        if !explicit {
            let style = super::table_element_style(element)?;
            style.set_property("field-sizing", "content")?;
            style.set_property("min-height", &format!("{}px", sizing.minimum))?;
            style.set_property("box-sizing", "border-box")?;
        }
    }
    if tree
        .presentation::<mikui_runtime::view_geometry::Frameless>(id)
        .is_some()
    {
        let style = super::table_element_style(element)?;
        style.set_property("border", "0")?;
        style.set_property("background", "transparent")?;
        style.set_property("min-height", "0")?;
        style.set_property("flex", "1 1 auto")?;
        style.set_property("overflow-y", "auto")?;
    }
    if !super::slider::styled(tree, id) && !super::tabs::styled(tree, id) {
        apply_geometry(tree, id, element)?;
    }
    if let Some(along) = tree.presentation::<Along>(id) {
        let on_top = tree.presentation::<OnTop>(id).is_some_and(|top| top.0);
        super::slider::place(element, along, on_top)?;
    }
    if let Some(edges) = tree
        .presentation::<mikui_runtime::view_geometry::InlinePadding>(id)
        .filter(|_| !super::tabs::styled(tree, id))
    {
        let style = super::table_element_style(element)?;
        style.set_property(
            "padding-inline",
            &format!("{}px {}px", edges.start, edges.end),
        )?;
        style.set_property("box-sizing", "border-box")?;
    }
    if let Some(fit) = tree.presentation::<mikui_runtime::view_geometry::FitContent>(id) {
        let node = tree.get(id).expect("FitContent belongs to a live node");
        let css = super::table_element_style(element)?;
        let inline_width = css.get_property_value("width")?;
        let width = if let Some(px) = mikui_layout::explicit_width_px(&node.resolved) {
            format!("{px}px")
        } else if !inline_width.is_empty() {
            inline_width
        } else if super::class_has_token(node.class.raw(), "w-full") {
            "100%".to_owned()
        } else {
            "fit-content".to_owned()
        };
        let responsive_width = [&node.resolved.sm, &node.resolved.md]
            .into_iter()
            .any(|value| value.as_ref().is_some_and(|value| value.width.is_some()));
        if responsive_width {
            // The component layer provides the default width while responsive utilities
            // remain free to select a different preferred width.
            css.remove_property("width")?;
            element.set_attribute("data-mikui-view-width", "")?;
            css.set_property("--mikui-view-width", &width)?;
        } else {
            css.set_property("width", &width)?;
        }
        let cap = fit.max_percent.min(100);
        let max_width = tree
            .presentation::<ViewGeometry>(id)
            .and_then(|geometry| geometry.max_width)
            .map(|px| px as f32)
            .or_else(|| mikui_layout::flex::max_width_px(&node.resolved))
            .map_or_else(|| format!("{cap}%"), |px| format!("min({cap}%, {px}px)"));
        css.set_property("max-width", &max_width)?;
        css.set_property("box-sizing", "border-box")?;
        css.set_property(
            "align-self",
            if fit.inline_end {
                "flex-end"
            } else {
                "flex-start"
            },
        )?;
    }
    if tree
        .presentation::<mikui_runtime::view_geometry::EdgeOverlay>(id)
        .is_some()
        && tree.get(id).is_some_and(|node| node.children.len() == 2)
    {
        super::table_element_style(element)?.set_property("position", "relative")?;
    }
    if let Some(edge) = tree
        .get(id)
        .and_then(|node| node.parent)
        .and_then(|parent| {
            let [_, child] = tree.get(parent)?.children.as_slice() else {
                return None;
            };
            if *child != id {
                return None;
            }
            tree.presentation::<mikui_runtime::view_geometry::EdgeOverlay>(parent)
        })
    {
        let css = super::table_element_style(element)?;
        css.set_property("position", "absolute")?;
        let centered = tree
            .presentation::<mikui_runtime::view_geometry::CenterInline>(id)
            .is_some();
        if centered {
            css.set_property("left", "50%")?;
        } else {
            css.set_property(
                if edge.inline_end {
                    "inset-inline-end"
                } else {
                    "inset-inline-start"
                },
                &format!("{}px", edge.inset),
            )?;
        }
        css.set_property(if edge.block_start { "top" } else { "bottom" }, "0")?;
        css.set_property(
            "translate",
            &format!(
                "{} {}%",
                if centered { "-50%" } else { "0" },
                if edge.block_start { -100. } else { 100. } * edge.outside
            ),
        )?;
    }
    project_viewport(tree, id, element)
}

fn apply_geometry(tree: &AppTree, id: NodeId, element: &Element) -> Result<(), JsValue> {
    if let Some(spacing) = tree.presentation::<mikui_runtime::view_geometry::Spacing>(id) {
        project_spacing(spacing, element)?;
    }
    let Some(geometry) = tree.presentation::<ViewGeometry>(id) else {
        return Ok(());
    };
    let Some(node) = tree.get(id) else {
        return Ok(());
    };
    let style = super::table_element_style(element)?;
    if geometry.fill {
        style.set_property("flex", &format!("{} 1 0px", geometry.grow.unwrap_or(1)))?;
        style.set_property("min-width", "var(--mikui-flex-min, 0px)")?;
    }
    if !matches!(node.kind, mikui_runtime::NodeKind::View(_)) {
        if let Some(height) = geometry.height {
            style.set_property("height", &format!("{height}px"))?;
        }
        if geometry.full_width {
            style.set_property("width", "100%")?;
        }
        return Ok(());
    }
    for (property, value) in [
        ("max-width", geometry.max_width),
        ("height", geometry.height),
        ("min-height", geometry.min_height),
        ("gap", geometry.gap),
        ("padding", geometry.padding),
        ("padding-inline", geometry.padding_inline),
    ] {
        if let Some(px) = value {
            style.set_property(property, &format!("{px}px"))?;
        }
    }
    style.set_property("box-sizing", "border-box")?;
    if node.resolved.items_center {
        style.set_property("align-items", "center")?;
    }
    if node.resolved.justify_between {
        style.set_property("justify-content", "space-between")?;
    }
    if geometry.full_width {
        style.set_property("width", "100%")?;
    }
    if let Some(width) = tree.presentation::<mikui_style::element::IntrinsicWidth>(id) {
        // Empty surfaces cannot be measured from text. Keep their intrinsic
        // width available even to hosts without the optional stylesheet.
        style.set_property("width", &format!("{}px", width.0))?;
    } else if !geometry.full_width && !geometry.fill {
        let width = mikui_layout::explicit_width_px(&node.resolved).or_else(|| {
            tree.presentation::<mikui_style::element::FallbackWidth>(id)
                .map(|fallback| fallback.0 as f32)
        });
        let fallback = width.map(|px| format!("{px}px")).or_else(|| {
            super::class_has_token(node.class.raw(), "w-full").then(|| "100%".to_owned())
        });
        if let Some(fallback) = fallback {
            // The component layer supplies the base width even without the
            // utility stylesheet. Breakpoint utilities can still override it.
            element.set_attribute("data-mikui-view-width", "")?;
            style.set_property("--mikui-view-width", &fallback)?;
        }
    }
    if geometry.equal_children {
        element.set_attribute("data-equal-children", "")?;
    }
    if geometry.clip {
        style.set_property("overflow", "hidden")?;
    }
    Ok(())
}

/// A stylesheet lays a spaced View out, and reads its values from variables.
/// Each such View sets all of them, so none is inherited from an outer one.
pub(super) fn project_spacing(
    spacing: &mikui_runtime::view_geometry::Spacing,
    element: &Element,
) -> Result<(), JsValue> {
    let style = super::table_element_style(element)?;
    for (prefix, at) in [("narrow", spacing.narrow), ("wide", spacing.wide)] {
        for (name, px) in [
            ("inline", at.inline),
            ("top", at.top),
            ("bottom", at.bottom),
            ("gap", at.gap),
        ] {
            style.set_property(&format!("--mikui-{prefix}-{name}"), &format!("{px}px"))?;
        }
    }
    if let Some(ratio) = spacing.narrow.ratio.or(spacing.wide.ratio) {
        style.set_property("--mikui-shape", &ratio.to_string())?;
    }
    Ok(())
}

#[cfg(all(test, target_arch = "wasm32"))]
#[path = "view_geometry_shown_tests.rs"]
mod shown_tests;

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_test::wasm_bindgen_test;
    use web_sys::{Event, HtmlIFrameElement};

    #[wasm_bindgen_test]
    fn an_update_writes_only_the_attributes_that_changed() {
        if web_sys::window().is_none() {
            return;
        }
        let element = crate::utils::document().create_element("div").unwrap();
        let mut tree = AppTree::new();
        let node = tree.push_view(tree.root(), "flex").unwrap();
        let set = |tree: &mut AppTree, value: &str| {
            let attributes = vec![("data-a", value.to_owned()), ("data-b", "kept".into())];
            tree.set_presentation(node, ElementAttributes(attributes));
        };
        set(&mut tree, "1");
        project(&tree, node, &element).unwrap();
        let observer = web_sys::MutationObserver::new(&js_sys::Function::new_no_args("")).unwrap();
        let options = web_sys::MutationObserverInit::new();
        options.set_attributes(true);
        observer.observe_with_options(&element, &options).unwrap();
        let written = |tree: &AppTree| {
            project(tree, node, &element).unwrap();
            observer
                .take_records()
                .iter()
                .map(|record| record.unchecked_into::<web_sys::MutationRecord>())
                .filter_map(|record| record.attribute_name())
                .filter(|name| name.starts_with("data-"))
                .collect::<Vec<_>>()
        };
        assert_eq!(written(&tree), Vec::<String>::new());
        set(&mut tree, "2");
        assert_eq!(written(&tree), ["data-a"]);
        assert_eq!(element.get_attribute("data-a").as_deref(), Some("2"));
        element.set_attribute("data-b", "the renderer's").unwrap();
        observer.take_records();
        set(&mut tree, "3");
        assert_eq!(written(&tree), ["data-a"]);
        assert_eq!(
            element.get_attribute("data-b").as_deref(),
            Some("the renderer's")
        );
        tree.set_presentation(node, ElementAttributes(Vec::new()));
        project(&tree, node, &element).unwrap();
        assert!(!element.has_attribute("data-a"));
    }

    #[wasm_bindgen_test]
    fn responsive_geometry_uses_one_listener_and_the_latest_retained_rules() {
        // The shared library suite also runs under Node. This case needs
        // the browser runner (WASM_BINDGEN_USE_BROWSER=1).
        if web_sys::window().is_none() {
            return;
        }
        let doc = crate::utils::document();
        let iframe = doc
            .create_element("iframe")
            .unwrap()
            .dyn_into::<HtmlIFrameElement>()
            .unwrap();
        iframe.set_width("320");
        doc.body().unwrap().append_child(&iframe).unwrap();
        let inner = iframe.content_document().unwrap();
        let window = inner.default_view().unwrap();
        let element = inner.create_element("div").unwrap();
        inner.body().unwrap().append_child(&element).unwrap();
        let mut tree = AppTree::new();
        let node = tree
            .push_view(tree.root(), "hidden md:flex flex-col md:flex-row")
            .unwrap();
        tree.set_presentation(node, ViewGeometry::default());
        project(&tree, node, &element).unwrap();

        let assert_layout = |display, direction| {
            let style = window.get_computed_style(&element).unwrap().unwrap();
            assert_eq!(style.get_property_value("display").unwrap(), display);
            assert_eq!(
                style.get_property_value("flex-direction").unwrap(),
                direction
            );
            assert_eq!(element.has_attribute("hidden"), display == "none");
        };
        let resize = |width: &str| {
            iframe.set_width(width);
            assert_eq!(window.inner_width().unwrap().as_f64(), width.parse().ok());
            window
                .dispatch_event(&Event::new("resize").unwrap())
                .unwrap();
        };
        assert_layout("none", "column");
        resize("840");
        assert_layout("flex", "row");
        let after_mount = NEXT_RESIZE_KEY.with(Cell::get);
        tree.set_class(node, "flex flex-col sm:flex-row md:flex-col md:hidden")
            .unwrap();
        for _ in 0..3 {
            project(&tree, node, &element).unwrap();
        }
        assert_eq!(NEXT_RESIZE_KEY.with(Cell::get), after_mount);
        assert_layout("none", "column");
        resize("720");
        assert_layout("flex", "row");
        resize("320");
        assert_layout("flex", "column");
        let key = RESIZE_KEYS.with(|keys| keys.get_checked(&element)).unwrap();
        super::super::windowed::dispose_windowed_collections(&element);
        assert!(!RESIZE_KEYS.with(|keys| keys.has(&element)));
        assert!(!RESIZE_LAYOUTS
            .with_borrow(|layouts| layouts.contains_key(&(key.as_f64().unwrap() as u32))));
        resize("840");
        assert_layout("flex", "column");
        iframe.remove();
    }

    #[wasm_bindgen_test]
    fn clearing_blur_preserves_other_motion() {
        // The shared library suite also runs under Node. This case needs
        // the browser runner (WASM_BINDGEN_USE_BROWSER=1).
        if web_sys::window().is_none() {
            return;
        }
        let element = crate::utils::document().create_element("div").unwrap();
        let mut tree = AppTree::new();
        let id = tree.push_view(tree.root(), "").unwrap();
        let frame = mikui_style::element::PaintMotion {
            x: 5.,
            blur: 4.,
            ..Default::default()
        };
        tree.set_presentation(id, frame);
        project(&tree, id, &element).unwrap();
        let style = super::super::table_element_style(&element).unwrap();
        assert_eq!(style.get_property_value("filter").unwrap(), "blur(4px)");
        tree.set_presentation(id, mikui_style::element::PaintMotion { blur: 0., ..frame });
        project(&tree, id, &element).unwrap();
        assert!(style.get_property_value("filter").unwrap().is_empty());
        assert_eq!(style.get_property_value("translate").unwrap(), "5px");
    }
}
