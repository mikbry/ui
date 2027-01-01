//! Balanced lines, and the Alert Dialog's layout, link and outline.
use std::{
    cell::Cell,
    collections::HashMap,
    num::NonZeroU16,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

use mikui_core::components::{
    alert_dialog, icon, overlay, AlertDialog, AlertDialogSize, Button, Component, Drawer, Icon,
    IconLabel, Mikui, Text, View,
};
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::element::{BalancedText, LineClamp, Paragraph};
use mikui_text::{
    CompositeTextSystem, FontId, FontQuery, FontRegistryRevision, GlyphCacheKey, GlyphImage,
    LayoutRun, LayoutSpec, TextError, TextSystem,
};

use crate::{
    balance::counter::LAYOUTS,
    bridge::WgpuRendererRegistry,
    scene::Primitive,
    theme::WgpuTheme,
    types::{Point, Rect, Size, TextAlign},
    walker::{
        debug_text_lines, walk_app_tree, walk_app_tree_cached, walk_app_tree_windowed_with_focus,
        WalkCache, WalkOptions, WalkOutput,
    },
    BlendSpace,
};

const LONG: &str = "This action cannot be undone. This will permanently delete \
                    your account from our servers.";

fn system() -> (CompositeTextSystem, FontId) {
    let mut system = CompositeTextSystem::new();
    let face = system
        .register_sfnt_face(
            Arc::from(include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice()),
            0,
        )
        .unwrap();
    (system, face)
}

fn options<'a>(
    width: f32,
    system: &'a dyn TextSystem,
    face: FontId,
    scroll_offsets: &'a HashMap<NodeId, f32>,
) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(width, 800.0),
        theme: WgpuTheme::default(),
        text_system: system,
        slug_font_id: Some(face),
        slug_font_id_bold: Some(face),
        slug_font_id_medium: Some(face),
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    }
}

fn walk(tree: &AppTree, width: f32, system: &dyn TextSystem, face: FontId) -> WalkOutput {
    let offsets = HashMap::new();
    walk_app_tree(
        tree,
        &WgpuRendererRegistry::with_defaults(),
        &options(width, system, face, &offsets),
    )
    .unwrap()
}

fn mount(content: impl Component + 'static) -> (AppTree, NodeId) {
    let (tree, _) = Mikui::new().child(content).into_parts();
    let id = tree.get(tree.root()).unwrap().children[0];
    (tree, id)
}

struct Painted {
    lines: Vec<(String, f32, f32)>,
    align: TextAlign,
}

/// The first painted `Text` holding `content`, and its lines.
fn painted(out: &WalkOutput, content: &str, system: &dyn TextSystem, face: FontId) -> Painted {
    let text = out
        .scene
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            Primitive::Text(text) if text.content == content => Some(text),
            _ => None,
        })
        .expect("painted text");
    Painted {
        lines: debug_text_lines(text, system, [Some(face); 3]),
        align: text.style.align,
    }
}

fn rect_of(out: &WalkOutput, id: NodeId) -> Rect {
    out.layouts
        .iter()
        .find(|layout| layout.node == id)
        .expect("laid out")
        .rect
}

/// A lone text, walked with `set` applied to its node.
fn lone(
    content: &str,
    class: &str,
    width: f32,
    set: impl FnOnce(&mut AppTree, NodeId),
) -> (Painted, Rect) {
    let (mut tree, id) = mount(Text::new(content).class(class));
    set(&mut tree, id);
    let (system, face) = system();
    let out = walk(&tree, width, &system, face);
    (painted(&out, content, &system, face), rect_of(&out, id))
}

fn words(lines: &[(String, f32, f32)]) -> Vec<&str> {
    lines.iter().map(|line| line.0.trim_end()).collect()
}

fn always(tree: &mut AppTree, id: NodeId) {
    tree.set_presentation(id, BalancedText::ALWAYS);
}

fn widest(lines: &[(String, f32, f32)]) -> f32 {
    lines.iter().map(|line| line.2 - line.1).fold(0.0, f32::max)
}

