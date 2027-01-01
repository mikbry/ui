//! Every combination of the Card for `measured/`, and one Card that the
//! positions script sizes. It is not an example: no viewer list names it.
use mikui_core::components::{
    AspectRatio, Card, CardContent, CardFooter, CardHeader, CardSize, Image, ImageFit, Text, View,
};
use mikui_core::layout::Direction;

const SIZES: [CardSize; 2] = [CardSize::Default, CardSize::Sm];
const FLAGS: [bool; 2] = [false, true];
const SHORT: &str = "Description";
const LONG: &str = "A description long enough to wrap onto a second line, both in the wide Card and in the narrow one.";

#[derive(Clone, Copy)]
struct Specimen {
    size: CardSize,
    footer: bool,
    cover: bool,
    action: bool,
    description: bool,
}

/// The same order as the reference's page.
fn specimens() -> impl Iterator<Item = Specimen> {
    SIZES.into_iter().flat_map(|size| {
        (0..16).map(move |index| Specimen {
            size,
            footer: FLAGS[index >> 3 & 1],
            cover: FLAGS[index >> 2 & 1],
            action: FLAGS[index >> 1 & 1],
            description: FLAGS[index & 1],
        })
    })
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

fn directed(view: View) -> View {
    let right_to_left = query("lang").is_some_and(|lang| lang != "en");
    view.direction(if right_to_left {
        Direction::Rtl
    } else {
        Direction::Ltr
    })
}

fn card(size: CardSize, footer: bool, cover: bool, action: bool, description: &str) -> Card {
    let mut card = Card::new().size(size);
    if cover {
        card = card.cover(image().class("w-full h-24"));
    }
    let mut header = CardHeader::new("Title", description);
    if action {
        header = header.action(Text::new("Action"));
    }
    card = card
        .heading(header)
        .content(CardContent::new().child(Text::new("Content")));
    if footer {
        card = card.footer(CardFooter::new().child(Text::new("Footer")));
    }
    card
}

fn image() -> Image {
    Image::from_encoded(include_bytes!("../assets/shadcn1.png").as_slice())
        .expect("bundled cover")
        .fit(ImageFit::Cover)
}

/// What `mount` writes on a wrapper in the DOM pane, as classes for the canvas.
fn wrapper(width: f32) -> View {
    #[cfg(feature = "webgpu-canvas")]
    {
        // Tailwind's spacing step is 4px.
        View::new().class(format!("flex flex-col w-{}", width / 4.0))
    }
    #[cfg(not(feature = "webgpu-canvas"))]
    {
        let _ = width;
        View::new()
    }
}

/// `?size=` and `?footer=` leave the others out: all of them on one page are
/// too much for a software adapter.
fn asked_for(one: &Specimen) -> bool {
    let size = if one.size == CardSize::Sm {
        "sm"
    } else {
        "default"
    };
    let is = |name: &str, value: &str| query(name).is_none_or(|asked| asked == value);
    is("size", size) && is("footer", if one.footer { "true" } else { "false" })
}

pub(super) fn examples() -> View {
    let grid = specimens()
        .filter(asked_for)
        .fold(View::new(), |grid, one| {
            grid.child(wrapper(320.0).child(card(
                one.size,
                one.footer,
                one.cover,
                one.action,
                if one.description { SHORT } else { "" },
            )))
        });
    #[cfg(feature = "webgpu-canvas")]
    let grid = grid.class("flex flex-wrap items-start gap-12 p-12");
    directed(grid)
}

pub(super) fn placed_example() -> View {
    let is = |name: &str, value: &str| query(name).as_deref() == Some(value);
    let description = match query("description").as_deref() {
        Some("short") => SHORT,
        Some("long") => LONG,
        _ => "",
    };
    let size = if is("size", "sm") {
        CardSize::Sm
    } else {
        CardSize::Default
    };
    let width = query("width")
        .and_then(|value| value.parse().ok())
        .unwrap_or(384.0);
    let mut one = card(
        size,
        is("footer", "true"),
        false,
        is("action", "true"),
        description,
    );
    // A framed cover, whose corners are to be a bare cover's.
    if is("cover", "ratio") {
        one = one.cover(AspectRatio::new().ratio(16, 9).image(image()));
    }
    let placed = wrapper(width).child(one);
    let around = View::new().child(placed);
    // Clear of the page's edges, where the DOM pane's fixed box is.
    #[cfg(feature = "webgpu-canvas")]
    let around = around.class("p-12");
    directed(around)
}

/// Lays the specimens out as the reference's page does, and names their
/// wrappers, or sizes the placed one.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount(placed: bool) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::{JsCast, JsValue};
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return Ok(());
    };
    let missing = || JsValue::from_str("Card specimen missing");
    let cards = document.query_selector_all(".card[data-slot=card]")?;
    let wrapper = |index: u32| {
        cards
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            .and_then(|card| card.parent_element())
            .ok_or_else(missing)
    };
    if placed {
        let wrapper = wrapper(0)?;
        let width = query("width").unwrap_or_else(|| "384".to_owned());
        wrapper.set_attribute("data-placed", "")?;
        return wrapper.set_attribute(
            "style",
            &format!("position:fixed;top:100px;left:400px;width:{width}px"),
        );
    }
    if cards.length() as usize != specimens().count() {
        return Err(missing());
    }
    let mut grid = None;
    for (index, one) in specimens().enumerate() {
        let wrapper = wrapper(index as u32)?;
        wrapper.set_attribute("style", "width:320px")?;
        let size = if one.size == CardSize::Sm {
            "sm"
        } else {
            "default"
        };
        wrapper.set_attribute("data-specimen-size", size)?;
        for (name, value) in [
            ("footer", one.footer),
            ("cover", one.cover),
            ("action", one.action),
            ("description", one.description),
        ] {
            wrapper.set_attribute(&format!("data-specimen-{name}"), &value.to_string())?;
        }
        grid = wrapper.parent_element();
    }
    grid.ok_or_else(missing)?.set_attribute(
        "style",
        "display:flex;flex-wrap:wrap;align-items:flex-start;gap:48px;padding:48px",
    )
}
