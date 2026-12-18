use std::time::Duration;

use crate::Primitive;
use mikui_core::components::{LowerToTree, LoweringRegistry};
use mikui_core::headless::toast::HISTORY_CAP;

use super::*;

pub(super) fn mount(placement: ToastPlacement) -> (AppTree, NodeId, WgpuToastStack) {
    let mut tree = AppTree::new();
    let root = tree.root();
    let mount = ToastViewport::new(placement)
        .lower_to_tree(&mut tree, root, &LoweringRegistry::with_defaults())
        .unwrap();
    let toast = WgpuToastStack::new(&tree, mount).unwrap();
    (tree, mount, toast)
}

fn render(tree: &AppTree, toast: &mut WgpuToastStack, width: f32, height: f32) -> Scene {
    let mut scene = Scene::new(Size::new(width, height));
    toast.paint(tree, &mut scene, &WgpuTheme::default());
    scene
}

fn rows(toast: &WgpuToastStack) -> Vec<(ToastId, Rect)> {
    toast
        .layout()
        .hit_regions
        .iter()
        .filter_map(|region| match region.target {
            ToastTarget::MarkRead(id) => Some((id, region.rect)),
            _ => None,
        })
        .collect()
}

#[test]
fn placement_is_bounded_and_newest_stays_on_the_configured_edge() {
    for placement in [ToastPlacement::TopRight, ToastPlacement::BottomRight] {
        let (tree, _, mut toast) = mount(placement);
        let ids: Vec<_> = (0..5)
            .map(|i| toast.push(ToastVariant::Info, format!("Notice {i}"), None))
            .collect();
        let scene = render(&tree, &mut toast, 370.0, 250.0);
        let visible = rows(&toast);
        assert_eq!(
            visible.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            [ids[4], ids[3], ids[2]]
        );
        assert!(scene.primitives.iter().any(|primitive| {
            matches!(primitive, Primitive::Text(text) if text.content == "Notice 4")
        }));
        let (_, newest) = visible[0];
        assert_eq!(newest.width_end(), 370.0 - GUTTER);
        match placement {
            ToastPlacement::TopRight => assert_eq!(newest.origin.y, GUTTER),
            ToastPlacement::BottomRight => assert_eq!(newest.height_end(), 250.0 - GUTTER),
        }
        let (_, next) = visible[1];
        assert!(newest.height_end() < next.origin.y || next.height_end() < newest.origin.y);

        render(&tree, &mut toast, 190.0, 100.0);
        let visible = rows(&toast);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].0, ids[4]);
        assert_eq!(visible[0].1.width_end(), 190.0 - GUTTER);

        render(&tree, &mut toast, 40.0, 100.0);
        assert!(toast.layout().hit_regions.is_empty());
        render(&tree, &mut toast, 190.0, 40.0);
        assert!(toast.layout().hit_regions.is_empty());
    }
}

#[test]
fn deadlines_and_actions_match_the_shared_lifecycle() {
    let (_, _, mut toast) = mount(ToastPlacement::default());
    let mut shared = ToastStack::new();
    let now = Instant::now();
    let early = now + Duration::from_secs(1);
    let late = now + Duration::from_secs(3);
    let persistent = toast.push(ToastVariant::Success, "Persistent", None);
    assert_eq!(persistent, shared.push(ToastVariant::Success, "Persistent"));
    let manual = toast.push(ToastVariant::Info, "Manual", Some(early));
    assert_eq!(manual, shared.push(ToastVariant::Info, "Manual"));
    let timed = toast.push(ToastVariant::Warning, "Timed", Some(late));
    assert_eq!(timed, shared.push(ToastVariant::Warning, "Timed"));
    assert_eq!(toast.next_deadline(), Some(early));
    assert!(!toast.expire(now));

    for target in [
        ToastTarget::ToggleMinimise(timed),
        ToastTarget::MarkRead(persistent),
        ToastTarget::Dismiss(manual),
        ToastTarget::Dismiss(manual),
    ] {
        assert_eq!(toast.apply(target), shared.apply(target));
    }
    assert_eq!(toast.next_deadline(), Some(late));
    assert!(!toast.expire(early));
    assert!(toast.expire(late));
    assert!(shared.apply(ToastTarget::Dismiss(timed)));
    assert_eq!(toast.stack().active(), shared.active());
    assert_eq!(toast.stack().history(), shared.history());
    assert_eq!(toast.stack().unread_count(), shared.unread_count());
    assert_eq!(toast.next_deadline(), None);
    assert!(!toast.expire(late));
}

#[test]
fn overflow_evicts_oldest_and_cleans_deadlines_and_history() {
    let (_, _, mut toast) = mount(ToastPlacement::default());
    let now = Instant::now();
    let first = toast.push(ToastVariant::Info, "Oldest", Some(now));
    for _ in 0..ACTIVE_CAP + HISTORY_CAP {
        toast.push(ToastVariant::Info, "Another", None);
    }
    assert_eq!(toast.stack().active().len(), ACTIVE_CAP);
    assert_eq!(toast.stack().history().len(), HISTORY_CAP);
    assert_eq!(toast.next_deadline(), None);
    assert!(!toast.apply(ToastTarget::Dismiss(first)));
    assert!(!toast.expire(now));
}

#[test]
fn a_hidden_or_recycled_mount_contributes_no_scene_or_hits() {
    let (mut tree, id, mut toast) = mount(ToastPlacement::default());
    toast.push(ToastVariant::Info, "Message", None);
    assert!(!render(&tree, &mut toast, 540.0, 360.0)
        .primitives
        .is_empty());
    tree.set_class(id, "hidden").unwrap();
    assert!(render(&tree, &mut toast, 540.0, 360.0)
        .primitives
        .is_empty());
    assert!(toast.layout().hit_regions.is_empty());

    tree.remove_node(id).unwrap();
    let root = tree.root();
    let replacement = ToastViewport::default()
        .lower_to_tree(&mut tree, root, &LoweringRegistry::with_defaults())
        .unwrap();
    assert_eq!(replacement.index(), id.index());
    assert_ne!(replacement, id);
    assert!(render(&tree, &mut toast, 540.0, 360.0)
        .primitives
        .is_empty());
    assert!(toast.layout().hit_regions.is_empty());
    assert!(WgpuToastStack::new(&tree, root).is_none());
}

#[test]
fn the_custom_viewport_reserves_no_flow_space_or_control_hits() {
    use mikui_core::components::{Button, Mikui};

    let button = || Button::new("Continue").class("w-32").on_press(|| {});
    let page = |with_toast| {
        let row = mikui_core::components::View::new().class("flex flex-col gap-6");
        let row = if with_toast {
            row.child(ToastViewport::default())
        } else {
            row
        };
        Mikui::new().child(row.child(button()))
    };
    let button_bounds = |core| {
        let mut app = crate::Mikui::from_core(core).unwrap().into_app();
        assert!(app.update_frame());
        let hits = app.hit_test_entries();
        let button = hits
            .iter()
            .find(|hit| hit.action.is_some())
            .expect("page button");
        (hits.len(), button.rect)
    };
    assert_eq!(button_bounds(page(false)), button_bounds(page(true)));
}
