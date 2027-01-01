//! What the stylesheet draws for a bare and a composed Card.
#![cfg(target_arch = "wasm32")]

use mikui_core::components::card::{CardHeader, CardSize};
use mikui_core::components::popover::Popover;
use mikui_core::components::{
    AspectRatio, Button, Card, CardContent, CardFooter, Component, Dialog, Drawer, HoverCard,
    Image, Mikui, Text, View,
};
use mikui_web::render::{render_tree, WebRendererRegistry};
use mikui_web::utils::document;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::*;
use web_sys::wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

wasm_bindgen_test_configure!(run_in_browser);

/// The library's utilities that move these measures, as an application's.
const UTILITIES: &str = "
    .px-4 { padding-inline: 16px } .pt-4 { padding-top: 16px } .pb-4 { padding-bottom: 16px }
    .p-4 { padding: 16px } .pt-0 { padding-top: 0 } .pb-0 { padding-bottom: 0 }
    .gap-4 { gap: 16px } .flex { display: flex } .flex-col { flex-direction: column }";

const SURFACE: [&str; 9] = [
    "background-color",
    "color",
    "border-top-left-radius",
    "border-bottom-right-radius",
    "box-shadow",
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
];

struct Page {
    wrapper: Element,
    style: Element,
}

impl Page {
    fn new(app: Mikui, utilities: &str) -> Self {
        let body = document().body().unwrap();
        let style = document().create_element("style").unwrap();
        style.set_text_content(Some(&format!(
            "{}{utilities}",
            mikui_web::DEFAULT_COMPONENT_CSS
        )));
        body.append_child(&style).unwrap();
        let (tree, _) = app.into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let registry = WebRendererRegistry::with_defaults();
        let wrapper = render_tree(&owner.borrow(), &document(), &registry, "", &owner).unwrap();
        body.append_child(&wrapper).unwrap();
        Self { wrapper, style }
    }

    fn one(&self, selector: &str) -> Element {
        self.wrapper
            .query_selector(selector)
            .unwrap()
            .unwrap_or_else(|| panic!("no {selector}"))
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.wrapper.remove();
        self.style.remove();
    }
}

fn computed(element: &Element, property: &str) -> String {
    web_sys::window()
        .unwrap()
        .get_computed_style(element)
        .unwrap()
        .unwrap()
        .get_property_value(property)
        .unwrap()
}

fn surface(element: &Element) -> [String; 9] {
    SURFACE.map(|property| computed(element, property))
}

fn padding(element: &Element) -> String {
    ["top", "right", "bottom", "left"]
        .map(|side| computed(element, &format!("padding-{side}")))
        .join(" ")
}

fn composed() -> Card {
    Card::new()
        .heading(CardHeader::new("Title", "Description"))
        .content(CardContent::new().child(Text::new("Content")))
}

fn bare() -> Card {
    Card::new().child(Text::new("Bare"))
}

fn one(card: impl Component + 'static, utilities: &str) -> Page {
    Page::new(Mikui::new().child(card), utilities)
}

const BARE: &str = ".card:not([data-slot])";
const COMPOSED: &str = "[data-slot=card]";

#[wasm_bindgen_test]
fn a_bare_and_a_composed_card_share_one_surface() {
    let page = Page::new(Mikui::new().child(bare()).child(composed()), "");
    let [bare, composed] = [page.one(BARE), page.one(COMPOSED)].map(|card| surface(&card));
    assert_eq!(bare, composed);
    assert_ne!(composed[4], "none");
    assert_eq!(composed[5..], ["0px"; 4]);
}

#[wasm_bindgen_test]
fn a_callers_text_size_wins_over_the_cards() {
    for (class, size, line) in [
        ("", "14px", "20px"),
        ("text-xs", "12px", "16px"),
        ("text-lg", "18px", "28px"),
    ] {
        let page = one(composed().class(class), "");
        let text = page.one("[data-slot=card-content] > *");
        assert_eq!(computed(&text, "font-size"), size, "{class}");
        assert_eq!(computed(&text, "line-height"), line, "{class}");
    }
}

#[wasm_bindgen_test]
fn the_cards_own_text_size_does_not_follow_the_root() {
    let root = document().document_element().unwrap();
    root.set_attribute("style", "font-size: 20px").unwrap();
    let page = one(composed(), "");
    let text = page.one("[data-slot=card-content] > *");
    let found = ["font-size", "line-height"].map(|property| computed(&text, property));
    root.remove_attribute("style").unwrap();
    assert_eq!(found, ["14px", "20px"]);
}

