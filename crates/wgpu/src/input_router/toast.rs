use crate::platform::ElementState;
use mikui_core::headless::toast::ToastTarget;
#[cfg(feature = "winit")]
use winit::event::WindowEvent;

use super::{left_button_state, DrawerDevice, HitTestEntry, InputRouter, RouteOutcome};
use crate::toast::WgpuToastStack;

impl InputRouter {
    #[cfg(feature = "winit")]
    /// Route one native event with a floating Toast viewport. A completed
    /// Toast gesture yields a typed target instead of a focusable control.
    /// Apply it to the same viewport and repaint after routing.
    pub fn route_with_toast(
        &mut self,
        event: &WindowEvent,
        hits: &[HitTestEntry],
        scale: f64,
        toast: &WgpuToastStack,
    ) -> (RouteOutcome, Option<ToastTarget>) {
        if let WindowEvent::MouseInput {
            device_id,
            state,
            button,
        } = event
        {
            if let Some(state) = left_button_state(*button, *state) {
                return self.route_toast_pointer(
                    state == ElementState::Pressed,
                    hits,
                    scale,
                    toast,
                    DrawerDevice::Winit(*device_id),
                );
            }
        }
        (self.route(event, hits, scale), None)
    }

    fn route_toast_pointer(
        &mut self,
        pressed: bool,
        hits: &[HitTestEntry],
        scale: f64,
        toast: &WgpuToastStack,
        device: DrawerDevice,
    ) -> (RouteOutcome, Option<ToastTarget>) {
        if self.preflight_pointer_button(pressed, hits, scale, device) {
            return (RouteOutcome::from_consumed(true), None);
        }
        let hit = if self.top_modal().is_none() && self.pointer.is_cursor_present() {
            self.pointer
                .cursor_logical(scale)
                .and_then(|point| toast.layout().hit(point))
                .map(|hit| toast.press(hit))
        } else {
            None
        };
        if pressed {
            if let Some(press) = hit {
                self.pointer.cancel();
                self.toast_press = Some(press);
                self.gesture_owned = true;
                return (RouteOutcome::from_consumed(true), None);
            }
        } else if let Some(armed) = self.toast_press.take() {
            self.gesture_owned = false;
            return (
                RouteOutcome::from_consumed(true),
                (hit.as_ref() == Some(&armed)).then_some(armed.action.target),
            );
        }
        // A Toast painted after an ordinary control masks that control at
        // release too, including when a notification appeared mid-gesture.
        let hits = if !pressed && hit.is_some() { &[] } else { hits };
        self.cancel_toast_press();
        (
            self.route_pointer_button(pressed, hits, scale, device),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use mikui_core::components::{LowerToTree, LoweringRegistry, ToastViewport};
    use mikui_core::{
        headless::{toast::ToastVariant, DialogOpenReason},
        overlay::Side,
    };
    use mikui_runtime::{AppTree, NodeId};

    use super::*;
    use crate::{
        drawer::{WgpuDrawer, WgpuDrawerDismissal},
        input_router::RouterKey,
        CornerRadii, Point, Rect, Scene, Size, WgpuTheme,
    };

    fn hit(node: NodeId, rect: Rect) -> HitTestEntry {
        HitTestEntry {
            node,
            rect,
            action: None,
            disabled: false,
            corner_radii: CornerRadii::all(0.0),
            clip_rect: None,
            rounded_clip: None,
            value_rect: None,
        }
    }

    fn setup() -> (AppTree, NodeId, WgpuToastStack, InputRouter) {
        let mut tree = AppTree::new();
        let root = tree.root();
        let id = ToastViewport::default()
            .lower_to_tree(&mut tree, root, &LoweringRegistry::with_defaults())
            .unwrap();
        let toast = WgpuToastStack::new(&tree, id).unwrap();
        (tree, id, toast, InputRouter::new())
    }

    fn paint(tree: &AppTree, toast: &mut WgpuToastStack) {
        toast.paint(
            tree,
            &mut Scene::new(Size::new(500.0, 300.0)),
            &WgpuTheme::default(),
        );
    }

    fn move_to_dismiss(router: &mut InputRouter, toast: &WgpuToastStack) -> (Rect, ToastTarget) {
        let button = toast
            .layout()
            .hit_regions
            .iter()
            .find(|hit| matches!(hit.target, ToastTarget::Dismiss(_)))
            .unwrap();
        router.route_cursor_moved(
            f64::from(button.rect.origin.x + 2.0) * 2.0,
            f64::from(button.rect.origin.y + 2.0) * 2.0,
        );
        (button.rect, button.target)
    }

    #[cfg(feature = "winit")]
    fn pointer(
        router: &mut InputRouter,
        pressed: bool,
        hits: &[HitTestEntry],
        toast: &WgpuToastStack,
    ) -> (RouteOutcome, Option<ToastTarget>) {
        pointer_from(
            router,
            pressed,
            hits,
            toast,
            crate::platform::DeviceId::dummy(),
        )
    }

    #[cfg(feature = "winit")]
    fn pointer_from(
        router: &mut InputRouter,
        pressed: bool,
        hits: &[HitTestEntry],
        toast: &WgpuToastStack,
        device_id: crate::platform::DeviceId,
    ) -> (RouteOutcome, Option<ToastTarget>) {
        use crate::platform::MouseButton;

        router.route_with_toast(
            &WindowEvent::MouseInput {
                device_id,
                state: if pressed {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                button: MouseButton::Left,
            },
            hits,
            2.0,
            toast,
        )
    }

    #[cfg(feature = "winit")]
    #[test]
    fn toast_owns_only_its_pointer_gesture_and_preserves_control_focus() {
        let (tree, _, mut toast, mut router) = setup();
        toast.push(ToastVariant::Info, "Persistent", None);
        paint(&tree, &mut toast);
        let (rect, target) = move_to_dismiss(&mut router, &toast);
        let background = NodeId::from_raw(2, 0);
        let field = NodeId::from_raw(3, 0);
        let outside = Rect::new(Point::new(0.0, 0.0), Size::new(40.0, 40.0));
        let hits = [hit(background, rect), hit(field, outside)];
        router.focus_text(field);
        assert!(router.top_modal().is_none());

        // The Toast is above the overlapping control, while its focus stays put.
        let (pressed, action) = pointer(&mut router, true, &hits, &toast);
        assert!(pressed.routed.is_consumed());
        assert_eq!(action, None);
        let (released, action) = pointer(&mut router, false, &hits, &toast);
        assert!(released.routed.is_consumed());
        assert!(released.click.is_none());
        assert_eq!(action, Some(target));
        assert!(toast.apply(target));
        assert_eq!(router.focused_text_node(), Some(field));

        router.route_cursor_moved(20.0, 20.0);
        pointer(&mut router, true, &hits, &toast);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert_eq!(release.click.unwrap().node, field);
        assert_eq!(action, None);
        router.blur_text();
        assert!(!router
            .route_keyboard(RouterKey::Tab, true, false, &hits)
            .routed
            .is_consumed());
    }

    #[cfg(feature = "winit")]
    #[test]
    fn dialog_priority_blocks_overlapping_toast_targets_and_preserves_the_trap() {
        let (tree, _, mut toast, mut router) = setup();
        toast.push(ToastVariant::Info, "Persistent", None);
        paint(&tree, &mut toast);
        let (rect, target) = move_to_dismiss(&mut router, &toast);
        let lower = NodeId::from_raw(2, 0);
        let lower_button = NodeId::from_raw(3, 0);
        let top = NodeId::from_raw(4, 0);
        let top_button = NodeId::from_raw(5, 0);
        let hits = [hit(lower_button, rect), hit(top_button, rect)];
        let reason = DialogOpenReason::Programmatic { return_focus: None };

        pointer(&mut router, true, &hits, &toast);
        router
            .open_dialog(lower, reason, rect, vec![lower_button], &hits)
            .unwrap();
        router
            .open_dialog(top, reason, rect, vec![top_button], &hits)
            .unwrap();
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);

        pointer(&mut router, true, &hits, &toast);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert_eq!(release.click.unwrap().node, top_button);
        assert_eq!(action, None);
        router.route_keyboard(RouterKey::Tab, true, false, &hits);
        assert_eq!(router.dialog_focus(&hits), Some(top_button));
        router.route_keyboard(RouterKey::Escape, true, false, &hits);
        assert_eq!(router.top_modal(), Some(lower));
        assert_eq!(toast.layout().hit_regions.last().unwrap().target, target);
        assert_eq!(toast.stack().active().len(), 1);
    }

    #[cfg(feature = "winit")]
    #[test]
    fn toast_route_preserves_the_native_drawer_grip_and_its_dismissal() {
        use winit::{
            dpi::PhysicalPosition,
            event::{DeviceEvent, DeviceId},
        };

        let (_, _, toast, mut router) = setup();
        let drawer = WgpuDrawer {
            side: Side::Bottom,
            extent: 100.0,
        };
        let viewport = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 300.0));
        let node = NodeId::from_raw(2, 0);
        router
            .open_drawer(
                node,
                DialogOpenReason::Programmatic { return_focus: None },
                viewport,
                drawer,
                vec![],
                &[],
            )
            .unwrap();
        let grip = drawer.grip_rect(drawer.panel_rect(viewport).unwrap());
        let x = f64::from(grip.origin.x + grip.size.width / 2.0) * 2.0;
        let y = f64::from(grip.origin.y + grip.size.height / 2.0) * 2.0;
        router.route_cursor_moved(x, y);
        let (press, _) = pointer(&mut router, true, &[], &toast);
        assert!(press.routed.is_consumed());
        router.route(
            &WindowEvent::CursorMoved {
                device_id: DeviceId::dummy(),
                position: PhysicalPosition::new(x, y + 80.0),
            },
            &[],
            2.0,
        );
        let (release, target) = pointer(&mut router, false, &[], &toast);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(target, None);
        assert!(!router.route_device_event(DeviceId::dummy(), &DeviceEvent::Added));
        assert_eq!(
            router.take_drawer_dismissed(),
            Some((node, WgpuDrawerDismissal::Drag { refocus: None }))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires an X11 display, for example xvfb-run"]
    fn foreign_toast_press_cannot_take_a_cancelled_drawer_release() {
        use crate::input_router::drawer::tests::x11_pointer_device;
        use crate::input_router::WgpuDialogCloseRequest;
        use crate::platform::DeviceId;

        let owner = x11_pointer_device();
        let other = DeviceId::dummy();
        assert_ne!(owner, other);
        let (tree, _, mut toast, mut router) = setup();
        toast.push(ToastVariant::Info, "Persistent", None);
        paint(&tree, &mut toast);
        let node = NodeId::from_raw(2, 0);
        let drawer = WgpuDrawer {
            extent: 100.0,
            ..WgpuDrawer::default()
        };
        let viewport = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 300.0));
        router
            .open_drawer(
                node,
                DialogOpenReason::Programmatic { return_focus: None },
                viewport,
                drawer,
                vec![],
                &[],
            )
            .unwrap();
        let grip = drawer.grip_rect(drawer.panel_rect(viewport).unwrap());
        router.route_cursor_moved(
            f64::from(grip.origin.x + grip.size.width / 2.0) * 2.0,
            f64::from(grip.origin.y + grip.size.height / 2.0) * 2.0,
        );
        let (press, _) = pointer_from(&mut router, true, &[], &toast, owner);
        assert!(press.routed.is_consumed());
        let life = router.dialog_generation(node).unwrap();
        router
            .close_dialog(&life, WgpuDialogCloseRequest::Unmount, &[])
            .unwrap();

        let (rect, target) = move_to_dismiss(&mut router, &toast);
        let hits = [hit(NodeId::from_raw(3, 0), rect)];
        for (pressed, device) in [(true, other), (false, owner)] {
            let (outcome, action) = pointer_from(&mut router, pressed, &hits, &toast, device);
            assert!(outcome.routed.is_consumed() && outcome.click.is_none());
            assert_eq!(action, None);
        }
        let (release, action) = pointer_from(&mut router, false, &hits, &toast, other);
        assert!(release.click.is_none());
        assert_eq!(action, None);

        let (press, action) = pointer_from(&mut router, true, &hits, &toast, other);
        assert!(press.routed.is_consumed() && press.click.is_none());
        assert_eq!(action, None);
        let (release, action) = pointer_from(&mut router, false, &hits, &toast, other);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(action, Some(target));
        assert!(toast.apply(target));
    }

