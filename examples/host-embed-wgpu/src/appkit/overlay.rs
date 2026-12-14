//! Map the current host menu to a single native group. An ID is valid for
//! one continuous visit, even if the host leaves and returns before a draw.
use super::*;
use mikui_native::appkit::{
    AccessibilityAction as Action, AccessibilityGeneration, AccessibilityNode as Node,
    AccessibilityRole as Role,
};
use std::collections::HashMap;

fn active(app: &HostApp) -> Option<(&'static str, &MenuList)> {
    if !app.window_focused || app.hud.composed.is_open() {
        return None;
    }
    match app.hud.overlay {
        OverlayState::Open => Some((app.hud.panel_title(), &app.hud.menu)),
        OverlayState::Settings => Some((app.hud.panel_title(), &app.hud.settings_menu)),
        OverlayState::QuitConfirm => Some((QUIT_TITLE, &app.hud.quit_menu)),
        _ => None,
    }
}

/// The controller can change a menu's values without moving its focus.
#[cfg(feature = "game")]
pub(super) fn menu_state(app: &HostApp) -> impl PartialEq {
    active(app).map(|(_, menu)| {
        let hud = &app.hud;
        (
            hud.overlay,
            menu.selected_index(),
            hud.mute,
            hud.volume,
            hud.quality,
        )
    })
}

#[derive(Default)]
pub(super) struct Mount {
    last_id: u64,
    group: Option<(OverlayState, u64)>,
}

impl Mount {
    pub(super) fn retire(&mut self) {
        self.group = None;
    }

    pub(super) fn changed(&mut self, app: &HostApp) {
        if self
            .group
            .is_some_and(|(route, _)| route != app.hud.overlay)
            || active(app).is_none()
        {
            self.retire();
        }
    }

    pub(super) fn dispatch(&mut self, app: &mut HostApp, id: u64, action: Action) -> bool {
        let Some((route, group)) = self.group else {
            return false;
        };
        let Some((_, menu)) = active(app) else {
            return false;
        };
        if route != app.hud.overlay || id <= group || id > self.last_id {
            return false;
        }
        let row = (id - group - 1) as usize;
        if row >= menu.items().len() || menu.is_item_disabled(row) {
            return false;
        }
        let menu = match route {
            OverlayState::Open => &mut app.hud.menu,
            OverlayState::Settings => &mut app.hud.settings_menu,
            OverlayState::QuitConfirm => &mut app.hud.quit_menu,
            _ => return false,
        };
        menu.select_index(row);
        let exit = action == Action::Press
            && app.handle_intent(NavigationIntent::Activate, Instant::now());
        self.changed(app);
        exit
    }

    pub(super) fn project(
        &mut self,
        app: &HostApp,
        layout: Option<OverlayLayout>,
        points: [f64; 2],
    ) -> Projection {
        self.changed(app);
        let (Some((title, menu)), Some((panel, column))) = (active(app), layout) else {
            self.retire();
            return Projection::default();
        };
        let (_, group) = *self.group.get_or_insert_with(|| {
            let group = self.last_id.checked_add(1).expect("HUD IDs exhausted");
            self.last_id = group
                .checked_add(menu.items().len() as u64)
                .expect("HUD IDs exhausted");
            (app.hud.overlay, group)
        });
        // The scene is in UI units. Apply its fit transform, then convert
        // to view points exactly once. AppKit handles the screen origin.
        let fit = f64::from(pause_overlay_scale(app.viewport));
        let sx = fit * points[0] / f64::from(app.viewport.width);
        let sy = fit * points[1] / f64::from(app.viewport.height);
        let bounds = |r: Rect| {
            [
                f64::from(r.origin.x) * sx,
                f64::from(r.origin.y) * sy,
                f64::from(r.size.width) * sx,
                f64::from(r.size.height) * sy,
            ]
        };
        let mut tree = Projection::default();
        tree.nodes.push(Node {
            id: group,
            parent: None,
            role: Role::Group,
            name: Some(title.into()),
            help: None,
            bounds: bounds(panel),
            enabled: true,
            focusable: false,
            pressable: false,
        });
        for (row, item) in menu.items().iter().enumerate() {
            let id = group + 1 + row as u64;
            let enabled = !item.is_disabled();
            let mut name = item.label().to_owned();
            let mut help = None;
            let rect = if app.hud.overlay == OverlayState::Settings {
                // Both cycle controls have exactly one host action. Don't
                // advertise slider adjustment or individual segment actions.
                match row {
                    AUDIO_SETTING => {
                        tree.checkboxes.insert(id, Some(!app.hud.mute));
                    }
                    VOLUME_SETTING => {
                        name = format!("{name}, {}", app.hud.volume_label());
                        if enabled {
                            help = Some("Cycle volume".into());
                        }
                    }
                    QUALITY_SETTING => {
                        name = format!("{name}, {}", QUALITY_LABELS[app.hud.quality]);
                        help = Some("Cycle quality".into());
                    }
                    _ => {}
                }
                settings_focus_rect(column, row)
            } else {
                pause_menu_row_rect(column, row)
            };
            tree.nodes.push(Node {
                id,
                parent: Some(group),
                role: Role::Button,
                name: Some(name),
                help,
                bounds: bounds(rect),
                enabled,
                focusable: enabled,
                pressable: enabled,
            });
            if enabled && menu.is_selected(row) {
                tree.focus = Some(id);
            }
        }
        tree
    }
}

