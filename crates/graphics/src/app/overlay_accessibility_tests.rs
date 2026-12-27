//! #1339: what each accessibility path holds while an overlay is open.
//!
//! Each case opens one overlay through input, asserts the shared tree against
//! `overlay_accessibility_expected.rs`, checks that AppKit and the retained
//! owner accept the frame, and prints every record (run with `--nocapture`).
//! Cases without an expectation belong to overlays not yet described.

use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use crate::{Point, Primitive, Rect, WgpuRendererRegistry};
use mikui_a11y::native::{NativeNodeId, NativeSnapshot};
use mikui_a11y::AccessTree;
use mikui_core::components::context_menu::ContextEntry;
use mikui_core::components::*;
use mikui_core::headless::toast::ToastVariant;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[path = "overlay_accessibility_contract_tests.rs"]
pub(in crate::app) mod contract;

#[path = "overlay_accessibility_host_checks.rs"]
pub(in crate::app) mod host_checks;

const WIDE: (u32, u32) = (800, 600);
const NARROW: (u32, u32) = (400, 600);

// ---------------------------------------------------------------- expecting

/// The shared tree the hosts publish and resolve against.
fn published_tree(app: &WgpuApp, tree: &mikui_runtime::AppTree, walk: &WalkSnapshot) -> AccessTree {
    super::overlay_accessibility::tree(app, tree, walk)
}

/// Compare one listing of the shared tree, without its bounds (they are
/// compared with painted geometry elsewhere).
fn check(name: &str, listed: &str) {
    let Some(expected) = expected::listing(name) else {
        return;
    };
    let without_bounds: String = listed
        .lines()
        .map(|line| {
            let (head, tail) = line.split_once(" <- ").expect("a listed node");
            let head = &head[..head.rfind(" [").unwrap_or(head.len())];
            format!("{head} <- {tail}\n")
        })
        .collect();
    assert_eq!(without_bounds, expected, "{name}");
}

mod expected {
    include!("overlay_accessibility_expected.rs");
}

// ---------------------------------------------------------------- building

fn page(overlay: impl Component + 'static) -> Mikui {
    Mikui::new()
        .child(Text::new("Text before"))
        .child(overlay)
        .child(Button::new("After").on_press(|| {}))
}

fn app_of(core: Mikui, size: (u32, u32)) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    app.set_surface_size(size.0, size.1, 1.0);
    app.rebuild_scene_from_tree();
    app
}

fn app_with(overlay: impl Component + 'static) -> WgpuApp {
    app_of(page(overlay), WIDE)
}

fn nodes_where(app: &WgpuApp, mut want: impl FnMut(&NodeKind) -> bool) -> Vec<NodeId> {
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    let mut out = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let node = tree.get(id).unwrap();
        if want(&node.kind) {
            out.push(id);
        }
        pending.extend(node.children.iter().rev().copied());
    }
    out
}

fn button(app: &WgpuApp, label: &str) -> NodeId {
    nodes_where(
        app,
        |k| matches!(k, NodeKind::Button(b) if b.label == label),
    )[0]
}

fn custom(app: &WgpuApp, name: &str) -> NodeId {
    nodes_where(
        app,
        |k| matches!(k, NodeKind::Custom { type_name, .. } if type_name == name),
    )[0]
}

/// The second child of the first wrapper that has `trigger` as its first child.
fn panel_of(app: &WgpuApp, trigger: NodeId) -> NodeId {
    let core = app.core().unwrap().borrow();
    let tree = core.tree();
    let parent = tree.get(trigger).unwrap().parent.unwrap();
    tree.get(parent).unwrap().children[1]
}

// ---------------------------------------------------------------- input

fn center(app: &WgpuApp, id: NodeId) -> Point {
    app.hit_test_entries()
        .iter()
        .find(|hit| hit.node == id)
        .expect("a painted hit region")
        .rect
        .center()
}

fn click_at(app: &mut WgpuApp, point: Point) {
    app.handle_mouse_press(point, Instant::now());
    app.rebuild_scene_from_tree();
    app.handle_mouse_release(point);
    app.rebuild_scene_from_tree();
}

fn click(app: &mut WgpuApp, id: NodeId) {
    let point = center(app, id);
    click_at(app, point);
}

fn tab_to(app: &mut WgpuApp, id: NodeId) -> bool {
    for _ in 0..12 {
        if app.interaction.focused_node == Some(id) {
            return true;
        }
        app.apply_tab_press(false);
        app.rebuild_scene_from_tree();
    }
    false
}

/// Keyboard focus, then pointer rest, then the hover clock, as the shell does.
fn focus_and_rest(app: &mut WgpuApp, id: NodeId) {
    let focused = tab_to(app, id);
    assert!(focused, "the trigger takes keyboard focus");
    let point = center(app, id);
    app.pointer
        .update_cursor_raw(f64::from(point.x), f64::from(point.y));
    let previous = app.interaction.hovered_node;
    app.update_hovered_node();
    app.route_anchored_hover(previous);
    idle_turns(app, [0, 2, 4]);
}