#[wasm_bindgen_test]
fn a_bare_card_has_no_box_of_its_own() {
    let page = one(bare(), "");
    page.wrapper
        .set_attribute("style", "font-size: 20px")
        .unwrap();
    let card = page.one(BARE);
    assert_eq!(padding(&card), "0px 0px 0px 0px");
    assert_eq!(computed(&card, "display"), "block");
    assert_eq!(computed(&card, "font-size"), "20px");
}

#[wasm_bindgen_test]
fn edge_to_edge_content_has_no_inline_padding_and_meets_the_footer() {
    for utilities in ["", UTILITIES] {
        let page = one(
            Card::new()
                .content(
                    CardContent::new()
                        .edge_to_edge(true)
                        .child(Text::new("Rows")),
                )
                .footer(CardFooter::new().child(Text::new("Footer"))),
            utilities,
        );
        let content = page.one("[data-slot=card-content]");
        assert_eq!(padding(&content), "0px 0px 0px 0px");
        assert_eq!(padding(&page.one(COMPOSED)), "16px 0px 0px 0px");
        // Without the utilities the content is a block, whose text's margins
        // show between it and the footer.
        if !utilities.is_empty() {
            let footer = page.one("[data-slot=card-footer]");
            assert_eq!(
                content.get_bounding_client_rect().bottom(),
                footer.get_bounding_client_rect().top()
            );
        }
    }
}

#[wasm_bindgen_test]
fn a_cover_of_any_kind_meets_the_top_and_takes_its_corners() {
    let page = one(composed().cover(View::new().child(Text::new("Cover"))), "");
    let card = page.one(COMPOSED);
    let cover = page.one(".card-has-cover > :first-child");
    assert_eq!(computed(&card, "padding-top"), "0px");
    assert_eq!(computed(&card, "padding-bottom"), "16px");
    for side in ["left", "right"] {
        let corner = format!("border-top-{side}-radius");
        assert_eq!(computed(&cover, &corner), computed(&card, &corner));
    }
}

const CORNERS: [&str; 4] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
];

fn corners(element: &Element) -> [String; 4] {
    CORNERS.map(|property| computed(element, property))
}

/// One grey pixel.
const PIXEL: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x68, 0x68, 0x68, 0xf8,
    0x0f, 0x00, 0x05, 0x84, 0x02, 0x80, 0x8c, 0xcd, 0x66, 0x26, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn image(class: &str) -> Image {
    Image::from_encoded(PIXEL).expect("a PNG").class(class)
}

fn framed(class: &str) -> AspectRatio {
    AspectRatio::new().ratio(16, 9).image(image(class))
}

#[wasm_bindgen_test]
fn a_cover_image_has_the_same_corners_bare_and_in_an_aspect_ratio() {
    let read = |card: Card| {
        let page = one(card, "");
        let top = computed(&page.one(COMPOSED), "border-top-left-radius");
        (corners(&page.one("img")), top)
    };
    let (bare, radius) = read(composed().cover(image("")));
    assert_ne!(radius, "0px");
    assert_eq!(bare, [radius.as_str(), radius.as_str(), "0px", "0px"]);
    let (inside, _) = read(composed().cover(framed("")));
    assert_eq!(inside, bare);
}

#[wasm_bindgen_test]
fn a_callers_rounding_wins_on_a_framed_cover() {
    let page = one(
        composed().cover(framed("square")),
        ".square { border-radius: 0 }",
    );
    assert_eq!(corners(&page.one("img")), ["0px"; 4]);
}

#[wasm_bindgen_test]
fn an_aspect_ratio_in_the_content_keeps_its_corners() {
    let alone = one(framed(""), "");
    let expected = corners(&alone.one("img"));
    drop(alone);
    assert_ne!(expected[2], "0px");
    let page = one(
        Card::new().content(CardContent::new().child(framed(""))),
        "",
    );
    assert_eq!(corners(&page.one("img")), expected);
}