#[test]
fn balanced_lines_keep_the_count_and_the_box_at_the_narrowest_width() {
    let (greedy, greedy_box) = lone(LONG, "text-sm", 300.0, |_, _| {});
    let (balanced, balanced_box) = lone(LONG, "text-sm", 300.0, always);
    assert_eq!(greedy_box, balanced_box);
    assert!(greedy.lines.len() >= 2);
    assert_eq!(greedy.lines.len(), balanced.lines.len());
    assert_ne!(words(&greedy.lines), words(&balanced.lines));
    assert!(widest(&balanced.lines) < widest(&greedy.lines));
    // A pixel narrower than the widest balanced line takes one more line.
    let (system, face) = system();
    let narrower = LayoutSpec {
        font_id: face,
        font_size_px: 14.0,
        line_height_px: 20.0,
        ..Default::default()
    };
    let runs = system.layout(LONG, &narrower, Some(widest(&balanced.lines) - 1.0));
    assert!(crate::balance::line_count(&runs) > balanced.lines.len());
    // `Paragraph::balance` asks for the same lines.
    let (paragraph, _) = lone(LONG, "text-sm", 300.0, |tree, id| {
        tree.set_presentation(
            id,
            Paragraph {
                line_height_em: 20.0 / 14.0,
                balance: true,
            },
        );
    });
    assert_eq!(words(&paragraph.lines), words(&balanced.lines));
}

#[test]
fn balanced_lines_are_centred_in_the_full_width() {
    let (text, bounds) = lone(LONG, "text-sm text-center", 300.0, always);
    assert_eq!(text.align, TextAlign::Center);
    for (line, left, right) in &text.lines {
        // A line's trailing space takes part in its alignment.
        let found = (left + right) * 0.5;
        assert!((found - bounds.origin.x - 150.0).abs() <= 2.5, "{line:?}");
    }
}

#[test]
fn a_right_to_left_text_balances_from_the_right() {
    let arabic = "لا يمكن التراجع عن هذا الإجراء وسيؤدي إلى حذف حسابك نهائيًا من خوادمنا \
                  وإزالة جميع بياناتك المرتبطة به";
    let mut system = CompositeTextSystem::new();
    let face = system
        .register_sfnt_face(
            Arc::from(
                include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf").as_slice(),
            ),
            0,
        )
        .unwrap();
    let run = |balanced: bool| {
        let (mut tree, view) = mount(View::new().child(Text::new(arabic).class("text-sm")));
        let id = tree.get(view).unwrap().children[0];
        assert!(tree.set_direction(view, Some(mikui_runtime::Direction::Rtl)));
        if balanced {
            always(&mut tree, id);
        }
        let out = walk(&tree, 300.0, &system, face);
        (painted(&out, arabic, &system, face), rect_of(&out, id))
    };
    let (greedy, _) = run(false);
    let (balanced, bounds) = run(true);
    assert!(greedy.lines.len() >= 2);
    assert_eq!(greedy.lines.len(), balanced.lines.len());
    assert!(widest(&balanced.lines) < widest(&greedy.lines));
    for (line, _, right) in &balanced.lines {
        let edge = bounds.origin.x + bounds.size.width;
        assert!((edge - right).abs() <= 4.0, "{line:?} {right} {edge}");
    }
}

#[test]
fn one_line_long_texts_and_clamped_overflow_stay_greedy() {
    let same = |content: &str, width: f32, set: &dyn Fn(&mut AppTree, NodeId)| {
        let (greedy, _) = lone(content, "text-sm", width, set);
        let (balanced, _) = lone(content, "text-sm", width, |tree, id| {
            set(tree, id);
            always(tree, id);
        });
        assert_eq!(greedy.lines, balanced.lines, "{content}");
        greedy.lines.len()
    };
    assert_eq!(same("One line.", 300.0, &|_, _| {}), 1);
    let long = [LONG; 4].join(" ");
    assert!(same(&long, 300.0, &|_, _| {}) > BalancedText::MAX_LINES);
    let clamp = |tree: &mut AppTree, id| {
        tree.set_presentation(id, LineClamp(NonZeroU16::new(1).unwrap()));
    };
    same(LONG, 300.0, &clamp);
}

#[test]
fn explicit_newlines_stay() {
    let content = format!("{LONG}\nLast line.");
    let (greedy, _) = lone(&content, "text-sm", 300.0, |_, _| {});
    let (balanced, _) = lone(&content, "text-sm", 300.0, always);
    assert_eq!(greedy.lines.len(), balanced.lines.len());
    assert_eq!(words(&balanced.lines).last(), Some(&"Last line."));
}