/// The window loop's idle turn, at these seconds from now.
fn idle_turns<const N: usize>(app: &mut WgpuApp, seconds: [u64; N]) {
    let now = Instant::now();
    for seconds in seconds {
        let at = now + Duration::from_secs(seconds);
        app.clock = crate::app::Clock(Some(Rc::new(move || at)));
        app.on_about_to_wait_tick();
        app.rebuild_scene_from_tree();
    }
    app.clock = Default::default();
}

// ---------------------------------------------------------------- painting

fn texts(app: &WgpuApp) -> Vec<(String, Rect)> {
    app.scene()
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::Text(t) => Some((t.content.clone(), t.rect)),
            _ => None,
        })
        .collect()
}

type Painted = Vec<(String, Rect)>;

/// All painted text and every popup rectangle: what must not change between
/// the frames a case is recorded from.
fn paint_state(app: &WgpuApp) -> (Painted, Painted) {
    let mut popups = app.menubars.measure_popup();
    popups.extend(app.comboboxes.measure_popup());
    if let Some(popup) = &app.context_popup {
        popups.extend(popup.measure());
    }
    (texts(app), popups)
}

fn new_texts(app: &WgpuApp, closed: &[(String, Rect)]) -> Vec<(String, Rect)> {
    texts(app)
        .into_iter()
        .filter(|t| !closed.contains(t))
        .collect()
}

fn r(rect: Rect) -> String {
    format!(
        "[{:.0},{:.0} {:.0}x{:.0}]",
        rect.origin.x, rect.origin.y, rect.size.width, rect.size.height
    )
}

fn layout_rect(rect: mikui_layout::Rect) -> String {
    format!(
        "[{:.0},{:.0} {:.0}x{:.0}]",
        rect.origin.x, rect.origin.y, rect.size.width, rect.size.height
    )
}

fn node_frame(app: &WgpuApp, id: NodeId) -> Option<Rect> {
    app.layouts.iter().find(|l| l.node == id).map(|l| l.rect)
}

// ---------------------------------------------------------------- printing

struct Open {
    app: WgpuApp,
    closed: Vec<(String, Rect)>,
    trigger: Option<NodeId>,
    panel: Option<NodeId>,
    /// Rectangles of popups that are not tree nodes.
    painted: Vec<(String, Rect)>,
}

fn kind(app: &WgpuApp, id: NodeId) -> String {
    let core = app.core().unwrap().borrow();
    match core.tree().get(id).map(|n| &n.kind) {
        Some(NodeKind::Button(b)) => format!("Button({})", b.label),
        Some(NodeKind::Text(t)) => format!("Text({})", t.content),
        Some(NodeKind::TextField(_)) => "TextField".into(),
        Some(NodeKind::View(_)) => "View".into(),
        Some(NodeKind::Card(_)) => "Card".into(),
        Some(NodeKind::ScrollArea(_)) => "ScrollArea".into(),
        Some(NodeKind::Custom { type_name, .. }) => format!("Custom({type_name})"),
        Some(_) => "other".into(),
        None => "gone".into(),
    }
}

fn mark(open: &Open, id: NodeId) -> &'static str {
    if Some(id) == open.panel {
        " <panel>"
    } else if Some(id) == open.trigger {
        " <trigger>"
    } else {
        ""
    }
}

fn shared(out: &mut String, open: &Open, access: &AccessTree) {
    for node in access.iter() {
        let mut depth = 1;
        let mut parent = node.parent;
        while let Some(id) = parent {
            depth += 1;
            parent = access.get(id).and_then(|p| p.parent);
        }
        let _ = write!(out, "{}{:?}", "  ".repeat(depth), node.role);
        match &node.name {
            Some(name) => {
                let _ = write!(out, " {name:?}");
            }
            None => out.push_str(" -"),
        }
        if let Some(d) = &node.description {
            let _ = write!(out, " desc={d:?}");
        }
        if node.disabled {
            out.push_str(" disabled");
        }
        if let Some(order) = node.focus_order {
            let _ = write!(out, " focus={order}");
        }
        if !node.actions.is_empty() {
            let _ = write!(out, " actions={:?}", node.actions);
        }
        let _ = writeln!(
            out,
            " {} <- {}{}",
            layout_rect(node.bounds),
            kind(&open.app, node.id),
            mark(open, node.id)
        );
    }
}