    #[cfg(feature = "winit")]
    #[test]
    fn toast_appearing_mid_press_masks_the_underlying_control_on_release() {
        let (tree, _, mut toast, mut router) = setup();
        let bounds = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 300.0));
        let hits = [hit(NodeId::from_raw(2, 0), bounds)];
        router.route_cursor_moved(40.0, 40.0);
        let (press, _) = pointer(&mut router, true, &hits, &toast);
        assert!(press.routed.is_consumed());

        toast.push(ToastVariant::Info, "New", None);
        paint(&tree, &mut toast);
        move_to_dismiss(&mut router, &toast);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);
    }

    #[cfg(feature = "winit")]
    #[test]
    fn overlapping_dismiss_bounds_after_relayout_cancel_the_press() {
        let (tree, _, mut toast, mut router) = setup();
        toast.push(ToastVariant::Info, "Notice", None);
        paint(&tree, &mut toast);
        let (bounds, target) = move_to_dismiss(&mut router, &toast);
        let hits = [hit(NodeId::from_raw(2, 0), bounds)];
        pointer(&mut router, true, &hits, &toast);
        toast.paint(
            &tree,
            &mut Scene::new(Size::new(501.0, 300.0)),
            &WgpuTheme::default(),
        );
        let cursor = router.pointer.cursor_logical(2.0).unwrap();
        assert_eq!(toast.layout().hit(cursor).unwrap().target, target);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed() && release.click.is_none());
        assert_eq!(action, None);
    }

    #[cfg(feature = "winit")]
    #[test]
    fn replacing_the_toast_owner_on_the_same_mount_cancels_the_held_press() {
        let (tree, mount, mut toast, mut router) = setup();
        let id = toast.push(ToastVariant::Info, "Original", None);
        paint(&tree, &mut toast);
        let (rect, target) = move_to_dismiss(&mut router, &toast);
        let hits = [hit(NodeId::from_raw(2, 0), rect)];
        let (press, _) = pointer(&mut router, true, &hits, &toast);
        assert!(press.routed.is_consumed());
        drop(toast);

        let mut replacement = WgpuToastStack::new(&tree, mount).unwrap();
        assert_eq!(
            replacement.push(ToastVariant::Info, "Replacement", None),
            id
        );
        paint(&tree, &mut replacement);
        let (replacement_rect, replacement_target) = move_to_dismiss(&mut router, &replacement);
        assert_eq!((replacement_rect, replacement_target), (rect, target));

        let (release, action) = pointer(&mut router, false, &hits, &replacement);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);

        pointer(&mut router, true, &hits, &replacement);
        let (_, action) = pointer(&mut router, false, &hits, &replacement);
        assert_eq!(action, Some(target));
    }

    #[cfg(feature = "winit")]
    #[test]
    fn expiry_and_cancellation_keep_a_stale_release_from_clicking_through() {
        let (tree, _, mut toast, mut router) = setup();
        let now = Instant::now();
        toast.push(ToastVariant::Warning, "Time limited", Some(now));
        paint(&tree, &mut toast);
        let (rect, _) = move_to_dismiss(&mut router, &toast);
        let hits = [hit(NodeId::from_raw(2, 0), rect)];
        pointer(&mut router, true, &hits, &toast);
        assert!(toast.expire(now));
        toast.push(ToastVariant::Info, "Replacement", None);
        paint(&tree, &mut toast);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);

        pointer(&mut router, true, &hits, &toast);
        router.route_cursor_left();
        move_to_dismiss(&mut router, &toast);
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);

        pointer(&mut router, true, &hits, &toast);
        assert!(router
            .route_keyboard(RouterKey::Escape, true, false, &hits)
            .routed
            .is_consumed());
        let (release, action) = pointer(&mut router, false, &hits, &toast);
        assert!(release.routed.is_consumed());
        assert!(release.click.is_none());
        assert_eq!(action, None);
    }
}