#[test]
fn balancing_below_a_width_stops_at_that_width() {
    let content = [LONG, LONG].join(" ");
    let run = |width: f32, balanced: Option<BalancedText>| {
        lone(&content, "text-sm", width, |tree, id| {
            if let Some(balanced) = balanced {
                tree.set_presentation(id, balanced);
            }
        })
        .0
        .lines
    };
    assert_ne!(
        run(767.0, Some(BalancedText::BELOW_MD)),
        run(767.0, None),
        "balanced below 768"
    );
    assert_eq!(
        run(768.0, Some(BalancedText::BELOW_MD)),
        run(768.0, None),
        "greedy from 768"
    );
}

#[test]
fn rich_text_is_balanced_too() {
    let markup = format!("<b>Warning.</b> {LONG}");
    let lines = |balanced: bool| {
        let (mut tree, id) = mount(Text::from_markup(&markup).class("text-sm"));
        if balanced {
            always(&mut tree, id);
        }
        let (system, face) = system();
        let out = walk(&tree, 300.0, &system, face);
        let mut lines: Vec<(f32, f32)> = Vec::new();
        for primitive in &out.scene.primitives {
            if let Primitive::PositionedText { run, origin, .. } = primitive {
                let y = origin.y + run.line_y_baseline_px;
                let right = origin.x
                    + run
                        .glyphs
                        .iter()
                        .map(|glyph| glyph.x_px + glyph.x_advance_px)
                        .fold(0.0, f32::max);
                match lines.iter_mut().find(|line| (line.0 - y).abs() < 1.0) {
                    Some(line) => line.1 = line.1.max(right),
                    None => lines.push((y, right)),
                }
            }
        }
        (
            lines.len(),
            lines.iter().map(|line| line.1).fold(0.0, f32::max),
        )
    };
    let (greedy, balanced) = (lines(false), lines(true));
    assert!(greedy.0 >= 2);
    assert_eq!(greedy.0, balanced.0);
    assert!(balanced.1 < greedy.1, "{balanced:?} {greedy:?}");
}

#[test]
fn balancing_does_not_split_a_word_with_a_hyphen() {
    let content = "Reads client-side-configuration now";
    for width in 150..260 {
        let (text, _) = lone(content, "text-sm", width as f32, always);
        let (greedy, _) = lone(content, "text-sm", width as f32, |_, _| {});
        let whole = |lines: &[(String, f32, f32)]| {
            lines
                .iter()
                .any(|line| line.0.contains("client-side-configuration"))
        };
        assert_eq!(whole(&text.lines), whole(&greedy.lines), "{width}");
    }
}

#[test]
fn a_drawer_stays_in_the_visible_viewport_and_a_dialog_in_its_own() {
    let full = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 800.0));
    let visible = Rect::new(Point::new(0.0, 100.0), Size::new(500.0, 400.0));
    let walk = |tree: &mut AppTree, visible: Rect| {
        let (system, face) = system();
        let offsets = HashMap::new();
        walk_app_tree_windowed_with_focus(
            tree,
            &WgpuRendererRegistry::with_defaults(),
            &options(500.0, &system, face, &offsets),
            None,
            visible,
            Some(full),
            false,
            None,
            None,
            None,
            None,
        )
        .unwrap()
        .0
    };
    let (mut tree, root) = mount(Drawer::new(Button::new("Open"), "Move").child(Text::new("Body")));
    let (trigger, panel) = overlay::parts(&tree, root).unwrap();
    let bounds = overlay::Bounds {
        x: visible.origin.x,
        y: visible.origin.y,
        width: visible.size.width,
        height: visible.size.height,
    };
    assert!(overlay::activate(&mut tree, trigger, bounds).is_some());
    let painted = rect_of(&walk(&mut tree, visible), panel);
    // As the renderer does after a frame: the panel is as high as its content.
    assert!(overlay::record_extent(
        &mut tree,
        panel,
        painted.size.height
    ));
    let input = overlay::layers(&tree, bounds)[0].rect;
    assert_eq!(painted.origin, Point::new(input.x, input.y));
    assert_eq!(painted.size, Size::new(input.width, input.height));

    let (mut tree, _) = Mikui::new()
        .child(View::new().child(AlertDialog::new("Delete").size(AlertDialogSize::Default)))
        .into_parts();
    let trigger = alert_trigger(&tree);
    assert!(alert_dialog::open_alert_dialog(&mut tree, trigger));
    let wrapper = tree.get(trigger).unwrap().parent.unwrap();
    let panel = tree.get(wrapper).unwrap().children[1];
    let painted = rect_of(&walk(&mut tree, visible), panel);
    assert!((painted.center().y - 400.0).abs() <= 1.0, "{painted:?}");
    // Out of sight there, it goes to the middle of the part that is seen.
    let top = Rect::new(Point::new(0.0, 0.0), Size::new(500.0, 300.0));
    let painted = rect_of(&walk(&mut tree, top), panel);
    assert!((painted.center().y - 150.0).abs() <= 1.0, "{painted:?}");
}