fn snapshot_lines(
    out: &mut String,
    open: &Open,
    snapshot: &NativeSnapshot,
    host_bounds: &HashMap<NativeNodeId, [f64; 4]>,
) {
    let mut depth = HashMap::new();
    for node in snapshot.iter() {
        let level = node
            .parent
            .map_or(1, |p| depth.get(&p).copied().unwrap_or(1) + 1);
        depth.insert(node.id, level);
        let Some(source) = node.source else { continue };
        let _ = write!(out, "{}{:?}", "  ".repeat(level - 1), node.role);
        match &node.name {
            Some(name) => {
                let _ = write!(out, " {name:?}");
            }
            None => out.push_str(" -"),
        }
        if let Some(d) = &node.description {
            let _ = write!(out, " desc={d:?}");
        }
        if node.disabled {
            out.push_str(" disabled");
        }
        if node.focusable {
            out.push_str(" focusable");
        }
        if !node.actions.is_empty() {
            let _ = write!(out, " actions={:?}", node.actions);
        }
        if snapshot.focus == node.id {
            out.push_str(" FOCUSED");
        }
        let [left, top, right, bottom] = host_bounds[&node.id];
        let _ = writeln!(
            out,
            " [{left:.0},{top:.0} {:.0}x{:.0}] <- {}{}",
            right - left,
            bottom - top,
            kind(&open.app, source),
            mark(open, source)
        );
    }
    if snapshot.focus == NativeNodeId::WINDOW {
        out.push_str("  (focus: window)\n");
    }
}

/// Print every record for one open overlay. The shared tree and the AppKit
/// nodes come from one frame. The Windows/Linux owner walks the unchanged app
/// once more. All painted text and popup rectangles are asserted equal across
/// the opening frame and both of these, so the overlay is still open in each.
fn record(name: &str, mut open: Open) {
    let mut out = format!("\n=== {name}\n");
    let core = Rc::clone(open.app.core().unwrap());

    out.push_str("painted:\n");
    if let Some(panel) = open.panel {
        match node_frame(&open.app, panel) {
            Some(rect) => {
                let _ = writeln!(out, "  panel node {}", r(rect));
            }
            None => out.push_str("  panel node: no frame\n"),
        }
    }
    for (label, rect) in &open.painted {
        let _ = writeln!(out, "  {label} {}", r(*rect));
    }
    for (content, rect) in new_texts(&open.app, &open.closed) {
        let _ = writeln!(out, "  new text {content:?} {}", r(rect));
    }
    let hits: Vec<_> = open
        .app
        .hit_test_entries()
        .iter()
        .filter(|h| {
            open.panel.is_some_and(|panel| {
                mikui_core::components::overlay::contains(core.borrow().tree(), panel, h.node)
            })
        })
        .map(|h| (h.node, h.rect, h.disabled))
        .collect();
    for (node, rect, disabled) in hits {
        let _ = writeln!(
            out,
            "  hit {}{} {}",
            kind(&open.app, node),
            if disabled { " (inert)" } else { "" },
            r(rect)
        );
    }

    let order: Vec<_> = open
        .app
        .focus_order()
        .into_iter()
        .map(|id| format!("{}{}", kind(&open.app, id), mark(&open, id)))
        .collect();
    let focused = open
        .app
        .interaction
        .focused_node
        .map(|id| format!("{}{}", kind(&open.app, id), mark(&open, id)));
    let _ = writeln!(out, "focus_order: {order:?}\nfocused: {focused:?}");

    let opened = paint_state(&open.app);
    assert!(
        opened.0.len() > open.closed.len() || !opened.1.is_empty(),
        "something of the overlay is painted"
    );

    // One frame for the shared tree and the AppKit nodes.
    let app = Rc::new(RefCell::new(std::mem::replace(
        &mut open.app,
        WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults()),
    )));
    let (_, walk) = WgpuApp::update_owner_frame(&app, || {}, || {});
    let walk = walk.expect("a presented frame");
    open.app = Rc::try_unwrap(app).ok().unwrap().into_inner();
    assert_eq!(
        paint_state(&open.app),
        opened,
        "still open in the tree frame"
    );
    let panel_frame = open.panel.and_then(|id| walk.frames.get(id).ok());
    if let Some(panel) = open.panel {
        let _ = writeln!(
            out,
            "panel in walk.layout: {}; walk frame: {}",
            walk.layout.get(panel).map_or("no".into(), layout_rect),
            panel_frame.map_or("none".into(), r)
        );
    }
    let shared_tree = published_tree(&open.app, core.borrow().tree(), &walk);
    let mut listed = String::new();
    shared(&mut listed, &open, &shared_tree);
    let ranked: Vec<_> = {
        let mut ranked: Vec<_> = shared_tree
            .iter()
            .filter_map(|node| Some((node.focus_order?, node.id)))
            .collect();
        ranked.sort_by_key(|&(rank, _)| rank);
        ranked.into_iter().map(|(_, id)| id).collect()
    };
    out.push_str("shared tree:\n");
    out.push_str(&listed);
    check(name, &listed);
    if expected::listing(name).is_some() {
        assert_eq!(ranked, open.app.focus_order(), "{name}: focus order");
    }

    #[cfg(all(target_os = "macos", feature = "appkit-host"))]
    {
        let (nodes, values, focus) =
            super::appkit_accessibility::measure_nodes(&open.app, walk).expect("an AppKit plan");
        assert!(
            mikui_native::appkit::accessibility_tree_is_publishable(&nodes, &values),
            "{name}: AppKit accepts the whole candidate"
        );
        out.push_str("AppKit nodes:\n");
        let mut depth = HashMap::new();
        for node in &nodes {
            let level = node
                .parent
                .map_or(1, |p| depth.get(&p).copied().unwrap_or(1) + 1);
            depth.insert(node.id, level);
            let _ = writeln!(
                out,
                "{}{:?} {:?}{}{}{}{} [{:.0},{:.0} {:.0}x{:.0}]{}{}",
                "  ".repeat(level),
                node.role,
                node.name.as_deref().unwrap_or("-"),
                node.help
                    .as_ref()
                    .map_or(String::new(), |h| format!(" help={h:?}")),
                if node.enabled { "" } else { " disabled" },
                if node.focusable { " focusable" } else { "" },
                if node.pressable { " pressable" } else { "" },
                node.bounds[0],
                node.bounds[1],
                node.bounds[2],
                node.bounds[3],
                if focus == Some(node.id) {
                    " FOCUSED"
                } else {
                    ""
                },
                values
                    .get(&node.id)
                    .map_or(String::new(), |value| format!(" value={value:?}")),
            );
        }
    }
    #[cfg(not(all(target_os = "macos", feature = "appkit-host")))]
    out.push_str("AppKit nodes: not built in this feature set\n");

    // The Windows/Linux owner, through its own `turn`.
    let focused_node = open.app.interaction.focused_node;
    let before = open.panel.and_then(|id| node_frame(&open.app, id));
    let app = std::mem::replace(
        &mut open.app,
        WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults()),
    );
    let size = app.last_surface_size.expect("sized");
    let mut owner = super::retained_accessibility::Owner::new(app).expect("owner");
    let mut captured = None;
    let mut after = None;
    let mut frames = None;
    let mut host_bounds = HashMap::new();
    let surface = super::retained_accessibility::Surface {
        width: size.0,
        height: size.1,
        dpi_scale: 1.0,
    };
    let published = owner.turn(
        surface,
        || {},
        |_| {},
        |app| {
            assert_eq!(paint_state(app), opened, "still open in the owner frame");
            after = Some(open.panel.and_then(|id| node_frame(app, id)));
            true
        },
        |snapshot, walk, _, _| {
            captured = Some(snapshot.clone());
            host_bounds = snapshot
                .iter()
                .map(|node| {
                    // The surface is the viewport here.
                    let bounds = match node.bounds {
                        Some(rect) if node.source.is_some() => [
                            rect.origin.x,
                            rect.origin.y,
                            rect.origin.x + rect.size.width,
                            rect.origin.y + rect.size.height,
                        ]
                        .map(f64::from),
                        _ => surface.bounds(walk, None),
                    };
                    (node.id, bounds)
                })
                .collect();
            frames = Some(open.panel.and_then(|id| walk.frames.get(id).ok()));
        },
    );
    assert_eq!(
        after.flatten(),
        before,
        "the owner frame paints the same panel"
    );
    assert_eq!(frames.flatten(), panel_frame, "the same walk frame");
    // Keep the app for printing node kinds.
    let _ = writeln!(
        out,
        "Windows/Linux owner snapshot (turn published: {}):",
        published.is_some()
    );
    assert!(published.is_some(), "{name}: the owner publishes");
    open.app = app_for_kinds(&core);
    let snapshot = captured.expect("a snapshot");
    host_checks::assert_published(name, &shared_tree, focused_node, &snapshot);
    snapshot_lines(&mut out, &open, &snapshot, &host_bounds);
    println!("{out}");
}

