use mikui_core::components::{Button, ButtonSize, Command, CommandGroup, CommandItem, View};
use mikui_core::headless::ButtonVariant;

use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-command-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("shortcuts", shortcuts())
        .sample("groups", groups())
        .sample("scrollable", scrollable())
        .sample("rtl", rtl())
        .finish()
}

const EMPTY: &str = "No results found.";
const PLACEHOLDER: &str = "Type a command or search...";

fn item(label: &str, paths: &str, shortcut: &str) -> CommandItem {
    let mut entry = CommandItem::new(label);
    if !paths.is_empty() {
        entry = entry.icon(document(paths));
    }
    if !shortcut.is_empty() {
        entry = entry.shortcut(shortcut);
    }
    entry
}

fn suggestions(
    heading: &str,
    labels: [&str; 3],
    icons: bool,
    disable_calculator: bool,
) -> CommandGroup {
    let glyphs = if icons {
        [CALENDAR, SMILE, CALCULATOR]
    } else {
        [""; 3]
    };
    CommandGroup::new(heading)
        .item(item(labels[0], glyphs[0], ""))
        .item(item(labels[1], glyphs[1], ""))
        .item(item(labels[2], glyphs[2], "").disabled(disable_calculator))
}

fn settings(heading: &str, labels: [&str; 3]) -> CommandGroup {
    CommandGroup::new(heading)
        .item(item(labels[0], USER, "⌘P"))
        .item(item(labels[1], CREDIT_CARD, "⌘B"))
        .item(item(labels[2], SETTINGS, "⌘S"))
}

fn english() -> Command {
    Command::new().placeholder(PLACEHOLDER).empty_message(EMPTY)
}

fn demo() -> Command {
    english()
        .class("max-w-96 border rounded-lg bg-card")
        .group(suggestions(
            "Suggestions",
            ["Calendar", "Search Emoji", "Calculator"],
            true,
            true,
        ))
        .group(settings("Settings", ["Profile", "Billing", "Settings"]))
}

fn trigger(id: &str) -> Button {
    Button::new("Open Menu")
        .size(ButtonSize::Default)
        .variant(ButtonVariant::Outline)
        .class(format!("command-dialog-trigger command-dialog-{id}"))
        .on_press(|| {})
}

fn basic() -> Button {
    trigger("basic")
}
fn shortcuts() -> Button {
    trigger("shortcuts")
}
fn groups() -> Button {
    trigger("groups")
}
fn scrollable() -> Button {
    trigger("scrollable")
}

