//! The Sidebar example. The DOM host moves the authored navigation into a
//! shared `WebSidebar`. The browser canvas host has no Sidebar mount.
use mikui_core::components::{
    dropdown_menu::MenuEntry, Avatar, AvatarSize, Button, ButtonIconPosition, ButtonSize,
    Collapsible, CollapsibleContent, CollapsibleTrigger, DropdownMenu, Image, Text, View,
};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::document, viewer_rows::Rows};

#[path = "viewer_sidebar_icons.rs"]
mod glyph;

/// A navigation control. Sidebar menu parts do not exist yet, so this is the
/// shared ghost Button with an authored full width.
fn item(label: &str, icon: Option<&str>) -> Button {
    let button = Button::new(label)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .class("w-full justify-start")
        .on_press(|| {});
    match icon {
        Some(paths) => button.icon(ButtonIconPosition::Start, document(paths)),
        None => button,
    }
}

fn entry(label: &str, paths: &str) -> MenuEntry {
    MenuEntry::new(label).icon(document(paths))
}

fn team_switcher() -> DropdownMenu {
    let team = |name: &str, key: &str, paths| entry(name, paths).shortcut(key);
    DropdownMenu::new(item("Acme Inc", Some(glyph::GALLERY_VERTICAL_END))).entries([
        MenuEntry::label("Teams"),
        team("Acme Inc", "⌘1", glyph::GALLERY_VERTICAL_END),
        team("Acme Corp.", "⌘2", glyph::AUDIO_WAVEFORM),
        team("Evil Corp.", "⌘3", glyph::COMMAND),
        MenuEntry::separator(),
        entry("Add team", glyph::PLUS),
    ])
}

fn section(title: &str, icon: &str, links: &[&str], open: bool) -> Collapsible {
    let content = links.iter().fold(
        CollapsibleContent::new().class("flex flex-col w-full gap-1 pl-5"),
        |content, link| content.child(item(link, None)),
    );
    Collapsible::composed(
        View::new()
            .class("flex flex-col w-full gap-1")
            .child(
                CollapsibleTrigger::new(item(title, None))
                    .indicator(document(icon), document(icon)),
            )
            .child(content),
    )
    .open(open)
}

fn platform() -> View {
    View::new()
        .class("flex flex-col w-full gap-1")
        .child(Text::new("Platform").class("text-xs text-muted-foreground"))
        .child(section(
            "Playground",
            glyph::SQUARE_TERMINAL,
            &["History", "Starred", "Settings"],
            true,
        ))
        .child(section(
            "Models",
            glyph::BOT,
            &["Genesis", "Explorer", "Quantum"],
            false,
        ))
        .child(section(
            "Documentation",
            glyph::BOOK_OPEN,
            &["Introduction", "Get Started", "Tutorials", "Changelog"],
            false,
        ))
        .child(section(
            "Settings",
            glyph::SETTINGS_2,
            &["General", "Team", "Billing", "Limits"],
            false,
        ))
}

fn project(name: &str, icon: &str) -> View {
    let more = Button::new("")
        .accessible_name("More")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .icon(ButtonIconPosition::Start, document(glyph::MORE_HORIZONTAL));
    View::new()
        .class("flex w-full items-center gap-1")
        .child(
            View::new()
                .class("flex-1 min-w-0")
                .child(item(name, Some(icon))),
        )
        .child(DropdownMenu::new(more).entries([
            entry("View Project", glyph::FOLDER),
            entry("Share Project", glyph::FORWARD),
            MenuEntry::separator(),
            entry("Delete Project", glyph::TRASH_2),
        ]))
}

fn projects() -> View {
    View::new()
        .class("flex flex-col w-full gap-1")
        .child(Text::new("Projects").class("text-xs text-muted-foreground"))
        .child(project("Design Engineering", glyph::FRAME))
        .child(project("Sales & Marketing", glyph::PIE_CHART))
        .child(project("Travel", glyph::MAP))
        .child(item("More", Some(glyph::MORE_HORIZONTAL)))
}

fn user_menu() -> DropdownMenu {
    let avatar = Avatar::new("CN").size(AvatarSize::Default);
    let avatar = match Image::from_encoded(include_bytes!("../assets/avatar/shadcn.png")) {
        Ok(image) => avatar.image(image.alt("shadcn")),
        Err(_) => avatar,
    };
    let trigger = Button::new("")
        .accessible_name("shadcn m@example.com")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .avatar_content(avatar);
    DropdownMenu::new(trigger).entries([
        MenuEntry::label("shadcn m@example.com"),
        MenuEntry::separator(),
        entry("Upgrade to Pro", glyph::SPARKLES),
        MenuEntry::separator(),
        entry("Account", glyph::BADGE_CHECK),
        entry("Billing", glyph::CREDIT_CARD),
        entry("Notifications", glyph::BELL),
        MenuEntry::separator(),
        entry("Log out", glyph::LOG_OUT),
    ])
}

fn demo() -> View {
    let navigation = View::new()
        .class("sidebar-content flex flex-col w-full gap-4")
        .child(team_switcher())
        .child(platform())
        .child(projects())
        .child(user_menu());
    let toggle = Button::new("")
        .accessible_name("Toggle Sidebar")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::IconSm)
        .class("sidebar-trigger")
        .icon(ButtonIconPosition::Start, document(glyph::PANEL_LEFT))
        .on_press(|| {});
    View::new()
        .class("sidebar-scope flex w-full h-full")
        .child(navigation)
        .child(
            View::new().class("flex flex-1 min-w-0 flex-col").child(
                View::new()
                    .class("flex h-16 items-center px-4")
                    .child(toggle),
            ),
        )
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-sidebar-rows.json"))
        .sample("demo", demo())
        .finish()
}

/// Hand the authored navigation and trigger to a `WebSidebar`.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_sidebar() -> Result<(), wasm_bindgen::JsValue> {
    use mikui_core::{headless::Sidebar, overlay::OverlayStack};
    use mikui_web::{dialog::WebDialogLayer, sidebar::WebSidebar};
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::{JsCast, JsValue};

    thread_local! {
        static SIDEBAR: RefCell<Option<WebSidebar>> = const { RefCell::new(None) };
    }
    let document = web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from_str("Sidebar document unavailable"))?;
    let part = |selector: &str| {
        document
            .query_selector(selector)?
            .ok_or_else(|| JsValue::from_str(&format!("Sidebar requires {selector}")))
    };
    let mut next = 1;
    let layer = WebDialogLayer::new(
        &document,
        Rc::new(RefCell::new(OverlayStack::default())),
        move |_| {
            let id = mikui_runtime::NodeId::from_raw(next, 0);
            next += 1;
            id
        },
    )?;
    let sidebar = WebSidebar::new(
        &layer,
        &part(".sidebar-scope")?,
        part(".sidebar-trigger")?.dyn_into()?,
        "Sidebar",
        part(".sidebar-content")?,
        Sidebar::new(),
    )?;
    SIDEBAR.set(Some(sidebar));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;

    #[test]
    fn the_sidebar_authors_one_scope_trigger_and_navigation() {
        let app = Mikui::new().child(examples());
        for hook in ["sidebar-scope", "sidebar-trigger", "sidebar-content"] {
            let found = app
                .tree()
                .nodes()
                .filter(|node| node.class.raw().split_whitespace().any(|c| c == hook))
                .count();
            assert_eq!(found, 1, "{hook}");
        }
    }
}