/// The same core again, only to name nodes while printing.
fn app_for_kinds(core: &Rc<RefCell<Mikui>>) -> WgpuApp {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    app.core = Some(Rc::clone(core));
    app
}

/// Assert that a tree panel is shown and painted, then record it.
fn record_panel(
    name: &str,
    app: WgpuApp,
    closed: Vec<(String, Rect)>,
    trigger: NodeId,
    panel: NodeId,
) {
    let rect = node_frame(&app, panel).expect("the open panel is painted");
    assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
    assert!(!new_texts(&app, &closed).is_empty(), "new text is painted");
    record(
        name,
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: Some(panel),
            painted: Vec::new(),
        },
    );
}

/// Click the button `label`; its panel is the wrapper's second child.
fn press_button(name: &str, overlay: impl Component + 'static, label: &str) {
    let mut app = app_with(overlay);
    let closed = texts(&app);
    let trigger = button(&app, label);
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel(name, app, closed, trigger, panel);
}

/// Click a custom trigger node; its panel is the wrapper's second child.
fn press_custom(name: &str, overlay: impl Component + 'static, type_name: &str) {
    let mut app = app_with(overlay);
    let closed = texts(&app);
    let trigger = custom(&app, type_name);
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel(name, app, closed, trigger, panel);
}

// ---------------------------------------------------------------- menus

