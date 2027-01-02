//! The horizontal axis of a `ScrollArea` through real walks. The numbers are
//! measured in the reference.

use std::collections::HashMap;

use mikui_core::components::{Button, Mikui, ScrollArea, Table, TableCell, TableRow, Text, View};
use mikui_runtime::view_geometry::{Frameless, Unbordered, ViewGeometry};
use mikui_runtime::{Direction, NodeId, NodeKind};
use mikui_text::BitmapTextSystem;

use super::{
    walk_app_tree_windowed_with_scroll_x, walk_app_tree_windowed_with_snapshot, WalkCache,
    WalkOptions, WalkOutput, WalkPaint,
};
use crate::bridge::WgpuRendererRegistry;
use crate::components::painted_scroll_bars;
use crate::theme::WgpuTheme;
use crate::types::{Point, Rect, Size};
use crate::BlendSpace;

fn options<'a>(
    text_system: &'a BitmapTextSystem,
    offsets: &'a HashMap<NodeId, f32>,
) -> WalkOptions<'a> {
    WalkOptions {
        viewport: Size::new(800., 600.),
        theme: WgpuTheme::default(),
        text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    }
}

/// Each bar as `(horizontal, track, thumb)`, from the area's corner.
type Bars = Vec<(bool, [f32; 4], [f32; 4])>;

fn walk(app: &mut Mikui, x: &[(NodeId, f32)], y: &[(NodeId, f32)]) -> (WalkOutput, Bars) {
    let text_system = BitmapTextSystem::new();
    let x: HashMap<_, _> = x.iter().copied().collect();
    let y: HashMap<_, _> = y.iter().copied().collect();
    let mut output = None;
    let painted = painted_scroll_bars(|| {
        output = Some(
            walk_app_tree_windowed_with_scroll_x(
                app.tree_mut(),
                &WgpuRendererRegistry::with_defaults(),
                &options(&text_system, &y),
                None,
                Rect::new(Point::new(0., 0.), Size::new(800., 600.)),
                None,
                false,
                None,
                None,
                None,
                None,
                Some(&x),
            )
            .expect("walk")
            .0,
        );
    });
    let output = output.unwrap();
    let area = rect_of(&output, areas(app)[0]);
    let relative = |r: Rect| {
        [
            r.origin.x - area.origin.x,
            r.origin.y - area.origin.y,
            r.size.width,
            r.size.height,
        ]
    };
    let bars = painted
        .iter()
        .map(|(across, bar)| (*across, relative(bar.track_rect), relative(bar.thumb_rect)))
        .collect();
    (output, bars)
}

fn areas(app: &Mikui) -> Vec<NodeId> {
    let tree = app.tree();
    let mut found = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let node = tree.get(id).unwrap();
        if matches!(node.kind, NodeKind::ScrollArea(_)) {
            found.push(id);
        }
        pending.extend(node.children.iter().rev());
    }
    found
}

fn rect_of(output: &WalkOutput, id: NodeId) -> Rect {
    output.layouts.iter().find(|l| l.node == id).unwrap().rect
}

#[track_caller]
fn near(got: [f32; 4], want: [f32; 4]) {
    assert!(
        got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.06),
        "got {got:?}, want {want:?}"
    );
}

/// The reference's `horizontal-demo`: a 384x458 area, content 964 wide.
fn gallery(opt_in: bool) -> Mikui {
    let mut content = View::new().class("flex w-max gap-4 p-4 h-114");
    for _ in 0..3 {
        content = content.child(View::new().class("w-75 h-10 shrink-0"));
    }
    let area = ScrollArea::new().class("w-96 border");
    let area = if opt_in {
        area.horizontal_scrollbar()
    } else {
        area
    };
    Mikui::new().child(area.child(content))
}

#[test]
fn horizontal_demo_at_rest_middle_and_end() {
    for (offset, thumb_x) in [(0., 2.), (291., 116.7), (582., 231.4)] {
        let mut app = gallery(true);
        let area = areas(&app)[0];
        let (out, bars) = walk(&mut app, &[(area, offset)], &[]);
        assert_eq!(out.scroll_content_widths[&area], 964.);
        assert_eq!(out.scroll_offsets_x[&area], offset);
        assert_eq!(bars.len(), 1, "{bars:?}");
        assert!(bars[0].0);
        near(bars[0].1, [1., 447., 382., 10.]);
        near(bars[0].2, [thumb_x, 449., 150.6, 7.]);
    }
}

#[test]
fn without_the_opt_in_the_content_scrolls_and_no_bar_shows() {
    let mut app = gallery(false);
    let area = areas(&app)[0];
    let content = app.tree().get(area).unwrap().children[0];
    let (at_rest, bars) = walk(&mut app, &[], &[]);
    assert!(bars.is_empty());
    let (moved, bars) = walk(&mut app, &[(area, 100.)], &[]);
    assert!(bars.is_empty());
    assert_eq!(moved.scroll_offsets_x[&area], 100.);
    assert_eq!(
        rect_of(&moved, content).origin.x,
        rect_of(&at_rest, content).origin.x - 100.
    );
}