#[wasm_bindgen_test]
fn a_footer_meets_the_bottom_with_its_rule() {
    let page = one(
        composed().footer(CardFooter::new().child(Text::new("Footer"))),
        "",
    );
    let card = page.one(COMPOSED);
    let footer = page.one("[data-slot=card-footer]");
    assert_eq!(padding(&card), "16px 0px 0px 0px");
    assert_eq!(padding(&footer), "16px 16px 16px 16px");
    assert_eq!(computed(&footer, "border-top-width"), "1px");
    assert_eq!(computed(&footer, "display"), "flex");
    assert_eq!(
        card.get_bounding_client_rect().bottom(),
        footer.get_bounding_client_rect().bottom()
    );
}

#[wasm_bindgen_test]
fn a_small_card_has_its_own_spacing_and_title() {
    let page = one(composed().size(CardSize::Sm), "");
    let card = page.one(COMPOSED);
    assert_eq!(card.get_attribute("data-size").as_deref(), Some("sm"));
    assert_eq!(padding(&card), "12px 0px 12px 0px");
    assert_eq!(computed(&card, "row-gap"), "12px");
    assert_eq!(
        computed(&page.one("[data-slot=card-content]"), "padding-left"),
        "12px"
    );
    assert_eq!(
        computed(&page.one("[data-slot=card-title]"), "font-size"),
        "14px"
    );
}

#[wasm_bindgen_test]
fn the_picker_moves_every_side_the_library_owns() {
    for utilities in ["", UTILITIES] {
        let page = one(composed().spacing_picker([4, 8]), utilities);
        let read = || {
            let card = page.one(COMPOSED);
            [
                padding(&card),
                computed(&card, "row-gap"),
                computed(&page.one("[data-slot=card-header]"), "padding-left"),
                computed(&page.one("[data-slot=card-content]"), "padding-right"),
            ]
        };
        assert_eq!(read(), ["16px 0px 16px 0px", "16px", "16px", "16px"]);
        let wide: HtmlElement = page
            .wrapper
            .query_selector_all("button")
            .unwrap()
            .item(1)
            .unwrap()
            .dyn_into()
            .unwrap();
        wide.click();
        assert_eq!(read(), ["32px 0px 32px 0px", "32px", "32px", "32px"]);
    }
}

#[wasm_bindgen_test]
fn an_empty_description_leaves_no_line() {
    let page = one(Card::new().heading(CardHeader::new("Title", "")), "");
    assert!(page
        .wrapper
        .query_selector("[data-slot=card-description]")
        .unwrap()
        .is_none());
    let title = page.one("[data-slot=card-title]");
    assert_eq!(title.parent_element().unwrap().child_element_count(), 1);
    let header = page.one("[data-slot=card-header]");
    assert_eq!(
        header.get_bounding_client_rect().height(),
        title.get_bounding_client_rect().height()
    );
}

/// A popover's own card keeps the popover's look, and a card inside it is a
/// card as anywhere else.
#[wasm_bindgen_test]
fn cards_in_a_popover() {
    let page = Page::new(
        Mikui::new().child(composed()).child(
            Popover::new("Open", "Title")
                .child(composed())
                .child(bare()),
        ),
        "",
    );
    let body = page.one(".mikui-popover > .card");
    assert_eq!(padding(&body), "16px 16px 16px 16px");
    assert_eq!(computed(&body, "row-gap"), "8px");
    assert_eq!(computed(&body, "border-top-width"), "1px");
    assert_eq!(computed(&body, "box-shadow"), "none");
    let inner = page.one(".mikui-popover [data-slot=card]");
    let outer = page.one("[data-slot=card]");
    assert_eq!(surface(&inner), surface(&outer));
    assert_eq!(padding(&inner), padding(&outer));
    let inner = page.one(".mikui-popover > .card > .card:not([data-slot])");
    assert_eq!(surface(&inner)[4], surface(&outer)[4]);
    assert_eq!(padding(&inner), "0px 0px 0px 0px");
}

/// Opens the panel and reads the card in it.
fn in_panel(panel: impl Component + 'static, selector: &str, under_root: bool) {
    let page = Page::new(Mikui::new().child(composed()).child(panel), "");
    let outer = page.one(COMPOSED);
    let button: HtmlElement = page.one("button").dyn_into().unwrap();
    button.click();
    let open = document()
        .query_selector(selector)
        .unwrap()
        .expect("an open panel");
    let card = open.query_selector(COMPOSED).unwrap().expect("its card");
    assert_eq!(
        card.closest("[data-mikui-root]").unwrap().is_some(),
        under_root
    );
    assert_eq!(surface(&card), surface(&outer));
    assert_eq!(padding(&card), padding(&outer));
    for property in ["display", "row-gap", "font-size"] {
        assert_eq!(computed(&card, property), computed(&outer, property));
    }
    open.remove();
}

