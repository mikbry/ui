#[path = "smoke/menubar.rs"]
mod menubar;

use super::native::{frame, send0, send1, Application, Bool, Frame, Id, Pool};
use super::{tree, Surface};
use mikui_native::appkit::{AccessibilityAttachment, AppKitWindow};
use mikui_runtime::NodeId;
use mikui_wgpu::app::AppKitAccessibility;
use std::cell::Cell;
use std::ffi::{c_char, CStr};
use std::time::{Duration, Instant};

unsafe fn children(element: Id) -> Vec<Id> {
    let array: Id = send0(element, c"accessibilityChildren");
    (0..send0::<usize>(array, c"count"))
        .map(|index| send1(array, c"objectAtIndex:", index))
        .collect()
}

unsafe fn text(element: Id, selector: &CStr) -> String {
    let value: Id = send0(element, selector);
    assert!(!value.is_null(), "missing value for {selector:?}");
    let bytes: *const c_char = send0(value, c"UTF8String");
    CStr::from_ptr(bytes).to_str().unwrap().to_owned()
}

fn press(button: Id) -> bool {
    unsafe { send0::<Bool>(button, c"accessibilityPerformPress") != Bool::from(false) }
}

struct Retained(Id);
impl Retained {
    unsafe fn new(element: Id) -> Self {
        Self(send0(element, c"retain"))
    }

    fn assert_detached(&self) {
        assert!(!press(self.0));
        assert!(unsafe { send0::<Id>(self.0, c"accessibilityParent") }.is_null());
        assert_eq!(unsafe { frame(self.0) }, Frame::default());
        assert_eq!(
            unsafe { send0::<Bool>(self.0, c"isAccessibilityFocused") },
            Bool::from(false)
        );
    }
}
impl Drop for Retained {
    fn drop(&mut self) {
        unsafe { send0::<()>(self.0, c"release") };
    }
}

pub(super) fn exercise(
    application: &Application,
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
    button_id: NodeId,
    count: &Cell<u32>,
) {
    wait_for_foreground(application, window);
    let view = window.content_view().as_raw().as_ptr();
    let frame_result = owner.redraw(|app| surface.present(app));
    assert!(frame_result.presented && !frame_result.published);
    assert!(unsafe { children(view) }.is_empty());
    assert!(owner.set_enabled(true));
    assert!(AccessibilityAttachment::attach(window).is_none());
    let failed = owner.redraw(|_| false);
    assert!(!failed.presented && !failed.published);
    assert!(unsafe { children(view) }.is_empty());
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.presented && result.published);

    let roots = unsafe { children(view) };
    assert_eq!(roots.len(), 1);
    let controls = unsafe { children(roots[0]) };
    assert_eq!(controls.len(), 2);
    let button = unsafe { Retained::new(controls[1]) };
    let first_frame = unsafe { frame(button.0) };
    unsafe {
        assert_eq!(text(roots[0], c"accessibilityRole"), "AXGroup");
        assert_eq!(text(controls[0], c"accessibilityRole"), "AXStaticText");
        assert_eq!(
            text(controls[0], c"accessibilityValue"),
            "Owned WGPU accessibility"
        );
        assert_eq!(text(button.0, c"accessibilityRole"), "AXButton");
        assert_eq!(text(button.0, c"accessibilityLabel"), "Count: 0");
        assert_eq!(send0::<Id>(button.0, c"accessibilityParent"), roots[0]);
        assert!(first_frame.width > 0.0 && first_frame.height > 0.0);
        send1::<_, ()>(button.0, c"setAccessibilityFocused:", Bool::from(true));
    }
    assert!(window.take_redraw_request());
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(
        unsafe { send0::<Bool>(button.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    assert_eq!(count.get(), 0);

    assert!(press(button.0));
    assert!(!press(button.0));
    assert!(window.take_redraw_request());
    let result = owner.redraw(|app| {
        assert!(
            unsafe { children(view) }.is_empty(),
            "AX publication preceded presentation"
        );
        surface.present(app)
    });
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(count.get(), 1);
    assert_eq!(unsafe { children(roots[0]) }[1], button.0);
    assert_eq!(unsafe { text(button.0, c"accessibilityLabel") }, "Count: 1");

    assert!(press(button.0));
    window.set_content_size([520.0, 330.0]);
    assert!(unsafe { children(view) }.is_empty());
    assert!(!press(button.0));
    let result = owner.redraw(|app| surface.present(app));
    assert!(!result.action_applied && result.presented && result.published);
    assert_eq!(unsafe { children(roots[0]) }[1], button.0);

    assert!(press(button.0));
    let (replacement, same_id) = tree("Replacement");
    assert_eq!(button_id, same_id);
    let result = owner.update(
        |app| {
            *app.core().unwrap().borrow_mut().tree_mut() = replacement;
        },
        |app| surface.present(app),
    );
    assert!(!result.action_applied && result.presented && result.published);
    assert_eq!(count.get(), 1);
    let new_root = unsafe { children(view) }[0];
    let new_button = unsafe { Retained::new(children(new_root)[1]) };
    assert_ne!(new_button.0, button.0);
    assert_eq!(
        unsafe { text(new_button.0, c"accessibilityLabel") },
        "Replacement"
    );
    button.assert_detached();
    assert!(!press(new_button.0));

    assert!(owner.set_enabled(false));
    assert!(unsafe { children(view) }.is_empty());
    new_button.assert_detached();
    assert!(owner.set_enabled(true));
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.presented && result.published);
    let new_root = unsafe { children(view) }[0];
    let newest = unsafe { Retained::new(children(new_root)[1]) };
    assert_ne!(newest.0, new_button.0);
    let trigger = scrolled_navigation(view, owner, surface);

    // The replacement has no Press handler. Check the live parent and frame
    // as well, so rejecting Press alone cannot pass the close check.
    assert_eq!(unsafe { children(view) }[0], new_root);
    assert_eq!(unsafe { children(new_root) }[1], newest.0);
    assert_eq!(
        unsafe { send0::<Id>(newest.0, c"accessibilityParent") },
        new_root
    );
    let live = unsafe { frame(newest.0) };
    assert!(live.width > 0.0 && live.height > 0.0);
    close_window(application, window, owner);
    newest.assert_detached();
    trigger.assert_detached();

    // A Sidebar replaces the application tree. Give it its own window so
    // both scenarios exercise teardown of a live publication on close.
    sidebar(application);
    println!("AppKit accessibility smoke passed on a presented Metal surface");
}

fn wait_for_foreground(application: &Application, window: &AppKitWindow) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut foreground = application.foreground(window);
    while !foreground.ready() && !window.is_closed() && Instant::now() < deadline {
        let _pool = Pool::new();
        application.pump_one();
        foreground = application.foreground(window);
    }
    assert!(
        foreground.ready(),
        "AppKit window did not reach the foreground: {foreground:?}"
    );
    eprintln!("AppKit window ready: {foreground:?}");
}