#[test]
fn an_offset_past_the_range_comes_back_into_it() {
    let mut app = gallery(true);
    let area = areas(&app)[0];
    let (out, _) = walk(&mut app, &[(area, 1000.)], &[]);
    assert_eq!(out.scroll_offsets_x[&area], 582.);
    // The content gets smaller.
    let content = app.tree().get(area).unwrap().children[0];
    let last = app.tree().get(content).unwrap().children[2];
    app.tree_mut().remove_node(last);
    let (out, _) = walk(&mut app, &[(area, 582.)], &[]);
    assert_eq!(out.scroll_offsets_x[&area], 266.);
}

fn both_bars(direction: Direction) -> Mikui {
    let area = ScrollArea::new()
        .class("w-48 h-72 shrink-0 rounded-md border")
        .horizontal_scrollbar()
        .child(View::new().class("w-125 h-150 shrink-0"));
    Mikui::new().child(View::new().direction(direction).child(area))
}

#[test]
fn both_bars_in_both_directions() {
    for (direction, thumbs, track_x, vertical_x) in [
        (Direction::Ltr, [2., 56.8, 111.6], 1., [181., 183.]),
        (Direction::Rtl, [121.6, 66.8, 12.], 11., [1., 2.]),
    ] {
        for (step, part) in [0., 0.5, 1.].into_iter().enumerate() {
            let mut app = both_bars(direction);
            let area = areas(&app)[0];
            let (out, bars) = walk(&mut app, &[(area, 310. * part)], &[(area, 314. * part)]);
            assert_eq!(out.scroll_offsets_x[&area], 310. * part);
            assert_eq!(out.scroll_offsets[&area], 314. * part);
            assert_eq!(bars.len(), 2, "{bars:?}");
            let [vertical, across] = [&bars[0], &bars[1]];
            assert!(!vertical.0 && across.0);
            near(vertical.1, [vertical_x[0], 1., 10., 286.]);
            let y = [2., 76.3, 150.6][step];
            near(vertical.2, [vertical_x[1], y, 7., 135.4]);
            near(across.1, [track_x, 277., 180., 10.]);
            near(across.2, [thumbs[step], 279., 68.4, 7.]);
        }
    }
}

#[test]
fn right_to_left_content_moves_to_the_right() {
    let mut app = both_bars(Direction::Rtl);
    let area = areas(&app)[0];
    let content = app.tree().get(area).unwrap().children[0];
    let (at_rest, _) = walk(&mut app, &[], &[]);
    let (moved, _) = walk(&mut app, &[(area, 50.)], &[]);
    assert_eq!(
        rect_of(&moved, content).origin.x,
        rect_of(&at_rest, content).origin.x + 50.
    );
}

#[test]
fn under_half_a_pixel_is_no_overflow() {
    // An area of 799.6 px around content of 800 px.
    for (width, content) in [
        (799.6, "w-200 h-10"),
        (384., "w-96 h-10"),
        (384., "w-10 h-10"),
    ] {
        let mut app = Mikui::new().child(
            ScrollArea::new()
                .class("w-full h-40")
                .horizontal_scrollbar()
                .child(View::new().class(content)),
        );
        let area = areas(&app)[0];
        app.tree_mut().set_presentation(area, Unbordered);
        let text_system = BitmapTextSystem::new();
        let (x, y) = (HashMap::from([(area, 5.)]), HashMap::new());
        let mut options = options(&text_system, &y);
        options.viewport.width = width;
        let mut out = None;
        let bars = painted_scroll_bars(|| {
            out = walk_app_tree_windowed_with_scroll_x(
                app.tree_mut(),
                &WgpuRendererRegistry::with_defaults(),
                &options,
                None,
                Rect::new(Point::new(0., 0.), options.viewport),
                None,
                false,
                None,
                None,
                None,
                None,
                Some(&x),
            )
            .ok();
        });
        let out = out.expect("walk").0;
        assert!(bars.is_empty(), "{content}: {bars:?}");
        assert_eq!(out.scroll_offsets_x[&area], 0., "{content}");
        assert_eq!(out.scroll_content_widths[&area], width, "{content}");
    }
}

