use std::{cell::RefCell, rc::Rc};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use mikui_console::{
    ConsoleSidebar, HeadlessSidebar, SidebarArea, SidebarFocus, SidebarItem, SidebarMode,
    SidebarSide,
};
use mikui_core::input::{NavigationDelegate, NavigationIntent as Nav, Routed};
use mikui_runtime::NodeId;

fn id(index: u32) -> NodeId {
    NodeId::from_raw(index, 0)
}

fn item(index: u32, label: &str, disabled: bool) -> SidebarItem {
    SidebarItem {
        id: id(index),
        label: label.into(),
        disabled,
    }
}

fn fixture(side: SidebarSide) -> ConsoleSidebar {
    ConsoleSidebar::new(
        HeadlessSidebar::new().side(side),
        vec![
            item(0, "Overview", false),
            item(1, "Reports", true),
            item(2, "Settings", false),
        ],
    )
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn paint(sidebar: &ConsoleSidebar) -> String {
    let mut buffer = Vec::new();
    sidebar.paint(&mut buffer).unwrap();
    String::from_utf8(buffer).unwrap()
}

#[test]
fn desktop_keyboard_and_controller_share_order_activation_and_host_boundaries() {
    let activations = Rc::new(RefCell::new(Vec::new()));
    let target = activations.clone();
    let mut sidebar =
        fixture(SidebarSide::Left).on_activate(move |id| target.borrow_mut().push(id));
    sidebar.refresh(80, 12);
    assert_eq!(sidebar.navigate(Nav::Next), Routed::Ignored);
    assert!(sidebar.focus_edge(false));
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    assert_eq!(sidebar.key(key(KeyCode::Tab)), Routed::Consumed);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(0))));
    assert_eq!(sidebar.navigate(Nav::Next), Routed::Consumed);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(2))));

    for rejected in [
        KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Repeat),
        KeyEvent::new_with_kind(KeyCode::Enter, KeyModifiers::NONE, KeyEventKind::Release),
        KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL),
    ] {
        assert_eq!(sidebar.key(rejected), Routed::Ignored);
    }
    assert!(activations.borrow().is_empty());
    assert_eq!(sidebar.navigate(Nav::Activate), Routed::Consumed);
    assert_eq!(sidebar.key(key(KeyCode::Char(' '))), Routed::Consumed);
    assert_eq!(*activations.borrow(), [id(2), id(2)]);

    assert_eq!(sidebar.navigate(Nav::Next), Routed::Ignored);
    assert_eq!(sidebar.focus(), None);
    assert!(sidebar.focus_edge(true));
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(2))));
    assert_eq!(
        sidebar.key(KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT)),
        Routed::Consumed
    );
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(0))));
    assert_eq!(sidebar.key(key(KeyCode::Up)), Routed::Consumed);
    assert_eq!(sidebar.navigate(Nav::Previous), Routed::Ignored);
    assert_eq!(sidebar.focus(), None);
}

#[test]
fn narrow_modal_wraps_blocks_background_and_returns_focus_on_back_or_activation() {
    let selected = Rc::new(RefCell::new(None));
    let target = selected.clone();
    let mut sidebar = fixture(SidebarSide::Right).on_activate(move |id| {
        target.replace(Some(id));
    });
    sidebar.refresh(40, 10);
    assert!(sidebar.focus_edge(false));
    assert_eq!(sidebar.navigate(Nav::Activate), Routed::Consumed);
    assert!(sidebar.is_modal());
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(0))));
    assert_eq!(sidebar.key(key(KeyCode::Char('x'))), Routed::Consumed);
    assert_eq!(sidebar.key(key(KeyCode::Down)), Routed::Consumed);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(2))));
    assert_eq!(sidebar.key(key(KeyCode::Tab)), Routed::Consumed);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    assert_eq!(
        sidebar.key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)),
        Routed::Consumed
    );
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(2))));
    assert_eq!(sidebar.navigate(Nav::Back), Routed::Consumed);
    assert!(!sidebar.is_modal());
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    assert_eq!(sidebar.navigate(Nav::Back), Routed::Ignored);

    assert_eq!(sidebar.key(key(KeyCode::Enter)), Routed::Consumed);
    assert_eq!(sidebar.navigate(Nav::Activate), Routed::Consumed);
    assert_eq!(*selected.borrow(), Some(id(0)));
    assert!(!sidebar.is_modal());
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
}