/// A text system that counts the layouts asked of it.
struct Counting {
    inner: CompositeTextSystem,
    layouts: AtomicUsize,
}

impl TextSystem for Counting {
    fn font_registry_revision(&self) -> Option<FontRegistryRevision> {
        self.inner.font_registry_revision()
    }
    fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
        self.inner.resolve_font(query)
    }
    fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError> {
        self.inner.register_font_bytes(bytes, index)
    }
    fn layout(&self, text: &str, spec: &LayoutSpec, max_width_px: Option<f32>) -> Vec<LayoutRun> {
        self.layouts.fetch_add(1, Ordering::Relaxed);
        self.inner.layout(text, spec, max_width_px)
    }
    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        self.inner.rasterize(key)
    }
    fn families(&self) -> Vec<String> {
        self.inner.families()
    }
}

#[test]
fn a_cached_frame_lays_out_no_more_than_a_greedy_one() {
    // A width no other test uses, so the first walk searches.
    const WIDTH: f32 = 287.0;
    let (inner, face) = system();
    let system = Counting {
        inner,
        layouts: AtomicUsize::new(0),
    };
    let offsets = HashMap::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let options = options(WIDTH, &system, face, &offsets);
    let (mut tree, id) = mount(Text::new(LONG).class("text-sm"));
    let frame = |tree: &AppTree| {
        let start = system.layouts.load(Ordering::Relaxed);
        let out = walk_app_tree(tree, &registry, &options).unwrap();
        (out, system.layouts.load(Ordering::Relaxed) - start)
    };
    let (_, greedy) = frame(&tree);
    always(&mut tree, id);
    let searches = || LAYOUTS.with(Cell::get);
    let start = searches();
    let (first, cold) = frame(&tree);
    let searched = searches() - start;
    let (second, warm) = frame(&tree);
    assert!((2..=14).contains(&searched), "{searched}");
    assert_eq!(cold, greedy + searched);
    assert_eq!(warm, greedy, "balancing adds no layout to a cached frame");
    assert_eq!(
        searches() - start,
        searched,
        "a cached frame searches nothing"
    );
    assert_eq!(first.scene.primitives, second.scene.primitives);
    // A walk that replays cached subtrees paints the same.
    let mut cache = WalkCache::new();
    for _ in 0..2 {
        let (cached, _) = walk_app_tree_cached(&tree, &registry, &options, &mut cache).unwrap();
        assert_eq!(cached.scene.primitives, second.scene.primitives);
    }
    eprintln!("layouts: greedy {greedy}, first balanced {cold}, cached {warm}");
}

/// An open Alert Dialog and the parts of its panel.
struct Dialog {
    out: WalkOutput,
    panel: Rect,
    title: Rect,
    description: Rect,
    media: Option<Rect>,
    icon: Option<Rect>,
    cancel: Rect,
    action: Rect,
    link: Option<Rect>,
    system: CompositeTextSystem,
    face: FontId,
}

fn dialog(component: AlertDialog, width: f32, rtl: bool) -> Dialog {
    let (mut tree, _) = Mikui::new()
        .child(View::new().child(component.title("Delete?").description(LONG)))
        .into_parts();
    open(&mut tree, width, rtl)
}

fn alert_trigger(tree: &AppTree) -> NodeId {
    tree.nodes()
        .find_map(|node| {
            matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "alert_dialog_trigger")
                .then_some(node.id)
        })
        .unwrap()
}