#[test]
fn what_a_nested_area_or_a_clipping_box_hides_does_not_widen_the_outer_one() {
    let wide = || View::new().class("w-225 h-10 shrink-0");
    let mut app = Mikui::new().child(
        ScrollArea::new().class("w-96 h-72 border").child(
            View::new()
                .class("flex w-max flex-col")
                .child(View::new().class("w-125 h-4"))
                .child(
                    ScrollArea::new()
                        .class("w-48 h-20 shrink-0 border")
                        .child(wide()),
                )
                .child(View::new().class("w-48 h-20").child(wide())),
        ),
    );
    let [outer, inner] = areas(&app)[..] else {
        panic!("two areas")
    };
    let content = app.tree().get(outer).unwrap().children[0];
    let clip = app.tree().get(content).unwrap().children[2];
    app.tree_mut().set_presentation(
        clip,
        ViewGeometry {
            clip: true,
            ..Default::default()
        },
    );
    for x in [[0., 0.], [40., 60.]] {
        let (out, _) = walk(&mut app, &[(outer, x[0]), (inner, x[1])], &[]);
        assert_eq!(out.scroll_content_widths[&outer], 500.);
        assert_eq!(out.scroll_content_widths[&inner], 900.);
        assert_eq!(out.scroll_offsets_x[&inner], x[1]);
    }
}

#[test]
fn hits_move_with_the_content_also_through_a_kept_cache() {
    let mut app = Mikui::new().child(
        ScrollArea::new().class("w-96 h-40 border").child(
            View::new()
                .class("flex w-max")
                .child(View::new().class("w-75 h-10 shrink-0"))
                .child(Button::new("Go"))
                .child(View::new().class("w-75 h-10 shrink-0"))
                .child(Text::new("end")),
        ),
    );
    let area = areas(&app)[0];
    let text_system = BitmapTextSystem::new();
    let (y, mut cache) = (HashMap::new(), WalkCache::default());
    let mut cached = |x: f32| {
        let x = HashMap::from([(area, x)]);
        walk_app_tree_windowed_with_snapshot(
            app.tree_mut(),
            &WgpuRendererRegistry::with_defaults(),
            &options(&text_system, &y),
            Some(&mut cache),
            false,
            WalkPaint {
                scroll_offsets_x: Some(&x),
                ..WalkPaint::default()
            },
            None,
        )
        .expect("walk")
        .0
    };
    let (before, after) = (cached(0.), cached(100.));
    assert_ne!(before.scene.primitives, after.scene.primitives);
    let hit = |out: &WalkOutput| {
        out.hit_tests
            .iter()
            .find(|hit| hit.disabled || hit.node != area)
            .expect("the button")
            .clone()
    };
    let (old, new) = (hit(&before), hit(&after));
    assert_eq!(new.rect.origin.x, old.rect.origin.x - 100.);
    let centre = old.rect.center();
    assert!(crate::pointer::hit_test(&before.hit_tests, centre).is_some());
    assert!(crate::pointer::hit_test(&after.hit_tests, centre).is_none());
}

#[test]
fn a_frameless_area_ignores_an_x_offset() {
    let mut app = gallery(true);
    let area = areas(&app)[0];
    app.tree_mut().set_presentation(area, Frameless);
    let (without, _) = walk(&mut app, &[], &[]);
    let (with, bars) = walk(&mut app, &[(area, 100.)], &[]);
    assert_eq!(without.scene.primitives, with.scene.primitives);
    assert!(with.scroll_offsets_x.is_empty() && bars.is_empty());
}

#[test]
fn right_to_left_content_wider_than_the_area_starts_at_its_right_edge() {
    let mut app = Mikui::new().child(
        View::new().direction(Direction::Rtl).child(
            ScrollArea::new()
                .class("w-96 border")
                .horizontal_scrollbar()
                .child(
                    View::new()
                        .class("flex w-max p-4")
                        .child(View::new().class("w-225 h-10")),
                ),
        ),
    );
    let area = areas(&app)[0];
    let content = app.tree().get(area).unwrap().children[0];
    let (out, _) = walk(&mut app, &[], &[]);
    let (outer, inner) = (rect_of(&out, area), rect_of(&out, content));
    assert_eq!(inner.width_end(), outer.width_end() - 1.);
    assert_eq!(out.scroll_content_widths[&area], 932.);
}

