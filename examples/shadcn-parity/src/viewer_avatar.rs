//! The shared Mik/ui recipe for the Base UI Avatar page.

use mikui_core::components::{
    Avatar, AvatarBadge, AvatarBadgeVariant, AvatarGroup, AvatarGroupCount, AvatarSize, Button,
    Icon, IconLabel, Image, View,
};
use mikui_core::headless::ButtonVariant;

use super::viewer_button::PLUS;
use super::viewer_icons::document;
use super::viewer_rows::Rows;
use super::viewer_rtl::localized;

const MENU_TRIGGER: &str = "avatar-menu-trigger";

const SHADCN: &[u8] = include_bytes!("../assets/avatar/shadcn.png");
const EVILRABBIT: &[u8] = include_bytes!("../assets/avatar/evilrabbit.png");
const MAXLEITER: &[u8] = include_bytes!("../assets/avatar/maxleiter.png");
const PRANATHIP: &[u8] = include_bytes!("../assets/avatar/pranathip.png");

fn portrait(bytes: &[u8], name: &str, initials: &str, monochrome: bool) -> Avatar {
    let image = if monochrome {
        Image::from_monochrome(bytes, 1.0)
    } else {
        Image::from_encoded(bytes)
    };
    let avatar = Avatar::new(initials).size(AvatarSize::Default);
    match image {
        Ok(image) => avatar.image(image.alt(name)),
        Err(_) => avatar,
    }
}

fn plus_icon() -> Icon {
    Icon::from_document(document(PLUS), IconLabel::Decorative)
}

fn online() -> AvatarBadge {
    AvatarBadge::new().variant(AvatarBadgeVariant::Success)
}

fn preview(count: &str) -> View {
    View::new()
        .class("flex flex-wrap items-center justify-center gap-6")
        .child(basic())
        .child(portrait(EVILRABBIT, "@evilrabbit", "ER", false).badge(online()))
        .child(group().count(AvatarGroupCount::new(count)))
}

fn demo() -> View {
    preview("+3")
}

fn basic() -> Avatar {
    portrait(SHADCN, "@shadcn", "CN", true)
}

fn badge() -> Avatar {
    portrait(SHADCN, "@shadcn", "CN", false).badge(online())
}

fn badge_with_icon() -> Avatar {
    portrait(PRANATHIP, "@pranathip", "PP", true)
        .badge(AvatarBadge::new().icon(plus_icon()).monochrome(true))
}

fn group() -> AvatarGroup {
    AvatarGroup::new()
        .avatar(basic())
        .avatar(portrait(MAXLEITER, "@maxleiter", "LR", true))
        .avatar(portrait(EVILRABBIT, "@evilrabbit", "ER", true))
}

fn group_count() -> AvatarGroup {
    group().count(AvatarGroupCount::new("+3"))
}

fn group_count_icon() -> AvatarGroup {
    group().count(AvatarGroupCount::new("").icon(plus_icon()))
}

fn sizes() -> View {
    View::new()
        .class("flex flex-wrap items-center justify-center gap-2")
        .child(basic().size(AvatarSize::Sm))
        .child(basic())
        .child(basic().size(AvatarSize::Lg))
}

fn dropdown() -> Button {
    Button::new("Account menu")
        .variant(ButtonVariant::Ghost)
        .rounded(true)
        .class(MENU_TRIGGER)
        .avatar_content(portrait(SHADCN, "shadcn", "CN", false))
        .on_press(|| {})
}

fn rtl() -> View {
    localized(|language| preview(if language == "ar" { "+٣" } else { "+3" }))
}

pub(crate) fn examples() -> View {
    Rows::new(include_str!("../viewer-avatar-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("badge", badge())
        .sample("badge-with-icon", badge_with_icon())
        .sample("group", group())
        .sample("group-count", group_count())
        .sample("group-count-icon", group_count_icon())
        .sample("sizes", sizes())
        .sample("dropdown", dropdown())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(target_arch = "wasm32")]
fn menu_model() -> mikui_core::headless::Dropdown {
    mikui_core::headless::Dropdown::builder()
        .items(["Profile", "Billing", "Settings", "Log out"])
        .build()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_menu_trigger(
    app: &mikui_core::components::Mikui,
) -> Option<mikui_runtime::NodeId> {
    app.tree()
        .nodes()
        .find(|node| node.class.raw() == MENU_TRIGGER)
        .map(|node| node.id)
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_menu(
    handle: &mikui_web::canvas::CanvasHandle,
    trigger: mikui_runtime::NodeId,
) -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::canvas::{CanvasDropdown, CanvasDropdownItem};
    let menu = CanvasDropdown::new(trigger, menu_model())
        .width(128.0)
        .align_left()
        .item(
            3,
            CanvasDropdownItem {
                separator_before: true,
                destructive: true,
                ..Default::default()
            },
        );
    handle
        .attach_dropdown(menu)
        .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_menu() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_web::dropdown::{DropdownItemVariant, WebDropdown, WebDropdownLayer};
    use std::cell::RefCell;
    use wasm_bindgen::{JsCast, JsValue};

    thread_local! {
        static MENU: RefCell<Option<WebDropdown>> = const { RefCell::new(None) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Avatar demo document is unavailable"))?;
    let trigger = document
        .query_selector(&format!(".{MENU_TRIGGER}"))?
        .ok_or_else(|| JsValue::from_str("Avatar menu trigger is unavailable"))?;
    let parent = trigger
        .parent_element()
        .ok_or_else(|| JsValue::from_str("Avatar menu parent is unavailable"))?;
    let next = trigger.next_sibling();
    let layer = WebDropdownLayer::new(&document)?;
    let menu = WebDropdown::with_trigger(&layer, trigger.dyn_into()?, menu_model())?;
    menu.set_panel_width(128)?;
    menu.align_left()?;
    menu.insert_separator_before(3)?;
    menu.set_item_variant(3, DropdownItemVariant::Destructive)?;
    parent.insert_before(&menu.element(), next.as_ref())?;
    MENU.with_borrow_mut(|slot| *slot = Some(menu));
    Ok(())
}
