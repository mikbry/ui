//! The actions and the ring of an Input Group on the canvas.

use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::components::{
    Button, ButtonIconPosition, ButtonSize, InputGroup, InputGroupAlign, Mikui, TextField,
};
use mikui_runtime::{ButtonVariant, NodeKind};
use mikui_text::CompositeTextSystem;

use super::{walk_app_tree_cached_with_capabilities, WalkCache, WalkOptions, WalkOutput};
use crate::theme::WgpuTheme;
use crate::types::{Color, Primitive, Quad, Size};
use crate::{BlendSpace, WgpuRendererRegistry};

const MARK: &str =
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5 12h14"/></svg>"#;
const LATO: &[u8] = include_bytes!("../../../text/tests/fixtures/lato/Lato-Regular.ttf");

fn walk(core: &Mikui, focus_ring_fade_delta: f32) -> WalkOutput {
    let mut system = CompositeTextSystem::new();
    let font = system.register_sfnt_face(Arc::from(LATO), 0).unwrap();
    let offsets = HashMap::new();
    let options = WalkOptions {
        viewport: Size::new(320.0, 200.0),
        theme: WgpuTheme::default(),
        text_system: &system,
        slug_font_id: Some(font),
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    walk_app_tree_cached_with_capabilities(
        core.tree(),
        &WgpuRendererRegistry::with_defaults(),
        &options,
        &mut WalkCache::default(),
        true,
    )
    .unwrap()
    .0
}

fn quads(out: &WalkOutput) -> impl Iterator<Item = &Quad> {
    out.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some(quad),
        _ => None,
    })
}

fn xs() -> Button {
    Button::new("Go")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Xs)
}

/// The width and the corner of the 24 px box.
fn small_box(core: Mikui) -> (f32, f32) {
    let out = walk(&core, 1.0);
    let quad = quads(&out).find(|q| q.rect.size.height == 24.0).unwrap();
    (quad.rect.size.width, quad.corner_radii.top_left)
}

#[test]
fn a_nova_group_gives_its_xs_action_its_own_measures() {
    let group = || InputGroup::new(TextField::new("")).action(InputGroupAlign::InlineEnd, xs());
    // The row's size in another group is the label at 14 px and 16 px.
    let (plain, _) = small_box(Mikui::new().child(group()));
    let core = Mikui::new().child(group().nova());
    let (nova, corner) = small_box(Mikui::new().child(group().nova()));
    // 6 px of padding at each side and the border.
    assert!((plain - nova - 2.0).abs() < 0.01, "{plain} and {nova}");
    let theme = WgpuTheme::default();
    assert_eq!(corner, theme.tokens.spacing.radius_relaxed - 3.0);
    let out = walk(&core, 1.0);
    let label = out.scene.primitives.iter().find_map(|p| match p {
        Primitive::Text(text) if text.content == "Go" => Some(text.style),
        _ => None,
    });
    let label = label.expect("the label");
    assert_eq!((label.font_size_px, label.line_height_px), (14.0, 20.0));
    // An icon adds its 14 px, a 4 px gap and 2 px of padding on its side.
    for side in [ButtonIconPosition::Start, ButtonIconPosition::End] {
        let mark = mikui_svg::parse_svg(MARK).expect("a valid mark");
        let group = InputGroup::new(TextField::new(""))
            .action(InputGroupAlign::InlineEnd, xs().icon(side, mark))
            .nova();
        let (marked, _) = small_box(Mikui::new().child(group));
        assert!((marked - nova - 20.0).abs() < 0.01, "{marked} and {nova}");
    }
}

/// The paint of the group's ring, with the focus taken or not.
fn group_ring(action: bool, editor: bool, focused: bool, delta: f32) -> Option<Color> {
    let group = InputGroup::new(TextField::new("").invalid(editor))
        .action(InputGroupAlign::InlineEnd, xs().invalid(action))
        .nova();
    let mut core = Mikui::new().child(group);
    if focused {
        let id = core
            .tree()
            .nodes()
            .find(|n| matches!(n.kind, NodeKind::TextField(_)))
            .unwrap()
            .id;
        core.tree_mut().focus_text_field(id);
    }
    let out = walk(&core, delta);
    // The group's box is the first one of its height; the ring is 3 px out.
    let group = quads(&out).find(|q| q.rect.size.height == 32.0).unwrap();
    let outer = group.rect.expand(3.0);
    let ring = quads(&out).find(|q| q.rect == outer);
    ring.map(|q| q.stroke.unwrap().color)
}

#[test]
fn an_invalid_group_keeps_its_ring_and_a_valid_one_fades_it_in() {
    let _lock = crate::transitions::tests::preference();
    for (action, editor) in [(true, false), (false, true)] {
        let rest = group_ring(action, editor, false, 1.0).expect("a ring at rest");
        assert!(rest.a > 0.0);
        for delta in [0.0, 1.0] {
            let focused = group_ring(action, editor, true, delta).expect("a ring with the focus");
            assert_eq!(
                focused, rest,
                "action {action} editor {editor} delta {delta}"
            );
        }
    }
    assert_eq!(group_ring(false, false, false, 1.0), None);
    let start = group_ring(false, false, true, 0.0).map_or(0.0, |ring| ring.a);
    let end = group_ring(false, false, true, 1.0).expect("a focused ring");
    assert_eq!(start, 0.0);
    assert!(end.a > 0.0);
}

/// The row once took the label alone, and the icon hung over the edge.
#[test]
fn an_action_of_another_size_has_room_for_its_icon() {
    let sm = || {
        Button::new("Go")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Sm)
    };
    let mark = || mikui_svg::parse_svg(MARK).expect("a valid mark");
    for side in [ButtonIconPosition::Start, ButtonIconPosition::End] {
        let group = InputGroup::new(TextField::new(""))
            .action(InputGroupAlign::InlineEnd, sm().icon(side, mark()));
        let (inside, _) = small_box(Mikui::new().child(group));
        let out = walk(&Mikui::new().child(sm().icon(side, mark())), 1.0);
        let alone = quads(&out).next().unwrap().rect.size.width;
        assert_eq!(inside, alone, "{side:?}");
    }
}