#[test]
fn breakpoints_remember_both_modes_and_content_without_stale_focus() {
    for (side, expected_column) in [(SidebarSide::Left, 24), (SidebarSide::Right, 0)] {
        let mut sidebar = fixture(side);
        sidebar.refresh(56, 12);
        assert_eq!(sidebar.model().mode(), SidebarMode::Desktop);
        assert_eq!(
            sidebar.main_area(),
            Some(SidebarArea {
                column: expected_column,
                row: 1,
                width: 31,
                height: 10
            })
        );
        sidebar.focus_edge(true);
        sidebar.refresh(55, 12);
        assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
        assert!(!sidebar.model().is_open());
        let narrow_area = sidebar.main_area().unwrap();
        assert!(!paint(&sidebar).contains("Settings"));
        sidebar.set_open(true);
        assert!(sidebar.is_modal());
        assert_eq!(sidebar.main_area(), Some(narrow_area));
        sidebar.set_items(vec![
            item(2, "Settings updated", false),
            item(0, "Overview", false),
        ]);
        assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(0))));
        sidebar.refresh(80, 12);
        assert!(!sidebar.is_modal());
        assert_eq!(sidebar.focus(), Some(SidebarFocus::Item(id(0))));
        sidebar.set_open(false);
        assert_eq!(sidebar.main_area().unwrap().width, 79);
        assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
        sidebar.refresh(40, 10);
        assert!(sidebar.is_modal());
        assert!(paint(&sidebar).contains("> Settings updated"));
        assert_eq!(sidebar.key(key(KeyCode::Esc)), Routed::Consumed);
        sidebar.refresh(80, 12);
        assert!(!sidebar.model().is_open());
        sidebar.set_open(true);
        assert!(paint(&sidebar).contains("Settings updated"));
    }
}

#[test]
fn tiny_bounds_suspend_and_replaced_or_disabled_items_repair_focus() {
    let mut sidebar = fixture(SidebarSide::Left);
    sidebar.refresh(80, 12);
    sidebar.focus_edge(true);
    sidebar.set_items(vec![item(2, "Disabled", true)]);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    sidebar.set_items(vec![item(3, "New", false)]);
    sidebar.focus_edge(true);
    sidebar.set_items(vec![]);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    sidebar.refresh(80, 2);
    assert!(sidebar.main_area().is_none());
    assert!(!sidebar.focus_edge(false));
    assert_eq!(sidebar.key(key(KeyCode::Enter)), Routed::Ignored);
    assert!(paint(&sidebar).is_empty());
    sidebar.refresh(80, 12);
    assert!(sidebar.model().is_open());
    assert_eq!(sidebar.focus(), None);
    sidebar.refresh(12, 3);
    sidebar.set_open(true);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    assert_eq!(sidebar.navigate(Nav::Next), Routed::Consumed);
    assert_eq!(sidebar.focus(), Some(SidebarFocus::Trigger));
    sidebar.blur();
    assert_eq!(sidebar.navigate(Nav::Activate), Routed::Consumed);
    assert_eq!(sidebar.key(key(KeyCode::Enter)), Routed::Consumed);
    assert!(sidebar.is_modal());
    sidebar.suspend();
    assert!(!sidebar.is_modal());
    assert!(paint(&sidebar).is_empty());
}

#[test]
fn paint_scrolls_to_focused_rows_clips_graphemes_and_sanitizes_controls() {
    let mut sidebar = fixture(SidebarSide::Right);
    sidebar.refresh(80, 3);
    sidebar.focus_edge(true);
    let view = paint(&sidebar);
    assert!(view.contains("\x1b[1;56H  Hide Sidebar"));
    assert!(view.contains("\x1b[2;56H> Settings"));
    assert!(!view.contains("Overview"));

    sidebar.set_items(vec![item(2, "evil\x1b[2J\n12345678901👩‍💻rest", false)]);
    let view = paint(&sidebar);
    assert!(!view.contains("\x1b[2J"));
    assert!(!view.contains('\n'));
    assert!(!view.contains("👩‍"));
    assert!(view.ends_with("12345678901 …"));
}
