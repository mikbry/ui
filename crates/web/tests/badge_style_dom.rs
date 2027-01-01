//! The DOM's Nova Badge: the measured rules, and what is kept by hand.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::{Badge, BadgePalette, BadgeVariant, Field, Mikui, TextField};
use mikui_runtime::ButtonIconPosition;
use mikui_style::element::{Inheritable, Paint};
use mikui_style::measured::shadcn_nova::{badge as look, badge_size as size};
use mikui_style::recipe::Color;
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use mikui_web::DEFAULT_COMPONENT_CSS;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;
use web_sys::{wasm_bindgen::JsCast, Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

/// Theme colours that differ from each other and between themes, and an
/// application's utilities, in Tailwind's layer.
const APP: &str = "
    :root { --primary: rgb(10, 0, 0); --primary-foreground: rgb(11, 0, 0);
        --secondary: rgb(12, 0, 0); --secondary-foreground: rgb(13, 0, 0);
        --destructive: rgb(14, 0, 0); --border: rgb(15, 0, 0); --muted: rgb(16, 0, 0);
        --muted-foreground: rgb(17, 0, 0); --foreground: rgb(18, 0, 0); --ring: rgb(19, 0, 0) }
    .dark { --primary: rgb(0, 10, 0); --primary-foreground: rgb(0, 11, 0);
        --secondary: rgb(0, 12, 0); --secondary-foreground: rgb(0, 13, 0);
        --destructive: rgb(0, 14, 0); --border: rgb(0, 15, 0); --muted: rgb(0, 16, 0);
        --muted-foreground: rgb(0, 17, 0); --foreground: rgb(0, 18, 0); --ring: rgb(0, 19, 0) }
    @layer utilities { .w-40 { width: 160px } .rounded-none { border-radius: 0 }
        .bg-app { background-color: rgb(7, 8, 9) } }";
const STILL: &str = "* { transition: none !important }";
const AROUND: &str = "rgb(1, 2, 3)";

struct Page(Element, Element);

impl Page {
    fn new(badges: Vec<Badge>, css: &str, extra: &str) -> Self {
        let body = document().body().unwrap();
        let style = document().create_element("style").unwrap();
        style.set_text_content(Some(&format!("{css}{APP}{extra}")));
        body.append_child(&style).unwrap();
        let root = document().create_element("div").unwrap();
        root.set_attribute("data-mikui-root", "").unwrap();
        root.set_attribute(
            "style",
            &format!("display: flex; flex-direction: column; width: 300px; color: {AROUND}"),
        )
        .unwrap();
        let (tree, _) = badges
            .into_iter()
            .fold(Mikui::new(), |ui, badge| ui.child(badge))
            .into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let registry = WebRendererRegistry::with_defaults();
        let mounted = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
        // The badges as children of the column itself.
        let badges = mounted.query_selector_all(".badge-nova, .badge").unwrap();
        for index in 0..badges.length() {
            root.append_child(&badges.item(index).unwrap()).unwrap();
        }
        body.append_child(&root).unwrap();
        Self(root, style)
    }

    fn get(&self, index: u32) -> Element {
        self.0.children().item(index).unwrap()
    }

    fn css(&self, index: u32, property: &str) -> String {
        css(&self.get(index), property)
    }

    fn focus(&self, index: u32) {
        self.get(index)
            .unchecked_into::<HtmlElement>()
            .focus()
            .unwrap();
    }

    /// What the browser makes of a declaration under this page's theme.
    fn computed(&self, property: &str, value: &str) -> String {
        let probe = document().create_element("i").unwrap();
        probe
            .set_attribute("style", &format!("{property}: {value}"))
            .unwrap();
        self.0.append_child(&probe).unwrap();
        let found = css(&probe, property);
        probe.remove();
        found
    }

    /// A generated paint, as this theme shows it.
    fn paint(&self, paint: Paint, dark: bool) -> String {
        let Paint::Themed { light, dark: night } = paint else {
            panic!("measured paints are themed")
        };
        self.computed("color", &css_color(if dark { night } else { light }))
    }

    fn text(&self, paint: Inheritable<Paint>, dark: bool) -> String {
        match paint {
            Inheritable::Own(paint) => self.paint(paint, dark),
            Inheritable::Inherited => AROUND.to_owned(),
        }
    }

    /// The generated ring, as this theme shows it.
    fn ring(&self, invalid: bool, dark: bool) -> String {
        let ring = look::link_shadows(look::Variant::Default, invalid, true)[0];
        let Paint::Themed { light, dark: night } = ring.color else {
            panic!("measured paints are themed")
        };
        let color = css_color(if dark { night } else { light });
        self.computed("box-shadow", &format!("0 0 0 {}px {color}", ring.spread))
    }

    fn theme(&self, dark: bool) {
        let class = if dark { "dark" } else { "" };
        self.0.set_class_name(class);
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.0.remove();
        self.1.remove();
    }
}

fn css(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn css_color(color: Color) -> String {
    match color {
        Color::Transparent => "transparent".to_owned(),
        Color::Token(token) => format!("var({})", token.property()),
        Color::Tint(token, share) => format!(
            "color-mix(in oklab, var({}) {}%, transparent)",
            token.property(),
            share * 100.
        ),
        _ => panic!("no measured Badge colour is of this kind"),
    }
}

/// A test cannot hover, and a headless browser may have no pointer that does:
/// the rules are read under an attribute instead.
fn hovering() -> String {
    DEFAULT_COMPONENT_CSS
        .replace("@media (hover: hover)", "@media all")
        .replace(":hover", "[data-test-hover]")
}

#[wasm_bindgen_test]
fn a_palette_wins_over_the_variant_at_rest_and_on_hover() {
    let linked = |variant| Badge::new("Go").variant(variant).link("#x");
    let page = Page::new(
        vec![
            linked(BadgeVariant::Secondary).palette(BadgePalette::BLUE),
            linked(BadgeVariant::Outline).palette(BadgePalette::RED),
            linked(BadgeVariant::Outline),
            Badge::new("Old"),
        ],
        &hovering(),
        STILL,
    );
    for dark in [false, true] {
        page.theme(dark);
        for hover in [false, true] {
            for (index, palette) in [(0, BadgePalette::BLUE), (1, BadgePalette::RED)] {
                let badge = page.get(index);
                badge
                    .toggle_attribute_with_force("data-test-hover", hover)
                    .unwrap();
                let colors = if dark { palette.dark } else { palette.light };
                let [r, g, b] = colors.background;
                let at = format!("dark {dark} hover {hover} badge {index}");
                assert_eq!(
                    page.css(index, "background-color"),
                    format!("rgb({r}, {g}, {b})"),
                    "{at}"
                );
                let [r, g, b] = colors.foreground;
                assert_eq!(
                    page.css(index, "color"),
                    format!("rgb({r}, {g}, {b})"),
                    "{at}"
                );
            }
            // The border stays the variant's.
            let border = look::link_border_color(look::Variant::Outline, false, false);
            assert_eq!(page.css(1, "border-top-color"), page.paint(border, dark));
        }
    }
    // Only a badge with a palette carries anything of its own.
    let own = page.get(0).get_attribute("style").unwrap();
    assert_eq!(own.matches("--badge-").count(), 4, "{own}");
    assert_eq!(page.get(2).get_attribute("style"), None);
    assert!(!page.get(2).has_attribute("data-palette"));
    // A badge that is not Nova takes none of these rules.
    assert_eq!(page.get(3).get_attribute("data-slot"), None);
}

#[wasm_bindgen_test]
fn an_invalid_badge_has_the_invalid_border_and_a_focused_ring() {
    let page = Page::new(
        vec![
            Badge::new("Link").link("#x").invalid(true),
            Badge::new("Text").invalid(true),
            Badge::new("Fine").link("#y").invalid(false),
        ],
        DEFAULT_COMPONENT_CSS,
        STILL,
    );
    // The browser's own ring of a link no rule styles.
    let bare = document().create_element("a").unwrap();
    bare.set_attribute("href", "#z").unwrap();
    bare.set_text_content(Some("bare"));
    document().body().unwrap().append_child(&bare).unwrap();
    bare.unchecked_ref::<HtmlElement>().focus().unwrap();
    let outline = ["outline-style", "outline-width", "outline-offset"];
    let browser = outline.map(|property| css(&bare, property));
    bare.remove();

    let default = look::Variant::Default;
    for dark in [false, true] {
        page.theme(dark);
        let invalid = look::link_border_color(default, true, false);
        assert_eq!(page.get(0).get_attribute("aria-invalid").unwrap(), "true");
        assert_eq!(page.css(0, "border-top-color"), page.paint(invalid, dark));
        let text = look::root_border_color(default, true);
        assert_eq!(page.css(1, "border-top-color"), page.paint(text, dark));
        let fine = look::link_border_color(default, false, false);
        assert_eq!(page.css(2, "border-top-color"), page.paint(fine, dark));
        for index in 0..3 {
            assert_eq!(page.css(index, "box-shadow"), "none", "{index}");
        }
        for (index, invalid) in [(0, true), (2, false)] {
            page.focus(index);
            assert_eq!(page.css(index, "box-shadow"), page.ring(invalid, dark));
            assert_eq!(outline.map(|property| page.css(index, property)), browser);
            let ring = look::link_shadows(default, false, true)[0].color;
            assert_eq!(page.css(index, "outline-color"), page.paint(ring, dark));
            page.get(index)
                .unchecked_into::<HtmlElement>()
                .blur()
                .unwrap();
        }
    }
}

#[wasm_bindgen_test]
fn a_ghost_badge_takes_the_colour_around_it() {
    let ghost = || Badge::new("Go").variant(BadgeVariant::Ghost).nova();
    let page = Page::new(
        vec![ghost(), ghost().link("#x")],
        DEFAULT_COMPONENT_CSS,
        STILL,
    );
    let rest = page.text(look::root_text_color(look::Variant::Ghost, false), false);
    assert_eq!(page.css(0, "color"), rest);
    let rest = page.text(look::link_text_color(look::Variant::Ghost, false), false);
    assert_eq!(page.css(1, "color"), rest);
}

#[wasm_bindgen_test]
fn a_label_badge_follows_its_field() {
    let body = document().body().unwrap();
    let style = document().create_element("style").unwrap();
    style.set_text_content(Some(&format!("{DEFAULT_COMPONENT_CSS}{APP}{STILL}")));
    body.append_child(&style).unwrap();
    let shown = |variant, disabled, invalid| {
        let field = Field::new("Name", TextField::new("").id("name"))
            .label_badge(Badge::new("Beta").variant(variant).nova())
            .disabled(disabled)
            .invalid(invalid);
        let owner = Rc::new(RefCell::new(Mikui::new().child(field).into_parts().0));
        let registry = WebRendererRegistry::with_defaults();
        let mounted = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
        let root = document().create_element("div").unwrap();
        root.set_attribute("data-mikui-root", "").unwrap();
        root.append_child(&mounted).unwrap();
        body.append_child(&root).unwrap();
        let badge = root.query_selector(".badge-nova").unwrap().unwrap();
        let found = (css(&badge, "opacity"), css(&badge, "color"));
        root.remove();
        found
    };
    assert_eq!(shown(BadgeVariant::Secondary, false, false).0, "1");
    assert_eq!(shown(BadgeVariant::Secondary, true, false).0, "0.5");
    // Only a badge without a colour of its own takes the invalid field's.
    for (variant, takes) in [
        (BadgeVariant::Ghost, true),
        (BadgeVariant::Secondary, false),
    ] {
        let [valid, invalid] = [false, true].map(|invalid| shown(variant, false, invalid).1);
        assert_eq!(
            valid != invalid,
            takes,
            "{variant:?}: {valid} and {invalid}"
        );
    }
    style.remove();
}

#[wasm_bindgen_test]
fn a_badge_is_as_wide_as_its_content_and_has_the_measured_size() {
    let mark = mikui_vector::Document {
        width: None,
        height: None,
        view_box: None,
        shapes: vec![],
    };
    let page = Page::new(
        vec![
            Badge::new("Go").nova(),
            Badge::new("Go").icon(ButtonIconPosition::Start, mark),
        ],
        DEFAULT_COMPONENT_CSS,
        STILL,
    );
    let width = page.get(0).get_bounding_client_rect().width();
    assert!(width < 100., "{width}");
    let px = |value: f32| format!("{value}px");
    assert_eq!(page.css(0, "height"), px(size::ROOT_HEIGHT));
    assert_eq!(
        page.css(1, "padding-left"),
        px(size::root_padding(false, true, false).left)
    );
    let icon = page.get(1).first_element_child().unwrap();
    assert_eq!(css(&icon, "width"), px(size::ICON_START_WIDTH));
    assert_eq!(css(&icon, "height"), px(size::ICON_START_HEIGHT));
}

#[wasm_bindgen_test]
fn an_application_class_wins_over_a_badge() {
    let app = || Badge::new("Go").class("w-40 rounded-none bg-app");
    let page = Page::new(
        vec![
            app().nova(),
            app().link("#x"),
            app().palette(BadgePalette::SKY),
        ],
        DEFAULT_COMPONENT_CSS,
        STILL,
    );
    for index in 0..3 {
        assert_eq!(page.css(index, "width"), "160px", "{index}");
        assert_eq!(page.css(index, "border-top-left-radius"), "0px", "{index}");
        assert_eq!(page.css(index, "background-color"), "rgb(7, 8, 9)");
    }
}

#[wasm_bindgen_test]
fn a_badge_transitions_unless_motion_is_reduced() {
    let page = Page::new(
        vec![Badge::new("Go").nova(), Badge::new("Go").link("#x")],
        DEFAULT_COMPONENT_CSS,
        "",
    );
    let root = document().document_element().unwrap();
    for (index, motion) in [(0, look::ROOT_TRANSITION), (1, look::LINK_TRANSITION)] {
        assert_eq!(
            page.css(index, "transition-duration"),
            format!("{}s", motion.duration.as_secs_f32())
        );
        root.set_attribute("data-mikui-reduced-motion", "").unwrap();
        assert_eq!(page.css(index, "transition-property"), "none");
        root.remove_attribute("data-mikui-reduced-motion").unwrap();
    }
}

#[wasm_bindgen_test]
fn a_focused_badge_link_has_an_outline_under_forced_colours() {
    // A test cannot force colours: the rules are read as if they were.
    let forced = DEFAULT_COMPONENT_CSS.replace("@media (forced-colors: active)", "@media all");
    let page = Page::new(vec![Badge::new("Go").link("#x")], &forced, STILL);
    page.focus(0);
    assert_eq!(page.css(0, "outline-style"), "solid");
    assert_eq!(page.css(0, "outline-width"), "2px");
}