fn entries() -> [MenuEntry; 4] {
    [
        MenuEntry::new("Copy").on_select(|| {}),
        MenuEntry::new("Unavailable").disabled(true),
        MenuEntry::new("Ticked").checkbox(true),
        MenuEntry::new("More").submenu([MenuEntry::new("Nested").on_select(|| {})]),
    ]
}

#[test]
fn dropdown_menu() {
    press_button(
        "Dropdown Menu",
        DropdownMenu::new(Button::new("Menu")).entries(entries()),
        "Menu",
    );
}

#[test]
fn dropdown_submenu() {
    let mut app = app_with(DropdownMenu::new(Button::new("Menu")).entries(entries()));
    let menu = button(&app, "Menu");
    click(&mut app, menu);
    let closed = texts(&app);
    let parent = panel_of(&app, menu);
    let trigger = app
        .hit_test_entries()
        .iter()
        .map(|hit| hit.node)
        .find(|&id| {
            let core = app.core().unwrap().borrow();
            mikui_core::components::overlay::contains(core.tree(), parent, id)
                && mikui_core::components::overlay::is_trigger(core.tree(), id)
        })
        .expect("the submenu row");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel("Dropdown Menu submenu", app, closed, trigger, panel);
}

#[test]
fn context_menu_items() {
    let mut app = app_with(
        ContextMenu::new("Target")
            .item("Copy")
            .item_disabled("Unavailable")
            .on_select(|_| {}),
    );
    let closed = texts(&app);
    let trigger = custom(&app, "context_menu_trigger");
    let point = center(&app, trigger);
    assert!(app.handle_secondary_press(point));
    app.rebuild_scene_from_tree();
    let painted = app.context_popup.as_ref().expect("popup state").measure();
    assert!(!painted.is_empty(), "painted popup");
    record(
        "Context Menu (items)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: None,
            painted,
        },
    );
}

#[test]
fn context_menu_rich_entries() {
    let mut app = app_with(rich_menu(|_| {}));
    let closed = texts(&app);
    let trigger = custom(&app, "rich_context_menu_trigger");
    let point = center(&app, trigger);
    assert!(app.handle_secondary_press(point));
    app.rebuild_scene_from_tree();
    assert!(app.choose_rich_row(trigger, None, 4, true));
    app.rebuild_scene_from_tree();
    let open = app.rich_menus.open_context_menu(trigger).expect("open");
    let panels = [Some(open.root), open.child.map(|child| child.2)];
    let painted: Vec<_> = panels
        .into_iter()
        .flatten()
        .map(|panel| ("popup".to_owned(), panel.rect))
        .collect();
    assert_eq!(painted.len(), 2, "the menu and its submenu");
    record(
        "Context Menu (rich entries)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: None,
            painted,
        },
    );
}

/// A row of each kind: a command, a disabled one, a heading, a checked one
/// and one with a submenu.
fn rich_menu(run: impl Fn(usize) + 'static) -> ContextMenu {
    ContextMenu::new("Target")
        .entries([
            ContextEntry::new("Copy").shortcut("Ctrl+C"),
            ContextEntry::new("Unavailable").disabled(true),
            ContextEntry::heading("View"),
            ContextEntry::new("Ticked").checkbox(true, false),
            ContextEntry::new("More").submenu([
                ContextEntry::new("Nested"),
                ContextEntry::new("Small").radio("size", true, false),
            ]),
        ])
        .on_select(run)
}

#[test]
fn menubar_menus() {
    let mut app = app_with(
        Menubar::new("Commands")
            .menu(
                MenubarMenu::new("File")
                    .item("Open")
                    .item_disabled("Unavailable"),
            )
            .menu(MenubarMenu::new("Edit").item("Undo"))
            .on_select(|_| {}),
    );
    let closed = texts(&app);
    let bar = custom(&app, "menubar");
    assert!(tab_to(&mut app, bar));
    let enter = PhysicalKey::Code(KeyCode::Enter);
    assert!(app.route_overlay_key(enter, true, false, false).is_some());
    app.route_overlay_key(enter, false, false, false);
    app.rebuild_scene_from_tree();
    let painted = app.menubars.measure_popup();
    assert!(!painted.is_empty(), "painted popup");
    record(
        "Menubar (MenubarMenu)",
        Open {
            app,
            closed,
            trigger: Some(bar),
            panel: None,
            painted,
        },
    );
}

#[test]
fn menubar_panels() {
    let app_menu = Menubar::new("Commands")
        .dropdown(MenubarPanel::new("File").entries(entries()))
        .dropdown(MenubarPanel::new("Edit").entries([MenuEntry::new("Undo")]));
    let mut app = app_with(app_menu);
    let closed = texts(&app);
    let trigger = nodes_where(&app, |k| {
        matches!(k, NodeKind::Button(_) | NodeKind::View(_))
    })
    .into_iter()
    .find(|&id| {
        app.hit_test_entries().iter().any(|h| h.node == id)
            && mikui_core::components::overlay::is_trigger(app.core().unwrap().borrow().tree(), id)
    })
    .expect("a menubar trigger");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel("Menubar (MenubarPanel)", app, closed, trigger, panel);
}