#[wasm_bindgen_test]
fn a_card_in_a_dialog_keeps_its_look() {
    in_panel(
        Dialog::new("Open", "Title").child(composed()),
        "dialog[open].mikui-dialog",
        false,
    );
}

#[wasm_bindgen_test]
fn a_card_in_a_drawer_keeps_its_look() {
    in_panel(
        Drawer::new(Button::new("Open"), "Title").child(composed()),
        "dialog[open][data-slot=drawer-content]",
        true,
    );
}

#[wasm_bindgen_test]
fn a_hidden_card_or_footer_stays_out_of_the_layout() {
    let with_footer = |class: &str| {
        composed().footer(
            CardFooter::new()
                .class(class)
                .child(Button::new("In the footer")),
        )
    };
    let page = one(with_footer("").class("hidden"), "");
    assert_eq!(computed(&page.one(COMPOSED), "display"), "none");
    drop(page);

    let page = one(with_footer("hidden"), "");
    assert_eq!(computed(&page.one(COMPOSED), "display"), "flex");
    let footer = page.one("[data-slot=card-footer]");
    assert_eq!(computed(&footer, "display"), "none");
    // What is not laid out cannot take the focus.
    let button: HtmlElement = page.one("button").dyn_into().unwrap();
    button.focus().unwrap();
    assert_ne!(document().active_element(), Some(button.into()));
}

#[wasm_bindgen_test]
fn an_applications_display_shows_a_hidden_card_again() {
    let page = one(
        composed()
            .class("hidden shown")
            .footer(CardFooter::new().class("hidden shown")),
        ".shown { display: flex }",
    );
    for part in [COMPOSED, "[data-slot=card-footer]"] {
        assert_eq!(computed(&page.one(part), "display"), "flex", "{part}");
    }
}

#[wasm_bindgen_test]
fn a_card_that_the_browser_may_reveal_keeps_its_display() {
    let page = one(composed(), "");
    let card = page.one(COMPOSED);
    card.set_attribute("hidden", "").unwrap();
    assert_eq!(computed(&card, "display"), "none");
    card.set_attribute("hidden", "until-found").unwrap();
    assert_eq!(computed(&card, "display"), "flex");
}

#[wasm_bindgen_test]
fn an_applications_padding_wins_over_the_cards() {
    for utilities in ["", UTILITIES] {
        let page = one(
            composed().class("compact"),
            &format!("{utilities} .compact {{ padding: 8px }}"),
        );
        assert_eq!(padding(&page.one(COMPOSED)), "8px 8px 8px 8px");
    }
}

#[wasm_bindgen_test]
fn an_applications_radius_reaches_the_card_its_cover_and_its_footer() {
    let page = Page::new(
        Mikui::new().child(bare()).child(
            Card::new()
                .cover(image("w-full"))
                .footer(CardFooter::new().child(Text::new("Footer"))),
        ),
        ":root { --radius-xl: 24px }",
    );
    assert_eq!(corners(&page.one(BARE)), ["24px"; 4]);
    assert_eq!(corners(&page.one(COMPOSED)), ["24px"; 4]);
    let footer = corners(&page.one("[data-slot=card-footer]"));
    assert_eq!(footer.iter().filter(|corner| *corner == "24px").count(), 2);
    let cover = corners(&page.one("[data-slot=card] img"));
    assert_eq!(cover.iter().filter(|corner| *corner == "24px").count(), 2);
}

#[wasm_bindgen_test]
fn a_card_in_a_hover_card_keeps_its_look() {
    let page = Page::new(
        Mikui::new()
            .child(composed())
            .child(HoverCard::with_trigger(Button::new("Open")).child(composed())),
        "",
    );
    let cards = page.wrapper.query_selector_all(COMPOSED).unwrap();
    assert_eq!(cards.length(), 2);
    let [outer, inner]: [Element; 2] = [0, 1].map(|at| cards.item(at).unwrap().dyn_into().unwrap());
    assert_eq!(surface(&inner), surface(&outer));
    assert_eq!(padding(&inner), padding(&outer));
}