fn open(tree: &mut AppTree, width: f32, rtl: bool) -> Dialog {
    let trigger = alert_trigger(tree);
    if rtl {
        let view = tree.get(tree.root()).unwrap().children[0];
        assert!(tree.set_direction(view, Some(mikui_runtime::Direction::Rtl)));
    }
    assert!(alert_dialog::open_alert_dialog(tree, trigger));
    let (system, face) = system();
    let out = walk(tree, width, &system, face);
    let wrapper = tree.get(trigger).unwrap().parent.unwrap();
    let panel = tree.get(wrapper).unwrap().children[1];
    let children = tree.get(panel).unwrap().children.clone();
    let media = children
        .iter()
        .copied()
        .skip(2)
        .find(|&id| matches!(tree.get(id).unwrap().kind, NodeKind::View(_)));
    let icon = media.and_then(|id| tree.get(id).unwrap().children.first().copied());
    Dialog {
        panel: rect_of(&out, panel),
        title: rect_of(&out, children[0]),
        description: rect_of(&out, children[1]),
        media: media.map(|id| rect_of(&out, id)),
        icon: icon.map(|id| rect_of(&out, id)),
        cancel: rect_of(&out, alert_dialog::cancel_button_id(tree, trigger).unwrap()),
        action: rect_of(&out, alert_dialog::action_button_id(tree, trigger).unwrap()),
        link: alert_dialog::description_link_id(tree, trigger).map(|id| rect_of(&out, id)),
        out,
        system,
        face,
    }
}