fn rtl() -> View {
    localized(|language| {
        let (placeholder, empty, suggested, suggested_items, group, settings_items) = match language
        {
            "ar" => (
                "اكتب أمرًا أو ابحث...",
                "لم يتم العثور على نتائج.",
                "اقتراحات",
                ["التقويم", "البحث عن الرموز التعبيرية", "الآلة الحاسبة"],
                "الإعدادات",
                ["الملف الشخصي", "الفوترة", "الإعدادات"],
            ),
            "he" => (
                "הקלד פקודה או חפש...",
                "לא נמצאו תוצאות.",
                "הצעות",
                ["לוח שנה", "חפש אמוג'י", "מחשבון"],
                "הגדרות",
                ["פרופיל", "חיוב", "הגדרות"],
            ),
            _ => (
                PLACEHOLDER,
                EMPTY,
                "Suggestions",
                ["Calendar", "Search Emoji", "Calculator"],
                "Settings",
                ["Profile", "Billing", "Settings"],
            ),
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(
                Command::new()
                    .placeholder(placeholder)
                    .empty_message(empty)
                    .class("max-w-96 border rounded-lg bg-card")
                    .group(suggestions(suggested, suggested_items, true, true))
                    .group(settings(group, settings_items)),
            )
    })
}

#[cfg(any(test, target_arch = "wasm32"))]
fn dialog_command(id: &str) -> Command {
    let suggestions = |icons| {
        suggestions(
            "Suggestions",
            ["Calendar", "Search Emoji", "Calculator"],
            icons,
            false,
        )
    };
    let settings = || settings("Settings", ["Profile", "Billing", "Settings"]);
    let command = english();
    match id {
        "basic" => command.group(suggestions(false)),
        "shortcuts" => command.group(settings()),
        "groups" => command.group(suggestions(true)).group(settings()),
        _ => [
            (
                "Navigation",
                &[
                    ("Home", HOME, "⌘H"),
                    ("Inbox", INBOX, "⌘I"),
                    ("Documents", FILE_TEXT, "⌘D"),
                    ("Folders", FOLDER, "⌘F"),
                ][..],
            ),
            (
                "Actions",
                &[
                    ("New File", PLUS, "⌘N"),
                    ("New Folder", FOLDER_PLUS, "⇧⌘N"),
                    ("Copy", COPY, "⌘C"),
                    ("Cut", SCISSORS, "⌘X"),
                    ("Paste", CLIPBOARD_PASTE, "⌘V"),
                    ("Delete", TRASH, "⌫"),
                ][..],
            ),
            (
                "View",
                &[
                    ("Grid View", LAYOUT_GRID, ""),
                    ("List View", LIST, ""),
                    ("Zoom In", ZOOM_IN, "⌘+"),
                    ("Zoom Out", ZOOM_OUT, "⌘-"),
                ][..],
            ),
            (
                "Account",
                &[
                    ("Profile", USER, "⌘P"),
                    ("Billing", CREDIT_CARD, "⌘B"),
                    ("Settings", SETTINGS, "⌘S"),
                    ("Notifications", BELL, ""),
                    ("Help & Support", HELP_CIRCLE, ""),
                ][..],
            ),
            (
                "Tools",
                &[
                    ("Calculator", CALCULATOR, ""),
                    ("Calendar", CALENDAR, ""),
                    ("Image Editor", IMAGE, ""),
                    ("Code Editor", CODE, ""),
                ][..],
            ),
        ]
        .into_iter()
        .fold(command, |command, (title, items)| {
            command.group(items.iter().fold(
                CommandGroup::new(title),
                |group, &(label, icon, shortcut)| group.item(item(label, icon, shortcut)),
            ))
        }),
    }
}

#[cfg(target_arch = "wasm32")]
const DIALOGS: [&str; 4] = ["basic", "shortcuts", "groups", "scrollable"];

#[cfg(target_arch = "wasm32")]
fn layer(
    document: &web_sys::Document,
) -> Result<mikui_web::dialog::WebDialogLayer, wasm_bindgen::JsValue> {
    use mikui_core::overlay::OverlayStack;
    use std::{cell::RefCell, rc::Rc};
    let mut next = 1;
    mikui_web::dialog::WebDialogLayer::new(
        document,
        Rc::new(RefCell::new(OverlayStack::default())),
        move |_| {
            let id = mikui_runtime::NodeId::from_raw(next, 0);
            next += 1;
            id
        },
    )
}

#[cfg(target_arch = "wasm32")]
fn document_host() -> Result<web_sys::Document, wasm_bindgen::JsValue> {
    web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("Command document unavailable"))
}

