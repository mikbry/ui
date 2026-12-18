//! Map the current host overlay to a single native group. An ID is valid for
//! one continuous visit, even if the host leaves and returns before a draw.
use super::*;
use field_guide::FieldGuide;
use mikui_native::appkit::{
    AccessibilityAction as Action, AccessibilityGeneration, AccessibilityNode as Node,
    AccessibilityRole as Role,
};
use std::collections::HashMap;

// A request changes Back into Cancel. Retire both handles even when
// activation and cancellation happen between two presented frames.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Pause,
    Settings,
    Quit,
    Guide,
    Detail(usize),
    CallSign(NodeId, Option<host_keyboard::RequestId>),
}

fn active(app: &HostApp) -> Option<Scope> {
    let hud = &app.hud;
    if !app.window_focused || hud.composed.is_open() {
        return None;
    }
    Some(match hud.overlay {
        OverlayState::Closed => return None,
        OverlayState::Open => Scope::Pause,
        OverlayState::Settings => Scope::Settings,
        OverlayState::QuitConfirm => Scope::Quit,
        OverlayState::Collection if hud.field_guide.detail => {
            Scope::Detail(hud.field_guide.menu.selected_index()?)
        }
        OverlayState::Collection => Scope::Guide,
        OverlayState::CallSign => {
            Scope::CallSign(hud.call_sign.live_target()?, hud.call_sign.pending_id())
        }
    })
}

impl Scope {
    fn menu(self, hud: &HudState) -> Option<&MenuList> {
        match self {
            Self::Pause => Some(&hud.menu),
            Self::Settings => Some(&hud.settings_menu),
            Self::Quit => Some(&hud.quit_menu),
            Self::Guide => Some(&hud.field_guide.menu),
            Self::Detail(_) => Some(&hud.field_guide.detail_menu),
            Self::CallSign(..) => None,
        }
    }

    fn can_press(self, hud: &HudState, row: usize) -> bool {
        self != Self::Pause || row != CALL_SIGN_ROW || hud.call_sign.live_target().is_some()
    }

    fn title(self, hud: &HudState) -> &'static str {
        if self == Self::Quit {
            QUIT_TITLE
        } else {
            hud.panel_title()
        }
    }
}

/// The controller can change a menu's values without moving its focus.
#[cfg(feature = "game")]
pub(super) fn menu_state(app: &HostApp) -> impl PartialEq {
    active(app).map(|visit| {
        let hud = &app.hud;
        (
            visit,
            visit.menu(hud).and_then(MenuList::selected_index),
            hud.mute,
            hud.volume,
            hud.quality,
        )
    })
}

#[derive(Default)]
pub(super) struct Mount {
    last_id: u64,
    group: Option<(Scope, u64)>,
    // Only continuously visible rows keep their native identity.
    row_ids: HashMap<usize, u64>,
}

impl Mount {
    pub(super) fn retire(&mut self) {
        self.group = None;
        self.row_ids.clear();
    }

    pub(super) fn changed(&mut self, app: &HostApp) {
        let Some((visit, _)) = self.group else { return };
        if active(app) != Some(visit) {
            self.retire();
        } else if visit == Scope::Guide {
            let rect = field_guide_rect(app.viewport, &app.theme);
            let mut rows = app.hud.field_guide.visible_rows(rect).map(|(i, _)| i);
            if let Some(first) = rows.next() {
                let visible = first..=rows.last().unwrap_or(first);
                self.row_ids.retain(|row, _| visible.contains(row));
            } else {
                self.row_ids.clear();
            }
        }
    }