/// `rect` from the panel's start edge: its left in left-to-right, its right
/// in right-to-left.
fn start(panel: Rect, rect: Rect, rtl: bool) -> [f32; 4] {
    let x = rect.origin.x - panel.origin.x;
    let x = if rtl {
        panel.size.width - x - rect.size.width
    } else {
        x
    };
    [
        x,
        rect.origin.y - panel.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

/// A dialog with the shared panel, which a size asks for.
fn sized() -> AlertDialog {
    AlertDialog::new("Delete").size(AlertDialogSize::Default)
}

/// Layout keeps a fraction of a pixel of slack in a text's width.
fn near(found: [f32; 4], expected: [f32; 4]) {
    assert!(
        found
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 0.1),
        "{found:?} {expected:?}"
    );
}

fn media_dialog() -> AlertDialog {
    let check = icon::fixture::check_document();
    sized().media(Icon::from_document(check, IconLabel::Decorative))
}

#[test]
fn from_640_px_the_header_is_at_the_start_and_the_buttons_in_a_row_at_the_end() {
    for rtl in [false, true] {
        let plain = dialog(sized(), 700.0, rtl);
        let at = |rect| start(plain.panel, rect, rtl);
        assert_eq!(plain.panel.size.width, 384.0);
        near(at(plain.title), [16.0, 16.0, 352.0, 24.0]);
        let found = at(plain.description);
        near(found, [16.0, 46.0, 352.0, found[3]]);
        let footer = 46.0 + plain.description.size.height + 16.0;
        let (cancel, action) = (at(plain.cancel), at(plain.action));
        // The end side: Action last, Cancel 8 before it.
        assert_eq!(action[0] + action[2], 368.0, "rtl {rtl}");
        assert_eq!(cancel[0] + cancel[2] + 8.0, action[0]);
        assert_eq!((cancel[1], action[1]), (footer + 17.0, footer + 17.0));
        assert_eq!(plain.panel.size.height, footer + 1.0 + 16.0 + 32.0 + 16.0);

        let media = dialog(media_dialog(), 700.0, rtl);
        let at = |rect| start(media.panel, rect, rtl);
        assert_eq!(at(media.media.unwrap()), [16.0, 16.0, 40.0, 40.0]);
        assert_eq!(media.icon.unwrap().size, Size::new(24.0, 24.0));
        near(at(media.title), [72.0, 16.0, 296.0, 24.0]);
        let found = at(media.description);
        near(found, [72.0, 46.0, 296.0, found[3]]);
    }
}

#[test]
fn below_640_px_the_header_is_centred_and_the_buttons_stacked() {
    for rtl in [false, true] {
        for width in [420.0, 639.0] {
            let plain = dialog(sized(), width, rtl);
            let at = |rect| start(plain.panel, rect, rtl);
            assert_eq!(plain.panel.size.width, 320.0);
            near(at(plain.title), [16.0, 16.0, 288.0, 24.0]);
            let (cancel, action) = (at(plain.cancel), at(plain.action));
            assert_eq!([action[0], action[2], action[3]], [16.0, 288.0, 32.0]);
            assert_eq!([cancel[0], cancel[2], cancel[3]], [16.0, 288.0, 32.0]);
            assert_eq!(action[1] + 40.0, cancel[1]);

            let media = dialog(media_dialog(), width, rtl);
            let at = |rect| start(media.panel, rect, rtl);
            assert_eq!(at(media.media.unwrap()), [140.0, 16.0, 40.0, 40.0]);
            near(at(media.title), [16.0, 70.0, 288.0, 24.0]);
        }
        let small = dialog(sized().size(AlertDialogSize::Sm), 700.0, rtl);
        let at = |rect| start(small.panel, rect, rtl);
        assert_eq!(small.panel.size.width, 320.0);
        let (cancel, action) = (at(small.cancel), at(small.action));
        assert_eq!([cancel[0], cancel[2]], [16.0, 140.0], "rtl {rtl}");
        assert_eq!([action[0], action[2]], [164.0, 140.0]);
    }
}

#[test]
fn the_link_rectangle_is_on_its_word() {
    for (width, rtl) in [(420.0, false), (700.0, false), (420.0, true), (700.0, true)] {
        let (mut tree, _) = Mikui::new()
            .child(View::new().child(sized().title("Delete?").description_link(
                "This will delete the chat. View ",
                "Settings",
                "#",
                " to manage what is kept.",
            )))
            .into_parts();
        let dialog = open(&mut tree, width, rtl);
        let content = "This will delete the chat. View Settings to manage what is kept.";
        let text = dialog
            .out
            .scene
            .primitives
            .iter()
            .find_map(|primitive| match primitive {
                Primitive::Text(text) if text.content == content => Some(text.clone()),
                _ => None,
            })
            .unwrap();
        let fonts = [Some(dialog.face); 3];
        let lines = debug_text_lines(&text, &dialog.system, fonts);
        let (index, (line, left, _)) = lines
            .iter()
            .enumerate()
            .find(|(_, line)| line.0.contains("Settings"))
            .unwrap();
        let measure = |content: &str| {
            let mut probe = text.clone();
            probe.content = content.to_owned();
            probe.style.align = TextAlign::Start;
            probe.rect.size.width = 10_000.0;
            let lines = debug_text_lines(&probe, &dialog.system, fonts);
            lines[0].2 - lines[0].1
        };
        let end = line.find("Settings").unwrap() + "Settings".len();
        let right = left + measure(&line[..end]);
        let link = dialog.link.unwrap();
        let top = text.rect.origin.y + index as f32 * text.style.line_height_px;
        assert!(
            (link.size.width - measure("Settings")).abs() <= 1.0,
            "{link:?}"
        );
        assert!(
            (link.origin.x + link.size.width - right).abs() <= 1.0,
            "{width} rtl {rtl}: {link:?} {right}"
        );
        // The rectangle starts at the glyphs' ascent, inside the line.
        assert!((link.origin.y - top).abs() <= 2.5, "{link:?} {top}");
    }
}

#[test]
fn the_ring_is_outside_the_panel_and_painted_before_its_clip() {
    let dialog = dialog(sized(), 420.0, false);
    let primitives = &dialog.out.scene.primitives;
    let quad = |rect: Rect, radius: f32| {
        primitives
            .iter()
            .position(|primitive| {
                matches!(primitive, Primitive::Quad(quad)
                    if quad.rect == rect && quad.corner_radii.top_left == radius)
            })
            .expect("quad")
    };
    let panel = dialog.panel;
    let outer = Rect::new(
        crate::types::Point::new(panel.origin.x - 1.0, panel.origin.y - 1.0),
        Size::new(panel.size.width + 2.0, panel.size.height + 2.0),
    );
    let (ring, fill) = (quad(outer, 15.0), quad(panel, 14.0));
    assert!(ring < fill);
    assert!(primitives[ring..fill].iter().all(|primitive| !matches!(
        primitive,
        Primitive::PushClip(_) | Primitive::PushClipRounded { .. }
    )));
    assert!(matches!(&primitives[fill], Primitive::Quad(quad) if quad.stroke.is_none()));
}
