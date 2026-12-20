#![cfg(target_arch = "wasm32")]
//! The Web renderer's `Icon` element (#1199), rendered from the same fixture
//! tree the Graphics and Console tests use.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_core::components::icon::fixture::{
    icon_fixture_tree, status_icon_fixture_tree, DECORATIVE_SIZE, NAMED, NAMED_SIZE,
};
use mikui_runtime::{AppTree, IconColor, IconLabel, IconProps, StyleClass};
use mikui_web::render::{render_tree, WebRendererRegistry};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

const SVG_NS: &str = "http://www.w3.org/2000/svg";

fn document() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}

fn mount(tree: AppTree) -> web_sys::Element {
    let doc = document();
    let owner = Rc::new(RefCell::new(tree));
    let mounted = render_tree(
        &owner.borrow(),
        &doc,
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
    .unwrap();
    doc.body().unwrap().append_child(&mounted).unwrap();
    mounted
}

fn mount_fixture() -> web_sys::Element {
    mount(icon_fixture_tree().into_parts().0)
}

fn wrappers(mounted: &web_sys::Element) -> Vec<web_sys::Element> {
    let list = mounted.query_selector_all(".mikui-icon").unwrap();
    (0..list.length())
        .map(|i| list.item(i).unwrap().dyn_into().unwrap())
        .collect()
}

fn inject_css(css: &str) {
    let doc = document();
    let style = doc.create_element("style").unwrap();
    style.set_text_content(Some(css));
    doc.head().unwrap().append_child(&style).unwrap();
}

fn computed(element: &web_sys::Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

#[wasm_bindgen_test]
fn acceptance_1_the_fixture_tree_renders_an_inline_svg_of_the_right_size_in_each_icon_wrapper() {
    let mounted = mount_fixture();
    let icons = wrappers(&mounted);
    assert_eq!(icons.len(), 2);
    for (wrapper, size) in icons.iter().zip([NAMED_SIZE, DECORATIVE_SIZE]) {
        let svg = wrapper.first_element_child().expect("an inline svg");
        assert_eq!(svg.namespace_uri().as_deref(), Some(SVG_NS));
        assert_eq!(svg.local_name(), "svg");
        assert_eq!(svg.get_attribute("width"), Some(size.to_string()));
        assert_eq!(svg.get_attribute("height"), Some(size.to_string()));
        assert_eq!(svg.get_attribute("viewBox").as_deref(), Some("0 0 24 24"));
        let rect = wrapper.get_bounding_client_rect();
        assert_eq!((rect.width(), rect.height()), (size as f64, size as f64));
        // Only the elements this renderer builds: a stroked `<path>`.
        assert_eq!(svg.child_element_count(), 1);
        let path = svg.first_element_child().unwrap();
        assert_eq!(path.namespace_uri().as_deref(), Some(SVG_NS));
        assert_eq!(path.local_name(), "path");
        assert_eq!(
            path.get_attribute("stroke-linecap").as_deref(),
            Some("round")
        );
        assert_eq!(
            path.get_attribute("stroke-linejoin").as_deref(),
            Some("round")
        );
        assert_eq!(path.get_attribute("stroke-width").as_deref(), Some("2"));
        assert_eq!(path.get_attribute("fill").as_deref(), Some("none"));
    }
    mounted.remove();
}

#[wasm_bindgen_test]
fn acceptance_1_a_document_without_shapes_renders_an_svg_with_no_path_at_the_same_size() {
    let mut tree = AppTree::new();
    let root = tree.root();
    tree.push_icon_unchecked(
        root,
        IconProps {
            image: mikui_runtime::IconImage::Document(
                mikui_vector::Document {
                    width: None,
                    height: None,
                    view_box: None,
                    shapes: vec![],
                }
                .into(),
            ),
            size: 20,
            color: IconColor::Text,
            label: IconLabel::Decorative,
            fallback: '*',
        },
        StyleClass::from_str(""),
    );
    let mounted = mount(tree);
    let wrapper = wrappers(&mounted).remove(0);
    assert_eq!(wrapper.child_element_count(), 1, "the <svg> alone");
    assert!(wrapper.query_selector("path").unwrap().is_none());
    let rect = wrapper.get_bounding_client_rect();
    assert_eq!((rect.width(), rect.height()), (20.0, 20.0));
    mounted.remove();
}

#[wasm_bindgen_test]
fn acceptance_2_a_decorative_icon_is_hidden_and_a_named_icon_is_an_image_with_its_name() {
    let mounted = mount_fixture();
    let icons = wrappers(&mounted);
    let (named, decorative) = (&icons[0], &icons[1]);
    assert_eq!(named.get_attribute("role").as_deref(), Some("img"));
    assert_eq!(named.get_attribute("aria-label").as_deref(), Some(NAMED));
    assert!(!named.has_attribute("aria-hidden"));
    assert_eq!(
        decorative.get_attribute("aria-hidden").as_deref(),
        Some("true")
    );
    assert!(!decorative.has_attribute("role"));
    assert!(!decorative.has_attribute("aria-label"));
    assert!(!decorative.has_attribute("tabindex"));
    mounted.remove();
}

#[wasm_bindgen_test]
fn acceptance_3_an_icon_with_no_colour_paints_current_color_and_inherits_the_text_colour() {
    let mounted = mount_fixture();
    let named = wrappers(&mounted).remove(0);
    let path = named
        .first_element_child()
        .unwrap()
        .first_element_child()
        .unwrap();
    assert_eq!(
        path.get_attribute("stroke").as_deref(),
        Some("currentColor")
    );
    assert!(!named.has_attribute("data-color"));
    let parent = named.parent_element().unwrap();
    parent
        .set_attribute("style", "color: rgb(10, 20, 30)")
        .unwrap();
    assert_eq!(computed(&named, "color"), "rgb(10, 20, 30)");
    assert_eq!(computed(&named, "color"), computed(&parent, "color"));
    parent
        .set_attribute("style", "color: rgb(40, 50, 60)")
        .unwrap();
    assert_eq!(computed(&named, "color"), "rgb(40, 50, 60)");
    mounted.remove();
}

#[wasm_bindgen_test]
fn acceptance_3_a_token_colour_follows_the_theme_in_light_and_dark() {
    inject_css(mikui_web::DEFAULT_COMPONENT_CSS);
    inject_css(":root { --destructive: rgb(200, 0, 0); } .dark { --destructive: rgb(0, 0, 200); }");
    let mounted = mount_fixture();
    let decorative = wrappers(&mounted).remove(1);
    assert_eq!(
        decorative.get_attribute("data-color").as_deref(),
        Some("destructive")
    );
    assert_eq!(computed(&decorative, "color"), "rgb(200, 0, 0)");
    mounted.set_class_name("dark");
    assert_eq!(computed(&decorative, "color"), "rgb(0, 0, 200)");
    mounted.set_class_name("");
    assert_eq!(computed(&decorative, "color"), "rgb(200, 0, 0)");
    mounted.remove();
}

/// The Web half of acceptance 1 of #1200, from the tree the Graphics and
/// Console tests share: each state of the status icon is a wrapper with the
/// `data-color` of its state around an inline `<svg>` with filled paths, and
/// with `styles.css` loaded the four colours are all different.
#[wasm_bindgen_test]
fn acceptance_1_each_status_icon_state_renders_a_filled_svg_in_its_own_colour() {
    inject_css(mikui_web::DEFAULT_COMPONENT_CSS);
    let mounted = mount(status_icon_fixture_tree().into_parts().0);
    let icons = wrappers(&mounted);
    assert_eq!(icons.len(), 5, "four states and the halo icon");
    let expected = [
        "success",
        "warning",
        "destructive",
        "muted-foreground",
        "success",
    ];
    for (wrapper, color) in icons.iter().zip(expected) {
        assert_eq!(wrapper.get_attribute("data-color").as_deref(), Some(color));
        assert_eq!(wrapper.get_attribute("role").as_deref(), Some("img"));
        let svg = wrapper.first_element_child().expect("an inline svg");
        assert_eq!(svg.namespace_uri().as_deref(), Some(SVG_NS));
        assert!(svg.child_element_count() >= 1);
        for index in 0..svg.child_element_count() {
            let path = svg.children().item(index).unwrap();
            assert_eq!(path.local_name(), "path");
            assert_eq!(path.get_attribute("fill").as_deref(), Some("currentColor"));
            assert!(!path.has_attribute("stroke"), "a status icon is filled");
        }
    }
    // Plain icons are 6 px wide with one path; the halo icon is 9 px with the
    // ring (35 % opacity) behind the circle.
    for wrapper in &icons[..4] {
        assert_eq!(wrapper.get_bounding_client_rect().width(), 6.0);
        assert_eq!(
            wrapper.first_element_child().unwrap().child_element_count(),
            1
        );
    }
    let halo = &icons[4];
    assert_eq!(halo.get_bounding_client_rect().width(), 9.0);
    let svg = halo.first_element_child().unwrap();
    assert_eq!(svg.child_element_count(), 2);
    assert_eq!(
        svg.children()
            .item(0)
            .unwrap()
            .get_attribute("fill-opacity")
            .as_deref(),
        Some("0.35")
    );
    assert!(!svg
        .children()
        .item(1)
        .unwrap()
        .has_attribute("fill-opacity"));
    // With the stylesheet loaded the four states paint four different colours.
    let colors: Vec<String> = icons[..4].iter().map(|w| computed(w, "color")).collect();
    for a in 0..4 {
        for b in a + 1..4 {
            assert_ne!(colors[a], colors[b], "states {a} and {b}: {colors:?}");
        }
    }
    assert_eq!(computed(&icons[4], "color"), colors[0]);
    mounted.remove();
}

/// #1200: an attachment's icon media is a tile that keeps its stylesheet size
/// (the default 40 px) around a 16 px icon, with the icon centred in it.
#[wasm_bindgen_test]
fn an_attachment_media_tile_keeps_its_width_around_a_small_icon() {
    use mikui_core::components::icon::fixture::check_document;
    use mikui_core::components::{Attachment, AttachmentGroup, Icon, Mikui};
    inject_css(mikui_web::DEFAULT_COMPONENT_CSS);
    let app = Mikui::new().child(
        AttachmentGroup::new().child(
            Attachment::new("Report")
                .icon(Icon::from_document(check_document(), IconLabel::Decorative).size(16)),
        ),
    );
    let mounted = mount(app.into_parts().0);
    let tile = mounted
        .query_selector("[data-slot=\"attachment-media\"]")
        .unwrap()
        .expect("media tile");
    let icon = tile.query_selector(".mikui-icon").unwrap().expect("icon");
    let tile_rect = tile.get_bounding_client_rect();
    let icon_rect = icon.get_bounding_client_rect();
    assert_eq!(tile_rect.width(), 40.0);
    assert_eq!(icon_rect.width(), 16.0);
    let centre = |r: &web_sys::DomRect| r.left() + r.width() / 2.0;
    assert!((centre(&tile_rect) - centre(&icon_rect)).abs() < 0.5);
    mounted.remove();
}