fn close_window(
    application: &Application,
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
) {
    let view = window.content_view().as_raw().as_ptr();
    let foreground = application.foreground(window);
    assert!(foreground.ready(), "lost foreground: {foreground:?}");
    window.close();
    assert!(window.is_closed());
    assert!(unsafe { children(view) }.is_empty());
    assert!(!owner.set_enabled(true));
}

fn sidebar(application: &Application) {
    use mikui_core::components::{Button, Menubar, MenubarMenu, View};
    use mikui_wgpu::{sidebar::WgpuSidebar, Mikui};
    use std::rc::Rc;

    let button = |view, name: &str| menubar::find(view, "AXButton", name);
    let count = Rc::new(Cell::new(0));
    let window = AppKitWindow::new("Sidebar accessibility", [120.0, 120.0], [520.0, 330.0]);
    let mut surface = Surface::new(&window);
    let app = Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new(
            "Navigation",
            View::new()
                .child(Button::new("Projects").on_press(|| {}))
                .child(menubar::commands(count.clone())),
            View::new()
                .child(Button::new("Background").on_press(|| {}))
                .child(Menubar::new("Page").menu(MenubarMenu::new("Edit").item("Undo"))),
        ))
        .into_app();
    let mut owner = surface.owner(app);
    window.show();
    application.activate();
    wait_for_foreground(application, &window);
    let view = window.content_view().as_raw().as_ptr();
    assert!(owner.set_enabled(true));
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.presented && result.published);
    let mut redraw = || {
        let result = owner.redraw(|app| surface.present(app));
        assert!(result.action_applied && result.presented && result.published);
    };
    let focused =
        |node| unsafe { send0::<Bool>(node, c"isAccessibilityFocused") != Bool::from(false) };
    let background = button(view, "Background");
    let edit = menubar::find(view, "AXMenuBarItem", "Edit");
    assert!(press(edit.0));
    redraw();
    let undo = menubar::find(view, "AXMenuItem", "Undo");
    assert!(focused(undo.0));
    assert!(!press(undo.0), "there is no registered command handler");
    let show = button(view, "Show sidebar");
    unsafe { send1::<_, ()>(show.0, c"setAccessibilityFocused:", Bool::from(true)) };
    redraw();
    assert!(focused(show.0));
    undo.assert_detached();
    assert!(press(show.0));
    redraw();
    let close = button(view, "Close sidebar");
    assert!(focused(close.0));
    show.assert_detached();
    background.assert_detached();
    edit.assert_detached();
    assert!(unsafe { frame(close.0) }.width > 0.0);
    let projects = button(view, "Projects");
    unsafe { send1::<_, ()>(projects.0, c"setAccessibilityFocused:", Bool::from(true)) };
    redraw();
    assert!(focused(projects.0) && !focused(close.0));
    let export = menubar::exercise(view, &count, &mut redraw);
    assert!(press(close.0));
    redraw();
    close.assert_detached();
    projects.assert_detached();
    export.assert_detached();
    let restored = button(view, "Show sidebar");
    assert_ne!(menubar::find(view, "AXMenuBarItem", "Edit").0, edit.0);
    edit.assert_detached();
    assert!(focused(restored.0));
    assert!(press(restored.0));
    redraw();
    let reopened = button(view, "Close sidebar");
    assert_ne!(reopened.0, close.0);
    assert!(focused(reopened.0));
    let live = unsafe { frame(reopened.0) };
    assert!(live.width > 0.0 && live.height > 0.0);
    close_window(application, &window, &mut owner);
    reopened.assert_detached();
}

