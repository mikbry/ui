use std::{cell::RefCell, rc::Rc};

use mikui_core::components::{Button, Menubar, MenubarMenu, ScrollArea};
use serde_json::json;

use super::*;
use crate::renderer::frame::StyledFrame;

fn fixture() -> (Mikui, Rc<RefCell<Vec<MenubarSelection>>>) {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&calls);
    let mut app = Mikui::new()
        .unwrap()
        .child(Button::new("Before"))
        .child(
            ScrollArea::new().child(
                Menubar::new("Commands")
                    .menu(
                        MenubarMenu::new("File")
                            .item("Open")
                            .item_disabled("Save")
                            .item("Quit"),
                    )
                    .menu(MenubarMenu::new("Share").disabled(true).item("Copy"))
                    .menu(MenubarMenu::new("View").item("Zoom"))
                    .menu(MenubarMenu::new("Help").item_disabled("About"))
                    .menu(MenubarMenu::new("Empty"))
                    .on_select(move |selection| record.borrow_mut().push(selection)),
            ),
        )
        .child(Button::new("After"));
    app.handle_resize((80, 24));
    (app, calls)
}

fn press(app: &mut Mikui, code: KeyCode) -> bool {
    app.handle_menubar_terminal_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn screen(app: &Mikui) -> String {
    let size = app.app.last_terminal_size();
    let mut frame = StyledFrame::new(size);
    app.render_content(true, size, &mut frame).unwrap();
    frame
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|span| span.content().as_str())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn keyboard_roves_switches_skips_disabled_and_fires_the_live_leaf_once() {
    let (mut app, calls) = fixture();
    assert!(!press(&mut app, KeyCode::Enter));
    app.app.select_next(app.selectables.len());
    assert_eq!(app.app.selected_index(), 1);
    assert_eq!(app.selectables.len(), 3);
    assert!(screen(&app).contains("[> File] (Share) [View]"));
    assert!(press(&mut app, KeyCode::Right));
    assert!(screen(&app).contains("[> View]"));
    press(&mut app, KeyCode::Down);
    assert!(screen(&app).contains("> Zoom"));
    press(&mut app, KeyCode::Left);
    let popup = screen(&app);
    assert!(popup.contains("[v File]"));
    assert!(popup.contains("> Open"));
    assert!(popup.contains("- Save"));
    assert!(!popup.contains("Zoom"));
    assert!(app.handle_menubar_terminal_key(KeyEvent::new(KeyCode::Down, KeyModifiers::CONTROL)));
    assert!(app.handle_menubar_terminal_key(KeyEvent::new_with_kind(
        KeyCode::Enter,
        KeyModifiers::NONE,
        KeyEventKind::Repeat
    )));
    assert!(screen(&app).contains("> Open"));
    press(&mut app, KeyCode::Down);
    assert!(screen(&app).contains("> Quit"));
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(*calls.borrow(), [MenubarSelection { menu: 0, item: 2 }]);
    let closed = screen(&app);
    assert!(closed.contains("[> File]"));
    assert!(!closed.contains("Save"));
    assert_eq!(app.app.selected_index(), 1);
}

#[test]
fn host_directional_input_shares_focus_and_escape_with_terminal_keys() {
    let (mut app, calls) = fixture();
    app.handle_navigation_key(&Key::Down);
    app.handle_navigation_key(&Key::Right);
    app.handle_navigation_key(&Key::Enter);
    assert!(screen(&app).contains("> Zoom"));
    app.handle_navigation_key(&Key::Right);
    assert!(screen(&app).contains("- About"));
    app.handle_navigation_key(&Key::Enter);
    assert!(calls.borrow().is_empty());
    assert!(screen(&app).contains("[v Help]"));
    app.handle_navigation_key(&Key::Right);
    assert!(screen(&app).contains("(No commands)"));
    press(&mut app, KeyCode::Left);
    app.handle_navigation_key(&Key::Escape);
    assert!(screen(&app).contains("[> Help]"));
    assert!(!screen(&app).contains("About"));
    assert!(!press(&mut app, KeyCode::Esc));
    press(&mut app, KeyCode::Home);
    press(&mut app, KeyCode::Up);
    assert!(screen(&app).contains("> Quit"));
    app.handle_navigation_key(&Key::Up);
    app.handle_navigation_key(&Key::Enter);
    assert_eq!(*calls.borrow(), [MenubarSelection { menu: 0, item: 0 }]);
}

#[test]
fn tab_leaves_the_bar_and_narrow_viewports_keep_the_active_trigger_visible() {
    let (mut app, _) = fixture();
    app.app.select_next(app.selectables.len());
    press(&mut app, KeyCode::End);
    app.handle_resize((16, 24));
    assert!(screen(&app).contains("[> Empty]"));
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::BackTab);
    assert_eq!(app.selectables[app.app.selected_index()].label(), "Before");
    app.handle_navigation_key(&Key::Down);
    assert!(screen(&app).contains("[> Empty]"));
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.selectables[app.app.selected_index()].label(), "After");
}

