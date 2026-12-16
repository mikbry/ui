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
    assert!(app.menubars.needs_mouse());
    app.handle_navigation_key(&Key::Down);
    let node = app.selected_menubar().unwrap();
    press(&mut app, KeyCode::Enter);
    let props = json!({
        "label": "Commands",
        "menus": [{"label": "File", "disabled": true, "items": [{"label": "Open"}]}]
    });
    app.core.tree_mut().set_custom_props(node, &props);
    app.build_layout();
    assert!(!app.menubars.needs_mouse());
    assert!(app.selected_menubar().is_none());
    assert_eq!(app.selectables.len(), 2);
    assert!(screen(&app).contains("(File)"));
    assert!(!screen(&app).contains("> Open"));
    assert!(!press(&mut app, KeyCode::Enter));
    assert!(calls.borrow().is_empty());

    app.core.tree_mut().remove_node(node);
    app.build_layout();
    assert!(!app.menubars.0.contains_key(&node));
    assert!(!app.has_menubar());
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
        assert!(app.has_menubar());
        assert!(!app.menubars.needs_mouse());
        let node = app.selected_menubar().unwrap();
        assert!(app.menubars.0[&node].model.open_menu().is_none());
        let clipped = screen(&app);
        assert!(!clipped.contains("[v File]"));
        assert!(!clipped.contains("> Open"));
        assert!(!clipped.contains("Esc Close"));

        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Char(' '));
        app.handle_navigation_key(&Key::Enter);
        assert!(calls.borrow().is_empty());

        app.handle_resize((80, 24));
        assert!(app.menubars.needs_mouse());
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
    assert!(!app.menubars.needs_mouse());
    assert!(app.selected_menubar().is_none());
    assert!(!screen(&app).contains("File"));
    assert!(!press(&mut app, KeyCode::Enter));
    assert_eq!(*calls.borrow(), [action]);
}

fn position(app: &Mikui, label: &str) -> (u16, u16) {
    screen(app)
        .lines()
        .enumerate()
        .find_map(|(row, line)| {
            let (before, _) = line.split_once(label)?;
            Some((column_width(before) as u16, row as u16))
        })
        .unwrap_or_else(|| panic!("missing {label} in {}", screen(app)))
}

fn click(app: &mut Mikui, label: &str) {
    let (column, row) = position(app, label);
    app.handle_menubar_click(column, row);
}

#[test]
fn trigger_and_popup_hits_follow_painted_columns_for_joined_labels() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&calls);
    let mut app = Mikui::new().unwrap().child(Button::new("Before")).child(
        Menubar::new("Tools")
            .menu(MenubarMenu::new("ស្ត្រី").item("First"))
            .menu(MenubarMenu::new("Edit").item("ស្ត្រី"))
            .on_select(move |item| record.borrow_mut().push(item)),
    );
    // The Khmer subscript adds no cell. Both triggers fit exactly, with
    // a one-column gap and the last terminal column reserved for autowrap.
    app.handle_resize((16, 12));
    assert!(screen(&app).contains("[ស្ត្រី] [Edit]"));
    click(&mut app, "[Edit]");
    let (x, y) = position(&app, "> ស្ត្រី");
    app.handle_menubar_click(x + 4, y);
    assert!(calls.borrow().is_empty());
    app.handle_menubar_click(x + 3, y);
    assert_eq!(*calls.borrow(), [MenubarSelection { menu: 1, item: 0 }]);
}

#[test]
fn pointer_takes_focus_switches_and_activates_only_enabled_visible_cells() {
    let (mut app, calls) = fixture();
    assert!(app.menubars.needs_mouse());
    click(&mut app, "Share");
    assert_eq!(app.app.selected_index(), 0);
    click(&mut app, "View");
    assert_eq!(app.app.selected_index(), 1);
    assert_eq!(
        app.app.focused_scroll_area(),
        app.selectables[1].scroll_area()
    );
    assert!(screen(&app).contains("> Zoom"));
    click(&mut app, "File");
    click(&mut app, "Save");
    let (x, y) = position(&app, "Quit");
    app.handle_menubar_click(x + 4, y); // right padding
    app.handle_menubar_click(3, y); // left margin
    assert!(calls.borrow().is_empty());
    assert!(screen(&app).contains("[v File]"));
    app.handle_menubar_click(x, y);
    app.handle_menubar_click(x, y);
    assert_eq!(*calls.borrow(), [MenubarSelection { menu: 0, item: 2 }]);
    click(&mut app, "File");
    click(&mut app, "File");
    assert!(screen(&app).contains("[> File]"));
    click(&mut app, "View");
    app.handle_menubar_click(0, 0);
    assert!(!screen(&app).contains("> Zoom"));
}

