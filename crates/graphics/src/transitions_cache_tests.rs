//! What the walk cache replays of a subtree that asked for transition values.

use std::collections::HashMap;
use std::time::Duration;

use mikui_core::components::{Button, Mikui, View};
use mikui_runtime::animation::set_reduced_motion;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::motion::Transition;
use mikui_text::BitmapTextSystem;

use crate::components::BlendSpace;
use crate::theme::WgpuTheme;
use crate::transitions::tests::preference;
use crate::transitions::Channel;
use crate::types::Size;
use crate::walker::{walk_app_tree_cached, WalkCache, WalkOptions};
use crate::{WgpuRenderCtx, WgpuRendererRegistry};

const ALL: Transition = Transition {
    properties: &["all"],
    duration: Duration::from_millis(150),
    delay: Duration::ZERO,
    easing: [0., 0., 1., 1.],
};

fn halfway() -> f32 {
    ALL.progress(Duration::from_millis(75))
}

/// Each plain Button asks for 1 while hovered and 0 otherwise.
pub(crate) struct Probe {
    replayable: bool,
    /// What the Buttons that were walked got.
    got: Vec<(NodeId, f32)>,
}

pub(crate) fn ask(tree: &AppTree, node: NodeId, ctx: &WgpuRenderCtx<'_>) {
    let mut probe = ctx.registry.motion_probe.borrow_mut();
    let Some(probe) = probe.as_mut() else {
        return;
    };
    let mut channel = Channel::new(tree, node, "probe", "opacity");
    if probe.replayable {
        channel = channel.replayable();
    }
    let target = if ctx.hovered_node == Some(node) {
        1.
    } else {
        0.
    };
    let mut motion = ctx.registry.transitions.borrow_mut();
    probe.got.push((node, motion.number(channel, target, &ALL)));
}

fn registry(replayable: bool) -> WgpuRendererRegistry {
    let registry = WgpuRendererRegistry::with_defaults();
    *registry.motion_probe.borrow_mut() = Some(Probe {
        replayable,
        got: Vec::new(),
    });
    registry
}

/// What one walk did.
#[derive(Debug, PartialEq)]
struct Walk {
    walked: u32,
    reused: u32,
    got: Vec<(NodeId, f32)>,
}

struct Page {
    core: Mikui,
    cache: WalkCache,
    hovered: Option<NodeId>,
}

impl Page {
    fn new(core: Mikui) -> Self {
        Self {
            core,
            cache: WalkCache::new(),
            hovered: None,
        }
    }

    /// Two Buttons, each in a View of its own.
    fn apart() -> Self {
        Self::new(
            Mikui::new()
                .child(View::new().child(Button::new("a")))
                .child(View::new().child(Button::new("b"))),
        )
    }

    /// Two Buttons in one View.
    fn together() -> Self {
        let both = View::new().child(Button::new("a")).child(Button::new("b"));
        Self::new(Mikui::new().child(both))
    }

    fn button(&self, label: &str) -> NodeId {
        let mut nodes = self.core.tree().nodes();
        let node = nodes
            .find(|node| matches!(&node.kind, NodeKind::Button(button) if button.label == label));
        node.expect("the button").id
    }

    fn hover(&mut self, label: Option<&str>) {
        self.hovered = label.map(|label| self.button(label));
    }

    /// A walk that no frame was begun for.
    fn walk(&mut self, registry: &WgpuRendererRegistry) -> Walk {
        let offsets = HashMap::new();
        let text_system = BitmapTextSystem::new();
        let options = WalkOptions {
            viewport: Size::new(800., 600.),
            theme: WgpuTheme::light(),
            text_system: &text_system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.,
            scroll_offsets: &offsets,
            hovered_node: self.hovered,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let (_, stats) =
            walk_app_tree_cached(self.core.tree(), registry, &options, &mut self.cache)
                .expect("walk");
        let mut probe = registry.motion_probe.borrow_mut();
        Walk {
            walked: stats.walked,
            reused: stats.reused,
            got: std::mem::take(&mut probe.as_mut().expect("a probe").got),
        }
    }

    fn frame(&mut self, registry: &WgpuRendererRegistry, millis: u64) -> Walk {
        registry.begin_frame(Duration::from_millis(millis));
        let walk = self.walk(registry);
        registry.commit_frame();
        walk
    }
}

impl Walk {
    fn of(&self, node: NodeId) -> Option<f32> {
        self.got
            .iter()
            .find(|(found, _)| *found == node)
            .map(|&(_, value)| value)
    }
}

fn replayed(walk: &Walk) {
    assert_eq!((walk.walked, &walk.got[..]), (0, &[][..]), "{walk:?}");
}

#[test]
fn a_settled_value_is_replayed_and_a_moving_one_is_walked() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    let (a, b) = (page.button("a"), page.button("b"));
    let first = page.frame(&registry, 0);
    assert_eq!((first.walked, first.reused), (4, 0));
    let still = page.frame(&registry, 10);
    assert_eq!((still.walked, still.reused), (0, 2));
    replayed(&still);
    assert!(!registry.motion_running());
    // The value from before the replayed frame is where the move starts.
    page.hover(Some("a"));
    let start = page.frame(&registry, 1000);
    assert_eq!((start.walked, start.reused), (2, 1));
    assert_eq!((start.of(a), start.of(b)), (Some(0.), None));
    assert!(registry.motion_running());
    let middle = page.frame(&registry, 1075);
    assert_eq!((middle.walked, middle.reused), (2, 1));
    assert_eq!(middle.of(a), Some(halfway()));
    let end = page.frame(&registry, 1150);
    assert_eq!((end.walked, end.reused), (2, 1));
    assert_eq!(end.of(a), Some(1.));
    assert!(!registry.motion_running());
    let after = page.frame(&registry, 1160);
    assert_eq!((after.walked, after.reused), (0, 2));
    replayed(&after);
}