fn learn() -> NavigationMenu {
    NavigationMenu::new("Main").group(NavigationMenuGroup::new("Learn").links([
        NavigationMenuLink::new("Documentation", "/docs").current(true),
        NavigationMenuLink::new("Examples", "/examples"),
    ]))
}

#[test]
fn navigation_menu_component() {
    let mut app = app_with(learn());
    let closed = texts(&app);
    let trigger = nodes_where(&app, |k| matches!(k, NodeKind::View(_)))
        .into_iter()
        .find(|&id| {
            app.hit_test_entries().iter().any(|h| h.node == id)
                && mikui_core::components::overlay::is_trigger(
                    app.core().unwrap().borrow().tree(),
                    id,
                )
        })
        .expect("a navigation trigger");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel("Navigation Menu (component)", app, closed, trigger, panel);
}

#[test]
fn navigation_menu_mounted() {
    use mikui_core::headless::{NavigationItem, NavigationLink, NavigationMenu as Model};
    let mut app = app_of(
        Mikui::new()
            .child(Text::new("Text before"))
            .child(View::new())
            .child(Button::new("After").on_press(|| {})),
        WIDE,
    );
    let slot = {
        let core = app.core().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[1]
    };
    let menu = app
        .mount_navigation_menu(
            slot,
            "Main",
            "",
            crate::components::WgpuNavigationMenu::new(
                Model::new(vec![NavigationItem::Group {
                    label: "Learn".into(),
                    links: vec![NavigationLink::new("Documentation", "/docs")],
                }]),
                false,
            ),
            |_, _, _| {},
        )
        .unwrap();
    app.rebuild_scene_from_tree();
    let closed = texts(&app);
    let controls = app
        .core()
        .unwrap()
        .borrow()
        .tree()
        .get(menu)
        .unwrap()
        .children
        .clone();
    let trigger = controls[0];
    click(&mut app, trigger);
    let painted: Vec<_> = controls
        .iter()
        .filter_map(|&id| node_frame(&app, id).map(|rect| (kind(&app, id), rect)))
        .collect();
    assert!(new_texts(&app, &closed)
        .iter()
        .any(|(text, _)| text.contains("Documentation")));
    record(
        "Navigation Menu (mount_navigation_menu)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: Some(menu),
            painted,
        },
    );
}

// ---------------------------------------------------------------- choices

fn choose(name: &str, select: Select) {
    let mut app = app_with(select);
    let closed = texts(&app);
    let trigger = custom(&app, "select");
    click(&mut app, trigger);
    let open = {
        let core = app.core().unwrap().borrow();
        matches!(&core.tree().get(trigger).unwrap().kind,
            NodeKind::Custom { props, .. } if props["open"] == true)
    };
    assert!(open, "the select is open");
    record_panel(name, app, closed, trigger, trigger);
}

#[test]
fn select_options() {
    choose(
        "Select (Select::new().option)",
        Select::new().option("One").option("Two").selected(0),
    );
}

#[test]
fn select_native() {
    choose(
        "Select (Select::native)",
        Select::native("Fruit")
            .item(SelectOption::new("a", "Apple"))
            .group("Stone", [SelectOption::new("p", "Plum")])
            .disabled_group("Gone", [SelectOption::new("m", "Mango")]),
    );
}

fn combo(name: &str, combobox: Combobox) {
    let mut app = app_with(combobox);
    let closed = texts(&app);
    let editor = nodes_where(&app, |k| matches!(k, NodeKind::TextField(_)))[0];
    let owner = custom(&app, "combobox");
    assert!(tab_to(&mut app, editor));
    assert!(app.combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false));
    app.rebuild_scene_from_tree();
    let painted = app.comboboxes.measure_popup();
    assert!(!painted.is_empty(), "painted popup");
    assert!(new_texts(&app, &closed)
        .iter()
        .any(|(text, _)| text.contains("Banana")));
    record(
        name,
        Open {
            app,
            closed,
            trigger: Some(editor),
            panel: Some(owner),
            painted,
        },
    );
}

fn fruit() -> Combobox {
    Combobox::new("Fruit")
        .item("Apple")
        .item_disabled("Apricot")
        .item("Banana")
}

#[test]
fn combobox_default() {
    combo("Combobox (default)", fruit());
}

#[test]
fn combobox_popup_multiple() {
    for (name, multiple, popup) in [
        ("Combobox (multiple)", true, false),
        ("Combobox (popup)", false, true),
    ] {
        let appearance = mikui_core::components::combobox::ComboboxAppearance {
            nova: true,
            multiple,
            popup,
            ..Default::default()
        };
        let overlay = fruit().appearance(appearance);
        let mut app = app_with(overlay);
        let closed = texts(&app);
        let owner = custom(&app, "combobox");
        let editors = nodes_where(&app, |k| matches!(k, NodeKind::TextField(_)));
        // This renderer opens every appearance from the editor.
        let trigger = editors[0];
        assert!(tab_to(&mut app, trigger));
        assert!(app.combobox_key(PhysicalKey::Code(KeyCode::ArrowDown), false, false));
        app.rebuild_scene_from_tree();
        let painted = app.comboboxes.measure_popup();
        assert!(!painted.is_empty(), "painted popup for {name}");
        record(
            name,
            Open {
                app,
                closed,
                trigger: Some(trigger),
                panel: Some(owner),
                painted,
            },
        );
    }
}