#[cfg(target_arch = "wasm32")]
fn dialog(
    document: &web_sys::Document,
    layer: &mikui_web::dialog::WebDialogLayer,
    id: &str,
    opener: Option<web_sys::HtmlElement>,
) -> Result<mikui_web::dialog::WebDialog, wasm_bindgen::JsValue> {
    use mikui_core::components::Mikui;
    use std::{cell::RefCell, rc::Rc};
    let (tree, _) = Mikui::new().child(dialog_command(id)).into_parts();
    let owner = Rc::new(RefCell::new(tree));
    let content = mikui_web::render::render_tree(
        &owner.borrow(),
        document,
        &mikui_web::WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )?;
    if let Some(input) = content.query_selector("input[data-slot=command-input]")? {
        input.set_attribute("autofocus", "")?;
    }
    let dialog = mikui_web::dialog::WebDialog::new(
        layer,
        "Command Palette",
        Some("Search for a command to run..."),
        content,
        opener,
    )?;
    let element = dialog.element();
    element.class_list().add_1("mikui-command-dialog")?;
    element.style().set_property("padding", "0")?;
    dialog.close_button().set_hidden(true);
    Ok(dialog)
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_dialogs() -> Result<(), wasm_bindgen::JsValue> {
    use std::cell::RefCell;
    use wasm_bindgen::JsCast;
    thread_local! {
        static MODALS: RefCell<Vec<mikui_web::dialog::WebDialog>> = const { RefCell::new(Vec::new()) };
    }
    let document = document_host()?;
    let layer = layer(&document)?;
    let mut dialogs = Vec::new();
    for id in DIALOGS {
        let selector = format!(".command-dialog-trigger.command-dialog-{id}");
        let Some(opener) = document.query_selector(&selector)? else {
            continue;
        };
        dialogs.push(dialog(&document, &layer, id, Some(opener.dyn_into()?))?);
    }
    MODALS.with_borrow_mut(|current| *current = dialogs);
    Ok(())
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_dialog_triggers(
    core: &mikui_core::components::Mikui,
) -> Vec<(mikui_runtime::NodeId, &'static str)> {
    DIALOGS
        .into_iter()
        .filter_map(|id| {
            let class = format!("command-dialog-{id}");
            core.tree()
                .nodes()
                .find(|node| {
                    node.class
                        .raw()
                        .split_whitespace()
                        .any(|token| token == class)
                })
                .map(|node| (node.id, id))
        })
        .collect()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn mount_canvas_dialogs(
    canvas: &mikui_web::canvas::CanvasHandle,
    triggers: Vec<(mikui_runtime::NodeId, &'static str)>,
) -> Result<(), wasm_bindgen::JsValue> {
    let document = document_host()?;
    if document
        .get_element_by_id("mikui-command-host-styles")
        .is_none()
    {
        let style = document.create_element("style")?;
        style.set_id("mikui-command-host-styles");
        style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
        if let Some(head) = document.head() {
            head.append_child(&style)?;
        }
    }
    let layer = layer(&document)?;
    for (node, id) in triggers {
        canvas
            .attach_browser_dialog(node, dialog(&document, &layer, id, None)?)
            .map_err(|error| wasm_bindgen::JsValue::from_str(&error.to_string()))?;
    }
    Ok(())
}

// Lucide 0.474.0 (ISC, viewer-reference/LICENSE-lucide.txt).
const CALENDAR: &str = r#"<path d="M8 2v4"></path><path d="M16 2v4"></path><path d="M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2Z"/><path d="M3 10h18"></path>"#;
const SMILE: &str = r#"<circle cx="12" cy="12" r="10"></circle><path d="M8 14s1.5 2 4 2 4-2 4-2"></path><line x1="9" x2="9.01" y1="9" y2="9"></line><line x1="15" x2="15.01" y1="9" y2="9"></line>"#;
const CALCULATOR: &str = r#"<path d="M6 2h12a2 2 0 0 1 2 2v16a2 2 0 0 1 -2 2h-12a2 2 0 0 1 -2 -2v-16a2 2 0 0 1 2 -2Z"/><line x1="8" x2="16" y1="6" y2="6"></line><line x1="16" x2="16" y1="14" y2="18"></line><path d="M16 10h.01"></path><path d="M12 10h.01"></path><path d="M8 10h.01"></path><path d="M12 14h.01"></path><path d="M8 14h.01"></path><path d="M12 18h.01"></path><path d="M8 18h.01"></path>"#;
const USER: &str = r#"<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"></path><circle cx="12" cy="7" r="4"></circle>"#;
const CREDIT_CARD: &str = r#"<path d="M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-16a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2Z"/><line x1="2" x2="22" y1="10" y2="10"></line>"#;
const SETTINGS: &str = r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"></path><circle cx="12" cy="12" r="3"></circle>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const HOME: &str = r#"<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"></path><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const INBOX: &str = r#"<path d="M22 12L16 12L14 15L10 15L8 12L2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const FILE_TEXT: &str = r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"></path><path d="M14 2v4a2 2 0 0 0 2 2h4"></path><path d="M10 9H8"></path><path d="M16 13H8"></path><path d="M16 17H8"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const FOLDER: &str = r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const PLUS: &str = r#"<path d="M5 12h14"></path><path d="M12 5v14"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const FOLDER_PLUS: &str = r#"<path d="M12 10v6"></path><path d="M9 13h6"></path><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const COPY: &str = r#"<path d="M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1 -2 2h-10a2 2 0 0 1 -2 -2v-10a2 2 0 0 1 2 -2Z"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const SCISSORS: &str = r#"<circle cx="6" cy="6" r="3"></circle><path d="M8.12 8.12 12 12"></path><path d="M20 4 8.12 15.88"></path><circle cx="6" cy="18" r="3"></circle><path d="M14.8 14.8 20 20"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const CLIPBOARD_PASTE: &str = r#"<path d="M15 2H9a1 1 0 0 0-1 1v2c0 .6.4 1 1 1h6c.6 0 1-.4 1-1V3c0-.6-.4-1-1-1Z"></path><path d="M8 4H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2M16 4h2a2 2 0 0 1 2 2v2M11 14h10"></path><path d="m17 10 4 4-4 4"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const TRASH: &str = r#"<path d="M3 6h18"></path><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"></path><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const LAYOUT_GRID: &str = r#"<path d="M4 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1 -1 1h-5a1 1 0 0 1 -1 -1v-5a1 1 0 0 1 1 -1Z"/><path d="M15 3h5a1 1 0 0 1 1 1v5a1 1 0 0 1 -1 1h-5a1 1 0 0 1 -1 -1v-5a1 1 0 0 1 1 -1Z"/><path d="M15 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1 -1 1h-5a1 1 0 0 1 -1 -1v-5a1 1 0 0 1 1 -1Z"/><path d="M4 14h5a1 1 0 0 1 1 1v5a1 1 0 0 1 -1 1h-5a1 1 0 0 1 -1 -1v-5a1 1 0 0 1 1 -1Z"/>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const LIST: &str = r#"<path d="M3 12h.01"></path><path d="M3 18h.01"></path><path d="M3 6h.01"></path><path d="M8 12h13"></path><path d="M8 18h13"></path><path d="M8 6h13"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const ZOOM_IN: &str = r#"<circle cx="11" cy="11" r="8"></circle><line x1="21" x2="16.65" y1="21" y2="16.65"></line><line x1="11" x2="11" y1="8" y2="14"></line><line x1="8" x2="14" y1="11" y2="11"></line>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const ZOOM_OUT: &str = r#"<circle cx="11" cy="11" r="8"></circle><line x1="21" x2="16.65" y1="21" y2="16.65"></line><line x1="8" x2="14" y1="11" y2="11"></line>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const BELL: &str = r#"<path d="M10.268 21a2 2 0 0 0 3.464 0"></path><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const HELP_CIRCLE: &str = r#"<circle cx="12" cy="12" r="10"></circle><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"></path><path d="M12 17h.01"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const IMAGE: &str = r#"<path d="M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-14a2 2 0 0 1 2 -2Z"/><circle cx="9" cy="9" r="2"></circle><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"></path>"#;
#[cfg(any(test, target_arch = "wasm32"))]
const CODE: &str = r#"<path d="M16 18L22 12L16 6"/><path d="M8 6L2 12L8 18"/>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;

    #[test]
    fn command_examples_lower_all_documented_icons() {
        let _ = Mikui::new().child(examples());
        for id in ["basic", "shortcuts", "groups", "scrollable"] {
            let _ = Mikui::new().child(dialog_command(id));
        }
    }
}
