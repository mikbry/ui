//! Minimal end-to-end demo of `mikui-native` (#555): a real native menu
//! bar (an app menu, a "View > Appearance" submenu, and a "Window" menu
//! macOS auto-populates) plus a tray/status item, both wired to a plain
//! `winit` window.
//!
//! Deliberately built directly on `winit`, not on `mikui-graphics`'s
//! `Mikui`/`WgpuApp` shell: a menu bar and a tray icon are an
//! `NSApplication`-level concern, not a rendering concern, and
//! `mikui-native` itself has no `mikui-graphics` (or even `winit`) dependency
//! at all — this example's own choice to use `winit` for its window is
//! exactly that, a choice, not something `mikui-native` requires.
//!
//! `cargo run -p native-menu-tray` opens the window; on macOS, open the
//! real menu bar and look in the status bar (top-right) for the tray
//! item. Off macOS, this still opens a plain window — `mikui-native`'s
//! menu/tray calls are documented no-ops there (see that crate's own
//! doc), so there is nothing else to see.

use mikui_native::{KeyEquivalent, Menu, MenuBar, MenuItem, Modifiers, StatusItem};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

const ID_NEW_WINDOW: u64 = 1;
const ID_QUIT: u64 = 2;
const ID_APPEARANCE_LIGHT: u64 = 3;
const ID_APPEARANCE_DARK: u64 = 4;
const ID_APPEARANCE_SYSTEM: u64 = 5;

/// Factored out of `App::resumed` so it's testable without a display —
/// mirrors `examples/native-window`'s own `build_scene` convention.
fn build_menu_bar() -> MenuBar {
    MenuBar::new()
        .menu(
            Menu::new("File")
                .item(MenuItem::new(ID_NEW_WINDOW, "New Window"))
                .separator()
                .item(
                    MenuItem::new(ID_QUIT, "Quit")
                        .key_equivalent(KeyEquivalent::with_modifiers('q', Modifiers::command())),
                ),
        )
        .menu(
            Menu::new("View").submenu(
                Menu::new("Appearance")
                    .item(MenuItem::new(ID_APPEARANCE_LIGHT, "Light"))
                    .item(MenuItem::new(ID_APPEARANCE_DARK, "Dark"))
                    .item(MenuItem::new(ID_APPEARANCE_SYSTEM, "System").checked(true)),
            ),
        )
        // Left empty on purpose: macOS auto-populates this with the live
        // open-window list purely because its title is "Window" — see
        // `MenuBar::windows_menu`.
        .menu(Menu::new("Window"))
}

/// Same deliberate "buildable with no display" shape as
/// [`build_menu_bar`]. Reuses [`ID_QUIT`] — a clicked item's id is
/// reported identically regardless of which installed menu it came from
/// (see [`mikui_native::poll_actions`]'s own doc), so a tray menu and the
/// main menu bar can safely share one.
fn build_status_item() -> StatusItem {
    StatusItem::new()
        .title("◆")
        .menu(Menu::new("Tray").item(MenuItem::new(ID_QUIT, "Quit mikui-native demo")))
}

#[derive(Default)]
struct App {
    window: Option<Window>,
    // Held for the app's lifetime so `Drop` doesn't remove the tray item
    // the moment `resumed` returns.
    status_item: Option<mikui_native::StatusItemHandle>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // `resumed` can fire more than once on some platform lifecycles;
        // only install once.
        if self.window.is_some() {
            return;
        }
        let window = event_loop
            .create_window(
                Window::default_attributes().with_title("mikui-native: menu & tray demo"),
            )
            .expect("mikui-native example: failed to create window");
        self.window = Some(window);

        mikui_native::install_menu_bar(&build_menu_bar());
        self.status_item = Some(mikui_native::install_status_item(&build_status_item()));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let WindowEvent::CloseRequested = event {
            event_loop.exit();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        for id in mikui_native::poll_actions() {
            match id {
                ID_QUIT => event_loop.exit(),
                ID_NEW_WINDOW => println!("File > New Window clicked"),
                ID_APPEARANCE_LIGHT => println!("View > Appearance > Light selected"),
                ID_APPEARANCE_DARK => println!("View > Appearance > Dark selected"),
                ID_APPEARANCE_SYSTEM => println!("View > Appearance > System selected"),
                other => println!("menu action {other}"),
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut builder = EventLoop::builder();
    #[cfg(target_os = "macos")]
    {
        // Without this, winit's own default menu (About/Hide/Quit) installs
        // itself from `applicationDidFinishLaunching:` — which runs before
        // `App::resumed` ever gets a chance to install this example's menu
        // — and this example's menu would silently replace that default the
        // instant it runs instead of being the only one that ever existed.
        // See `mikui_native::install_menu_bar`'s own doc for the same
        // caveat.
        use winit::platform::macos::EventLoopBuilderExtMacOS;
        builder.with_default_menu(false);
    }
    let event_loop = builder.build()?;
    let mut app = App::default();
    event_loop.run_app(&mut app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_has_the_expected_top_level_menus_in_order() {
        let bar = build_menu_bar();
        let titles: Vec<&str> = bar.menus.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(titles, ["File", "View", "Window"]);
        assert!(
            bar.windows_menu().is_some(),
            "the \"Window\" menu must be detected for auto-population"
        );
    }

    #[test]
    fn file_menu_has_new_window_a_separator_and_quit_with_cmd_q() {
        use mikui_native::MenuEntry;

        let bar = build_menu_bar();
        let file = &bar.menus[0];
        assert_eq!(file.entries.len(), 3);
        assert!(matches!(&file.entries[0], MenuEntry::Item(i) if i.id == ID_NEW_WINDOW));
        assert!(matches!(file.entries[1], MenuEntry::Separator));
        let MenuEntry::Item(quit) = &file.entries[2] else {
            panic!("expected the third File entry to be the Quit item");
        };
        assert_eq!(quit.id, ID_QUIT);
        assert_eq!(
            quit.key_equivalent,
            Some(KeyEquivalent::with_modifiers('q', Modifiers::command()))
        );
    }

    #[test]
    fn view_menu_nests_an_appearance_submenu_with_three_choices() {
        use mikui_native::MenuEntry;

        let bar = build_menu_bar();
        let view = &bar.menus[1];
        assert_eq!(view.entries.len(), 1);
        let MenuEntry::Submenu(appearance) = &view.entries[0] else {
            panic!("expected View's one entry to be the Appearance submenu");
        };
        assert_eq!(appearance.title, "Appearance");
        assert_eq!(appearance.entries.len(), 3);
    }

    #[test]
    fn status_item_has_a_title_and_a_one_item_tray_menu() {
        let status = build_status_item();
        assert_eq!(status.title, Some("◆".to_string()));
        let menu = status.menu.expect("tray menu must be configured");
        assert_eq!(menu.entries.len(), 1);
    }
}