#[test]
fn a_channel_that_does_not_opt_in_is_walked_every_frame() {
    let _lock = preference();
    let registry = registry(false);
    let mut page = Page::apart();
    page.frame(&registry, 0);
    for millis in [10, 20] {
        let walk = page.frame(&registry, millis);
        assert_eq!((walk.walked, walk.reused, walk.got.len()), (4, 0, 2));
    }
}

#[test]
fn opting_in_and_out_keeps_the_value_shown() {
    let _lock = preference();
    let registry = registry(false);
    let opt = |replayable| {
        let mut probe = registry.motion_probe.borrow_mut();
        probe.as_mut().expect("a probe").replayable = replayable;
    };
    let mut page = Page::apart();
    let a = page.button("a");
    page.frame(&registry, 0);
    opt(true);
    page.hover(Some("a"));
    assert_eq!(page.frame(&registry, 1000).of(a), Some(0.));
    assert!(registry.motion_running());
    page.frame(&registry, 1150);
    opt(false);
    page.hover(None);
    assert_eq!(page.frame(&registry, 2000).of(a), Some(1.));
    assert!(registry.motion_running());
}

#[test]
fn a_removed_node_leaves_no_value_behind() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::together();
    let (a, b) = (page.button("a"), page.button("b"));
    page.frame(&registry, 0);
    replayed(&page.frame(&registry, 10));
    page.core.tree_mut().remove_node(a);
    page.frame(&registry, 20);
    assert_eq!(registry.transitions.borrow().shown_nodes(), [b]);
    replayed(&page.frame(&registry, 30));
    assert_eq!(registry.transitions.borrow().shown_nodes(), [b]);
}

#[test]
fn a_replay_inside_a_walked_parent_stays_in_its_entry() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::together();
    let a = page.button("a");
    page.frame(&registry, 0);
    page.hover(Some("b"));
    let start = page.frame(&registry, 1000);
    assert_eq!((start.of(a), start.reused), (None, 1));
    page.frame(&registry, 1150);
    replayed(&page.frame(&registry, 1160));
    page.hover(Some("a"));
    assert_eq!(page.frame(&registry, 2000).of(a), Some(0.));
}

#[test]
fn a_walk_that_did_not_show_does_not_skip_a_move() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    let a = page.button("a");
    page.frame(&registry, 0);
    page.hover(Some("a"));
    assert_eq!(page.walk(&registry).of(a), Some(1.));
    assert_eq!(page.frame(&registry, 1000).of(a), Some(0.));
    assert!(registry.motion_running());
}

#[test]
fn walks_without_frames_reuse_too() {
    let registry = registry(true);
    let mut page = Page::apart();
    page.walk(&registry);
    for _ in 0..2 {
        let walk = page.walk(&registry);
        assert_eq!((walk.walked, walk.reused), (0, 2));
    }
    assert_eq!(registry.transitions.borrow().mark(), 2);
}

#[test]
fn the_same_frame_walked_again_still_moves() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    let a = page.button("a");
    page.frame(&registry, 0);
    page.hover(Some("a"));
    registry.begin_frame(Duration::from_millis(1000));
    page.walk(&registry);
    registry.begin_frame(Duration::from_millis(1000));
    let again = page.walk(&registry);
    registry.commit_frame();
    assert_eq!(again.of(a), Some(0.));
    assert_eq!(page.frame(&registry, 1075).of(a), Some(halfway()));
}

#[test]
fn a_finished_move_does_not_play_again_on_a_clock_that_starts_again() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    page.frame(&registry, 0);
    page.hover(Some("a"));
    page.frame(&registry, 1000);
    page.frame(&registry, 1150);
    replayed(&page.frame(&registry, 5));
    assert!(!registry.motion_running());
}

#[test]
fn reduced_motion_between_frames_ends_the_move_and_the_next_one_moves() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    let a = page.button("a");
    page.frame(&registry, 0);
    page.hover(Some("a"));
    page.frame(&registry, 1000);
    set_reduced_motion(true);
    let ended = page.frame(&registry, 1010);
    let still = page.frame(&registry, 1020);
    set_reduced_motion(false);
    assert_eq!(ended.of(a), Some(1.));
    replayed(&still);
    replayed(&page.frame(&registry, 1030));
    page.hover(None);
    assert_eq!(page.frame(&registry, 2000).of(a), Some(1.));
    assert!(registry.motion_running());
}

#[test]
fn a_replay_after_the_motion_was_settled_keeps_the_value() {
    let _lock = preference();
    let registry = registry(true);
    let mut page = Page::apart();
    let a = page.button("a");
    page.frame(&registry, 0);
    registry.settle_motion();
    replayed(&page.frame(&registry, 10));
    page.hover(Some("a"));
    assert_eq!(page.frame(&registry, 1000).of(a), Some(0.));
}

#[test]
fn two_trees_on_one_registry_each_move_from_their_own_value() {
    let _lock = preference();
    let registry = registry(true);
    let (mut first, mut second) = (Page::apart(), Page::apart());
    first.frame(&registry, 0);
    second.frame(&registry, 10);
    replayed(&first.frame(&registry, 20));
    replayed(&second.frame(&registry, 30));
    replayed(&first.frame(&registry, 40));
    first.hover(Some("a"));
    let a = first.button("a");
    assert_eq!(first.frame(&registry, 1000).of(a), Some(0.));
    // A cache handed to another tree is not replayed for it.
    let mut other = Page::apart();
    other.cache = second.cache;
    let walk = other.frame(&registry, 1010);
    assert_eq!(walk.got.len(), 2, "{walk:?}");
}