#[test]
fn an_open_menu_follows_its_trigger_on_x_and_leaves_with_it_as_on_y() {
    use mikui_core::components::{overlay, DropdownMenu, MenuEntry};

    let mut app = Mikui::new().child(
        ScrollArea::new().class("w-64 h-40").child(
            View::new()
                .class("flex w-max h-96")
                .child(View::new().class("w-24 shrink-0"))
                .child(DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("Edit")]))
                .child(View::new().class("w-96 shrink-0")),
        ),
    );
    let area = areas(&app)[0];
    let content = app.tree().get(area).unwrap().children[0];
    let menu = app.tree().get(content).unwrap().children[1];
    let (trigger, panel) = overlay::parts(app.tree(), menu).unwrap();
    let visible = overlay::Bounds {
        x: 0.,
        y: 0.,
        width: 800.,
        height: 600.,
    };
    overlay::activate(app.tree_mut(), trigger, visible).unwrap();
    let frame = |out: &WalkOutput, id| out.layouts.iter().find(|l| l.node == id).map(|l| l.rect);

    let (start, _) = walk(&mut app, &[], &[]);
    let (moved, _) = walk(&mut app, &[(area, 50.)], &[]);
    for id in [trigger, panel] {
        let (from, to) = (frame(&start, id).unwrap(), frame(&moved, id).unwrap());
        assert_eq!(to.origin.x, from.origin.x - 50.);
        assert_eq!(to.origin.y, from.origin.y);
    }
    let (across, _) = walk(&mut app, &[(area, 1000.)], &[]);
    let (down, _) = walk(&mut app, &[], &[(area, 1000.)]);
    assert_eq!(frame(&across, panel), frame(&down, panel));
    assert_eq!(frame(&across, panel), None);
}

/// `scrollWidth` and `scrollHeight` of the DOM page: the end padding comes
/// after a direct child, not after what overflows a child of its own.
#[test]
fn end_padding_follows_a_direct_child_only() {
    for direction in [Direction::Ltr, Direction::Rtl] {
        for (deep, width, height) in [(false, 532., 632.), (true, 516., 616.)] {
            let content = View::new().class("w-125 h-150 shrink-0");
            let area = ScrollArea::new()
                .class("w-48 h-72 shrink-0 border p-4")
                .horizontal_scrollbar();
            let area = if deep {
                area.child(View::new().class("w-24 h-24 shrink-0").child(content))
            } else {
                area.child(content)
            };
            let mut app = Mikui::new().child(View::new().direction(direction).child(area));
            let area = areas(&app)[0];
            let (out, _) = walk(&mut app, &[(area, 1000.)], &[(area, 1000.)]);
            let found = [
                out.scroll_content_widths[&area],
                out.scroll_content_lens[&area],
                out.scroll_offsets_x[&area],
                out.scroll_offsets[&area],
            ];
            // The border takes 2 px of the 192 x 288.
            assert_eq!(
                found,
                [width, height, width - 190., height - 286.],
                "{direction:?}, deep {deep}"
            );
        }
    }
}

#[test]
fn padding_around_content_that_fits_is_no_overflow() {
    let mut app = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 border p-4")
            .horizontal_scrollbar()
            .child(View::new().class("h-10 shrink-0"))
            .child(Text::new("end")),
    );
    let area = areas(&app)[0];
    let (out, bars) = walk(&mut app, &[], &[]);
    assert!(bars.is_empty(), "{bars:?}");
    assert_eq!(out.scroll_content_widths[&area], 190.);
    let viewport = rect_of(&out, area).size.height - 2.;
    assert_eq!(out.scroll_content_lens[&area], viewport);
}

#[test]
fn a_frameless_area_keeps_its_range_without_the_end_padding() {
    let mut app = Mikui::new().child(
        ScrollArea::new()
            .class("w-48 h-72 shrink-0 p-4")
            .child(View::new().class("w-125 h-150 shrink-0")),
    );
    let area = areas(&app)[0];
    app.tree_mut().set_presentation(area, Frameless);
    let (out, _) = walk(&mut app, &[], &[]);
    // The start padding, then the child. The border is not counted.
    assert_eq!(out.scroll_content_lens[&area], 616.);
}

/// The cell cuts such a line at its edge, so nothing of it can be scrolled to.
#[test]
fn a_line_cut_by_its_capped_cell_gives_nothing_to_scroll() {
    const LONG: &str =
        "An unbroken line that is far wider than the column and the area it stands in";
    for direction in [Direction::Ltr, Direction::Rtl] {
        let table = Table::new().row(
            TableRow::new()
                .cell(TableCell::text(LONG).class("max-w-10 whitespace-nowrap"))
                .cell(TableCell::text("next")),
        );
        let mut app = Mikui::new().child(
            View::new()
                .direction(direction)
                .child(ScrollArea::new().class("w-48").child(table)),
        );
        let area = areas(&app)[0];
        let (out, bars) = walk(&mut app, &[(area, 50.)], &[]);
        let text = app.tree().nodes().find(
            |node| matches!(&node.kind, NodeKind::Text(text) if text.content.as_str() == LONG),
        );
        let text = rect_of(&out, text.expect("setup: the line").id);
        assert!(text.size.width > 192., "setup: a line of {text:?}");
        let viewport = out.scroll_viewports[&area].rect.size.width;
        assert_eq!(out.scroll_content_widths[&area], viewport, "{direction:?}");
        assert_eq!(out.scroll_offsets_x[&area], 0., "{direction:?}");
        assert!(bars.is_empty(), "{direction:?}: {bars:?}");
    }
}