fn scrolled_navigation(
    view: Id,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
) -> Retained {
    use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu, NavigationTarget};
    use mikui_wgpu::components::WgpuNavigationMenu;
    use std::rc::Rc;

    let followed = Rc::new(Cell::new(None));
    let capture = Rc::clone(&followed);
    let result = owner.update(
        |app| {
            let scroll = {
                let mut core = app.core().unwrap().borrow_mut();
                let tree = core.tree_mut();
                tree.push_scroll_area(tree.root(), "w-64 h-16").unwrap()
            };
            let menu = NavigationMenu::new(vec![NavigationItem::Group {
                label: "Learn".into(),
                links: vec![
                    NavigationLink::new("Documentation", "/docs"),
                    NavigationLink::new("Examples", "/examples"),
                ],
            }]);
            app.mount_navigation_menu(
                scroll,
                "Sections",
                "h-32 shrink-0",
                WgpuNavigationMenu::new(menu, false),
                move |_, target, link| {
                    assert_eq!(link.href, "/docs");
                    capture.set(Some(target));
                },
            )
            .unwrap();
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    let roots = unsafe { children(view) };
    assert_eq!(roots.len(), 2);
    let menu = unsafe { Retained::new(roots[1]) };
    let trigger = unsafe { Retained::new(children(menu.0)[0]) };
    unsafe {
        assert_eq!(
            text(menu.0, c"accessibilitySubrole"),
            "AXLandmarkNavigation"
        );
        assert_eq!(text(menu.0, c"accessibilityLabel"), "Sections");
        assert_eq!(send0::<Id>(menu.0, c"accessibilityParent"), view);
        assert_eq!(send0::<Id>(trigger.0, c"accessibilityParent"), menu.0);
        assert_eq!(text(trigger.0, c"accessibilityRole"), "AXButton");
    }
    let mut redraw = || {
        let result = owner.redraw(|app| surface.present(app));
        assert!(result.action_applied && result.presented && result.published);
        assert_eq!(unsafe { children(view) }[1], menu.0);
        assert_eq!(unsafe { children(menu.0) }[0], trigger.0);
    };
    assert!(press(trigger.0));
    redraw();
    let controls = unsafe { children(menu.0) };
    assert_eq!(controls.len(), 2, "fully clipped link must be absent");
    let link = unsafe { Retained::new(controls[1]) };
    unsafe {
        assert_eq!(text(link.0, c"accessibilityRole"), "AXLink");
        assert_eq!(text(link.0, c"accessibilityLabel"), "Documentation");
        assert_eq!(send0::<Id>(link.0, c"accessibilityParent"), menu.0);
        let bounds = frame(link.0);
        assert!(bounds.height > 0.0 && bounds.height < frame(trigger.0).height);
        assert_eq!(bounds.y, frame(menu.0).y);
        send1::<_, ()>(link.0, c"setAccessibilityFocused:", Bool::from(true));
    }
    redraw();
    assert_eq!(unsafe { children(menu.0) }[1], link.0);
    assert_eq!(
        unsafe { send0::<Bool>(link.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    assert_eq!(followed.get(), None);
    assert!(press(link.0));
    redraw();
    assert_eq!(
        followed.get(),
        Some(NavigationTarget::Link { group: 0, index: 0 })
    );
    assert_eq!(unsafe { children(menu.0) }, [trigger.0]);
    link.assert_detached();
    trigger
}