#[test]
fn popup_above_the_trigger_uses_the_scrolled_window_and_blocks_covered_controls() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let record = calls.clone();
    let mut app = Mikui::new()
        .unwrap()
        .child(Menubar::new("Other").menu(MenubarMenu::new("Other").item("Hidden")))
        .child(
            Menubar::new("Main")
                .menu(
                    MenubarMenu::new("File")
                        .item("First")
                        .item("Second")
                        .item("Third")
                        .item("Last"),
                )
                .on_select(move |item| record.borrow_mut().push(item)),
        );
    app.handle_resize((30, 5));
    let (other, row) = position(&app, "Other");
    click(&mut app, "File");
    press(&mut app, KeyCode::End);
    assert!(screen(&app).contains("> Last"));
    assert!(!screen(&app).contains("First"));
    assert_eq!(position(&app, "Last").1, row);
    app.handle_menubar_click(other, row);
    assert_eq!(*calls.borrow(), [MenubarSelection { menu: 0, item: 3 }]);
    assert!(!screen(&app).contains("Hidden"));
}

#[test]
fn split_pane_and_wide_label_offsets_follow_the_rendered_trigger_window() {
    use crate::components::resizable::ConsoleResizable;
    use mikui_core::headless::{PanelLimits, Resizable, ResizableOrientation};

    let model = Resizable::new(
        ResizableOrientation::Horizontal,
        50.0,
        PanelLimits::default(),
        PanelLimits::default(),
    )
    .unwrap();
    let mut app = Mikui::new().unwrap().child(
        ScrollArea::new().child(ConsoleResizable::new(
            model,
            2,
            Button::new("Left"),
            Menubar::new("Tools")
                .menu(MenubarMenu::new("文件").item("New"))
                .menu(MenubarMenu::new("Edit").item("Undo")),
        )),
    );
    app.handle_resize((60, 2));
    assert!(app.menubars.0.is_empty());
    assert!(app.has_menubar());
    assert!(!app.menubars.needs_mouse());
    app.handle_resize((60, 12));
    assert!(app.menubars.needs_mouse());
    let (x, y) = position(&app, "[Edit]");
    assert!(x > 30);
    app.handle_menubar_click(x - 1, y); // one cell between triggers
    assert!(app.selected_menubar().is_none());
    app.handle_menubar_click(x, y);
    assert!(screen(&app).contains("[v Edit]"));
    assert!(position(&app, "Undo").0 > 30);
    app.handle_resize((28, 12));
    assert!(!screen(&app).contains("文件"));
    app.handle_menubar_click(x, y);
    assert!(screen(&app).contains("[v Edit]"));
    click(&mut app, "Undo");
    assert!(screen(&app).contains("[> Edit]"));
    click(&mut app, "Edit");
    assert!(screen(&app).contains("> Undo"));
    app.handle_resize((14, 12));
    assert!(!app.menubars.needs_mouse());
    assert!(!screen(&app).contains("Undo"));
}

#[test]
fn clicks_cannot_move_focus_out_of_an_active_edit() {
    let mut app = Mikui::new()
        .unwrap()
        .child(mikui_core::components::TextField::new("content"))
        .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")));
    app.handle_resize((80, 24));
    app.handle_enter();
    click(&mut app, "File");
    assert!(app.editing);
    assert_eq!(app.app.selected_index(), 0);
    assert!(!screen(&app).contains("> Open"));
}

#[test]
fn native_select_cancels_on_menubar_click_and_host_cursor_moves() {
    use mikui_core::components::Select;

    for transfer in [None, Some(Key::Up), Some(Key::Down)] {
        let changes = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&changes);
        let mut app = Mikui::new()
            .unwrap()
            .child(
                Select::native("Fruit")
                    .option("Apple")
                    .option("Plum")
                    .selected(0)
                    .on_change(move |i| record.borrow_mut().push(i)),
            )
            .child(Menubar::new("Commands").menu(MenubarMenu::new("File").item("Open")))
            .child(Button::new("After"));
        app.handle_resize((40, 24));
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(app.handle_native_select_key(key(KeyCode::Enter)));
        assert!(app.handle_native_select_key(key(KeyCode::Down)));
        assert!(screen(&app).contains("> Plum"));
        match transfer {
            None => {
                click(&mut app, "File");
                assert!(screen(&app).contains("> Open"));
                assert!(press(&mut app, KeyCode::Esc));
            }
            Some(ref direction) => app.handle_navigation_key(direction),
        }
        let backwards = transfer == Some(Key::Up);
        assert_eq!(app.app.selected_index(), if backwards { 2 } else { 1 });
        assert!(!screen(&app).contains("Plum"));
        app.handle_navigation_key(if backwards { &Key::Down } else { &Key::Tab });
        if !backwards {
            app.handle_navigation_key(&Key::Down);
        }
        assert_eq!(app.app.selected_index(), 0);
        assert_eq!(app.selectables[0].label(), "Apple");
        assert!(app.handle_native_select_key(key(KeyCode::Enter)));
        assert!(screen(&app).contains("> Apple"));
        assert!(changes.borrow().is_empty());
    }
}