#[derive(Default)]
pub(super) struct Projection {
    nodes: Vec<Node>,
    focus: Option<u64>,
    checkboxes: HashMap<u64, Option<bool>>,
}

impl Projection {
    pub(super) fn publish(
        self,
        attachment: &AccessibilityAttachment<'_>,
        generation: AccessibilityGeneration,
    ) -> bool {
        attachment.publish_with_checkboxes(generation, self.nodes, self.focus, self.checkboxes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_wgpu::Primitive;

    fn draw(app: &mut HostApp, mount: &mut Mount) -> Projection {
        let (_, _, layout, _) = app.frame();
        mount.project(app, layout, [960.0, 720.0])
    }

    fn key_down(app: &mut HostApp, code: u16) {
        let (logical, physical) = key(code).unwrap();
        assert!(!app.handle_host_key(&logical, PhysicalKey::Code(physical), Instant::now()));
    }

    #[test]
    fn native_focus_and_press_follow_keyboard_state_and_disabled_rows() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        key_down(&mut app, 53);
        let pause = draw(&mut app, &mut mount);
        assert_eq!(pause.focus, Some(pause.nodes[1].id));
        let settings = pause.nodes[2].id;
        assert!(!mount.dispatch(&mut app, settings, Action::Focus));
        assert_eq!(draw(&mut app, &mut mount).focus, Some(settings));
        key_down(&mut app, 36);
        let panel = draw(&mut app, &mut mount);
        let audio = panel.nodes[1].id;
        let volume = panel.nodes[2].id;
        assert_eq!(panel.checkboxes[&audio], Some(true));
        assert!(!mount.dispatch(&mut app, volume, Action::Press));
        assert_eq!(app.hud.volume, 0.75);
        key_down(&mut app, 46);
        let muted = draw(&mut app, &mut mount);
        assert_eq!(muted.focus, Some(audio));
        assert_eq!(muted.checkboxes[&audio], Some(false));
        assert_eq!(muted.nodes[2].name.as_deref(), Some("Volume (muted), 75%"));
        let row = &muted.nodes[2];
        assert!(!row.pressable && !row.focusable && !row.enabled);
        for id in [volume, settings, muted.nodes[0].id, u64::MAX] {
            for action in [Action::Press, Action::Focus] {
                assert!(!mount.dispatch(&mut app, id, action));
            }
        }
        assert_eq!(app.hud.volume, 0.75);
        assert_eq!(draw(&mut app, &mut mount).focus, Some(audio));
        key_down(&mut app, 125);
        assert_eq!(draw(&mut app, &mut mount).focus, Some(panel.nodes[3].id));
        assert!(!mount.dispatch(&mut app, panel.nodes[3].id, Action::Press));
        assert_eq!(app.hud.quality, 2);
        assert!(!mount.dispatch(&mut app, panel.nodes[4].id, Action::Press));
        let pause = draw(&mut app, &mut mount);
        assert_eq!(pause.focus, Some(pause.nodes[2].id));
        assert_ne!(pause.focus, Some(settings));
        assert!(!mount.dispatch(&mut app, settings, Action::Press));
        assert_eq!(app.hud.overlay, OverlayState::Open);
    }

    #[cfg(feature = "game")]
    #[test]
    fn ignored_gamepad_events_preserve_queued_ax_but_navigation_supersedes_it() {
        use gilrs::{Axis, Button, EventType};

        let mut app = HostApp::new();
        let mut mount = Mount::default();
        let mut pads = gamepad::Gamepads::default();
        let code = Button::South.to_nec().unwrap();
        let tilt = |y| EventType::AxisChanged(Axis::LeftStickY, y, code);
        let press = EventType::ButtonPressed(Button::South, code);
        key_down(&mut app, 53);
        let settings = draw(&mut app, &mut mount).nodes[2].id;

        // Model the attachment's single pending slot and between-frame
        // invalidation. The same live row must accept both Focus and Press.
        for action in [Action::Focus, Action::Press] {
            pads.set_active(false, || None);
            let mut buffered = Some((0, press));
            pads.set_active(true, || buffered.take());
            let mut pending = Some((settings, action));
            for event in [
                press, // Still held from before activation.
                EventType::ButtonReleased(Button::South, code),
                EventType::ButtonRepeated(Button::South, code),
                EventType::ButtonChanged(Button::South, 1.0, code),
                EventType::ButtonPressed(Button::North, code),
                EventType::AxisChanged(Axis::LeftStickX, 1.0, code),
                tilt(0.2),
                EventType::Disconnected,
                EventType::Connected,
            ] {
                assert!(!pads.dispatch(&mut app, 0, event, |app| {
                    pending = None;
                    mount.changed(app);
                }));
            }
            let (id, action) = pending.take().unwrap();
            assert!(!mount.dispatch(&mut app, id, action));
            let tree = draw(&mut app, &mut mount);
            match action {
                Action::Focus => assert_eq!(tree.focus, Some(settings)),
                Action::Press => assert_eq!(tree.focus, Some(tree.nodes[1].id)),
            }
        }
        assert_eq!(app.hud.overlay, OverlayState::Settings);

        // The target stays enabled and mounted, even after moving away
        // and back. Route and ID validation alone cannot reject this press.
        let audio = draw(&mut app, &mut mount).nodes[1].id;
        let mut pending = Some((audio, Action::Press));
        for event in [tilt(-0.9), tilt(0.9)] {
            assert!(!pads.dispatch(&mut app, 0, event, |app| {
                pending = None;
                mount.changed(app);
            }));
        }
        assert!(pending.is_none());
        assert_eq!(draw(&mut app, &mut mount).focus, Some(audio));
        assert!(!app.hud.mute);

        // A value change also expires a queued press on the very same row.
        let mut pending = Some((audio, Action::Press));
        assert!(!pads.dispatch(&mut app, 0, press, |_| pending = None));
        assert!(pending.is_none());
        assert!(app.hud.mute);
        assert_eq!(draw(&mut app, &mut mount).focus, Some(audio));
    }

    #[test]
    fn only_a_current_confirmation_can_exit() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        key_down(&mut app, 53);
        let pause = draw(&mut app, &mut mount);
        let quit = pause.nodes.last().unwrap().id;
        assert!(!mount.dispatch(&mut app, quit, Action::Press));
        let confirm = draw(&mut app, &mut mount);
        assert_eq!(confirm.nodes.len(), 3);
        assert_eq!(confirm.focus, Some(confirm.nodes[1].id));
        let exit = confirm.nodes[2].id;
        assert!(!mount.dispatch(&mut app, quit, Action::Press));
        assert!(!mount.dispatch(&mut app, confirm.nodes[1].id, Action::Press));
        assert!(app.hud.menu.is_selected(QUIT_ROW));
        key_down(&mut app, 36);
        let confirm = draw(&mut app, &mut mount);
        assert!(!mount.dispatch(&mut app, exit, Action::Press));
        let current = confirm.nodes[2].id;
        app.hud.composed.open();
        assert!(!mount.dispatch(&mut app, current, Action::Press));
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        app.on_focus_lost();
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        app.window_focused = true;
        let restored = draw(&mut app, &mut mount);
        assert!(!mount.dispatch(&mut app, current, Action::Press));
        assert!(mount.dispatch(&mut app, restored.nodes[2].id, Action::Press));
    }