#[test]
fn disabled_or_removed_bars_release_the_cursor_and_drop_open_state() {
    let (mut app, calls) = fixture();
    app.handle_navigation_key(&Key::Down);
    let node = app.selected_menubar().unwrap();
    press(&mut app, KeyCode::Enter);
    let props = json!({
        "label": "Commands",
        "menus": [{"label": "File", "disabled": true, "items": [{"label": "Open"}]}]
    });
    app.core.tree_mut().set_custom_props(node, &props);
    app.build_layout();
    assert!(app.selected_menubar().is_none());
    assert_eq!(app.selectables.len(), 2);
    assert!(screen(&app).contains("(File)"));
    assert!(!screen(&app).contains("> Open"));
    assert!(!press(&mut app, KeyCode::Enter));
    assert!(calls.borrow().is_empty());

    app.core.tree_mut().remove_node(node);
    app.build_layout();
    assert!(app.menubars.get(node).is_none());
    assert!(!screen(&app).contains("(File)"));
}

#[test]
fn clipping_the_bar_closes_its_popup_and_blocks_activation_until_it_returns() {
    for size in [(80, 4), (5, 24)] {
        let (mut app, calls) = fixture();
        app.handle_navigation_key(&Key::Down);
        press(&mut app, KeyCode::Enter);
        assert!(screen(&app).contains("> Open"));

        app.handle_resize(size);
        let node = app.selected_menubar().unwrap();
        assert!(app.menubars.get(node).unwrap().open_menu().is_none());
        let clipped = screen(&app);
        assert!(!clipped.contains("[v File]"));
        assert!(!clipped.contains("> Open"));
        assert!(!clipped.contains("Esc Close"));

        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char(' '));
        app.handle_navigation_key(&Key::Enter);
        assert!(calls.borrow().is_empty());

        app.handle_resize((80, 24));
        assert!(screen(&app).contains("[> File]"));
        assert!(!screen(&app).contains("> Open"));
        press(&mut app, KeyCode::Enter);
        assert!(calls.borrow().is_empty());
        press(&mut app, KeyCode::Enter);
        assert_eq!(*calls.borrow(), [MenubarSelection { menu: 0, item: 0 }]);
    }
}

#[test]
fn remote_command_from_core_receives_the_live_tree_and_refreshes_the_layout() {
    let mut tree = AppTree::new();
    let action = tree.actions_mut().register_remote();
    let node = tree
        .push_custom(
            tree.root(),
            menubar::TYPE_NAME,
            json!({
                "label": "Commands",
                "menus": [{"label": "File", "items": [{"label": "Open"}]}],
                "actions": [[action]],
            }),
            "",
        )
        .unwrap();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&calls);
    tree.actions_mut().set_remote_hook(move |live_tree, id| {
        record.borrow_mut().push(id);
        live_tree.remove_node(node);
    });

    let core = mikui_core::components::Mikui::with_tree(tree);
    let mut app = Mikui::from_core(core).unwrap();
    app.handle_resize((80, 24));
    assert!(press(&mut app, KeyCode::Enter));
    assert!(screen(&app).contains("> Open"));
    assert!(press(&mut app, KeyCode::Enter));
    assert_eq!(*calls.borrow(), [action]);
    assert!(app.core.tree().get(node).is_none());
    assert!(app.selected_menubar().is_none());
    assert!(!screen(&app).contains("File"));
    assert!(!press(&mut app, KeyCode::Enter));
    assert_eq!(*calls.borrow(), [action]);
}