// ---------------------------------------------------------------- panels

#[test]
fn popover_titled() {
    let mut app = app_with(
        Popover::new("Info", "Details")
            .child(Text::new("Body copy"))
            .child(Button::new("Apply").on_press(|| {})),
    );
    let closed = texts(&app);
    let trigger = button(&app, "Info");
    let panel = custom(&app, "popover");
    click(&mut app, trigger);
    assert!(app.popovers.top().is_some());
    let body = app.popovers.top().unwrap().body;
    let painted = vec![(
        "body".to_owned(),
        node_frame(&app, body).expect("painted body"),
    )];
    record(
        "Popover (Popover::new)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: Some(panel),
            painted,
        },
    );
}

#[test]
fn popover_anchored() {
    press_button(
        "Popover (Popover::with_trigger)",
        Popover::with_trigger(Button::new("Info"))
            .title("Details")
            .description("Describes it")
            .child(Button::new("Apply").on_press(|| {})),
        "Info",
    );
}

#[test]
fn hover_card_labelled() {
    let mut app = app_with(HoverCard::new("Profile").content("Card body"));
    let closed = texts(&app);
    let trigger = custom(&app, "hover_card_trigger");
    let panel = panel_of(&app, trigger);
    focus_and_rest(&mut app, trigger);
    assert!(new_texts(&app, &closed)
        .iter()
        .any(|(text, _)| text.contains("Card body")));
    let painted = new_texts(&app, &closed);
    record(
        "Hover Card (HoverCard::new)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: Some(panel),
            painted,
        },
    );
}

fn preview() -> HoverCard {
    HoverCard::with_trigger(Button::new("Profile").on_press(|| {}))
        .heading("Person")
        .content("Card body")
        .child(Button::new("Follow").on_press(|| {}))
        .open_delay(Duration::ZERO)
}

#[test]
fn hover_card_preview_on_press() {
    press_button(
        "Hover Card (with_trigger, open_on_press)",
        preview().open_on_press(true),
        "Profile",
    );
}

#[test]
fn hover_card_preview_hover() {
    let mut app = app_with(preview());
    let closed = texts(&app);
    let trigger = button(&app, "Profile");
    let panel = panel_of(&app, trigger);
    focus_and_rest(&mut app, trigger);
    record_panel(
        "Hover Card (with_trigger, hover and focus)",
        app,
        closed,
        trigger,
        panel,
    );
}

#[test]
fn tooltip_described() {
    for (name, overlay) in [
        (
            "Tooltip (description)",
            Tooltip::description(Button::new("Save").on_press(|| {}), "Saves it"),
        ),
        (
            "Tooltip (shortcut)",
            Tooltip::shortcut(
                Button::new("Save").on_press(|| {}),
                "Saves it",
                KbdGroup::new().key("S"),
            ),
        ),
    ] {
        let mut app = app_with(overlay);
        let closed = texts(&app);
        let trigger = button(&app, "Save");
        let panel = panel_of(&app, trigger);
        focus_and_rest(&mut app, trigger);
        record_panel(name, app, closed, trigger, panel);
    }
}

#[test]
fn tooltip_automatic() {
    let mut app = app_with(Tooltip::new("Saves it").trigger(Button::new("Save").on_press(|| {})));
    let closed = texts(&app);
    let trigger = button(&app, "Save");
    let tooltip = custom(&app, "tooltip");
    assert!(tab_to(&mut app, trigger));
    let painted = new_texts(&app, &closed);
    assert!(painted.iter().any(|(text, _)| text == "Saves it"));
    record(
        "Tooltip (Tooltip::new().trigger, painted by the walker)",
        Open {
            app,
            closed,
            trigger: Some(trigger),
            panel: Some(tooltip),
            painted,
        },
    );
}

#[test]
fn tooltip_host_controlled() {
    let anchor = mikui_core::geometry::Rect::new(
        mikui_core::geometry::Point::new(100.0, 200.0),
        mikui_core::geometry::Size::new(80.0, 30.0),
    );
    let build = |visible| {
        app_with(
            Tooltip::new("Saves it")
                .anchor(anchor)
                .content_size(mikui_core::geometry::Size::new(90.0, 28.0))
                .visible(visible),
        )
    };
    let closed = texts(&build(false));
    let app = build(true);
    let tooltip = custom(&app, "tooltip");
    let painted = new_texts(&app, &closed);
    assert!(painted.iter().any(|(text, _)| text == "Saves it"));
    record(
        "Tooltip (host-controlled, visible)",
        Open {
            app,
            closed,
            trigger: None,
            panel: Some(tooltip),
            painted,
        },
    );
}