    #[test]
    fn inactive_routes_retire_pause() {
        for row in [0, COLLECTION_ROW, CALL_SIGN_ROW] {
            let mut app = HostApp::new();
            let mut mount = Mount::default();
            key_down(&mut app, 53);
            let id = draw(&mut app, &mut mount).nodes[row + 1].id;
            assert!(!mount.dispatch(&mut app, id, Action::Press));
            assert_ne!(app.hud.overlay, OverlayState::Open);
            assert!(draw(&mut app, &mut mount).nodes.is_empty());
            key_down(&mut app, 53);
            let paused = draw(&mut app, &mut mount);
            assert_ne!(paused.nodes[row + 1].id, id);
            assert!(!mount.dispatch(&mut app, id, Action::Press));
            assert_eq!(app.hud.overlay, OverlayState::Open);
        }
    }

    #[test]
    fn close_and_reopen_before_paint_retire_the_previous_visit() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        key_down(&mut app, 53);
        let old = draw(&mut app, &mut mount).nodes[2].id;
        for _ in 0..2 {
            key_down(&mut app, 53);
            mount.changed(&app);
        }
        let current = draw(&mut app, &mut mount).nodes[2].id;
        assert_ne!(old, current);
        assert!(!mount.dispatch(&mut app, old, Action::Press));
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(0));
    }

    fn assert_painted_focus(app: &mut HostApp, mount: &mut Mount, points: [f64; 2], zoom: f64) {
        let (_, scene, layout, _) = app.frame();
        let tree = mount.project(app, layout, points);
        let focused = tree
            .nodes
            .iter()
            .find(|node| Some(node.id) == tree.focus)
            .unwrap();
        let highlights = field_guide_acceptance::painted_highlights(&scene);
        assert_eq!(highlights.len(), 1);
        let r = highlights[0];
        assert!(scene.primitives.iter().any(|p| matches!(
            p, Primitive::Text(t) if t.content == active(app).unwrap().0
                && t.style.color == app.theme.title_style().color
        )));
        for (point, unit) in
            focused
                .bounds
                .into_iter()
                .zip([r.origin.x, r.origin.y, r.size.width, r.size.height])
        {
            assert!((point - f64::from(unit) * zoom).abs() < 0.001);
        }
    }

    #[test]
    fn fitted_bounds_track_the_painted_highlight_at_both_scales_and_contrasts() {
        for invalid in [None, Some("NaN"), Some("inf"), Some("-1")] {
            assert_eq!(ui_scale(invalid), 1.0);
        }
        assert_ne!(
            theme(true).glass_panel_style().solid_fill,
            theme(false).glass_panel_style().solid_fill
        );
        for contrast in [false, true] {
            let mut app = HostApp::new();
            app.theme = theme(contrast);
            let mut mount = Mount::default();
            for zoom in [1.0, 2.0] {
                for dpi in [1, 2] {
                    for (w, h) in [(1280, 960), (960, 720), (480, 200)] {
                        app.resize_hud(PhysicalSize::new(w * dpi, h * dpi), f64::from(dpi) * zoom);
                        for route in [
                            OverlayState::Open,
                            OverlayState::Settings,
                            OverlayState::QuitConfirm,
                        ] {
                            app.hud.overlay = route;
                            let count = active(&app).unwrap().1.items().len();
                            for _ in 0..count {
                                assert_painted_focus(
                                    &mut app,
                                    &mut mount,
                                    [w.into(), h.into()],
                                    zoom,
                                );
                                key_down(&mut app, 125);
                            }
                        }
                    }
                }
            }
        }
    }
}
