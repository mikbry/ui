//! The canvas's measured Badge.

use std::collections::HashMap;
use std::time::Duration;

use mikui_core::components::{Badge, ButtonIconPosition, Mikui, View};
use mikui_runtime::{NodeId, NodeKind};
use mikui_text::{layout_width_px, CompositeTextSystem, FontId};

use crate::components::{measure_label_width, BlendSpace};
use crate::theme::button_paint_tests::chevron;
use crate::theme::WgpuTheme;
use crate::types::{Primitive, Rect, Size, Text};
use crate::walker::{walk_app_tree_cached, WalkCache, WalkOptions, WalkOutput, WalkStats};
use crate::WgpuRendererRegistry;

/// A face whose advances are fractions of a pixel.
fn faces() -> (CompositeTextSystem, FontId) {
    let bytes: &[u8] = include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf");
    let mut system = CompositeTextSystem::new();
    let font = system
        .register_sfnt_face(bytes.to_vec().into(), 0)
        .expect("Lato registers");
    (system, font)
}

struct Page {
    /// Boxed: as in a host, the tree stays where it is while the cache lives.
    core: Box<Mikui>,
    registry: WgpuRendererRegistry,
    cache: WalkCache,
    text_system: CompositeTextSystem,
    font: FontId,
    theme: WgpuTheme,
    space: BlendSpace,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
}

impl Page {
    fn new(view: View) -> Self {
        let (text_system, font) = faces();
        Self {
            core: Box::new(Mikui::new().child(view)),
            registry: WgpuRendererRegistry::with_defaults(),
            cache: WalkCache::new(),
            text_system,
            font,
            theme: WgpuTheme::dark(),
            space: BlendSpace::Linear,
            hovered: None,
            focused: None,
        }
    }

    fn badges(&self) -> Vec<NodeId> {
        let nodes = self.core.tree().nodes().filter(
            |node| matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "badge"),
        );
        nodes.map(|node| node.id).collect()
    }

    fn options(&self) -> WalkOptions<'_> {
        static OFFSETS: std::sync::OnceLock<HashMap<NodeId, f32>> = std::sync::OnceLock::new();
        WalkOptions {
            viewport: Size::new(800., 600.),
            theme: self.theme,
            text_system: &self.text_system,
            slug_font_id: Some(self.font),
            slug_font_id_bold: Some(self.font),
            slug_font_id_medium: Some(self.font),
            caret_visible: true,
            focus_ring_fade_delta: 1.,
            scroll_offsets: OFFSETS.get_or_init(HashMap::new),
            hovered_node: self.hovered,
            armed_node: None,
            focused_node: self.focused,
            root_backdrop: None,
            blend_space: self.space,
        }
    }

    fn walk(&mut self) -> (WalkOutput, WalkStats) {
        let mut cache = std::mem::take(&mut self.cache);
        let walked = walk_app_tree_cached(
            self.core.tree(),
            &self.registry,
            &self.options(),
            &mut cache,
        );
        self.cache = cache;
        walked.expect("walk")
    }

    fn frame(&mut self, millis: u64) -> WalkOutput {
        self.registry.begin_frame(Duration::from_millis(millis));
        let output = self.walk().0;
        self.registry.commit_frame();
        output
    }

    /// The same state, walked by a host that has no motion and no cache.
    fn settled(&self) -> WalkOutput {
        let registry = WgpuRendererRegistry::with_defaults();
        walk_app_tree_cached(
            self.core.tree(),
            &registry,
            &self.options(),
            &mut WalkCache::new(),
        )
        .expect("walk")
        .0
    }

    fn width(&self, label: &str) -> f32 {
        measure_label_width(&self.text_system, self.font, 12., 16., label)
    }
}

fn place(output: &WalkOutput, node: NodeId) -> Rect {
    let found = output.layouts.iter().find(|layout| layout.node == node);
    found.expect("a place").rect
}

fn text<'a>(output: &'a WalkOutput, content: &str) -> &'a Text {
    let found = output.scene.primitives.iter().find_map(|p| match p {
        Primitive::Text(text) if text.content == content => Some(text),
        _ => None,
    });
    found.expect("the label")
}

fn row(badges: impl IntoIterator<Item = Badge>) -> View {
    let row = View::new().class("flex flex-row items-center gap-2");
    badges.into_iter().fold(row, View::child)
}

#[test]
fn a_badge_is_as_wide_as_its_label_and_chrome() {
    let labels = ["Badge", "Secondary", "Destructive", "Outline"];
    let mut page = Page::new(row(labels.map(|label| Badge::new(label).nova())));
    let output = page.frame(0);
    let recipe = mikui_style::badge::badge();
    let chrome = (recipe.inset(false) * 2) as f32;
    let mut next = None;
    for (label, node) in labels.into_iter().zip(page.badges()) {
        let rect = place(&output, node);
        // A browser's layout unit is 1/64 px, rounded up.
        let wanted = layout_width_px(page.width(label)) + chrome;
        assert!(
            (rect.size.width - wanted).abs() < 1e-3,
            "{label}: {rect:?}, wanted {wanted}"
        );
        if let Some(x) = next {
            assert!((rect.origin.x - x as f32).abs() < 1e-3, "{label}: {rect:?}");
        }
        next = Some(rect.width_end() + 8.);
    }
}

#[test]
fn no_label_is_narrower_than_itself() {
    let letters = "AVTWaifjlmnoy .-0123456789";
    let labels: Vec<String> = (1..=letters.len())
        .flat_map(|end| {
            (0..end)
                .step_by(3)
                .map(move |from| letters[from..end].to_owned())
        })
        .collect();
    for adorned in [false, true] {
        for chunk in labels.chunks(8) {
            let badges = chunk.iter().map(|label| {
                let badge = Badge::new(label.clone()).nova();
                if adorned {
                    badge.icon(ButtonIconPosition::Start, chevron())
                } else {
                    badge
                }
            });
            let mut page = Page::new(View::new().child(row(badges)));
            let output = page.frame(0);
            for label in chunk {
                let given = text(&output, label).rect.size.width;
                assert!(
                    given >= page.width(label),
                    "{label:?}: {given} < {}",
                    page.width(label)
                );
            }
        }
    }
}