// ---------------------------------------------------------------- modals

#[test]
fn dialog() {
    let mut app = app_with(
        Dialog::new("Edit", "Edit profile")
            .description("Change it")
            .child(Text::new("Body copy"))
            .footer_button(Button::new("Save").on_press(|| {})),
    );
    let closed = texts(&app);
    let trigger = custom(&app, "alert_dialog_trigger");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    assert!(app.has_open_alert_dialog());
    record_panel("Dialog", app, closed, trigger, panel);
}

fn confirm() -> AlertDialog {
    AlertDialog::new("Delete")
        .title("Delete it?")
        .description("This is final")
}

#[test]
fn alert_dialog_inline() {
    press_custom("Alert Dialog (no size)", confirm(), "alert_dialog_trigger");
}

#[test]
fn alert_dialog_sized() {
    press_custom(
        "Alert Dialog (size)",
        confirm().size(AlertDialogSize::Default),
        "alert_dialog_trigger",
    );
}

fn drawer(modal: bool) -> Drawer {
    Drawer::new(Button::new("Open"), "Settings")
        .description("Change them")
        .modal(modal)
        .child(Text::new("Body copy"))
        .close(Button::new("Done"))
}

#[test]
fn drawer_modal() {
    press_button("Drawer (modal)", drawer(true), "Open");
}

#[test]
fn drawer_not_modal() {
    press_button("Drawer (not modal)", drawer(false), "Open");
}

/// From 768 px the surface is a centered dialog with a close button.
fn responsive_drawer() -> Drawer {
    drawer(true).wide_side(mikui_core::headless::surface::Edge::Center)
}

#[test]
fn drawer_centered_when_wide() {
    press_button("Drawer (centered from 768px)", responsive_drawer(), "Open");
}

#[test]
fn drawer_at_the_bottom_when_narrow() {
    let mut app = app_of(page(responsive_drawer()), NARROW);
    let closed = texts(&app);
    let trigger = button(&app, "Open");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel(
        "Drawer (the same, below 768px)",
        app,
        closed,
        trigger,
        panel,
    );
}

#[test]
fn toast() {
    let mut app = app_with(ToastViewport::default());
    let closed = texts(&app);
    let mount = custom(&app, ToastViewport::TYPE_NAME);
    app.push_toast(mount, ToastVariant::Success, "Saved", None)
        .unwrap();
    assert!(app.update_frame());
    app.handle_render_outcome_for_redraw(crate::render::RenderOutcome::Drawn);
    let layout = app.toast_stack(mount).unwrap().layout();
    assert!(!layout.hit_regions.is_empty(), "painted rows");
    let mut painted = Vec::new();
    for (index, hit) in layout.hit_regions.iter().enumerate() {
        painted.push((format!("hit region {index}"), hit.rect));
    }
    assert!(new_texts(&app, &closed)
        .iter()
        .any(|(text, _)| text.contains("Saved")));
    record(
        "Toast (ToastViewport + push_toast)",
        Open {
            app,
            closed,
            trigger: None,
            panel: Some(mount),
            painted,
        },
    );
}

#[test]
fn mobile_sidebar() {
    let content = View::new()
        .child(Text::new("Text before"))
        .child(Button::new("After").on_press(|| {}));
    let navigation = View::new().child(Button::new("Home").on_press(|| {}));
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            navigation,
            content,
        ))
        .into_app();
    app.set_surface_size(NARROW.0, NARROW.1, 1.0);
    app.rebuild_scene_from_tree();
    let closed = texts(&app);
    let sidebar = app.sidebar.as_ref().unwrap();
    let (trigger, panel) = (sidebar.trigger, sidebar.panel);
    click(&mut app, trigger);
    assert!(
        app.sidebar_modal().is_some(),
        "the drawer is open and modal"
    );
    record_panel("Mobile Sidebar", app, closed, trigger, panel);
}

#[test]
fn menu_inside_a_drawer() {
    let inner = DropdownMenu::new(Button::new("Menu")).entries([MenuEntry::new("Copy")]);
    let mut app = app_with(Drawer::new(Button::new("Open"), "Settings").child(inner));
    let open = button(&app, "Open");
    click(&mut app, open);
    let closed = texts(&app);
    let trigger = button(&app, "Menu");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel("Menu inside a Drawer", app, closed, trigger, panel);
}

#[test]
fn alert_dialog_over_a_modal_drawer() {
    let confirm = confirm().size(AlertDialogSize::Default);
    let mut app = app_with(Drawer::new(Button::new("Open"), "Settings").child(confirm));
    let open = button(&app, "Open");
    click(&mut app, open);
    let closed = texts(&app);
    let trigger = custom(&app, "alert_dialog_trigger");
    let panel = panel_of(&app, trigger);
    click(&mut app, trigger);
    record_panel("Alert Dialog over a Drawer", app, closed, trigger, panel);
}
