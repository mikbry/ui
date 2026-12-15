#[path = "smoke/menubar.rs"]
mod menubar;
#[path = "text_field.rs"]
mod text_field;

use super::native::{frame, sel_registerName, send0, send1, Application, Bool, Frame, Id, Pool};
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

    let editor = text_field::exercise(window, owner, surface, button.0);
    assert_eq!(count.get(), 1);
    assert!(press(button.0));
    let (replacement, same_id) = tree("Replacement");
    assert_eq!(button_id, same_id);
    let result = owner.update(
        |app| {
            *app.core().unwrap().borrow_mut().tree_mut() = replacement;
            app.set_ui_scale(1.0);
            app.set_theme(mikui_wgpu::WgpuTheme::light());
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
    editor.assert_detached();
    assert!(unsafe { send0::<Id>(editor.0, c"accessibilityValue") }.is_null());
    window.take_redraw_request();
    unsafe { send1::<_, ()>(editor.0, c"setAccessibilityFocused:", Bool::from(true)) };
    assert!(!window.take_redraw_request(), "retired editor queued Focus");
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
    let checkbox = checkboxes(application, window, owner, surface);
    assert_eq!(unsafe { children(children(view)[1])[0] }, trigger.0);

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
    checkbox.assert_detached();
    assert!(unsafe { send0::<Id>(checkbox.0, c"accessibilityValue") }.is_null());

    // A Sidebar replaces the application tree. Give it its own window so
    // both scenarios exercise teardown of a live publication on close.
    sidebar(application);
    toggles(application);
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

fn toggles(application: &Application) {
    use mikui_core::components::{
        Mikui, Progress, ScrollArea, Spinner, Toggle, ToggleGroup, ToggleGroupItem,
    };
    use mikui_wgpu::{WgpuApp, WgpuRendererRegistry};

    let window = AppKitWindow::new("Toggle accessibility", [120.0, 120.0], [480.0, 300.0]);
    let mut surface = Surface::new(&window);
    let core = Mikui::new().child(
        ScrollArea::new()
            .class("w-80 h-60")
            .child(Toggle::new().label("Bold").pressed(false))
            .child(
                ToggleGroup::single("Alignment")
                    .item(ToggleGroupItem::new("Left").pressed(true))
                    .item(ToggleGroupItem::new("Center").disabled(true))
                    .item(ToggleGroupItem::new("Right")),
            )
            .child(Progress::new("Upload").max(4.).value(1.))
            .child(Spinner::new().label("Saving changes")),
    );
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let mut owner = surface.owner(app);
    window.show();
    application.activate();
    wait_for_foreground(application, &window);
    let view = window.content_view().as_raw().as_ptr();
    assert!(owner.set_enabled(true));
    let mut redraw = |applied| {
        let result = owner.redraw(|app| surface.present(app));
        assert!(result.presented && result.published);
        assert_eq!(result.action_applied, applied);
    };
    redraw(false);
    let bold = menubar::find(view, "AXButton", "Bold");
    let group = menubar::find(view, "AXGroup", "Alignment");
    let radio = |name| menubar::find(group.0, "AXRadioButton", name);
    let left = radio("Left");
    let center = radio("Center");
    let right = radio("Right");
    let upload = menubar::find(view, "AXProgressIndicator", "Upload");
    let status = unsafe {
        let node = children(view)
            .into_iter()
            .find(|&node| text(node, c"accessibilityRole") == "AXStaticText")
            .unwrap();
        assert_eq!(text(node, c"accessibilityValue"), "Saving changes");
        Retained::new(node)
    };
    assert!(!press(status.0) && !press(upload.0) && !press(center.0));
    assert_eq!(checked_value(bold.0), 0);
    assert!(press(bold.0));
    redraw(true);
    assert_eq!(checked_value(bold.0), 1);
    assert_eq!(checked_value(left.0), 1);
    assert_eq!(checked_value(right.0), 0);
    assert!(press(right.0));
    redraw(true);
    assert_eq!(checked_value(left.0), 0);
    assert_eq!(checked_value(right.0), 1);
    assert_eq!(checked_value(bold.0), 1);
    close_window(application, &window, &mut owner);
    for node in [bold, group, left, center, right, upload, status] {
        node.assert_detached();
    }
}

fn sidebar(application: &Application) {
    use mikui_core::components::{
        Button, Checkbox, Label, Menubar, MenubarMenu, Progress, ScrollArea, TextField, View,
    };
    use mikui_wgpu::{sidebar::WgpuSidebar, Mikui};
    use std::rc::Rc;

    fn elements(view: Id, role: &str) -> Vec<Id> {
        let mut stack = unsafe { children(view) };
        let mut found = Vec::new();
        while let Some(node) = stack.pop() {
            unsafe {
                if text(node, c"accessibilityRole") == role {
                    found.push(node);
                }
                stack.extend(children(node));
            }
        }
        found
    }

    fn only_checkbox(view: Id, label: &str) -> Retained {
        let controls = elements(view, "AXCheckBox");
        assert_eq!(controls.len(), 1, "masked or fully clipped checkbox leaked");
        unsafe {
            assert_eq!(text(controls[0], c"accessibilityLabel"), label);
            Retained::new(controls[0])
        }
    }

    let button = |view, name: &str| menubar::find(view, "AXButton", name);
    let count = Rc::new(Cell::new(0));
    let window = AppKitWindow::new("Sidebar accessibility", [120.0, 120.0], [520.0, 330.0]);
    let mut surface = Surface::new(&window);
    let app = Mikui::new()
        .unwrap()
        .with_sidebar(WgpuSidebar::new(
            "Navigation",
            View::new()
                .class("flex flex-col gap-2")
                .child(Button::new("Projects").on_press(|| {}))
                .child(
                    ScrollArea::new()
                        .class("w-48 h-10 shrink-0")
                        .child(
                            Checkbox::new()
                                .id("shared")
                                .indeterminate(true)
                                .class("w-16 h-16 shrink-0"),
                        )
                        .child(Checkbox::new().class("w-16 h-16 shrink-0")),
                )
                .child(Label::new("Pinned").for_id("shared"))
                .child(menubar::commands(count.clone())),
            View::new()
                .class("flex flex-col gap-2")
                .child(Button::new("Background").on_press(|| {}))
                .child(Checkbox::new().id("shared"))
                .child(Label::new("Alerts").for_id("shared"))
                .child(TextField::new("Draft").placeholder("Title"))
                .child(Menubar::new("Page").menu(MenubarMenu::new("Edit").item("Undo")))
                .child(Progress::new("Upload").value(1.125).max(7.5))
                .child(Progress::new("Sync")),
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
    let progress = |name| menubar::find(view, "AXProgressIndicator", name);
    let upload = progress("Upload");
    let sync = progress("Sync");
    assert!(!press(upload.0) && !press(sync.0));
    unsafe {
        let number = |selector| {
            let value: Id = send0(upload.0, selector);
            assert!(!value.is_null(), "missing number for {selector:?}");
            send0::<f64>(value, c"doubleValue")
        };
        assert_eq!(number(c"accessibilityValue"), 1.125);
        assert_eq!(number(c"accessibilityMinValue"), 0.0);
        assert_eq!(number(c"accessibilityMaxValue"), 7.5);
        assert_eq!(text(sync.0, c"accessibilityHelp"), "In progress");
        assert!(send0::<Id>(sync.0, c"accessibilityValue").is_null());
    }
    let background = only_checkbox(view, "Alerts");
    let background_button = button(view, "Background");
    let edit = menubar::find(view, "AXMenuBarItem", "Edit");
    let title = menubar::find(view, "AXTextField", "Title");
    let focus_title =
        || unsafe { send1::<_, ()>(title.0, c"setAccessibilityFocused:", Bool::from(true)) };
    focus_title();
    redraw();
    assert!(focused(title.0));
    assert!(press(edit.0));
    redraw();
    let undo = menubar::find(view, "AXMenuItem", "Undo");
    assert!(focused(undo.0) && !focused(title.0));
    assert!(!press(undo.0), "there is no registered command handler");
    focus_title();
    redraw();
    assert!(focused(title.0));
    assert_eq!(unsafe { text(title.0, c"accessibilityValue") }, "Draft");
    undo.assert_detached();
    assert!(press(edit.0));
    redraw();
    let reopened = menubar::find(view, "AXMenuItem", "Undo");
    assert!(focused(reopened.0) && !focused(title.0));
    assert_ne!(reopened.0, undo.0);
    let show = button(view, "Show sidebar");
    unsafe { send1::<_, ()>(show.0, c"setAccessibilityFocused:", Bool::from(true)) };
    redraw();
    assert!(focused(show.0));
    reopened.assert_detached();
    assert!(press(show.0));
    redraw();
    let close = button(view, "Close sidebar");
    assert!(focused(close.0));
    show.assert_detached();
    background.assert_detached();
    background_button.assert_detached();
    title.assert_detached();
    upload.assert_detached();
    sync.assert_detached();
    assert!(elements(view, "AXProgressIndicator").is_empty());
    assert!(unsafe { send0::<Id>(upload.0, c"accessibilityValue") }.is_null());
    edit.assert_detached();
    let pinned = only_checkbox(view, "Pinned");
    let clipped = unsafe { frame(pinned.0) };
    assert_eq!(clipped.width, 64.0);
    assert!(
        clipped.height > 0.0 && clipped.height <= 40.0,
        "{clipped:?}"
    );
    assert_eq!(checked_value(pinned.0), 2);
    assert!(press(pinned.0));
    redraw();
    assert!(focused(pinned.0));
    assert_eq!(checked_value(pinned.0), 1);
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
    pinned.assert_detached();
    assert_ne!(progress("Upload").0, upload.0);
    assert_ne!(progress("Sync").0, sync.0);
    let alerts = only_checkbox(view, "Alerts");
    assert_ne!(alerts.0, background.0);
    assert_eq!(checked_value(alerts.0), 0);
    background.assert_detached();
    export.assert_detached();
    let restored = button(view, "Show sidebar");
    assert_ne!(menubar::find(view, "AXMenuBarItem", "Edit").0, edit.0);
    edit.assert_detached();
    assert!(focused(restored.0));
    assert!(press(restored.0));
    redraw();
    alerts.assert_detached();
    let returned = only_checkbox(view, "Pinned");
    assert_ne!(returned.0, pinned.0);
    assert_eq!(checked_value(returned.0), 1);
    let reopened = button(view, "Close sidebar");
    assert_ne!(reopened.0, close.0);
    assert!(focused(reopened.0));
    let live = unsafe { frame(reopened.0) };
    assert!(live.width > 0.0 && live.height > 0.0);
    close_window(application, &window, &mut owner);
    reopened.assert_detached();
    returned.assert_detached();
}

fn checked_value(element: Id) -> i32 {
    unsafe {
        let value: Id = send0(element, c"accessibilityValue");
        assert!(!value.is_null());
        assert_eq!(
            send1::<_, Bool>(value, c"isKindOfClass:", super::native::class(c"NSNumber")),
            Bool::from(true)
        );
        send0(value, c"intValue")
    }
}

fn checkboxes(
    application: &Application,
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
) -> Retained {
    use mikui_core::components::{Checkbox, Label, LowerToTree, TextField, View};
    use std::rc::Rc;

    let view = window.content_view().as_raw().as_ptr();
    let changes = Rc::new(std::cell::RefCell::new(Vec::new()));
    let capture = Rc::clone(&changes);
    const ROW_CLASS: &str = "flex items-center gap-2 h-10";
    let mut id = None;
    let result = owner.update(
        |app| {
            let core = app.core().unwrap();
            let weak = Rc::downgrade(core);
            let alerts =
                Checkbox::new()
                    .id("alerts")
                    .indeterminate(true)
                    .on_change(move |checked| {
                        // A user callback can borrow the retained owner after write-back.
                        assert!(weak.upgrade().unwrap().try_borrow_mut().is_ok());
                        capture.borrow_mut().push(checked);
                    });
            let mut row = View::new()
                .class(ROW_CLASS)
                .child(alerts)
                .child(Label::new("Alerts").for_id("alerts"))
                .child(Checkbox::new().id("locked").checked(true).disabled(true))
                .child(Label::new("Locked").for_id("locked"))
                .child(
                    TextField::new("José")
                        .placeholder("Recipient")
                        .class("w-24"),
                );
            let mut core = core.borrow_mut();
            let registry = core.registry().clone();
            let tree = core.tree_mut();
            id = Some(row.lower_to_tree(tree, tree.root(), &registry).unwrap());
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    #[cfg(feature = "slug")]
    assert!(surface.renderer.last_frame_slug_bytes() > 0);
    let row_id = id.unwrap();
    let group = unsafe { Retained::new(children(view)[2]) };
    let controls = unsafe { children(group.0) };
    assert_eq!(controls.len(), 5);
    let recipient = unsafe { Retained::new(controls[4]) };
    let checkbox = unsafe { Retained::new(controls[0]) };
    let disabled = controls[2];
    let initial = unsafe { frame(checkbox.0) };
    unsafe {
        assert_eq!(text(checkbox.0, c"accessibilityRole"), "AXCheckBox");
        assert_eq!(text(checkbox.0, c"accessibilityLabel"), "Alerts");
        assert_eq!(send0::<Id>(checkbox.0, c"accessibilityParent"), group.0);
        assert!(initial.width > 0.0 && initial.height > 0.0);
        assert_eq!(
            send0::<Bool>(checkbox.0, c"isAccessibilityEnabled"),
            Bool::from(true)
        );
        assert_eq!(checked_value(checkbox.0), 2);
        for (element, selector, allowed) in [
            (checkbox.0, c"accessibilityPerformPress", true),
            (checkbox.0, c"setAccessibilityFocused:", true),
            (checkbox.0, c"setAccessibilityValue:", false),
            (disabled, c"accessibilityPerformPress", false),
            (disabled, c"setAccessibilityFocused:", false),
        ] {
            assert_eq!(
                send1::<_, Bool>(
                    element,
                    c"isAccessibilitySelectorAllowed:",
                    sel_registerName(selector.as_ptr())
                ),
                Bool::from(allowed)
            );
        }
        assert_eq!(text(disabled, c"accessibilityLabel"), "Locked");
        assert_eq!(checked_value(disabled), 1);
        assert_eq!(
            send0::<Bool>(disabled, c"isAccessibilityEnabled"),
            Bool::from(false)
        );
        assert!(!press(disabled));
        send1::<_, ()>(disabled, c"setAccessibilityFocused:", Bool::from(true));
        send1::<_, ()>(checkbox.0, c"setAccessibilityFocused:", Bool::from(true));
    }
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(
        unsafe { send0::<Bool>(checkbox.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    assert_eq!(checked_value(checkbox.0), 2);
    assert!(changes.take().is_empty());

    window.set_content_size([800.0, 600.0]);
    let result = owner.update(
        |app| {
            app.set_ui_scale(2.0);
            app.set_theme(mikui_wgpu::WgpuTheme::dark().with_high_contrast());
            let mut core = app.core().unwrap().borrow_mut();
            let label = core.tree().get(row_id).unwrap().children[1];
            assert!(core.tree_mut().set_text(label, "Email alerts"));
        },
        |app| surface.present(app),
    );
    assert!(result.presented && result.published);
    assert_eq!(unsafe { children(group.0)[0] }, checkbox.0);
    assert_eq!(
        unsafe { text(checkbox.0, c"accessibilityLabel") },
        "Email alerts"
    );
    assert_eq!(
        unsafe { send0::<Bool>(checkbox.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    assert_eq!(unsafe { frame(checkbox.0) }.width, 2.0 * initial.width);
    unsafe {
        assert_eq!(children(group.0)[4], recipient.0);
        assert_eq!(text(recipient.0, c"accessibilityRole"), "AXTextField");
        send1::<_, ()>(recipient.0, c"setAccessibilityFocused:", Bool::from(true));
    }
    let result = owner.redraw(|app| surface.present(app));
    assert!(result.action_applied && result.presented && result.published);
    assert_eq!(
        unsafe { send0::<Bool>(recipient.0, c"isAccessibilityFocused") },
        Bool::from(true)
    );
    for (before, after) in [(2, 1), (1, 0)] {
        assert!(press(checkbox.0));
        assert!(!press(checkbox.0));
        assert_eq!(checked_value(checkbox.0), before);
        let result = owner.redraw(|app| surface.present(app));
        assert!(result.action_applied && result.presented && result.published);
        assert_eq!(unsafe { children(group.0)[0] }, checkbox.0);
        assert_eq!(checked_value(checkbox.0), after);
        assert_eq!(
            unsafe { send0::<Bool>(recipient.0, c"isAccessibilityFocused") },
            Bool::from(false)
        );
        assert_eq!(unsafe { text(recipient.0, c"accessibilityValue") }, "José");
    }
    assert_eq!(changes.take(), [true, false]);

    if let Some(directory) = std::env::var_os("MIKUI_AX_OBSERVER_DIR") {
        observe_changes(application, window, owner, surface, directory.as_ref());
        assert_eq!(changes.take(), [true, false]);
        assert_eq!(checked_value(checkbox.0), 0);
    }

    // Fence a queued Press and retire the actual object on a published omission.
    assert!(press(checkbox.0));
    let mut set_row = |class: &str| {
        let result = owner.update(
            |app| {
                assert!(app
                    .core()
                    .unwrap()
                    .borrow_mut()
                    .tree_mut()
                    .set_class(row_id, class)
                    .unwrap());
            },
            |app| surface.present(app),
        );
        assert!(!result.action_applied && result.presented && result.published);
    };
    set_row("hidden");
    recipient.assert_detached();
    assert!(unsafe { send0::<Id>(recipient.0, c"accessibilityValue") }.is_null());
    checkbox.assert_detached();
    assert!(unsafe { send0::<Id>(checkbox.0, c"accessibilityValue") }.is_null());
    set_row(ROW_CLASS);
    let new_field = unsafe { children(children(view)[2])[4] };
    assert_ne!(new_field, recipient.0);
    assert_eq!(unsafe { text(new_field, c"accessibilityValue") }, "José");
    recipient.assert_detached();
    let returned = unsafe { Retained::new(children(children(view)[2])[0]) };
    assert_ne!(returned.0, checkbox.0);
    assert_eq!(checked_value(returned.0), 0);
    checkbox.assert_detached();
    assert!(changes.take().is_empty());
    returned
}

// A separate AX client drives two more Press actions. Keep serving native
// queries and redraws until it has received and checked both value changes.
fn observe_changes(
    application: &Application,
    window: &AppKitWindow,
    owner: &mut AppKitAccessibility<'_>,
    surface: &mut Surface<'_>,
    directory: &std::path::Path,
) {
    use std::io::Write;
    let done = directory.join("done");
    let mut ready = std::fs::File::create_new(directory.join("ready")).unwrap();
    write!(ready, "{}", std::process::id()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done.exists() {
        assert!(Instant::now() < deadline, "AX observer timed out");
        let _pool = Pool::new();
        application.pump_one();
        if window.take_redraw_request() {
            let result = owner.redraw(|app| surface.present(app));
            assert!(result.presented && result.published);
        }
    }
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