    pub(super) fn dispatch(&mut self, app: &mut HostApp, id: u64, action: Action) -> bool {
        self.changed(app);
        let Some((visit, group)) = self.group else {
            return false;
        };
        let Some(menu) = visit.menu(&app.hud) else {
            // Focus already belongs to the field. The hint is a press-only
            // shortcut, never a second keyboard navigation target.
            let intent = if action != Action::Press {
                return false;
            } else if id == group + 1 && app.hud.call_sign.next_request().is_some() {
                NavigationIntent::Activate
            } else if id == group + 2 {
                NavigationIntent::Back
            } else {
                return false;
            };
            let exit = app.handle_intent(intent, Instant::now());
            self.changed(app);
            return exit;
        };
        let Some((&row, _)) = self.row_ids.iter().find(|(_, target)| **target == id) else {
            return false;
        };
        if row >= menu.items().len()
            || menu.is_item_disabled(row)
            || (action == Action::Press && !visit.can_press(&app.hud, row))
        {
            return false;
        }
        match app.hud.overlay {
            OverlayState::Open => app.hud.menu.select_index(row),
            OverlayState::Settings => app.hud.settings_menu.select_index(row),
            OverlayState::QuitConfirm => app.hud.quit_menu.select_index(row),
            OverlayState::Collection => {
                let guide = &mut app.hud.field_guide;
                if guide.detail {
                    guide.detail_menu.select_index(row);
                } else if action == Action::Focus {
                    guide.focus_entry(field_guide_rect(app.viewport, &app.theme), row);
                } else {
                    guide.menu.select_index(row);
                }
            }
            _ => return false,
        }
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
        let (Some(visit), Some((panel, column))) = (active(app), layout) else {
            self.retire();
            return Projection::default();
        };
        let (visit, group) = *self.group.get_or_insert_with(|| {
            let group = self.last_id.checked_add(1).expect("HUD IDs exhausted");
            // Reserve two IDs for guide text or the Call sign controls.
            self.last_id = group.checked_add(2).expect("HUD IDs exhausted");
            (visit, group)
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
            name: Some(visit.title(&app.hud).into()),
            help: None,
            bounds: bounds(panel),
            enabled: true,
            focusable: false,
            pressable: false,
        });
        let text = |id, rect, name: String| Node {
            id,
            parent: Some(group),
            role: Role::StaticText,
            name: Some(name),
            help: None,
            bounds: bounds(rect),
            enabled: true,
            focusable: false,
            pressable: false,
        };
        let Some(menu) = visit.menu(&app.hud) else {
            let field = &app.hud.call_sign;
            let pending = field.pending_id().is_some();
            let available = field.next_request().is_some();
            let value = field.display().text();
            let mut control = text(
                group + 1,
                host_keyboard::focus_rect(column),
                if pending {
                    format!("Demo keyboard pending, {value}")
                } else if available {
                    format!("Request demo keyboard, {value}")
                } else {
                    format!("Demo keyboard unavailable, {value}")
                },
            );
            // The field launches a service. There is no editor or AX setter.
            // While the service owns the draft only cancellation is actionable.
            if available {
                control.role = Role::Button;
                control.pressable = true;
            }
            control.focusable = true;
            tree.focus = Some(control.id);
            tree.nodes.push(control);
            let back = if pending {
                "Cancel demo keyboard"
            } else {
                "Back"
            };
            tree.nodes.push(Node {
                id: group + 2,
                parent: Some(group),
                role: Role::Button,
                name: Some(back.into()),
                help: None,
                bounds: bounds(host_keyboard::hint_rect(column, &app.theme, 1)),
                enabled: true,
                focusable: false,
                pressable: true,
            });
            return tree;
        };
        let guide = &app.hud.field_guide;
        let rows: Vec<_> = match visit {
            Scope::Detail(_) => {
                for (i, (rect, label)) in guide.detail_text(column).into_iter().enumerate() {
                    tree.nodes
                        .push(text(group + 1 + i as u64, rect, label.into()));
                }
                vec![(0, FieldGuide::back_rect(column))]
            }
            Scope::Guide => guide.visible_rows(column).collect(),
            _ => (0..menu.items().len())
                .map(|row| {
                    let rect = if visit == Scope::Settings {
                        settings_focus_rect(column, row)
                    } else {
                        pause_menu_row_rect(column, row)
                    };
                    (row, rect)
                })
                .collect(),
        };
        for (row, rect) in rows {
            let item = &menu.items()[row];
            let id = *self.row_ids.entry(row).or_insert_with(|| {
                self.last_id = self.last_id.checked_add(1).expect("HUD IDs exhausted");
                self.last_id
            });
            let enabled = !item.is_disabled();
            let mut name = item.label().to_owned();
            let mut help = None;
            if visit == Scope::Settings {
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
            }
            tree.nodes.push(Node {
                id,
                parent: Some(group),
                role: Role::Button,
                name: Some(name),
                help,
                bounds: bounds(rect),
                enabled,
                focusable: enabled,
                pressable: enabled && visit.can_press(&app.hud, row),
            });
            if enabled && menu.is_selected(row) {
                tree.focus = Some(id);
            }
        }
        if visit == Scope::Guide {
            let (rect, position) = guide.position(column);
            tree.nodes.push(text(group + 1, rect, position));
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
    use mikui_graphics::Primitive;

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
        use gamepad::Input::*;
        use gilrs::Button;

        let mut app = HostApp::new();
        let mut mount = Mount::default();
        let mut pads = gamepad::Gamepads::default();
        let press = Press(Button::South);
        key_down(&mut app, 53);
        let settings = draw(&mut app, &mut mount).nodes[2].id;

        // Model the attachment's single pending slot and between-frame
        // invalidation. The same live row must accept both Focus and Press.
        for action in [Action::Focus, Action::Press] {
            pads.set_active(false);
            pads.enqueue(0, Connected);
            pads.enqueue(0, press);
            pads.set_active(true);
            let mut pending = Some((settings, action));
            for event in [
                press, // Still held from before activation.
                Release(Button::South),
                Press(Button::North),
                Stick(0.2),
                Disconnected,
                Connected,
            ] {
                pads.enqueue(0, event);
            }
            assert!(!pads.flush(&mut app, |app| {
                pending = None;
                mount.changed(app);
            }));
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
        pads.enqueue(0, Stick(-0.9));
        pads.enqueue(0, Stick(0.9));
        let mut changes = 0;
        assert!(!pads.flush(&mut app, |app| {
            changes += 1;
            pending = None;
            mount.changed(app);
        }));
        assert_eq!(changes, 2);
        assert!(pending.is_none());
        assert_eq!(draw(&mut app, &mut mount).focus, Some(audio));
        assert!(!app.hud.mute);

        // A value change also expires a queued press on the very same row.
        let mut pending = Some((audio, Action::Press));
        pads.enqueue(0, press);
        assert!(!pads.flush(&mut app, |_| pending = None));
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

    fn call_sign(app: &mut HostApp, mount: &mut Mount, value: &str, pending: bool) -> [u64; 2] {
        let tree = draw(app, mount);
        let [group, field, back] = tree.nodes.as_slice() else {
            panic!("expected only Call sign")
        };
        assert_eq!(group.name.as_deref(), Some("Call sign"));
        assert_eq!(group.role, Role::Group);
        assert_eq!(field.parent, Some(group.id));
        assert_eq!(tree.focus, Some(field.id));
        assert!(field.enabled && field.focusable);
        assert_eq!(field.pressable, !pending);
        assert_eq!(
            field.role,
            if pending {
                Role::StaticText
            } else {
                Role::Button
            }
        );
        let action = if pending {
            "Demo keyboard pending"
        } else {
            "Request demo keyboard"
        };
        assert_eq!(field.name, Some(format!("{action}, {value}")));
        assert_eq!(back.parent, Some(group.id));
        assert_eq!(back.role, Role::Button);
        assert!(back.enabled && back.pressable && !back.focusable);
        assert_eq!(
            back.name.as_deref(),
            Some(if pending {
                "Cancel demo keyboard"
            } else {
                "Back"
            })
        );
        assert!(tree.checkboxes.is_empty());
        [field.id, back.id]
    }

    #[test]
    fn call_sign_actions_follow_the_displayed_draft_and_retire_with_each_request() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        key_down(&mut app, 53);
        let pause = draw(&mut app, &mut mount);
        let launch = pause.nodes[CALL_SIGN_ROW + 1].id;
        assert!(!mount.dispatch(&mut app, launch, Action::Press));
        let [request, back] = call_sign(&mut app, &mut mount, "Scout", false);
        assert!(!mount.dispatch(&mut app, request, Action::Focus));
        assert!(app.hud.call_sign.pending_id().is_none());
        assert!(!mount.dispatch(&mut app, request, Action::Press));
        let first = app.hud.call_sign.pending_id().unwrap();
        let [draft, cancel] = call_sign(&mut app, &mut mount, "Scout", true);
        for id in [launch, request, back, draft] {
            assert!(!mount.dispatch(&mut app, id, Action::Press));
        }
        assert!(!mount.dispatch(&mut app, cancel, Action::Focus));
        key_down(&mut app, 36);
        assert_eq!(app.hud.call_sign.pending_id(), Some(first));
        let now = Instant::now() + Duration::from_secs(1);
        assert!(app.poll_keyboard(now));
        assert_eq!(
            call_sign(&mut app, &mut mount, "Rover", true),
            [draft, cancel]
        );
        assert_eq!(app.hud.call_sign.value.text(), "Scout");
        assert!(!mount.dispatch(&mut app, cancel, Action::Press));
        let idle = call_sign(&mut app, &mut mount, "Scout", false);
        assert_ne!(idle[0], request);
        assert!(!mount.dispatch(&mut app, idle[0], Action::Press));
        let second = app.hud.call_sign.pending_id().unwrap();
        assert_ne!(first, second);
        let pending = call_sign(&mut app, &mut mount, "Scout", true);
        assert!(!mount.dispatch(&mut app, cancel, Action::Press));
        assert_eq!(app.hud.call_sign.pending_id(), Some(second));
        assert!(app.poll_keyboard(now + Duration::from_secs(1)));
        assert!(app.poll_keyboard(now + Duration::from_secs(2)));
        assert!(!app.poll_keyboard(now + Duration::from_secs(3)));
        let current = call_sign(&mut app, &mut mount, "Rover", false);
        assert!(!mount.dispatch(&mut app, pending[1], Action::Press));
        assert!(!mount.dispatch(&mut app, current[1], Action::Press));
        let restored = draw(&mut app, &mut mount);
        assert_eq!(restored.focus, Some(restored.nodes[CALL_SIGN_ROW + 1].id));
        assert!(!mount.dispatch(&mut app, restored.nodes[1].id, Action::Press));
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        key_down(&mut app, 53);
        let resumed = draw(&mut app, &mut mount);
        for id in [
            launch,
            request,
            back,
            cancel,
            current[0],
            current[1],
            restored.nodes[1].id,
        ] {
            for action in [Action::Focus, Action::Press] {
                assert!(!mount.dispatch(&mut app, id, action));
            }
        }
        assert_eq!(draw(&mut app, &mut mount).focus, Some(resumed.nodes[1].id));
    }

    #[test]
    fn call_sign_resize_preserves_the_request_but_loss_or_replacement_cancels_it() {
        for loss in 0..5 {
            let mut app = HostApp::new();
            let mut mount = Mount::default();
            host_keyboard_acceptance::enter(&mut app);
            let request = call_sign(&mut app, &mut mount, "Scout", false)[0];
            assert!(!mount.dispatch(&mut app, request, Action::Press));
            let original = app.hud.call_sign.pending_id().unwrap();
            let old = call_sign(&mut app, &mut mount, "Scout", true);
            mount.retire();
            app.resize_hud(PhysicalSize::new(480, 200), 2.0);
            let resized = call_sign(&mut app, &mut mount, "Scout", true);
            assert_ne!(old, resized);
            assert!(!mount.dispatch(&mut app, old[1], Action::Press));
            assert_eq!(app.hud.call_sign.pending_id(), Some(original));
            match loss {
                0 => app.on_focus_lost(),
                1 => app.hud.composed.open(),
                2 => app.hud.call_sign.enabled = false,
                3 => app.hud.call_sign.target = None,
                _ => app.hud.call_sign.target = Some(NodeId::from_raw(901, 1)),
            }
            assert!(!mount.dispatch(&mut app, resized[1], Action::Press));
            app.poll_keyboard(Instant::now());
            assert!(app.hud.call_sign.pending_id().is_none());
            assert_eq!(
                app.receive_keyboard(original, host_keyboard::Reply::Complete("late".into())),
                Routed::Ignored
            );
            if loss < 2 {
                assert!(draw(&mut app, &mut mount).nodes.is_empty());
                app.on_focus_lost();
                app.window_focused = true;
            } else if loss < 4 {
                let menu = draw(&mut app, &mut mount);
                let launch = &menu.nodes[CALL_SIGN_ROW + 1];
                assert_eq!(menu.focus, Some(launch.id));
                assert!(!launch.pressable);
                assert!(!mount.dispatch(&mut app, launch.id, Action::Press));
                assert_eq!(app.hud.overlay, OverlayState::Open);
                continue;
            }
            let current = call_sign(&mut app, &mut mount, "Scout", false);
            assert_ne!(current[0], request);
            assert!(!mount.dispatch(&mut app, resized[1], Action::Press));
            assert_eq!(app.hud.overlay, OverlayState::CallSign);
        }
    }

    #[cfg(feature = "game")]
    #[test]
    fn call_sign_controller_request_and_cancel_between_frames_retire_both_handles() {
        use gamepad::Input::*;
        use gilrs::Button;
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        host_keyboard_acceptance::enter(&mut app);
        let old = call_sign(&mut app, &mut mount, "Scout", false);
        let mut pads = gamepad::Gamepads::default();
        pads.set_active(true);
        for event in [
            Connected,
            Press(Button::South),
            Release(Button::South),
            Press(Button::East),
        ] {
            pads.enqueue(0, event);
        }
        let mut changes = 0;
        assert!(!pads.flush(&mut app, |app| {
            mount.changed(app);
            changes += 1;
        }));
        assert_eq!(changes, 2);
        assert_ne!(old, call_sign(&mut app, &mut mount, "Scout", false));
        for id in old {
            assert!(!mount.dispatch(&mut app, id, Action::Press));
        }
        call_sign(&mut app, &mut mount, "Scout", false);
    }

    #[test]
    fn guide_focus_reaches_every_entry_and_retires_clipped_rows() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        key_down(&mut app, 53);
        let launch = draw(&mut app, &mut mount).nodes[COLLECTION_ROW + 1].id;
        assert!(!mount.dispatch(&mut app, launch, Action::Press));
        let mut tree = draw(&mut app, &mut mount);
        let first = tree.focus.unwrap();
        let last = field_guide::ENTRIES.len();
        for index in (0..=last).chain((0..last).rev()) {
            let name = app.hud.field_guide.menu.items()[index].label();
            let id = tree
                .nodes
                .iter()
                .find(|node| node.name.as_deref() == Some(name))
                .unwrap()
                .id;
            assert!(!mount.dispatch(&mut app, id, Action::Focus));
            tree = draw(&mut app, &mut mount);
            assert_eq!(tree.focus, Some(id));
            assert!(app.hud.field_guide.menu.is_selected(index));
            assert_eq!(tree.nodes[0].name.as_deref(), Some("Field guide"));
            assert_eq!(tree.nodes[0].role, Role::Group);
            let position = tree.nodes.last().unwrap();
            assert_eq!(position.role, Role::StaticText);
            assert!(!position.focusable && !position.pressable);
            let expected = if index == last {
                "Back to pause menu".to_owned()
            } else {
                format!("Entry {} / {last}", index + 1)
            };
            assert_eq!(position.name.as_ref(), Some(&expected));
            let rows = &tree.nodes[1..tree.nodes.len() - 1];
            assert_eq!(rows.len(), 7);
            for row in rows {
                assert_eq!(row.parent, Some(tree.nodes[0].id));
                assert_eq!(row.role, Role::Button);
                assert!(row.enabled && row.focusable && row.pressable);
            }
            if index == last {
                assert_eq!(rows[0].name.as_deref(), Some("Jasper"));
                for stale in [launch, first, position.id, tree.nodes[0].id] {
                    for action in [Action::Focus, Action::Press] {
                        assert!(!mount.dispatch(&mut app, stale, action));
                    }
                }
                assert_eq!(draw(&mut app, &mut mount).focus, Some(id));
            }
        }
        assert_ne!(tree.focus, Some(first));
        assert!(!mount.dispatch(&mut app, first, Action::Press));
        assert!(!app.hud.field_guide.detail);
        key_down(&mut app, 126); // Wrap to Back.
        let back = draw(&mut app, &mut mount).focus.unwrap();
        assert!(!mount.dispatch(&mut app, back, Action::Press));
        assert_eq!(app.hud.overlay, OverlayState::Open);
        assert!(app.hud.menu.is_selected(COLLECTION_ROW));
        key_down(&mut app, 36);
        let restored = draw(&mut app, &mut mount);
        assert_ne!(restored.focus, Some(back));
        assert!(!mount.dispatch(&mut app, back, Action::Press));
        assert_eq!(app.hud.overlay, OverlayState::Collection);
        assert!(app.hud.field_guide.menu.is_selected(last));
    }

    #[test]
    fn guide_detail_owns_back_and_rejects_stale_requests_between_frames() {
        let mut app = HostApp::new();
        let mut mount = Mount::default();
        app.hud.overlay = OverlayState::Collection;
        let list = draw(&mut app, &mut mount);
        let granite = list.nodes[2].id;
        assert!(!mount.dispatch(&mut app, granite, Action::Press));
        let detail = draw(&mut app, &mut mount);
        let back = detail.focus.unwrap();
        assert_eq!(detail.nodes.len(), 4);
        for (node, label) in detail.nodes[1..3]
            .iter()
            .zip(["Granite", field_guide::ENTRIES[1].1])
        {
            assert_eq!(node.role, Role::StaticText);
            assert_eq!(node.name.as_deref(), Some(label));
            assert!(!node.pressable && !node.focusable);
            assert!(!mount.dispatch(&mut app, node.id, Action::Press));
        }
        assert_eq!(detail.nodes[3].id, back);
        assert_eq!(detail.nodes[3].name.as_deref(), Some("Back to field guide"));
        assert!(!mount.dispatch(&mut app, list.nodes[1].id, Action::Press));
        assert!(!mount.dispatch(&mut app, back, Action::Focus));
        assert!(app.hud.field_guide.detail);
        assert!(app.hud.field_guide.menu.is_selected(1));
        for code in [53, 125, 36] {
            key_down(&mut app, code);
            mount.changed(&app);
        }
        let other = draw(&mut app, &mut mount);
        assert_eq!(other.nodes[1].name.as_deref(), Some("Obsidian"));
        assert_ne!(other.focus, Some(back));
        assert!(!mount.dispatch(&mut app, back, Action::Press));
        assert!(app.hud.field_guide.detail);
        app.hud.composed.open();
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        app.on_focus_lost();
        assert!(draw(&mut app, &mut mount).nodes.is_empty());
        app.window_focused = true;
        let current = draw(&mut app, &mut mount).focus.unwrap();
        assert!(!mount.dispatch(&mut app, other.focus.unwrap(), Action::Press));
        assert!(app.hud.field_guide.detail);
        assert!(!mount.dispatch(&mut app, current, Action::Press));
        let restored = draw(&mut app, &mut mount);
        assert_eq!(restored.focus, Some(restored.nodes[3].id));
        assert_ne!(restored.nodes[2].id, granite);
        assert!(!mount.dispatch(&mut app, granite, Action::Press));
        assert!(!app.hud.field_guide.detail);
        assert!(app.hud.field_guide.menu.is_selected(2));
    }

    #[cfg(feature = "game")]
    #[test]
    fn guide_controller_invalidates_each_scope_change_even_on_row_zero() {
        use gamepad::Input::*;
        use gilrs::Button;
        let mut app = HostApp::new();
        app.hud.overlay = OverlayState::Collection;
        let mut mount = Mount::default();
        let first = draw(&mut app, &mut mount).focus;
        let mut pads = gamepad::Gamepads::default();
        pads.set_active(true);
        for event in [
            Connected,
            Press(Button::South),
            Release(Button::South),
            Press(Button::East),
            Press(Button::DPadDown),
        ] {
            pads.enqueue(0, event);
        }
        let mut changes = 0;
        assert!(!pads.flush(&mut app, |app| {
            mount.changed(app);
            changes += 1;
        }));
        assert_eq!(changes, 3);
        assert!(app.hud.field_guide.menu.is_selected(1));
        assert_ne!(Some(draw(&mut app, &mut mount).nodes[1].id), first);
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
            p, Primitive::Text(t) if t.content == active(app).unwrap().title(&app.hud)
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
                            OverlayState::Collection,
                            OverlayState::CallSign,
                        ] {
                            app.hud.overlay = route;
                            let count = active(&app)
                                .unwrap()
                                .menu(&app.hud)
                                .map_or(1, |menu| menu.items().len());
                            for _ in 0..count {
                                assert_painted_focus(
                                    &mut app,
                                    &mut mount,
                                    [w.into(), h.into()],
                                    zoom,
                                );
                                if route == OverlayState::CallSign
                                    || (route == OverlayState::Collection
                                        && !app
                                            .hud
                                            .field_guide
                                            .menu
                                            .is_selected(field_guide::ENTRIES.len()))
                                {
                                    key_down(&mut app, 36);
                                    assert_painted_focus(
                                        &mut app,
                                        &mut mount,
                                        [w.into(), h.into()],
                                        zoom,
                                    );
                                    key_down(&mut app, 53);
                                }
                                key_down(&mut app, 125);
                            }
                        }
                    }
                }
            }
        }
    }
}
