#![forbid(unsafe_code)]
//! # mikui-layout — backend-neutral flex layout engine over `AppTree`
//!
//! Issue #63 (F1 of the mikui goal/course-correction foundations, dated
//! 2026-11-16): Sprint 5's `mikui-graphics` walker shipped a deliberately small,
//! wgpu-local layout pass (top-down vertical flow — see that crate's
//! `walker.rs` module docs) as a bridge move, not a permanent architecture.
//! This crate is the shared substrate that move always pointed at: it
//! consumes [`mikui_runtime::AppTree`] + [`mikui_runtime::ResolvedStyle`]
//! directly, measures `Text`/`Button`/`Custom` leaves through a
//! caller-supplied [`LeafMeasure`] callback (never shaping a glyph itself),
//! and returns computed border-box rects keyed by
//! [`mikui_runtime::NodeId`] — usable by any backend, not just wgpu.
//!
//! ## What's in scope today
//!
//! A from-scratch flex algorithm (row/column, wrap, grow/shrink,
//! justify/align, gap, min/max) over the token set `mikui-runtime`'s class
//! parser already resolves: `flex`, `flex-col`, `flex-wrap`, `flex-1`,
//! `items-center`, `justify-between`/`justify-center`/`justify-around`/
//! `justify-evenly` (#295), `gap-*`/`space-x-*`/
//! `space-y-*`, padding/margin tokens, `container`/`max-w-4xl`/`h-16`/
//! `h-auto`, and `hidden`. See [`flex`]'s module docs for the algorithm
//! itself and the correctness tolerances/gaps it names explicitly.
//!
//! ## What's deliberately not here
//!
//! No renderer, device, or surface type appears anywhere in this crate
//! (`grep -rn "wgpu::\|web_sys::\|crossterm::" crates/layout/src` must
//! stay empty) — a consuming backend converts this crate's own
//! [`Point`]/[`Size`]/[`Rect`] into its own geometry at the call site.
//!
//! ## Status: the `mikui-graphics` walker calls this crate (#287)
//!
//! "The wgpu walker can consume computed rects instead of owning permanent
//! layout logic" (issue #63 acceptance criterion) started as a claim about
//! *compatibility* only, proven by `mikui-graphics`'s own
//! `tests/mikui_layout_interop.rs` (originally a dev-dependency test: this
//! crate laying out the canonical showcase tree with a measurer that wraps
//! the walker's own `&dyn mikui_text::TextSystem`, then converting the
//! resulting rects into `mikui_graphics::types::Rect`). Issue #287 did the real
//! surgery that claim deferred: `mikui-graphics`'s `walker.rs` now calls
//! [`compute_layout`] directly via its own `WgpuLeafMeasure` (promoted from
//! that interop test's sketch), and its `WalkCache` was redesigned to key
//! subtree reuse on each node's own computed rect instead of the
//! `cursor_y`/`content_x`/`content_width` triple a combined render-and-
//! measure pass used to produce. Falsifiable check:
//! `grep -n "mikui_layout" crates/graphics/src/walker.rs` returns the
//! walker's own call into [`compute_layout`] (in `walk_app_tree_inner`), not
//! just this module doc comment's own mentions.

pub mod flex;
pub mod geometry;
pub mod measure;
mod table_box;

pub use flex::{
    compute_layout, compute_layout_with_viewport, compute_windowed_layout, end_padding_px,
    explicit_height_px, explicit_width_px, leaf_padding_px, measure_fixed_height,
    measure_fixed_width, table_column_widths, table_outer_width, windowed_content_height,
    LayoutResult, WIDTH_RECOVERY_EPSILON_PX,
};
pub use geometry::{Insets, Point, Rect, Size};
pub use measure::{LeafMeasure, Measured};
pub use table_box::TableRowLines;

#[cfg(test)]
mod authored_widths_tests;

#[cfg(test)]
mod button_group_tests;
#[cfg(test)]
mod gap_tests;
#[cfg(test)]
mod image_width_tests;
#[cfg(test)]
mod row_items_start_tests;
#[cfg(test)]
mod separator_tests;
#[cfg(test)]
mod table_columns_tests;

#[cfg(test)]
mod tests {
    use mikui_runtime::{AppTree, ButtonVariant, NodeId, ResolvedStyle, TextVariant};
    use mikui_text::{
        BitmapTextSystem, FontId, HintingMode, LayoutSpec, TextSystem, VariationSettings,
    };

    use super::*;

    #[test]
    fn component_class_names_do_not_change_plain_view_layout() {
        let mut tree = AppTree::new();
        let row = tree.push_view(tree.root(), "flex w-40").unwrap();
        for class in ["alert-dialog-panel", "calendar-cell-62", "avatar-shaped"] {
            let item = tree.push_view(row, class).unwrap();
            let child = tree.push_view(item, "w-4 h-6").unwrap();
            let layout = compute_layout(&tree, Size::new(280., 120.), &FakeMeasure::new());
            assert_eq!(
                layout.get(item).unwrap().size,
                Size::new(16., 24.),
                "{class}"
            );
            assert_eq!(
                layout.get(child).unwrap().size,
                Size::new(16., 24.),
                "{class}"
            );
        }
    }

    #[test]
    fn inline_padding_counts_both_edges_and_mirrors_once() {
        use mikui_runtime::{view_geometry::InlinePadding, Direction};
        for direction in [Direction::Ltr, Direction::Rtl] {
            let mut tree = AppTree::new();
            let row = tree.push_view(tree.root(), "flex w-40").unwrap();
            let item = tree.push_view(row, "flex px-5").unwrap();
            tree.set_direction(item, Some(direction));
            tree.set_presentation(item, InlinePadding { start: 5, end: 12 });
            let child = tree.push_view(item, "w-4 h-4").unwrap();
            let layout = compute_layout(&tree, Size::new(280., 120.), &FakeMeasure::new());
            let item = layout.get(item).unwrap();
            assert_eq!(item.size.width, 33.);
            let offset = layout.get(child).unwrap().origin.x - item.origin.x;
            assert_eq!(offset, if direction == Direction::Ltr { 5. } else { 12. });
        }
    }

    #[test]
    fn retained_geometry_uses_the_same_insets_gap_and_cap_during_allocation() {
        use mikui_runtime::view_geometry::{ContentInsets, ViewGeometry};
        let mut tree = AppTree::new();
        let row = tree.push_view(tree.root(), "flex").unwrap();
        let child = tree.push_view(row, "flex").unwrap();
        tree.set_presentation(
            child,
            ViewGeometry {
                gap: Some(16),
                ..Default::default()
            },
        );
        tree.set_presentation(
            child,
            ContentInsets {
                inline: 1.,
                top: 0.,
                bottom: 0.,
            },
        );
        tree.push_view(child, "w-4 h-4 shrink-0").unwrap();
        let last = tree.push_view(child, "w-4 h-4 shrink-0").unwrap();
        let sibling = tree.push_view(row, "w-8 shrink-0").unwrap();
        for width in [60., 320.] {
            let layout = compute_layout(&tree, Size::new(width, 120.), &FakeMeasure::new());
            assert_eq!(layout.get(child).unwrap().size.width, 50.);
            let end = layout.get(last).unwrap();
            assert_eq!(
                layout.get(sibling).unwrap().origin.x,
                end.origin.x + end.size.width + 1.
            );
        }
        let mut tree = AppTree::new();
        let row = tree.push_view(tree.root(), "flex").unwrap();
        let a = tree.push_view(row, "flex-1 h-4").unwrap();
        let b = tree.push_view(row, "flex-1 h-4").unwrap();
        tree.set_presentation(
            a,
            ViewGeometry {
                fill: true,
                max_width: Some(100),
                ..Default::default()
            },
        );
        tree.set_presentation(
            b,
            ViewGeometry {
                fill: true,
                ..Default::default()
            },
        );
        let layout = compute_layout(&tree, Size::new(320., 120.), &FakeMeasure::new());
        assert_eq!(layout.get(a).unwrap().size.width, 100.);
        assert_eq!(layout.get(b).unwrap().size.width, 220.);
    }

    #[test]
    fn row_shrink_keeps_the_child_and_inline_padding_clear_of_its_sibling() {
        use mikui_runtime::view_geometry::{InlinePadding, ViewGeometry};

        for padding in [Some(InlinePadding { start: 20, end: 12 }), None] {
            let mut tree = AppTree::new();
            let row = tree.push_view(tree.root(), "flex").unwrap();
            let item = tree.push_view(row, "flex px-2").unwrap();
            tree.set_presentation(
                item,
                ViewGeometry {
                    padding_inline: Some(16),
                    ..ViewGeometry::default()
                },
            );
            if let Some(padding) = padding {
                tree.set_presentation(item, padding);
            }
            let child = tree.push_view(item, "w-4 h-4 shrink-0").unwrap();
            let sibling = tree.push_view(row, "w-8 h-4 shrink-0").unwrap();

            let result = compute_layout(&tree, Size::new(60., 120.), &FakeMeasure::new());
            let item = result.get(item).unwrap();
            let child = result.get(child).unwrap();
            let sibling = result.get(sibling).unwrap();
            let start = padding.map_or(16., |edges| edges.start as f32);
            let end = padding.map_or(16., |edges| edges.end as f32);

            assert_eq!(item.size.width, 48.);
            assert_eq!(child.origin.x - item.origin.x, start);
            assert_eq!(sibling.origin.x - (child.origin.x + child.size.width), end);
        }
    }

    #[test]
    fn intrinsic_column_children_cap_width_and_anchor_decoration_on_logical_edges() {
        use mikui_runtime::{
            view_geometry::{EdgeOverlay, FitContent},
            Direction,
        };
        for rtl in [false, true] {
            for end in [false, true] {
                let mut tree = AppTree::new();
                let column = tree
                    .push_view(tree.root(), "flex flex-col items-center w-40")
                    .unwrap();
                tree.set_direction(
                    column,
                    Some(if rtl { Direction::Rtl } else { Direction::Ltr }),
                );
                let item = tree.push_view(column, "flex flex-col").unwrap();
                tree.set_presentation(
                    item,
                    FitContent {
                        max_percent: 75,
                        inline_end: end,
                    },
                );
                tree.set_presentation(
                    item,
                    EdgeOverlay {
                        inline_end: end,
                        block_start: end,
                        inset: 4.,
                        outside: 0.75,
                    },
                );
                tree.push_view(item, "w-48 h-10").unwrap();
                let badge = tree.push_view(item, "w-4 h-4").unwrap();
                let next = tree.push_view(column, "h-2").unwrap();
                let layout = compute_layout(&tree, Size::new(280., 120.), &FakeMeasure::new());
                let item = layout.get(item).unwrap();
                let badge = layout.get(badge).unwrap();
                assert_eq!(item.size, Size::new(120., 40.));
                assert_eq!(item.origin.x, if end != rtl { 40. } else { 0. });
                assert_eq!(
                    badge.origin.x - item.origin.x,
                    if end != rtl { 100. } else { 4. }
                );
                assert_eq!(badge.origin.y, if end { -12. } else { 36. });
                assert_eq!(layout.get(next).unwrap().origin.y, 40.);
            }
        }
    }

    #[test]
    fn fit_content_caps_fixed_responsive_and_full_width_children() {
        use mikui_runtime::view_geometry::FitContent;

        let mut tree = AppTree::new();
        let column = tree
            .push_view(tree.root(), "flex flex-col w-40 h-24")
            .unwrap();
        let fixed = tree.push_view(column, "flex flex-col flex-1 w-48").unwrap();
        let content = tree.push_view(fixed, "h-4").unwrap();
        let full = tree.push_view(column, "w-full h-4").unwrap();
        let responsive = tree.push_view(column, "w-16 sm:w-48 h-4").unwrap();
        let max_width = tree.push_view(column, "w-48 max-w-20 h-4").unwrap();
        for id in [fixed, full, responsive, max_width] {
            tree.set_presentation(
                id,
                FitContent {
                    max_percent: 75,
                    inline_end: true,
                },
            );
        }

        for (viewport, responsive_width) in [(320., 64.), (640., 120.)] {
            let layout = compute_layout(&tree, Size::new(viewport, 120.), &FakeMeasure::new());
            assert_eq!(layout.get(fixed).unwrap().size, Size::new(120., 48.));
            assert_eq!(layout.get(fixed).unwrap().origin.x, 40.);
            assert_eq!(layout.get(content).unwrap().size.width, 120.);
            assert_eq!(layout.get(full).unwrap().size.width, 120.);
            assert_eq!(layout.get(responsive).unwrap().size.width, responsive_width);
            assert_eq!(layout.get(max_width).unwrap().size.width, 80.);
        }
    }

    #[test]
    fn centered_overlay_tracks_its_container_and_reserves_no_flow_height() {
        use mikui_runtime::view_geometry::{CenterInline, EdgeOverlay};
        let mut tree = AppTree::new();
        let column = tree.push_view(tree.root(), "flex flex-col w-full").unwrap();
        tree.set_presentation(
            column,
            EdgeOverlay {
                inline_end: true,
                block_start: false,
                inset: 4.,
                outside: -0.5,
            },
        );
        tree.push_view(column, "h-20").unwrap();
        let control = tree.push_view(column, "w-4 h-4").unwrap();
        tree.set_presentation(control, CenterInline);
        for width in [120., 320.] {
            let layout = compute_layout(&tree, Size::new(width, 120.), &FakeMeasure::new());
            assert_eq!(
                layout.get(control).unwrap().origin,
                Point::new((width - 16.) / 2., 56.)
            );
            assert_eq!(layout.get(column).unwrap().size.height, 80.);
        }
    }

    #[test]
    fn edge_overlay_keeps_three_actual_children_in_flow_with_a_hidden_middle() {
        use mikui_runtime::view_geometry::EdgeOverlay;

        let mut tree = AppTree::new();
        let column = tree
            .push_view(tree.root(), "flex flex-col gap-2 w-40")
            .unwrap();
        tree.set_presentation(
            column,
            EdgeOverlay {
                inline_end: true,
                block_start: true,
                inset: 4.,
                outside: 0.75,
            },
        );
        tree.push_view(column, "h-10").unwrap();
        let middle = tree.push_view(column, "hidden sm:block h-3").unwrap();
        let last = tree.push_view(column, "w-4 h-4").unwrap();

        let layout = compute_layout(&tree, Size::new(320., 120.), &FakeMeasure::new());
        assert!(layout.get(middle).is_none());
        assert_eq!(layout.get(last).unwrap().origin, Point::new(0., 48.));
        assert_eq!(layout.get(column).unwrap().size.height, 64.);

        let layout = compute_layout(&tree, Size::new(640., 120.), &FakeMeasure::new());
        assert_eq!(layout.get(middle).unwrap().origin.y, 48.);
        assert_eq!(layout.get(last).unwrap().origin, Point::new(0., 68.));
    }

    #[test]
    fn filling_views_split_remaining_space_by_weight_after_fixed_children() {
        use mikui_runtime::view_geometry::ViewGeometry;
        let mut tree = AppTree::new();
        let row = tree.push_view(tree.root(), "w-80 flex").unwrap();
        let fixed = tree.push_view(row, "w-4 shrink-0").unwrap();
        let ids = [0, 1, 3].map(|weight| {
            let id = tree.push_view(row, "h-2").unwrap();
            tree.set_presentation(
                id,
                ViewGeometry {
                    fill: true,
                    grow: Some(weight),
                    ..Default::default()
                },
            );
            id
        });
        let layout = compute_layout(&tree, Size::new(360., 100.), &FakeMeasure::new());
        assert_eq!(layout.get(fixed).unwrap().size.width, 16.);
        assert_eq!(
            ids.map(|id| layout.get(id).unwrap().size.width),
            [0., 76., 228.]
        );
    }

    #[test]
    fn responsive_width_stretches_until_the_first_matching_breakpoint() {
        let mut tree = AppTree::new();
        let column = tree
            .push_view(tree.root(), "w-96 flex flex-col items-center")
            .unwrap();
        let child = tree.push_view(column, "w-full sm:w-64 md:w-72").unwrap();
        for (viewport, width) in [(480., 384.), (640., 256.), (800., 288.)] {
            let layout = compute_layout(&tree, Size::new(viewport, 200.), &FakeMeasure::new());
            assert_eq!(layout.get(child).unwrap().size.width, width);
        }
    }

    #[test]
    fn full_width_button_uses_the_columns_inner_width() {
        use mikui_runtime::view_geometry::ViewGeometry;

        let mut tree = AppTree::new();
        let column = tree
            .push_view(tree.root(), "w-48 p-4 flex flex-col items-center")
            .unwrap();
        let wide = tree
            .push_button(column, "Apply", ButtonVariant::Outline, "", None)
            .unwrap();
        let natural = tree
            .push_button(column, "Apply", ButtonVariant::Outline, "", None)
            .unwrap();
        tree.set_presentation(
            wide,
            ViewGeometry {
                full_width: true,
                ..ViewGeometry::default()
            },
        );

        let layout = compute_layout(&tree, Size::new(360.0, 100.0), &FakeMeasure::new());
        let wide = layout.get(wide).unwrap();
        let natural = layout.get(natural).unwrap();
        assert_eq!(wide.origin.x, 16.0);
        assert_eq!(wide.size.width, 160.0);
        assert_eq!(wide.size.height, natural.size.height);
        assert!(natural.size.width < wide.size.width);
    }

    #[test]
    fn responsive_row_uses_its_own_width_and_children_can_fill_their_slots() {
        use mikui_runtime::view_geometry::{ResponsiveRow, ViewGeometry};

        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "flex w-80").unwrap();
        let label = tree.push_view(group, "h-5").unwrap();
        let leaf = tree
            .push_custom(group, "measured", serde_json::Value::Null, "")
            .unwrap();
        tree.set_presentation(group, ResponsiveRow { min_width: 400 });
        tree.set_presentation(
            label,
            ViewGeometry {
                fill: true,
                grow: Some(2),
                ..ViewGeometry::default()
            },
        );
        tree.set_presentation(
            leaf,
            ViewGeometry {
                fill: true,
                full_width: true,
                ..ViewGeometry::default()
            },
        );

        let measure = FakeMeasure::new();
        let viewport = Size::new(720.0, 100.0);
        let narrow = compute_layout(&tree, viewport, &measure);
        assert_eq!(narrow.get(leaf).unwrap().origin, Point::new(0.0, 20.0));
        assert_eq!(narrow.get(leaf).unwrap().size.width, 320.0);

        tree.set_class(group, "flex w-120").unwrap();
        let wide = compute_layout(&tree, viewport, &measure);
        assert_eq!(wide.get(leaf).unwrap().origin, Point::new(320.0, 0.0));
        assert_eq!(wide.get(leaf).unwrap().size.width, 160.0);
    }

    #[test]
    fn fixed_overlay_keeps_flow_and_definite_scroll_space_separate() {
        use mikui_runtime::view_geometry::OutOfFlow;

        let mut tree = AppTree::new();
        let group = tree.push_view(tree.root(), "flex flex-col gap-2").unwrap();
        let trigger = tree.push_view(group, "h-4").unwrap();
        let panel = tree
            .push_view(group, "flex flex-col gap-2 p-2 max-w-24")
            .unwrap();
        let header = tree.push_view(panel, "h-5").unwrap();
        let area = tree.push_scroll_area(panel, "flex-1").unwrap();
        let content = tree.push_view(area, "h-96").unwrap();
        let footer = tree.push_view(panel, "h-5").unwrap();
        let sibling = tree.push_view(group, "h-4").unwrap();
        tree.set_presentation(panel, OutOfFlow);

        let viewport = Size::new(340.0, 400.0);
        let measure = FakeMeasure::new();
        let mut result = compute_layout(&tree, viewport, &measure);
        assert!(result.get(panel).is_none());
        assert!(result.get(content).is_none());
        assert_eq!(result.get(trigger).unwrap().origin.y, 0.0);
        assert_eq!(result.get(sibling).unwrap().origin.y, 24.0);

        let bounds = Rect::new(Point::new(19.0, 110.0), Size::new(211.0, 125.0));
        result.insert_fixed(&tree, &measure, viewport.width, panel, bounds);
        result.insert_fixed(&tree, &measure, viewport.width, panel, bounds);
        assert_eq!(result.get(panel), Some(bounds));
        assert_eq!(result.get(header).unwrap().origin, Point::new(27.0, 118.0));
        assert_eq!(result.get(area).unwrap().size, Size::new(195.0, 53.0));
        assert_eq!(result.get(content).unwrap().size.height, 384.0);
        assert_eq!(result.get(footer).unwrap().bottom(), 227.0);
        assert_eq!(result.get(sibling).unwrap().origin.y, 24.0);
        assert_eq!(result.iter().filter(|(id, _)| *id == panel).count(), 1);
    }

    #[test]
    fn fixed_overlay_materializes_windowed_rows_after_placing_its_scroll_area() {
        use mikui_runtime::{view_geometry::OutOfFlow, WindowedRows};
        use std::{collections::HashMap, num::NonZeroU32};

        let mut tree = AppTree::new();
        let panel = tree.push_view(tree.root(), "flex flex-col p-2").unwrap();
        tree.set_presentation(panel, OutOfFlow);
        let area = tree.push_scroll_area(panel, "flex-1").unwrap();
        tree.install_windowed_rows(
            area,
            WindowedRows {
                count: 100,
                row_height: NonZeroU32::new(20).unwrap(),
            },
            |tree, row, index| {
                tree.push_text(row, index.to_string(), TextVariant::Body, "")?;
                Ok(())
            },
        );
        let viewport = Size::new(320.0, 490.0);
        let bounds = Rect::new(Point::new(20.0, 160.0), Size::new(240.0, 96.0));
        let offsets = HashMap::from([(area, 620.0)]);
        let measure = FakeMeasure::new();
        let mut result = compute_windowed_layout(&mut tree, viewport, &measure, &offsets).unwrap();
        assert!(tree.mounted_windowed_rows(area).is_empty());
        result
            .insert_windowed_fixed(&mut tree, &measure, viewport.width, &offsets, panel, bounds)
            .unwrap();
        assert_eq!(result.get(area).unwrap().size.height, 80.0);
        let (_, row) = tree
            .mounted_windowed_rows(area)
            .iter()
            .find(|(index, _)| *index == 31)
            .unwrap();
        assert_eq!(result.get(*row).unwrap().origin, Point::new(28.0, 788.0));
    }

    #[test]
    fn fixed_item_media_and_half_step_gap_drive_wrapping() {
        use mikui_runtime::{ImageFit, ImageSource, TextureHandle};
        let mut tree = AppTree::new();
        let row = tree
            .push_view(tree.root(), "flex flex-wrap gap-2.5")
            .unwrap();
        let media = tree
            .push_image(
                row,
                ImageSource::Texture(TextureHandle(1)),
                ImageFit::Cover,
                128,
                64,
                "w-10 h-10",
            )
            .unwrap();
        let title = tree.push_text(row, "Text", TextVariant::Body, "").unwrap();
        let measure = FakeMeasure::new();
        let layout = compute_layout(&tree, Size::new(82., 120.), &measure);
        assert_eq!(layout.get(media).unwrap().size, Size::new(40., 40.));
        assert_eq!(layout.get(title).unwrap().origin.x, 50.);
        let narrow = compute_layout(&tree, Size::new(81., 120.), &measure);
        assert_eq!(narrow.get(title).unwrap().origin.y, 50.);
        tree.set_class(row, "flex gap-2.5 gap-2").unwrap();
        let layout = compute_layout(&tree, Size::new(82., 120.), &measure);
        assert_eq!(layout.get(title).unwrap().origin.x, 48.);
    }

    #[test]
    fn issue_275_flex_measures_only_the_window_at_thousands_or_millions_of_rows() {
        use std::{cell::Cell, collections::HashMap, num::NonZeroU32, rc::Rc};

        #[derive(Default)]
        struct Counter(Cell<usize>);
        impl LeafMeasure for Counter {
            fn measure_text(
                &self,
                _: &str,
                _: TextVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                self.0.set(self.0.get() + 1);
                Measured::new(40.0, 20.0)
            }
            fn measure_button(
                &self,
                _: &str,
                _: ButtonVariant,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                unreachable!()
            }
            fn measure_text_field(
                &self,
                _: &str,
                _: &str,
                _: &ResolvedStyle,
                _: Option<f32>,
            ) -> Measured {
                unreachable!()
            }
        }

        for count in [10_000, 1_000_000] {
            let built = Rc::new(Cell::new(0));
            let mut tree = AppTree::new();
            let area = tree.push_scroll_area(tree.root(), "h-40 p-1").unwrap();
            let counter = Rc::clone(&built);
            tree.install_windowed_rows(
                area,
                mikui_runtime::WindowedRows {
                    count,
                    row_height: NonZeroU32::new(20).unwrap(),
                },
                move |tree, row, index| {
                    counter.set(counter.get() + 1);
                    tree.push_text(row, index.to_string(), TextVariant::Body, "")?;
                    Ok(())
                },
            );
            assert_eq!(tree.nodes().count(), 2);

            let measure = Counter::default();
            let viewport = Size::new(400.0, 600.0);
            let mut offsets = HashMap::from([(area, 20_004.0)]);
            let first = compute_windowed_layout(&mut tree, viewport, &measure, &offsets).unwrap();
            let first_rows = tree.mounted_windowed_rows(area);
            assert_eq!(first_rows.len(), 12);
            assert_eq!(first_rows[0].0, 998);
            assert_eq!(first.get(first_rows[2].1).unwrap().origin.y, 20_004.0);
            assert_eq!(built.get(), 12);
            let measured_per_frame = measure.0.get();
            assert!((12..=24).contains(&measured_per_frame));
            let retained = first_rows[3].1;
            let retained_revision = tree.subtree_revision(retained);
            let departed = first_rows[0].1;

            offsets.insert(area, 20_024.0);
            measure.0.set(0);
            compute_windowed_layout(&mut tree, viewport, &measure, &offsets).unwrap();
            assert_eq!(built.get(), 13);
            assert_eq!(measure.0.get(), measured_per_frame);
            assert_eq!(tree.mounted_windowed_rows(area)[2], (1_001, retained));
            assert_eq!(tree.subtree_revision(retained), retained_revision);
            assert!(tree.get(departed).is_none());
            let revision = tree.subtree_revision(area);
            compute_windowed_layout(&mut tree, viewport, &measure, &offsets).unwrap();
            assert_eq!(tree.subtree_revision(area), revision);
            assert_eq!(
                windowed_content_height(&tree, area),
                Some(count as f32 * 20.0 + 8.0)
            );

            tree.set_windowed_count(area, 3);
            compute_windowed_layout(&mut tree, viewport, &measure, &offsets).unwrap();
            assert_eq!(tree.mounted_windowed_rows(area).len(), 3);
            assert_eq!(tree.mounted_windowed_rows(area)[0].0, 0);
            println!("#275 count={count} mounted=12 measured={measured_per_frame} built_on_one_row_scroll=1");
        }
    }

    #[test]
    fn direction_mirrors_each_wrapped_line_but_keeps_logical_order_and_local_overrides() {
        use mikui_runtime::Direction::{Ltr, Rtl};
        let mut tree = AppTree::new();
        let outer = tree.push_view(tree.root(), "p-2").unwrap();
        let row = tree
            .push_view(outer, "flex flex-wrap gap-2 justify-between")
            .unwrap();
        let first = tree.push_view(row, "w-10 h-4").unwrap();
        let second = tree.push_view(row, "w-8 h-4").unwrap();
        let third = tree.push_view(row, "w-12 h-4").unwrap();
        let nested = tree.push_view(outer, "w-16 flex gap-1").unwrap();
        let a = tree.push_view(nested, "w-4").unwrap();
        let b = tree.push_view(nested, "w-4").unwrap();
        tree.set_direction(outer, Some(Rtl));
        tree.set_direction(nested, Some(Ltr));
        let result = compute_layout(&tree, Size::new(116.0, 200.0), &FakeMeasure::new());
        let x = |id| result.get(id).unwrap().origin.x;
        assert_eq!([x(first), x(second), x(third)], [68.0, 8.0, 60.0]);
        assert!(result.get(third).unwrap().origin.y > result.get(first).unwrap().origin.y);
        assert_eq!([x(nested), x(a), x(b)], [44.0, 44.0, 64.0]);
        assert!(result.is_rtl(first));
        assert!(!result.is_rtl(a));
        assert_eq!(
            result.iter().map(|(id, _)| id).collect::<Vec<_>>(),
            [outer, row, first, second, third, nested, a, b]
        );
    }

    #[test]
    fn aspect_ratio_uses_constrained_width_and_fills_content_without_intrinsic_height() {
        use mikui_runtime::{AspectRatioValue, NodeKind};
        for (w, h) in [(16, 9), (1, 1), (9, 16)] {
            let mut tree = AppTree::new();
            let wrapper = tree.push_view(tree.root(), "max-w-48 px-4").unwrap();
            let frame = tree.push_view(wrapper, "").unwrap();
            let NodeKind::View(props) = &mut tree.get_mut(frame).unwrap().kind else {
                unreachable!()
            };
            props.aspect_ratio = AspectRatioValue::new(w, h);
            let content = tree.push_view(frame, "bg-card").unwrap();
            tree.push_view(content, "h-96").unwrap();
            let sibling = tree.push_view(wrapper, "h-4").unwrap();
            for viewport in [320.0, 96.0, 0.0] {
                let result = compute_layout(&tree, Size::new(viewport, 20.0), &FakeMeasure::new());
                let frame_rect = result.get(frame).unwrap();
                let width = (viewport.min(192.0) - 32.0).max(0.0);
                let height = width * h as f32 / w as f32;
                assert!((frame_rect.size.width - width).abs() < 0.001);
                assert!((frame_rect.size.height - height).abs() < 0.001);
                assert_eq!(frame_rect, result.get(content).unwrap());
                assert!((result.get(sibling).unwrap().origin.y - height).abs() < 0.001);
            }
            tree.set_class(frame, "hidden").unwrap();
            let result = compute_layout(&tree, Size::new(320.0, 200.0), &FakeMeasure::new());
            assert!(result.get(frame).is_none());
            assert!(result.get(content).is_none());
            assert_eq!(result.get(sibling).unwrap().origin.y, 0.0);
        }
    }

    #[test]
    fn ratio_recomputes_after_row_shrink_and_ignores_content_minimum_width() {
        use mikui_runtime::{AspectRatioValue, NodeKind};
        let mut tree = AppTree::new();
        let row = tree.push_view(tree.root(), "flex items-center").unwrap();
        let wrapper = tree.push_view(row, "w-80").unwrap();
        let frame = tree.push_view(wrapper, "").unwrap();
        let NodeKind::View(props) = &mut tree.get_mut(frame).unwrap().kind else {
            unreachable!()
        };
        props.aspect_ratio = AspectRatioValue::new(16, 9);
        let content = tree.push_view(frame, "").unwrap();
        tree.push_view(content, "w-96 h-96").unwrap();
        tree.push_view(row, "w-20 shrink-0").unwrap();
        let result = compute_layout(&tree, Size::new(240.0, 400.0), &FakeMeasure::new());
        let rect = result.get(frame).unwrap();
        assert_eq!(rect.size, Size::new(160.0, 90.0));
    }

    /// Deterministic fake measurer — exact-pixel assertions on the
    /// canonical showcase tree must not depend on real glyph metrics, which
    /// can legitimately change as `mikui-text` grows. 8px per character,
    /// wraps greedily at whole characters when a `max_width_px` is given.
    struct FakeMeasure {
        char_width: f32,
        line_height: f32,
    }

    impl FakeMeasure {
        fn new() -> Self {
            Self {
                char_width: 8.0,
                line_height: 20.0,
            }
        }

        fn measure_str(&self, s: &str, max_width_px: Option<f32>) -> Measured {
            let chars = s.chars().count().max(1) as f32;
            let natural_width = chars * self.char_width;
            let Some(max_width) = max_width_px else {
                return Measured::new(natural_width, self.line_height);
            };
            if max_width <= 0.0 || natural_width <= max_width {
                return Measured::new(
                    natural_width.min(max_width.max(natural_width)),
                    self.line_height,
                );
            }
            let per_line = (max_width / self.char_width).floor().max(1.0);
            let lines = (chars / per_line).ceil().max(1.0);
            Measured::new(max_width, self.line_height * lines)
        }
    }

    impl LeafMeasure for FakeMeasure {
        fn measure_text(
            &self,
            content: &str,
            _variant: TextVariant,
            _style: &ResolvedStyle,
            max_width_px: Option<f32>,
        ) -> Measured {
            self.measure_str(content, max_width_px)
        }

        fn measure_button(
            &self,
            label: &str,
            _variant: ButtonVariant,
            _style: &ResolvedStyle,
            _max_width_px: Option<f32>,
        ) -> Measured {
            // Buttons never wrap — pad the label's natural width, fixed
            // height, same shape as the `mikui-graphics` theme's button box.
            let label_width = self.measure_str(label, None).size.width;
            Measured::new(label_width + 32.0, 36.0)
        }

        fn measure_text_field(
            &self,
            value: &str,
            placeholder: &str,
            _style: &ResolvedStyle,
            max_width_px: Option<f32>,
        ) -> Measured {
            // A text field fills whatever width it's given, same as a real
            // `<input>`; with no definite width (a Row's flex-basis query)
            // report the wider of value/placeholder's natural width, fixed
            // height matching the `mikui-graphics` theme's input box.
            match max_width_px {
                Some(width) => Measured::new(width, 28.0),
                None => {
                    let value_width = self.measure_str(value, None).size.width;
                    let placeholder_width = self.measure_str(placeholder, None).size.width;
                    Measured::new(value_width.max(placeholder_width), 28.0)
                }
            }
        }
    }

    /// Rebuilds `examples/showcase-common::create_showcase_ui`'s structure
    /// directly against `mikui_runtime::AppTree` (the same level
    /// `mikui-graphics`'s own walker tests build at) rather than depending on
    /// the `showcase-common`/`mikui` crates, which would add the `mikui` bridge
    /// and the features of its renderers to this crate's tests: Cargo adds up
    /// features, and `web` with `console` is refused.
    struct ShowcaseTree {
        tree: AppTree,
        header_row: NodeId,
        header_logo: NodeId,
        header_caption: NodeId,
        header_github: NodeId,
        main_container: NodeId,
        hero_heading: NodeId,
        buttons: [NodeId; 5],
    }

    fn build_showcase_tree() -> ShowcaseTree {
        let mut tree = AppTree::new();
        let root = tree.root();

        // #328: the real `create_showcase_ui` wraps its page in a
        // `ScrollArea` rather than a plain `View` — mirrored here so this
        // fixture's layout math matches the shipped structure exactly
        // (same box-clamp-but-let-content-overflow contract either way,
        // per `layout_container`/`layout_column_children`, but a `View`
        // and a `ScrollArea` differ in their own column-shrink floor —
        // see `distribute_main_axis`'s doc comment — so this choice is
        // not cosmetic).
        let page = tree.push_scroll_area(root, "flex-1").unwrap();

        // Header
        let header = tree.push_view(page, "border-b").unwrap();
        let header_row = tree
            .push_view(
                header,
                "container mx-auto px-4 h-16 flex items-center justify-between",
            )
            .unwrap();
        let logo_group = tree
            .push_view(header_row, "flex items-center space-x-4")
            .unwrap();
        let header_logo = tree
            .push_text(
                logo_group,
                // #569: mirrors `create_showcase_ui`'s own corrected
                // branding text — was the stale "miklabs/ui".
                "Mik/ui",
                TextVariant::Heading2,
                "text-xl font-semibold",
            )
            .unwrap();
        let header_caption = tree
            .push_text(
                logo_group,
                "Modern UI toolkit for Rust, C, C++ & Python",
                TextVariant::Caption,
                "text-sm text-muted-foreground hidden sm:block",
            )
            .unwrap();
        let actions_group = tree
            .push_view(header_row, "flex items-center gap-4")
            .unwrap();
        let action = tree.actions_mut().register_local(|ctx| ctx.mark_dirty());
        let header_github = tree
            .push_button(
                actions_group,
                "GitHub",
                ButtonVariant::Ghost,
                "",
                Some(action),
            )
            .unwrap();

        // Main content
        let main = tree.push_view(page, "flex-1").unwrap();
        let main_container = tree
            .push_view(main, "container mx-auto py-8 px-4 max-w-4xl space-y-8")
            .unwrap();

        let hero = tree.push_view(main_container, "text-center mb-12").unwrap();
        let hero_heading = tree
            .push_text(
                hero,
                // #569: mirrors `create_showcase_ui`'s own corrected
                // branding text — see `header_logo` above.
                "Mik/ui Component Library",
                TextVariant::Heading1,
                "text-4xl font-bold tracking-tight text-foreground mb-4",
            )
            .unwrap();
        tree.push_text(
            hero,
            "Beautiful, accessible components for Rust, C, C++ & Python",
            TextVariant::Caption,
            "text-xl text-muted-foreground",
        )
        .unwrap();

        let card = tree
            .push_view(
                main_container,
                "rounded-lg border bg-card text-card-foreground shadow-sm p-6",
            )
            .unwrap();
        let card_header = tree.push_view(card, "mb-6").unwrap();
        tree.push_text(
            card_header,
            "Button Components",
            TextVariant::Heading2,
            "text-2xl font-semibold leading-none tracking-tight",
        )
        .unwrap();
        tree.push_text(
            card_header,
            "Various button styles and variants",
            TextVariant::Caption,
            "text-sm text-muted-foreground mt-2",
        )
        .unwrap();
        let button_row = tree.push_view(card, "flex flex-wrap gap-4").unwrap();
        let button_specs = [
            ("Primary", ButtonVariant::Primary),
            ("Secondary", ButtonVariant::Secondary),
            ("Destructive", ButtonVariant::Destructive),
            ("Outline", ButtonVariant::Outline),
            ("Ghost", ButtonVariant::Ghost),
        ];
        let mut buttons = [NodeId::from_raw(0, 0); 5];
        for (i, (label, variant)) in button_specs.into_iter().enumerate() {
            buttons[i] = tree
                .push_button(button_row, label, variant, "", None)
                .unwrap();
        }

        // Footer
        let footer = tree.push_view(page, "border-t mt-auto").unwrap();
        let footer_row = tree
            .push_view(footer, "container mx-auto px-4 py-6")
            .unwrap();
        let footer_flex = tree
            .push_view(
                footer_row,
                "flex flex-col sm:flex-row items-center justify-between gap-4 text-sm text-muted-foreground",
            )
            .unwrap();
        tree.push_text(footer_flex, "Built with Rust", TextVariant::Caption, "")
            .unwrap();

        ShowcaseTree {
            tree,
            header_row,
            header_logo,
            header_caption,
            header_github,
            main_container,
            hero_heading,
            buttons,
        }
    }

    #[test]
    fn canonical_showcase_layout_lays_out_the_tree() {
        let showcase = build_showcase_tree();
        let measure = FakeMeasure::new();
        let result = compute_layout(&showcase.tree, Size::new(1200.0, 900.0), &measure);

        // AC: "At least one test lays out the canonical showcase tree."
        assert!(
            result.len() > 10,
            "expected the full showcase tree to be laid out"
        );

        // `h-16` on the header row resolves to a fixed 64px height.
        let header_row = result.get(showcase.header_row).unwrap();
        assert!((header_row.size.height - 64.0).abs() < 0.01);

        // `items-center` centers both flex groups within that 64px band: a
        // leaf's own height is well under 64px, so the github button's top
        // must sit strictly after the row's top and its bottom strictly
        // before the row's bottom.
        let github = result.get(showcase.header_github).unwrap();
        assert!(github.size.height < 64.0);
        assert!(github.origin.y > header_row.origin.y);
        assert!(github.bottom() < header_row.bottom());

        // `justify-between`: the logo group (left) sits strictly before the
        // github button (right) — they must not overlap on the main axis.
        let logo = result.get(showcase.header_logo).unwrap();
        assert!(github.origin.x > logo.right());

        // `hidden sm:block` (#473): at this 1200px viewport — at/above the
        // `sm:` breakpoint — the `sm:block` override wins, so the caption
        // gets a real entry rather than staying hidden. See
        // `header_caption_is_hidden_below_sm_and_visible_at_and_above_it`
        // for the narrow-viewport (below `sm:`) half of this behavior.
        assert!(result.get(showcase.header_caption).is_some());

        // `max-w-4xl` + `mx-auto`: at a wide viewport the main container
        // clamps to 896px and centers within the 1200px-wide page.
        let main = result.get(showcase.main_container).unwrap();
        assert!((main.size.width - 896.0).abs() < 0.01);
        assert!(
            main.origin.x > 0.0,
            "mx-auto must center the clamped container"
        );

        // Every button in the wrap row got a rect.
        for id in showcase.buttons {
            assert!(result.get(id).is_some());
        }

        // The hero heading (`text-4xl`) must be present and non-zero sized.
        let heading = result.get(showcase.hero_heading).unwrap();
        assert!(heading.size.width > 0.0 && heading.size.height > 0.0);
    }

    #[test]
    fn header_caption_is_hidden_below_sm_and_visible_at_and_above_it() {
        // #473: `text-sm text-muted-foreground hidden sm:block` on the
        // showcase header caption — generalizing #437's viewport-aware
        // breakpoint plumbing from `Input`'s font size to the parser's own
        // `sm:`/`md:` no-op. Below `640px` (`mikui_runtime::style::
        // BREAKPOINT_SM_PX`) the base `hidden` utility wins and the
        // caption gets no layout entry at all; at and above it,
        // `sm:block` wins and it does.
        let showcase = build_showcase_tree();
        let measure = FakeMeasure::new();

        let narrow = compute_layout(&showcase.tree, Size::new(639.0, 900.0), &measure);
        assert!(narrow.get(showcase.header_caption).is_none());

        let at_breakpoint = compute_layout(&showcase.tree, Size::new(640.0, 900.0), &measure);
        assert!(at_breakpoint.get(showcase.header_caption).is_some());

        let wide = compute_layout(&showcase.tree, Size::new(1200.0, 900.0), &measure);
        assert!(wide.get(showcase.header_caption).is_some());
    }

    #[test]
    fn sm_flex_row_switches_from_column_to_row_at_the_sm_breakpoint() {
        // #473: `flex-col sm:flex-row` (the showcase footer's own class
        // string, minus the unrelated utilities) — below `sm:` two
        // children stack in a column (second child's top strictly after
        // the first's bottom); at/above `sm:` `sm:flex-row` switches them
        // to a row (same top, side by side).
        let mut tree = AppTree::new();
        let root = tree.root();
        let parent = tree.push_view(root, "flex flex-col sm:flex-row").unwrap();
        let first_id = tree
            .push_text(parent, "one", TextVariant::Body, "")
            .unwrap();
        let second_id = tree
            .push_text(parent, "two", TextVariant::Body, "")
            .unwrap();
        let measure = FakeMeasure::new();

        let narrow = compute_layout(&tree, Size::new(600.0, 900.0), &measure);
        let first = narrow.get(first_id).unwrap();
        let second = narrow.get(second_id).unwrap();
        assert!(
            second.origin.y > first.origin.y,
            "below sm:, flex-col must stack the children vertically"
        );

        let wide = compute_layout(&tree, Size::new(1200.0, 900.0), &measure);
        let first = wide.get(first_id).unwrap();
        let second = wide.get(second_id).unwrap();
        assert!(
            (first.origin.y - second.origin.y).abs() < 0.01,
            "at/above sm:, flex-row must lay the children out side by side"
        );
        assert!(second.origin.x > first.origin.x);
    }

    #[test]
    fn a_table_row_lays_its_cells_out_side_by_side_with_no_flex_class() {
        // #274: `NodeKind::TableRow` is row-direction *intrinsically*
        // (`direction()`'s own `matches!(kind, NodeKind::TableRow(_))`
        // check) — `mikui-core`'s `Table` builder deliberately seeds no
        // `flex` class into the row (it would also leak into `mikui-web`'s
        // `<tr>` DOM output), so this must hold with a bare, class-less
        // `TableRow`.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let table = tree.push_table_unchecked(root, empty_class());
        let section = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row = tree.push_table_row_unchecked(section, empty_class());
        let first =
            tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, empty_class());
        let second =
            tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, empty_class());
        let first_text = tree.push_text(first, "A", TextVariant::Body, "").unwrap();
        let second_text = tree.push_text(second, "B", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 900.0), &measure);
        let first_rect = result.get(first_text).unwrap();
        let second_rect = result.get(second_text).unwrap();
        assert!(
            (first_rect.origin.y - second_rect.origin.y).abs() < 0.01,
            "a TableRow's cells must share the same row, not stack vertically"
        );
        assert!(
            second_rect.origin.x > first_rect.origin.x,
            "the second cell must sit to the right of the first"
        );
    }

    #[test]
    fn table_columns_with_matching_flex_1_classes_stay_aligned_as_the_table_grows() {
        // #274 review round 3 (P1): `flex-1` cells on every row used to be
        // distributed per row, via `layout_row_children` — the same path
        // any other Row-direction box goes through. Growth adds on top of
        // each row's own content basis, and basis differs whenever rows'
        // own content does, so two rows with the *identical* `flex-1`
        // class diverged once the table had to grow to fill its 600px
        // box: `Name`/`Status` landed the second column at x=292, while
        // `Ada Lovelace`/`Active` landed it at x=324 — reproducing the
        // review's own numbers exactly. `layout_table` negotiates every
        // column's basis once across all rows before growing, so both
        // rows must land on the exact same second-column x.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let flex1 = || mikui_runtime::StyleClass::from_str("flex-1".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let header = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Header,
            empty_class(),
        );
        let header_row = tree.push_table_row_unchecked(header, empty_class());
        let h1 = tree.push_table_cell_unchecked(
            header_row,
            mikui_runtime::TableCellKind::ColumnHeader,
            flex1(),
        );
        let h2 = tree.push_table_cell_unchecked(
            header_row,
            mikui_runtime::TableCellKind::ColumnHeader,
            flex1(),
        );
        tree.push_text(h1, "Name", TextVariant::Body, "").unwrap();
        let h2_text = tree.push_text(h2, "Status", TextVariant::Body, "").unwrap();

        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let body_row = tree.push_table_row_unchecked(body, empty_class());
        let b1 =
            tree.push_table_cell_unchecked(body_row, mikui_runtime::TableCellKind::Data, flex1());
        let b2 =
            tree.push_table_cell_unchecked(body_row, mikui_runtime::TableCellKind::Data, flex1());
        tree.push_text(b1, "Ada Lovelace", TextVariant::Body, "")
            .unwrap();
        let b2_text = tree.push_text(b2, "Active", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 900.0), &measure);
        let header_x = result.get(h2_text).unwrap().origin.x;
        let body_x = result.get(b2_text).unwrap().origin.x;
        assert!(
            (header_x - body_x).abs() < 0.01,
            "flex-1 columns must land at the same x in every row, got header={header_x} body={body_x}"
        );
    }

    #[test]
    fn table_columns_with_matching_fixed_widths_stay_aligned_when_shrinking_below_content() {
        // #274 review round 3 (P1): the same cross-row divergence also
        // reproduced with a *fixed* `w-24` class on every cell once the
        // table was constrained narrower than its content (100px, with
        // content wide enough to force a shrink) — rows shrink toward
        // their own min-content floor, and that floor differs whenever
        // rows' content does. The review's own numbers: x=50 vs x=80.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w24 = || mikui_runtime::StyleClass::from_str("w-24".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let header = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Header,
            empty_class(),
        );
        let header_row = tree.push_table_row_unchecked(header, empty_class());
        let h1 = tree.push_table_cell_unchecked(
            header_row,
            mikui_runtime::TableCellKind::ColumnHeader,
            w24(),
        );
        let h2 = tree.push_table_cell_unchecked(
            header_row,
            mikui_runtime::TableCellKind::ColumnHeader,
            w24(),
        );
        tree.push_text(h1, "AAAAAA", TextVariant::Body, "").unwrap();
        let h2_text = tree.push_text(h2, "B", TextVariant::Body, "").unwrap();

        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let body_row = tree.push_table_row_unchecked(body, empty_class());
        let b1 =
            tree.push_table_cell_unchecked(body_row, mikui_runtime::TableCellKind::Data, w24());
        let b2 =
            tree.push_table_cell_unchecked(body_row, mikui_runtime::TableCellKind::Data, w24());
        tree.push_text(b1, "AAAAAA", TextVariant::Body, "").unwrap();
        let b2_text = tree.push_text(b2, "B", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(100.0, 900.0), &measure);
        let header_x = result.get(h2_text).unwrap().origin.x;
        let body_x = result.get(b2_text).unwrap().origin.x;
        assert!(
            (header_x - body_x).abs() < 0.01,
            "w-24 columns must land at the same x in every row even when shrinking, got header={header_x} body={body_x}"
        );
    }

    #[test]
    fn a_tables_intrinsic_width_is_the_sum_of_each_columns_own_widest_cell_not_the_widest_row() {
        // #274 review round 4 (P1): a `Table`'s intrinsic width used to
        // come from the generic container formula every other container
        // arm uses — for a Column-direction wrapper (a `TableSection`'s
        // rows, a `Table`'s sections), that's the *widest single child*,
        // which here means the widest single *row*'s own sum of its
        // cells. With row0 = [80px, 8px] (sum 88) and row1 = [8px, 80px]
        // (sum 88, same total, mismatched columns), that formula reports
        // 88 — but the columns' own true combined width (max(80,8) +
        // max(8,80) = 160) is what final layout actually renders. An
        // ample-space flex row sibling, positioned from that wrong 88px
        // natural width, would then overlap the table's real 160px of
        // rendered columns.
        let mut tree = AppTree::new();
        let root = tree.root();
        let outer_row = tree.push_view(root, "flex").unwrap();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w = |units: u32| mikui_runtime::StyleClass::from_str(format!("w-{units}"));
        // A bare table fills a row; `w-max` keeps it as wide as its content.
        let content = mikui_runtime::StyleClass::from_str("w-max".to_string());
        let table = tree.push_table_unchecked(outer_row, content);
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row0 = tree.push_table_row_unchecked(body, empty_class());
        let r0c0 = tree.push_table_cell_unchecked(row0, mikui_runtime::TableCellKind::Data, w(20));
        let r0c1 = tree.push_table_cell_unchecked(row0, mikui_runtime::TableCellKind::Data, w(2));
        let r0c0_text = tree.push_text(r0c0, "", TextVariant::Body, "").unwrap();
        let r0c1_text = tree.push_text(r0c1, "", TextVariant::Body, "").unwrap();
        let row1 = tree.push_table_row_unchecked(body, empty_class());
        let r1c0 = tree.push_table_cell_unchecked(row1, mikui_runtime::TableCellKind::Data, w(2));
        let r1c1 = tree.push_table_cell_unchecked(row1, mikui_runtime::TableCellKind::Data, w(20));
        let r1c0_text = tree.push_text(r1c0, "", TextVariant::Body, "").unwrap();
        let r1c1_text = tree.push_text(r1c1, "", TextVariant::Body, "").unwrap();
        let sibling = tree.push_view(outer_row, "w-8").unwrap();

        let measure = FakeMeasure::new();
        // Ample space: the sibling's own position only depends on how
        // wide the table reports its own intrinsic size as, never on any
        // shrink/grow negotiation at the outer row.
        let result = compute_layout(&tree, Size::new(900.0, 600.0), &measure);
        let sibling_rect = result.get(sibling).unwrap();
        assert!(
            (sibling_rect.origin.x - 160.0).abs() < 0.01,
            "the sibling must start after the table's true 160px column total, got x={}",
            sibling_rect.origin.x
        );

        // And the table's own columns must render within that same
        // 160px, not past it into the sibling's own box.
        let col1_x = result.get(r0c1_text).unwrap().origin.x;
        assert!(
            (col1_x - 88.0).abs() < 0.01,
            "column 1's text must be at x=88 (column 0's 80px and 8px padding), got {col1_x}"
        );
        for id in [r0c0_text, r0c1_text, r1c0_text, r1c1_text] {
            let rect = result.get(id).unwrap();
            assert!(
                rect.origin.x + rect.size.width <= sibling_rect.origin.x + 0.01,
                "no cell may extend past the sibling's own starting x, got {rect:?}"
            );
        }
    }

    #[test]
    fn a_table_rows_own_padding_is_subtracted_from_the_column_budget_before_negotiating() {
        // #274 review round 4 (P2): columns used to be negotiated against
        // the table's *entire* inner width, with no allowance for a
        // row's own `px-*` padding — a 200px table with a padded (`px-4`,
        // 16px/side) row and two `flex-1` cells handed each cell half of
        // the *unreduced* 200px, then started placing them 16px inset,
        // overflowing the table's own box by exactly the padding.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let table = tree.push_table_unchecked(
            root,
            mikui_runtime::StyleClass::from_str("w-50".to_string()),
        );
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row = tree.push_table_row_unchecked(
            body,
            mikui_runtime::StyleClass::from_str("px-4".to_string()),
        );
        let flex1 = || mikui_runtime::StyleClass::from_str("flex-1".to_string());
        let c0 = tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, flex1());
        let c1 = tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, flex1());
        let c0_text = tree.push_text(c0, "", TextVariant::Body, "").unwrap();
        let c1_text = tree.push_text(c1, "", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let table_rect = result.get(table).unwrap();
        assert!(
            (table_rect.size.width - 200.0).abs() < 0.01,
            "w-50 must still render the table itself at 200px, got {}",
            table_rect.size.width
        );
        let c0_rect = result.get(c0_text).unwrap();
        let c1_rect = result.get(c1_text).unwrap();
        let right_edge = c1_rect.origin.x + c1_rect.size.width;
        assert!(
            right_edge <= table_rect.size.width + 0.01,
            "the row's own px-4 padding must come out of the column budget, \
             not be added on top of it — right edge {right_edge} must stay \
             within the table's own {}px box",
            table_rect.size.width
        );
        assert!(
            c0_rect.origin.x >= 16.0 - 0.01,
            "the first cell must still start inset by the row's own left padding, got {}",
            c0_rect.origin.x
        );
    }

    #[test]
    fn a_table_places_cells_using_the_same_negotiated_gap_every_row_was_sized_against() {
        // #274 review round 4 (P2): column widths were negotiated using
        // the shared max gap across every row (so the row with the
        // *largest* `gap-*` never has its cells clipped), but then each
        // row placed its own cells using *its own* individual gap class
        // — a row with no gap at all packed its cells tighter than the
        // negotiation assumed, desyncing its own second column from
        // every other row's.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let gapped_row = tree.push_table_row_unchecked(
            body,
            mikui_runtime::StyleClass::from_str("gap-4".to_string()),
        );
        let g0 =
            tree.push_table_cell_unchecked(gapped_row, mikui_runtime::TableCellKind::Data, w20());
        let g1 =
            tree.push_table_cell_unchecked(gapped_row, mikui_runtime::TableCellKind::Data, w20());
        let g1_text = tree.push_text(g1, "", TextVariant::Body, "").unwrap();
        let _ = tree.push_text(g0, "", TextVariant::Body, "").unwrap();

        let plain_row = tree.push_table_row_unchecked(body, empty_class());
        let p0 =
            tree.push_table_cell_unchecked(plain_row, mikui_runtime::TableCellKind::Data, w20());
        let p1 =
            tree.push_table_cell_unchecked(plain_row, mikui_runtime::TableCellKind::Data, w20());
        let p1_text = tree.push_text(p1, "", TextVariant::Body, "").unwrap();
        let _ = tree.push_text(p0, "", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let gapped_x = result.get(g1_text).unwrap().origin.x;
        let plain_x = result.get(p1_text).unwrap().origin.x;
        assert!(
            (gapped_x - plain_x).abs() < 0.01,
            "both rows' second column must land at the same x — the row \
             with its own gap-4 class must not pull its cells closer \
             together than the shared negotiated gap, got gapped={gapped_x} plain={plain_x}"
        );
    }

    #[test]
    fn a_shrink_0_table_cell_never_shrinks_below_its_own_basis() {
        // #274 review round 4 (P2): column shrinking always floored at
        // `min_content_width`, ignoring `shrink-0` (#374) entirely — two
        // `w-24 shrink-0` cells (96px each) in a 100px table shrank to
        // 50px each instead of overflowing the table while keeping their
        // full 96px, the same "never shrinks, overflow instead" contract
        // an ordinary row's own `shrink-0` child already gets.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let table = tree.push_table_unchecked(
            root,
            mikui_runtime::StyleClass::from_str("w-25".to_string()),
        );
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row = tree.push_table_row_unchecked(body, empty_class());
        let shrink0 = || mikui_runtime::StyleClass::from_str("w-24 shrink-0".to_string());
        let c0 = tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, shrink0());
        let c1 = tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, shrink0());

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let table_rect = result.get(table).unwrap();
        assert!(
            (table_rect.size.width - 192.0).abs() < 0.01,
            "a w-25 table whose columns cannot shrink is as wide as them, got {}",
            table_rect.size.width
        );
        for (name, id) in [("first", c0), ("second", c1)] {
            let rect = result.get(id).unwrap();
            assert!(
                (rect.size.width - 96.0).abs() < 0.01,
                "the {name} shrink-0 cell must keep its full 96px basis \
                 even though the table can't fit both, got {}",
                rect.size.width
            );
        }
    }

    #[test]
    fn a_table_rows_second_column_lands_at_the_same_x_whether_or_not_that_row_has_its_own_padding()
    {
        // #274 review round 5: the column *budget* was already negotiated
        // against the shared, max-across-rows padding (round 4's P2), but
        // *placement* still started each row's own cursor from that row's
        // own actual padding — a row with no padding at all got "free"
        // extra room the negotiation never budgeted for, shifting its
        // columns relative to a padded row's. Reproduces the review's own
        // numbers: with a `px-4` row and a plain row, both `w-20`/`w-20`,
        // the second column landed at 96px in the padded row and 80px in
        // the other before this fix.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(
            root,
            mikui_runtime::StyleClass::from_str("w-50".to_string()),
        );
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let padded_row = tree.push_table_row_unchecked(
            body,
            mikui_runtime::StyleClass::from_str("px-4".to_string()),
        );
        let pr0 =
            tree.push_table_cell_unchecked(padded_row, mikui_runtime::TableCellKind::Data, w20());
        let pr1 =
            tree.push_table_cell_unchecked(padded_row, mikui_runtime::TableCellKind::Data, w20());

        let plain_row = tree.push_table_row_unchecked(body, empty_class());
        let qr0 =
            tree.push_table_cell_unchecked(plain_row, mikui_runtime::TableCellKind::Data, w20());
        let qr1 =
            tree.push_table_cell_unchecked(plain_row, mikui_runtime::TableCellKind::Data, w20());

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let padded_col1_x = result.get(pr1).unwrap().origin.x;
        let plain_col1_x = result.get(qr1).unwrap().origin.x;
        assert!(
            (padded_col1_x - plain_col1_x).abs() < 0.01,
            "both rows' second column must land at the same x regardless \
             of which row has its own px-4 — got padded={padded_col1_x} plain={plain_col1_x}"
        );
        assert!(
            (result.get(pr0).unwrap().origin.x - result.get(qr0).unwrap().origin.x).abs() < 0.01,
            "first column must also start at the same x in both rows"
        );
    }

    #[test]
    fn a_tighter_max_w_on_one_rows_cell_caps_the_whole_columns_width_not_just_that_cell() {
        // #274 review round 5: a column's resolved width came straight
        // from its widest cell's own basis, with `ceiling` (the tightest
        // `max-w-*` across every cell in that column) only ever consulted
        // while handing out extra free space to growers — never applied
        // to the basis itself. A `w-20` cell's 80px basis in one row and
        // a `max-w-10` cell's 40px ceiling in another row's *same* column
        // therefore resolved the column at 80px, which the `max-w-10`
        // cell then had to silently shrink itself back down to 40px for,
        // desyncing its own rendered box from the column every other
        // cell (and the row's own width accounting) used.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row_a = tree.push_table_row_unchecked(body, empty_class());
        let a0 = tree.push_table_cell_unchecked(
            row_a,
            mikui_runtime::TableCellKind::Data,
            mikui_runtime::StyleClass::from_str("max-w-10".to_string()),
        );
        let a1 = tree.push_table_cell_unchecked(row_a, mikui_runtime::TableCellKind::Data, w20());

        let row_b = tree.push_table_row_unchecked(body, empty_class());
        let b0 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());
        let b1 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let a0_width = result.get(a0).unwrap().size.width;
        let b0_width = result.get(b0).unwrap().size.width;
        assert!(
            (a0_width - 40.0).abs() < 0.01,
            "the max-w-10 cell must render at its own 40px ceiling, got {a0_width}"
        );
        assert!(
            (b0_width - 40.0).abs() < 0.01,
            "the column's other row's w-20 cell must be capped at the \
             same 40px the column resolved to, not keep its own 80px \
             basis, got {b0_width}"
        );
        let a1_x = result.get(a1).unwrap().origin.x;
        let b1_x = result.get(b1).unwrap().origin.x;
        assert!(
            (a1_x - 40.0).abs() < 0.01 && (b1_x - 40.0).abs() < 0.01,
            "the second column must start at x=40 in both rows, matching \
             the first column's capped width, got a1_x={a1_x} b1_x={b1_x}"
        );
    }

    #[test]
    fn a_shrink_0_cells_floor_overrides_another_rows_tighter_max_w_ceiling() {
        // #274 review round 6: round 5's basis-to-ceiling clamp (see the
        // test just above) went too far once a `shrink-0` cell is
        // involved — a `max-w-10` cell's 40px ceiling in one row must
        // not drag a *different* row's `w-20 shrink-0` cell in the same
        // column down below its own required 80px, overlapping the next
        // column (which the review reproduced starting at x=40 while the
        // shrink-0 cell's own content still rendered out to x=80).
        // `shrink-0`'s own "never shrinks" contract has to outrank
        // another cell's independent `max-w-*` preference.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row_a = tree.push_table_row_unchecked(body, empty_class());
        let a0 = tree.push_table_cell_unchecked(
            row_a,
            mikui_runtime::TableCellKind::Data,
            mikui_runtime::StyleClass::from_str("max-w-10".to_string()),
        );
        let a1 = tree.push_table_cell_unchecked(row_a, mikui_runtime::TableCellKind::Data, w20());

        let row_b = tree.push_table_row_unchecked(body, empty_class());
        let b0 = tree.push_table_cell_unchecked(
            row_b,
            mikui_runtime::TableCellKind::Data,
            mikui_runtime::StyleClass::from_str("w-20 shrink-0".to_string()),
        );
        let b1 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let b0_width = result.get(b0).unwrap().size.width;
        assert!(
            (b0_width - 80.0).abs() < 0.01,
            "the w-20 shrink-0 cell must keep its full 80px basis even \
             though another row's max-w-10 cell shares its column, got {b0_width}"
        );
        let a1_x = result.get(a1).unwrap().origin.x;
        let b1_x = result.get(b1).unwrap().origin.x;
        assert!(
            (a1_x - 80.0).abs() < 0.01 && (b1_x - 80.0).abs() < 0.01,
            "the second column must start at x=80 in both rows (the \
             shrink-0 cell's own required width), not x=40, got \
             a1_x={a1_x} b1_x={b1_x}"
        );
        let a0_width = result.get(a0).unwrap().size.width;
        assert!(
            (a0_width - 40.0).abs() < 0.01,
            "the max-w-10 cell must still render narrower than its own \
             column, at its own 40px ceiling, got {a0_width}"
        );
    }

    #[test]
    fn an_ordinary_cells_unbreakable_text_floor_overrides_another_rows_tighter_max_w_ceiling() {
        // #274 review round 7: round 6's fix only widened the ceiling for
        // an explicitly-`shrink-0` cell's floor — but a cell with no
        // `shrink-0` class at all can still have an unbreakable text
        // floor (no spaces to wrap on) just as real as `shrink-0`'s own
        // explicit contract. A `max-w-10` cell's 40px ceiling in one row
        // must not drag a *different*, plain (non-`shrink-0`) row's cell
        // containing one unbreakable 80px word down to 40px either — the
        // review reproduced that word still rendering at its full 80px,
        // overlapping the next column starting at x=40, despite
        // `layout_table`'s own box-model bookkeeping staying internally
        // consistent.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row_a = tree.push_table_row_unchecked(body, empty_class());
        let a0 = tree.push_table_cell_unchecked(
            row_a,
            mikui_runtime::TableCellKind::Data,
            mikui_runtime::StyleClass::from_str("max-w-10".to_string()),
        );
        let a1 = tree.push_table_cell_unchecked(row_a, mikui_runtime::TableCellKind::Data, w20());

        let row_b = tree.push_table_row_unchecked(body, empty_class());
        // No `w-*`, no `shrink-0` — just one unbreakable 10-char word
        // (80px at this test harness's 8px/char) with nothing to wrap on.
        let b0 = tree.push_table_cell_unchecked(
            row_b,
            mikui_runtime::TableCellKind::Data,
            empty_class(),
        );
        tree.push_text(b0, "XXXXXXXXXX", TextVariant::Body, "")
            .unwrap();
        let b1 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let b0_width = result.get(b0).unwrap().size.width;
        assert!(
            (b0_width - 96.0).abs() < 0.01,
            "the plain cell's unbreakable 80px word must not be forced \
             narrower just because another row's max-w-10 cell shares \
             its column, got {b0_width}"
        );
        let a1_x = result.get(a1).unwrap().origin.x;
        let b1_x = result.get(b1).unwrap().origin.x;
        assert!(
            (a1_x - 96.0).abs() < 0.01 && (b1_x - 96.0).abs() < 0.01,
            "the second column must start at x=96 in both rows (the \
             unbreakable word's width and padding), not x=40, got \
             a1_x={a1_x} b1_x={b1_x}"
        );
        let a0_width = result.get(a0).unwrap().size.width;
        assert!(
            (a0_width - 40.0).abs() < 0.01,
            "the max-w-10 cell must still render narrower than its own \
             column, at its own 40px ceiling, got {a0_width}"
        );
    }

    #[test]
    fn table_column_widths_agrees_with_compute_layouts_own_cell_rects() {
        // #274 review round 8: "Route column width distribution for ALL
        // backends through the shared layout engine (F1) so Web, Console
        // and WGPU agree" — `mkui-web`/`mkui-console` have no nested-box
        // layout pass of their own to read a `TableCell`'s rect out of,
        // so they call the new public `table_column_widths` directly
        // instead of `compute_layout`'s full tree walk. This pins that
        // the two can never disagree: the same `max-w-10`/`w-20`
        // same-column-conflict shape round 5/6's own tests use, checked
        // both ways.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let w20 = || mikui_runtime::StyleClass::from_str("w-20".to_string());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row_a = tree.push_table_row_unchecked(body, empty_class());
        let a0 = tree.push_table_cell_unchecked(
            row_a,
            mikui_runtime::TableCellKind::Data,
            mikui_runtime::StyleClass::from_str("max-w-10".to_string()),
        );
        let a1 = tree.push_table_cell_unchecked(row_a, mikui_runtime::TableCellKind::Data, w20());
        let row_b = tree.push_table_row_unchecked(body, empty_class());
        let b0 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());
        let b1 = tree.push_table_cell_unchecked(row_b, mikui_runtime::TableCellKind::Data, w20());

        let measure = FakeMeasure::new();
        let viewport = Size::new(600.0, 600.0);
        let result = compute_layout(&tree, viewport, &measure);
        let via_compute_layout = [
            result.get(a0).unwrap().size.width,
            result.get(a1).unwrap().size.width,
        ];
        let via_compute_layout_other_row = [
            result.get(b0).unwrap().size.width,
            result.get(b1).unwrap().size.width,
        ];
        assert_eq!(
            via_compute_layout, via_compute_layout_other_row,
            "both rows must already agree on column widths via compute_layout \
             (sanity check before comparing against the standalone entry point)"
        );

        let via_table_column_widths =
            table_column_widths(&tree, &measure, viewport.width, table, viewport.width);
        assert_eq!(
            via_table_column_widths,
            via_compute_layout.to_vec(),
            "the standalone table_column_widths entry point must return \
             exactly the same per-column widths compute_layout's own \
             layout_table arm settles on for the identical tree"
        );
    }

    #[test]
    fn a_table_rows_own_explicit_height_is_not_overridden_by_its_content() {
        // #274 review round 6: `layout_table`'s hand-rolled row/section
        // stacking never consulted `explicit_height_px` at all — only
        // the row's own *content* height fed `row_height`, unlike every
        // other container (`layout_container`'s `own_height`), which
        // resolves `explicit_height_px(style).unwrap_or(content)`. An
        // `h-16` (64px) row with short content rendered at its content's
        // own much smaller height instead.
        let mut tree = AppTree::new();
        let root = tree.root();
        let empty_class = || mikui_runtime::StyleClass::from_str(String::new());
        let table = tree.push_table_unchecked(root, empty_class());
        let body = tree.push_table_section_unchecked(
            table,
            mikui_runtime::TableSectionKind::Body,
            empty_class(),
        );
        let row = tree.push_table_row_unchecked(
            body,
            mikui_runtime::StyleClass::from_str("h-16".to_string()),
        );
        let cell =
            tree.push_table_cell_unchecked(row, mikui_runtime::TableCellKind::Data, empty_class());
        tree.push_text(cell, "", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(600.0, 600.0), &measure);
        let row_height = result.get(row).unwrap().size.height;
        assert!(
            (row_height - 64.0).abs() < 0.01,
            "an h-16 row must render at its own explicit 64px, not its \
             content's much smaller height, got {row_height}"
        );
    }

    #[test]
    fn max_w_4xl_container_goes_full_width_on_a_narrow_viewport() {
        let showcase = build_showcase_tree();
        let measure = FakeMeasure::new();
        let result = compute_layout(&showcase.tree, Size::new(500.0, 900.0), &measure);
        let main = result.get(showcase.main_container).unwrap();
        // Viewport (500) minus the page's own px-4 contributions is below
        // 896px, so `max-w-4xl` never actually clamps — the container
        // takes the full available width instead.
        assert!(main.size.width < 896.0);
        assert!(main.origin.x >= 0.0 && main.origin.x < 1.0);
    }

    #[test]
    fn buttons_wrap_onto_a_second_line_at_a_narrow_viewport() {
        let showcase = build_showcase_tree();
        let measure = FakeMeasure::new();
        // Narrow enough that five buttons (each ~96-176px wide via the fake
        // measurer) cannot fit on one line.
        let result = compute_layout(&showcase.tree, Size::new(360.0, 900.0), &measure);
        let first = result.get(showcase.buttons[0]).unwrap();
        let last = result.get(showcase.buttons[4]).unwrap();
        assert!(
            last.origin.y > first.origin.y,
            "expected flex-wrap to push the last button onto a later line"
        );
    }

    #[test]
    fn explicit_width_overrides_column_stretch_without_a_max_width_clamp() {
        // #380: a plain `w-*` column child must not be stretched to the
        // column's full width the way the default `Align::Stretch` would
        // otherwise hand it — same precedence an explicit `h-*` already has
        // over the column's height stretch budget.
        let mut tree = AppTree::new();
        let root = tree.root();
        let child = tree.push_view(root, "w-80").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 600.0), &measure);
        let child_rect = result.get(child).unwrap();
        assert!((child_rect.size.width - 320.0).abs() < 0.01);
    }

    #[test]
    fn numeric_max_width_clamps_in_a_wide_parent_and_fills_a_narrow_one() {
        // #380's generalization of `max-w-4xl`: any `max-w-N` clamps the
        // same way, and only when the available width actually exceeds it.
        let mut tree = AppTree::new();
        let root = tree.root();
        let child = tree.push_view(root, "max-w-96").unwrap();
        let measure = FakeMeasure::new();

        let wide = compute_layout(&tree, Size::new(1000.0, 600.0), &measure);
        let wide_child = wide.get(child).unwrap();
        assert!((wide_child.size.width - 384.0).abs() < 0.01);

        let narrow = compute_layout(&tree, Size::new(200.0, 600.0), &measure);
        let narrow_child = narrow.get(child).unwrap();
        assert!((narrow_child.size.width - 200.0).abs() < 0.01);
    }

    #[test]
    fn explicit_width_and_max_width_combine_to_the_smaller_of_the_two() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let narrower_width = tree.push_view(root, "w-40 max-w-96").unwrap();
        let narrower_max = tree.push_view(root, "w-96 max-w-40").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 600.0), &measure);

        // w-40 (160px) is narrower than max-w-96 (384px) — the explicit
        // width is already under the clamp.
        assert!((result.get(narrower_width).unwrap().size.width - 160.0).abs() < 0.01);
        // max-w-40 (160px) is narrower than w-96 (384px) — the clamp wins.
        assert!((result.get(narrower_max).unwrap().size.width - 160.0).abs() < 0.01);
    }

    #[test]
    fn mx_auto_centers_an_explicit_width_column_child() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let child = tree.push_view(root, "w-80 mx-auto").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 600.0), &measure);
        let child_rect = result.get(child).unwrap();
        assert!((child_rect.size.width - 320.0).abs() < 0.01);
        assert!(
            (child_rect.origin.x - 340.0).abs() < 0.01,
            "(1000 - 320) / 2 = 340"
        );
    }

    #[test]
    fn padding_sits_inside_an_explicit_width_not_added_on_top() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let parent = tree.push_view(root, "w-80 p-4").unwrap();
        let text = tree.push_text(parent, "hi", TextVariant::Body, "").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 600.0), &measure);
        let parent_rect = result.get(parent).unwrap();
        assert!((parent_rect.size.width - 320.0).abs() < 0.01);
        let text_rect = result.get(text).unwrap();
        // p-4 = 4 * 4px = 16px inset on every side.
        assert!((text_rect.origin.x - 16.0).abs() < 0.01);
    }

    #[test]
    fn row_child_with_explicit_width_and_a_flex_1_sibling_do_not_overlap() {
        // Regression guard for the row (main-axis) half of #380: without
        // `layout_subtree_forced_width`, the `w-40` child's own class would
        // win back over the row's distributed final width inside
        // `layout_container`, desyncing its rendered size from the
        // position `layout_row_children` already committed to for its
        // `flex-1` sibling.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let fixed = tree.push_view(row, "w-40").unwrap();
        let grower = tree.push_view(row, "flex-1").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(500.0, 600.0), &measure);
        let fixed_rect = result.get(fixed).unwrap();
        let grower_rect = result.get(grower).unwrap();
        assert!((fixed_rect.size.width - 160.0).abs() < 0.01);
        assert!(
            (grower_rect.origin.x - (fixed_rect.origin.x + fixed_rect.size.width)).abs() < 0.01,
            "flex-1 sibling must start exactly where the w-40 sibling ends, no gap or overlap"
        );
    }

    #[test]
    fn row_shrink_renders_a_w_child_at_its_shrunk_width_not_its_own_class() {
        // A tighter regression than the no-overlap test above: a row too
        // narrow for a `w-40` (160px) child plus its empty `flex-1` sibling
        // forces `distribute_main_axis` to shrink the `w-40` child's own
        // basis down from 160px. `layout_row_children`'s render pass must
        // use that shrunk value, not let the child's own `w-*` class
        // reassert itself — the exact bug `layout_subtree_forced_width`
        // exists to prevent (#380).
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let fixed = tree.push_view(row, "w-40").unwrap();
        tree.push_view(row, "flex-1").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(50.0, 600.0), &measure);
        let fixed_rect = result.get(fixed).unwrap();
        assert!(
            fixed_rect.size.width < 160.0,
            "expected the w-40 child to shrink below its own 160px class in a 50px row, got {}",
            fixed_rect.size.width
        );
    }

    #[test]
    fn column_wrapper_around_an_explicit_width_grandchild_does_not_overlap_a_row_sibling() {
        // #380 review follow-up: `min_content_width`'s Column branch used to
        // floor a child's *contribution* to its own parent's min-content
        // width using the automatic-minimum-size formula (the smaller of its
        // own content floor and its `w-*`) — correct for a node's own
        // main-axis shrink floor, but wrong here, since a Column's cross
        // axis never actually shrinks a child below its explicit `w-*` (see
        // `layout_container`'s stretch-override precedence): the grandchild
        // below always renders at its own 320px regardless of what width
        // its Column wrapper is squeezed to. Before the fix, the wrapper's
        // own min-content floor came out as 0 (the grandchild's empty
        // content floor), so the row shrank the wrapper to 240px while the
        // grandchild still rendered at 320px, overlapping the next sibling
        // by 80px.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let wrapper = tree.push_view(row, "").unwrap();
        let grandchild = tree.push_view(wrapper, "w-80 h-10").unwrap();
        let sibling = tree.push_view(row, "w-40 h-10 shrink-0").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 600.0), &measure);

        let wrapper_rect = result.get(wrapper).unwrap();
        let grandchild_rect = result.get(grandchild).unwrap();
        let sibling_rect = result.get(sibling).unwrap();

        assert!(
            (wrapper_rect.size.width - 320.0).abs() < 0.01,
            "wrapper must not shrink below its unshrinkable w-80 child's width, got {}",
            wrapper_rect.size.width
        );
        assert!(
            (grandchild_rect.origin.x + grandchild_rect.size.width - sibling_rect.origin.x).abs()
                < 0.01,
            "the w-80 grandchild's right edge ({}) must land exactly at the shrink-0 \
             sibling's left edge ({}), no overlap",
            grandchild_rect.origin.x + grandchild_rect.size.width,
            sibling_rect.origin.x
        );
    }

    #[test]
    fn a_leaf_s_w_class_never_inflates_its_column_wrapper_s_shrink_floor() {
        // #380 review follow-up: the Column-wrapper fix above must gate on
        // the child actually being a container — `natural_width`/
        // `layout_container` only ever honor `w-*` for a View/Card/
        // ScrollArea/Root; a `Text` leaf always renders at its own measured
        // content width regardless of any `w-*` class it happens to carry
        // (e.g. inherited from a shared class string). Reading `w-*`
        // unconditionally here would floor the wrapper at a width wider
        // than the leaf ever actually occupies, blocking a shrink that
        // should succeed instead of forcing visible overflow.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let wrapper = tree.push_view(row, "").unwrap();
        tree.push_text(wrapper, "hello world foo", TextVariant::Body, "w-80")
            .unwrap();
        let sibling = tree.push_view(row, "w-40 shrink-0").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(100.0, 600.0), &measure);

        let wrapper_rect = result.get(wrapper).unwrap();
        let sibling_rect = result.get(sibling).unwrap();

        // Correct floor is the text's longest-word min-content width (40px,
        // "hello"/"world" at 8px/char) — not the irrelevant `w-80` (320px),
        // and not its un-shrunk natural width (120px) either.
        assert!(
            (wrapper_rect.size.width - 40.0).abs() < 0.01,
            "expected the wrapper to shrink to its text's 40px word-wrap floor, got {}",
            wrapper_rect.size.width
        );
        assert!(
            (wrapper_rect.size.width + sibling_rect.size.width - 200.0).abs() < 0.01,
            "sanity: wrapper (40) + sibling (160) should total 200, got {}",
            wrapper_rect.size.width + sibling_rect.size.width
        );
    }

    #[test]
    fn row_wrapper_around_a_shrink_0_grandchild_does_not_overlap_a_row_sibling() {
        // Same bug family as the Column-wrapper test above (#380 review
        // follow-up), but through the *Row* arms of `min_content_width`
        // instead of the Column arm: `layout_row_children`'s own `line_min`
        // floors a `shrink-0` child at its natural (never-shrinks) basis
        // width, but `min_content_width`'s Row/Row-wrap branches recursed
        // into plain `min_content_width` on every child regardless of
        // `shrink_0`, so a `shrink-0` grandchild's contribution to its Row
        // wrapper's own min-content floor collapsed to its automatic-
        // minimum-size value (its empty content floor) instead of its real,
        // never-shrinks natural width — the same wrapper-shrinks-too-far,
        // grandchild-stays-wide overlap as the Column case.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let wrapper = tree.push_view(row, "flex").unwrap();
        let grandchild = tree.push_view(wrapper, "w-80 h-10 shrink-0").unwrap();
        let sibling = tree.push_view(row, "w-40 h-10 shrink-0").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 600.0), &measure);

        let wrapper_rect = result.get(wrapper).unwrap();
        let grandchild_rect = result.get(grandchild).unwrap();
        let sibling_rect = result.get(sibling).unwrap();

        assert!(
            (wrapper_rect.size.width - 320.0).abs() < 0.01,
            "wrapper must not shrink below its shrink-0 w-80 child's width, got {}",
            wrapper_rect.size.width
        );
        assert!(
            (grandchild_rect.origin.x + grandchild_rect.size.width - sibling_rect.origin.x).abs()
                < 0.01,
            "the w-80 grandchild's right edge ({}) must land exactly at the shrink-0 \
             sibling's left edge ({}), no overlap",
            grandchild_rect.origin.x + grandchild_rect.size.width,
            sibling_rect.origin.x
        );
    }

    #[test]
    fn max_width_clamp_during_grow_redistributes_freed_space_to_the_unclamped_sibling() {
        // #380 review follow-up: `distribute_main_axis`'s grow branch had
        // no notion of a per-child upper bound, so a `flex-1 max-w-40`
        // child grew to an even 250px share in a 500px row, then got
        // clamped down to 160px only inside `layout_container` — after
        // `layout_row_children` had already committed to 250px for
        // positioning the next sibling, leaving a 90px gap nobody used.
        // Real CSS flexbox redistributes a clamped child's unused growth
        // to its still-growable siblings instead.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let clamped = tree.push_view(row, "flex-1 max-w-40").unwrap();
        let grower = tree.push_view(row, "flex-1").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(500.0, 600.0), &measure);

        let clamped_rect = result.get(clamped).unwrap();
        let grower_rect = result.get(grower).unwrap();

        assert!(
            (clamped_rect.size.width - 160.0).abs() < 0.01,
            "expected max-w-40 to clamp its grown width to 160px, got {}",
            clamped_rect.size.width
        );
        assert!(
            (grower_rect.size.width - 340.0).abs() < 0.01,
            "expected the unclamped sibling to absorb the 90px max-w-40 couldn't use, got {}",
            grower_rect.size.width
        );
        assert!(
            (grower_rect.origin.x - (clamped_rect.origin.x + clamped_rect.size.width)).abs() < 0.01,
            "the unclamped sibling must start exactly where the clamped child ends, no gap"
        );
    }

    #[test]
    fn a_leaf_s_max_w_class_never_caps_its_own_flex_grow_share() {
        // #380 review follow-up: `line_max`'s own clamp must gate on
        // `is_container` the same way `column_child_min_width_contribution`
        // does — `max-w-*` only ever clamps a View/Card/ScrollArea/Root box
        // in `layout_container`, never a leaf's own measured size. A
        // `flex-1 max-w-40` `Text` leaf ("hi", 16px natural) and a plain
        // `flex-1` View (0px natural) in a 500px row split 484px of free
        // space evenly (242px each) on top of their own basis: the text's
        // basis grows to 16 + 242 = 258px, the view's to 0 + 242 = 242px.
        // Gating this wrong would instead cap the leaf at its irrelevant
        // 160px max-w-40 and hand the freed 98px to the sibling (340px),
        // the same way an actual `max-w-*` *container* sibling would.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let leaf = tree
            .push_text(row, "hi", TextVariant::Body, "flex-1 max-w-40")
            .unwrap();
        let grower = tree.push_view(row, "flex-1").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(500.0, 600.0), &measure);

        let leaf_rect = result.get(leaf).unwrap();
        let grower_rect = result.get(grower).unwrap();
        assert!(
            (grower_rect.size.width - 242.0).abs() < 0.01,
            "expected the Text leaf's irrelevant max-w-40 not to cap its grow share, \
             leaving the sibling at its even 242px share, got {}",
            grower_rect.size.width
        );
        assert!(
            (grower_rect.origin.x - (leaf_rect.origin.x + 258.0)).abs() < 0.01,
            "expected the sibling to start right after the leaf's grown 258px slot, got {}",
            grower_rect.origin.x
        );
    }

    /// A real `mikui-text` leaf measurer — satisfies the AC that text leaves
    /// are measured through an explicit callback into `mikui-text`, wired to
    /// the permanent bitmap debug-fallback system (ADR 0002).
    struct BitmapMeasure {
        system: BitmapTextSystem,
    }

    impl LeafMeasure for BitmapMeasure {
        fn measure_text(
            &self,
            content: &str,
            _variant: TextVariant,
            _style: &ResolvedStyle,
            max_width_px: Option<f32>,
        ) -> Measured {
            let font_size_px = 16.0;
            let spec = LayoutSpec {
                base_direction: Default::default(),
                font_id: FontId::BITMAP,
                font_generation: 0,
                font_size_px,
                line_height_px: (font_size_px * 1.25).max(font_size_px + 2.0),
                align: mikui_text::TextAlign::Start,
                max_lines: None,
                hinting: HintingMode::None,
                variations: VariationSettings::empty(),
                synthesis_flags: 0,
            };
            let runs = self
                .system
                .layout(content, &spec, max_width_px.map(|w| w.max(1.0)));
            let width = runs
                .iter()
                .flat_map(|r| r.glyphs.iter())
                .map(|g| g.x_px + g.x_advance_px)
                .fold(0.0_f32, f32::max);
            let height = spec.line_height_px * (runs.len().max(1) as f32);
            Measured::new(width, height)
        }

        fn measure_button(
            &self,
            label: &str,
            variant: ButtonVariant,
            style: &ResolvedStyle,
            _max_width_px: Option<f32>,
        ) -> Measured {
            let label_size = self
                .measure_text(label, TextVariant::Label, style, None)
                .size;
            let _ = variant;
            Measured::new(label_size.width + 32.0, 36.0)
        }

        fn measure_text_field(
            &self,
            value: &str,
            placeholder: &str,
            style: &ResolvedStyle,
            max_width_px: Option<f32>,
        ) -> Measured {
            match max_width_px {
                Some(width) => Measured::new(width, 28.0),
                None => {
                    let value_width = self
                        .measure_text(value, TextVariant::Body, style, None)
                        .size
                        .width;
                    let placeholder_width = self
                        .measure_text(placeholder, TextVariant::Body, style, None)
                        .size
                        .width;
                    Measured::new(value_width.max(placeholder_width), 28.0)
                }
            }
        }
    }

    #[test]
    fn canonical_showcase_layout_with_real_bitmap_text_system() {
        let showcase = build_showcase_tree();
        let measure = BitmapMeasure {
            system: BitmapTextSystem::new(),
        };
        let result = compute_layout(&showcase.tree, Size::new(1200.0, 900.0), &measure);
        assert!(result.len() > 10);
        let heading = result.get(showcase.hero_heading).unwrap();
        assert!(heading.size.width > 0.0 && heading.size.height > 0.0);
    }

    #[test]
    fn image_leaf_takes_its_intrinsic_size_without_flex_grow() {
        // #196: an `Image` with no `flex-1` gets exactly its own
        // intrinsic width/height as its final box — `avail_width` for a
        // non-growing Row child equals its natural width (see
        // `layout_row_children`'s basis-then-distribute shape), so this
        // is the common case, not a special one.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let image = tree
            .push_image(
                row,
                mikui_runtime::ImageSource::Texture(mikui_runtime::TextureHandle(1)),
                mikui_runtime::ImageFit::Cover,
                40,
                20,
                "",
            )
            .unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 300.0), &measure);
        let rect = result.get(image).unwrap();
        assert_eq!(rect.size.width, 40.0);
        assert_eq!(rect.size.height, 20.0);
    }

    #[test]
    fn flex_grow_image_fills_the_rows_free_width_but_keeps_its_intrinsic_height() {
        // #196: `flex-1` is the (only) mechanism that gives an `Image`'s
        // box a different aspect ratio than its own intrinsic one — the
        // exact scenario `ImageFit::Contain`/`Cover` exist to handle.
        // `layout_subtree`'s `Image` arm uses `avail_width` (the row's
        // already-distributed per-child budget) for width while keeping
        // the intrinsic height, so growing past the 40px natural width
        // must not also grow the 20px height.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let image = tree
            .push_image(
                row,
                mikui_runtime::ImageSource::Texture(mikui_runtime::TextureHandle(1)),
                mikui_runtime::ImageFit::Contain,
                40,
                20,
                "flex-1",
            )
            .unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 300.0), &measure);
        let rect = result.get(image).unwrap();
        assert!(
            rect.size.width > 40.0,
            "flex-1 must grow past the intrinsic width, got {}",
            rect.size.width
        );
        assert_eq!(
            rect.size.height, 20.0,
            "height stays the image's own intrinsic height"
        );
    }

    #[test]
    fn column_children_overflow_instead_of_overlapping_when_shorter_than_content() {
        // #328: two `View` siblings, each with real text content, whose
        // combined natural height exceeds a deliberately short viewport.
        // Before the fix, `distribute_main_axis` shrank both proportionally
        // with no floor, compressing each below its own text's required
        // height — the text inside then overflowed its own box downward,
        // past the next sibling's top, producing visible overlap. The
        // fix's contract: a `View` never shrinks below its subtree's own
        // natural height, so the second sibling's top must never land
        // above the first sibling's bottom, no matter how short the
        // viewport is.
        let mut tree = AppTree::new();
        let root = tree.root();
        let first = tree.push_view(root, "").unwrap();
        tree.push_text(
            first,
            "First section heading and a line of body copy under it",
            TextVariant::Heading2,
            "",
        )
        .unwrap();
        let second = tree.push_view(root, "").unwrap();
        tree.push_text(
            second,
            "Second section heading and a line of body copy under it",
            TextVariant::Heading2,
            "",
        )
        .unwrap();

        let measure = FakeMeasure::new();
        // Each `View`'s natural (unwrapped) text line is far taller than
        // this combined budget once both are present.
        let result = compute_layout(&tree, Size::new(200.0, 10.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();
        assert!(
            first_rect.bottom() <= second_rect.origin.y + 0.01,
            "siblings must never overlap: first bottom {} vs second top {}",
            first_rect.bottom(),
            second_rect.origin.y
        );

        // Each `View`'s own box must still be at least as tall as its
        // child's natural content height — the floor the fix adds.
        let first_text = result
            .iter()
            .find(|(id, _)| tree.get(*id).unwrap().parent == Some(first))
            .map(|(_, r)| r)
            .unwrap();
        assert!(
            first_rect.size.height + 0.01 >= first_text.size.height,
            "a View must not shrink below its own subtree's required height"
        );
    }

    #[test]
    fn canonical_showcase_tree_does_not_overlap_at_a_short_viewport() {
        // Same contract as the minimal repro above, exercised against the
        // full canonical showcase tree (header / hero / card / footer) at
        // a viewport far shorter than its natural content height.
        let showcase = build_showcase_tree();
        let measure = FakeMeasure::new();
        let result = compute_layout(&showcase.tree, Size::new(800.0, 300.0), &measure);

        let header_row = result.get(showcase.header_row).unwrap();
        let main = result.get(showcase.main_container).unwrap();
        assert!(
            header_row.bottom() <= main.origin.y + 0.01,
            "header must stay above the main content even when the window is too short: \
             header bottom {} vs main top {}",
            header_row.bottom(),
            main.origin.y
        );

        let heading = result.get(showcase.hero_heading).unwrap();
        assert!(
            heading.origin.y >= main.origin.y - 0.01,
            "hero heading must stay inside the main container's top edge"
        );
    }

    #[test]
    fn explicit_height_scroll_area_keeps_its_shrunk_size_not_its_h_class() {
        // #341 regression: a `ScrollArea` with an explicit `h-16` (64px)
        // class, shrunk to 36px by `distribute_main_axis` because a 64px
        // sibling leaves only 36px of a 100px viewport, must report its
        // own box at 36px — not silently revert to the explicit 64px on
        // `layout_column_children`'s re-resolve pass, which would push
        // its bottom edge 28px past the viewport.
        let mut tree = AppTree::new();
        let root = tree.root();
        let sibling = tree.push_view(root, "h-16").unwrap();
        let scroll = tree.push_scroll_area(root, "h-16").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);

        let sibling_rect = result.get(sibling).unwrap();
        let scroll_rect = result.get(scroll).unwrap();

        assert!(
            (sibling_rect.size.height - 64.0).abs() < 0.01,
            "the plain View sibling's own explicit height must be unaffected: got {}",
            sibling_rect.size.height
        );
        assert!(
            (scroll_rect.size.height - 36.0).abs() < 0.01,
            "the ScrollArea must keep the shrunk 36px the column assigned it, \
             not revert to its own explicit h-16 (64px): got {}",
            scroll_rect.size.height
        );
        assert!(
            scroll_rect.bottom() <= 100.0 + 0.01,
            "the ScrollArea's box must stay within the 100px viewport: bottom at {}",
            scroll_rect.bottom()
        );
    }

    #[test]
    fn explicit_height_scroll_area_shrinks_its_flex_1_descendant_too() {
        // #341 round-2 regression: forcing the ScrollArea's own
        // `.size.height` back to 36px (the test above) is not enough on
        // its own — a `flex-1` descendant *inside* that ScrollArea must
        // also be laid out against the 36px budget, not the box's own
        // explicit `h-16` (64px), or it overflows past the ScrollArea's
        // own corrected box. Same 100px viewport / 64px sibling / h-16
        // ScrollArea as above, but with an empty `flex-1` View inside the
        // ScrollArea standing in for arbitrary nested content.
        let mut tree = AppTree::new();
        let root = tree.root();
        let _sibling = tree.push_view(root, "h-16").unwrap();
        let scroll = tree.push_scroll_area(root, "h-16").unwrap();
        let inner = tree.push_view(scroll, "flex-1").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);

        let scroll_rect = result.get(scroll).unwrap();
        let inner_rect = result.get(inner).unwrap();

        assert!(
            (scroll_rect.size.height - 36.0).abs() < 0.01,
            "the ScrollArea must still be shrunk to 36px: got {}",
            scroll_rect.size.height
        );
        assert!(
            (inner_rect.size.height - 36.0).abs() < 0.01,
            "the flex-1 descendant must be laid out against the ScrollArea's \
             real 36px budget, not its explicit h-16 (64px): got {}",
            inner_rect.size.height
        );
        assert!(
            inner_rect.bottom() <= 100.0 + 0.01,
            "the flex-1 descendant's box must stay within the 100px viewport: bottom at {}",
            inner_rect.bottom()
        );
    }

    #[test]
    fn explicit_height_row_scroll_area_stretches_its_child_to_its_shrunk_size() {
        // #341 round-3 regression: `layout_container`'s Row-direction
        // `cross_override` derived straight from `explicit`, bypassing
        // `force_height`/`definite_target` entirely — so a row-flex
        // `ScrollArea.h-16` shrunk to 36px by the round-2 `force_height`
        // path still stretch-aligned its child against the stale 64px
        // explicit height instead of the real 36px budget. Same 100px
        // viewport / 64px sibling / h-16 ScrollArea shape as the two
        // column-axis tests above, but the ScrollArea is row-flex
        // (`"h-16 flex"`) and the inner child is cross-axis (height)
        // stretched rather than main-axis grown.
        let mut tree = AppTree::new();
        let root = tree.root();
        let _sibling = tree.push_view(root, "h-16").unwrap();
        let scroll = tree.push_scroll_area(root, "h-16 flex").unwrap();
        let inner = tree.push_view(scroll, "flex-1").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);

        let scroll_rect = result.get(scroll).unwrap();
        let inner_rect = result.get(inner).unwrap();

        assert!(
            (scroll_rect.size.height - 36.0).abs() < 0.01,
            "the row-flex ScrollArea must still be shrunk to 36px: got {}",
            scroll_rect.size.height
        );
        assert!(
            (inner_rect.size.height - 36.0).abs() < 0.01,
            "the row-flex child must be cross-axis stretched to the \
             ScrollArea's real 36px budget, not its explicit h-16 (64px): \
             got {}",
            inner_rect.size.height
        );
        assert!(
            inner_rect.bottom() <= 100.0 + 0.01,
            "the row-flex child's box must stay within the 100px viewport: bottom at {}",
            inner_rect.bottom()
        );
    }

    #[test]
    fn scroll_area_shrink_floor_is_zero_unlike_a_plain_view_sibling() {
        // #328: the one case where `ChildPlan::shrink_to_zero` actually
        // changes the outcome. A `View` sibling (natural height ~60px: 3
        // short wrapped lines at this width) and a `ScrollArea` sibling
        // (natural height ~200px: a much longer run of text) together
        // overflow a 100px viewport. The `View`'s floor is its own
        // natural height, so it must come out unchanged at ~60px; the
        // `ScrollArea`'s floor is zero, so it must absorb the entire
        // shortfall instead, landing at `100 - 60 = 40px` — not shared
        // proportionally the way two plain `View`s would split it.
        let mut tree = AppTree::new();
        let root = tree.root();
        let view = tree.push_view(root, "").unwrap();
        tree.push_text(
            view,
            "Three short lines of wrapped text sit here for the view",
            TextVariant::Body,
            "",
        )
        .unwrap();
        let scroll = tree.push_scroll_area(root, "").unwrap();
        tree.push_text(
            scroll,
            "A much longer run of text that wraps across many more lines \
             than the plain view above, so its natural content height is \
             far taller than the view's own and than the viewport itself",
            TextVariant::Body,
            "",
        )
        .unwrap();

        let measure = FakeMeasure::new();
        // Narrow width so both text blocks wrap into multiple lines; the
        // `View`'s natural height alone is already well under 100px, and
        // the `ScrollArea`'s is well over it.
        let result = compute_layout(&tree, Size::new(120.0, 100.0), &measure);

        let view_rect = result.get(view).unwrap();
        let scroll_rect = result.get(scroll).unwrap();

        // Sanity: without the budget constraint, the View's natural
        // height is far below 100px and the ScrollArea's is far above —
        // otherwise this test wouldn't actually exercise the shrink path
        // the way it's meant to.
        let natural = compute_layout(&tree, Size::new(120.0, 10_000.0), &measure);
        let view_natural = natural.get(view).unwrap().size.height;
        let scroll_natural = natural.get(scroll).unwrap().size.height;
        assert!(view_natural > 0.0 && view_natural < 100.0);
        assert!(scroll_natural > 100.0);

        assert!(
            (view_rect.size.height - view_natural).abs() < 0.01,
            "a plain View must never shrink below its own natural height: \
             natural {view_natural} vs got {}",
            view_rect.size.height
        );
        assert!(
            (scroll_rect.size.height - (100.0 - view_natural)).abs() < 0.01,
            "a ScrollArea's floor is zero, so it alone must absorb the \
             shortfall the View's unshrinkable floor leaves behind: \
             expected {} vs got {}",
            100.0 - view_natural,
            scroll_rect.size.height
        );
    }

    #[test]
    fn shrink_0_keeps_an_explicit_height_scroll_area_from_collapsing_to_zero() {
        // #374 regression: an explicit-height `ScrollArea` (unlike the
        // #328 test above, whose ScrollArea has no `h-*` at all and so
        // starts with a large natural-height shrink budget to absorb a
        // deficit from) can be squeezed all the way to a *zero*-height,
        // unreachable box once the deficit an unshrinkable sibling leaves
        // behind exceeds the ScrollArea's own explicit height — a 128px
        // (`h-32`) sibling plus a 64px (`h-16`) ScrollArea in a 100px
        // viewport leaves a 92px deficit, more than the ScrollArea's own
        // 64px, so it shrinks all the way to zero and the remaining 28px
        // deficit simply overflows (same as the sanity check below).
        // `shrink-0` opts the ScrollArea out of the zero floor, same as a
        // plain View/Card sibling already has, keeping it at its full
        // explicit 64px — the accepted trade-off being that the *column*
        // as a whole now overflows its own 100px box instead (same as any
        // other unshrinkable View/Card sibling already does today).
        let mut tree = AppTree::new();
        let root = tree.root();
        let sibling = tree.push_view(root, "h-32").unwrap();
        let without_shrink_0 = tree.push_scroll_area(root, "h-16").unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);

        let sibling_rect = result.get(sibling).unwrap();
        let collapsed_rect = result.get(without_shrink_0).unwrap();
        assert!(
            (sibling_rect.size.height - 128.0).abs() < 0.01,
            "sanity: the sibling's own explicit height is unaffected: got {}",
            sibling_rect.size.height
        );
        assert!(
            collapsed_rect.size.height < 0.01,
            "sanity: without `shrink-0`, a 128px sibling + 64px ScrollArea \
             in a 100px viewport must collapse the ScrollArea to zero (92px \
             deficit, more than its own 64px) — got {}; if this no longer \
             collapses, the scenario below isn't exercising the regression \
             this test guards against",
            collapsed_rect.size.height
        );

        let mut tree = AppTree::new();
        let root = tree.root();
        let sibling = tree.push_view(root, "h-32").unwrap();
        let scroll = tree.push_scroll_area(root, "h-16 shrink-0").unwrap();

        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);
        let sibling_rect = result.get(sibling).unwrap();
        let scroll_rect = result.get(scroll).unwrap();

        assert!(
            (sibling_rect.size.height - 128.0).abs() < 0.01,
            "the sibling's own explicit height is still unaffected: got {}",
            sibling_rect.size.height
        );
        assert!(
            (scroll_rect.size.height - 64.0).abs() < 0.01,
            "`shrink-0` must keep the ScrollArea at its full explicit h-16 \
             (64px), not shrink it toward zero: got {}",
            scroll_rect.size.height
        );
        assert!(
            scroll_rect.bottom() > 100.0 + 0.01,
            "the accepted trade-off: the column as a whole now overflows \
             its own 100px viewport instead of the ScrollArea collapsing — \
             bottom at {}",
            scroll_rect.bottom()
        );
    }

    #[test]
    fn row_shrink_0_scroll_area_floors_at_its_natural_width_not_min_content() {
        // #374 review round 3: `shrink-0`'s whole point (real CSS
        // `flex-shrink: 0`) is "never shrinks at all" — the test above
        // already confirms that on the **column** (height) axis, but
        // `layout_row_children`'s own floor for a non-`shrink_to_zero`
        // child was `min_content_width` unconditionally (#338's floor for
        // an *ordinary* `View`/`Card`, correct there), not the child's own
        // natural basis width — so a `shrink-0` `ScrollArea` on the row
        // (width) axis could still be compressed down to its min-content
        // width, same as if `shrink-0` had never been set.
        //
        // A fixed-width `Text` sibling (80px, never shrinks — a leaf, not
        // a container, so it never enters the shrink pool at all) plus a
        // `ScrollArea` wrapping "AAAAAAAAAA BB" (natural width 104px =
        // 13 chars * 8px; min-content width 80px = its longer word,
        // "AAAAAAAAAA", 10 chars * 8px) in a 150px Row: 80 + 104 = 184px,
        // a 34px deficit. Before this fix, the only shrinkable child
        // (the ScrollArea) would absorb all 34px off its *min-content*
        // floor too — see the same two children with no `shrink-0` below,
        // which shrinks all the way to 70px, narrower than even its own
        // 80px min-content width, the `ScrollArea`-absorbs-the-whole-
        // deficit contract #338/#328 always intended there. `shrink-0`
        // must instead keep it at its full natural 104px, leaving the
        // 34px deficit as genuine Row overflow — exactly the column
        // axis's own already-correct behaviour.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        tree.push_text(row, "FIXEDFIXED", TextVariant::Body, "")
            .unwrap();
        let without_shrink_0 = tree.push_scroll_area(row, "").unwrap();
        tree.push_text(without_shrink_0, "AAAAAAAAAA BB", TextVariant::Body, "")
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(150.0, 100.0), &measure);
        let collapsed_rect = result.get(without_shrink_0).unwrap();
        assert!(
            (collapsed_rect.size.width - 70.0).abs() < 0.01,
            "sanity: without `shrink-0`, the ScrollArea must absorb the \
             full 34px deficit off its zero floor (104 - 34 = 70px, below \
             even its own 80px min-content width) — got {}; if this no \
             longer matches, the scenario below isn't exercising the \
             regression this test guards against",
            collapsed_rect.size.width
        );

        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        tree.push_text(row, "FIXEDFIXED", TextVariant::Body, "")
            .unwrap();
        let scroll = tree.push_scroll_area(row, "shrink-0").unwrap();
        tree.push_text(scroll, "AAAAAAAAAA BB", TextVariant::Body, "")
            .unwrap();

        let result = compute_layout(&tree, Size::new(150.0, 100.0), &measure);
        let scroll_rect = result.get(scroll).unwrap();
        assert!(
            (scroll_rect.size.width - 104.0).abs() < 0.01,
            "`shrink-0` must keep the ScrollArea at its full natural width \
             (104px) on the row axis too, not shrink it toward its \
             min-content width (80px) or further: got {}",
            scroll_rect.size.width
        );
        assert!(
            scroll_rect.right() > 150.0 + 0.01,
            "the accepted trade-off: the Row as a whole now overflows its \
             own 150px viewport instead of the ScrollArea shrinking below \
             its natural width — right edge at {}",
            scroll_rect.right()
        );
    }

    #[test]
    fn row_children_floor_at_min_content_width_instead_of_collapsing_further() {
        // #338: mirrors #328's column (height) floor fix for the row
        // (width) axis. Two `View` children, each wrapping `Text` with two
        // whitespace-separated words of very different lengths, laid out
        // in a Row narrower than even their *combined* min-content width
        // (each child's longer word). Before this fix, `layout_row_children`
        // shrank with a flat zero floor, so both children would keep
        // shrinking past the point their longest word could still fit; the
        // fix's contract: a `View` child's row-axis floor is its own
        // min-content width, so it never shrinks narrower than that, and
        // any further shortfall surfaces as genuine overflow past the
        // Row's own box instead.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();

        let first = tree.push_view(row, "").unwrap();
        // Natural (unwrapped) width: 13 chars * 8px = 104px. Min-content
        // width: the longer word, "AAAAAAAAAA" (10 chars) = 80px.
        tree.push_text(first, "AAAAAAAAAA BB", TextVariant::Body, "")
            .unwrap();
        let second = tree.push_view(row, "").unwrap();
        // Natural width: 20 chars * 8px = 160px. Min-content width: the
        // longer word, "DDDDDDDDDDDDDDDD" (16 chars) = 128px.
        tree.push_text(second, "CCC DDDDDDDDDDDDDDDD", TextVariant::Body, "")
            .unwrap();

        let measure = FakeMeasure::new();
        // Narrower than the combined min-content width (80 + 128 = 208px),
        // so both children are forced all the way down to their own floors.
        let result = compute_layout(&tree, Size::new(150.0, 100.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();

        assert!(
            (first_rect.size.width - 80.0).abs() < 0.01,
            "expected the first child to floor at its min-content width (80px), got {}",
            first_rect.size.width
        );
        assert!(
            (second_rect.size.width - 128.0).abs() < 0.01,
            "expected the second child to floor at its min-content width (128px), got {}",
            second_rect.size.width
        );

        // Sanity: the floors together (208px) already exceed the 150px
        // Row budget — without them, the old zero floor would have let
        // both children keep shrinking proportionally to fit inside it.
        assert!(first_rect.size.width + second_rect.size.width > 150.0);
    }

    #[test]
    fn row_min_content_width_of_a_wrapping_child_is_its_widest_item_not_the_sum() {
        // #338 follow-up: a `flex-wrap` row's own min-content contribution
        // is bounded by its single widest child, not the sum of every
        // child's — a line break can fall between any two items, so
        // everything but the widest one can always drop onto its own
        // line. Getting this wrong (treating a wrapping row the same as a
        // non-wrapping one, i.e. summing) would make `button_row` below
        // floor at its full unwrapped width (88 + gap-4 (16px) + 72 = 176px)
        // and never shrink at all — worse than the pre-#338 zero floor,
        // which let it shrink and still wrap correctly.
        //
        // `button_row` ("Primary" 88px + "Ghost" 72px via the fake
        // measurer's button padding) sits inside an outer Row squeezed to
        // 60px — narrower than even `button_row`'s correct 88px floor (its
        // widest single button), so `button_row` must bottom out at 88px
        // (not 176px), and its buttons must still wrap onto separate lines
        // at that width.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let button_row = tree.push_view(row, "flex flex-wrap gap-4").unwrap();
        let primary = tree
            .push_button(button_row, "Primary", ButtonVariant::Primary, "", None)
            .unwrap();
        let ghost = tree
            .push_button(button_row, "Ghost", ButtonVariant::Ghost, "", None)
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(60.0, 100.0), &measure);

        let button_row_rect = result.get(button_row).unwrap();
        assert!(
            (button_row_rect.size.width - 88.0).abs() < 0.01,
            "expected button_row to floor at its widest child's width (88px), not \
             its full unwrapped sum (176px) or shrink past it: got {}",
            button_row_rect.size.width
        );

        let primary_rect = result.get(primary).unwrap();
        let ghost_rect = result.get(ghost).unwrap();
        assert!(
            ghost_rect.origin.y > primary_rect.origin.y,
            "the two buttons must still wrap onto separate lines at the floored \
             width: Primary top {} vs Ghost top {}",
            primary_rect.origin.y,
            ghost_rect.origin.y
        );
    }

    #[test]
    fn row_text_field_floors_at_a_small_fixed_width_not_its_full_value() {
        // #342 review follow-up: `min_content_width`'s `TextField` arm
        // originally floored at the field's own max-content width — the
        // full value/placeholder content width, same `measure_text_field`
        // call `natural_width` uses for its basis — instead of a small
        // fixed minimum. A `TextField` fills whatever width it's given
        // (see `TEXT_FIELD_MIN_WIDTH_PX`'s doc comment), so that was
        // strictly worse than the pre-#338 zero floor: a long value's
        // `View` wrapper would refuse to shrink below its full content
        // width at all, pushing a sibling clean out of the Row's own
        // viewport instead of just shrinking the field down to a usable
        // size.
        //
        // A 300px Row holds a `flex-1` `View` wrapping a `TextField` with
        // a 100-character value (800px via the fake measurer's 8px/char)
        // plus a 64px sibling `Button` ("Btn4": 4 chars * 8px + 32px
        // padding). The field's `View` must shrink enough to leave room
        // for the button, not hold its floor at the value's full width.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let field_wrapper = tree.push_view(row, "flex-1").unwrap();
        let long_value: String = "a".repeat(100);
        tree.push_text_field(field_wrapper, long_value, "", "", false, false, None)
            .unwrap();
        let button = tree
            .push_button(row, "Btn4", ButtonVariant::Primary, "", None)
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(300.0, 100.0), &measure);

        let field_wrapper_rect = result.get(field_wrapper).unwrap();
        let button_rect = result.get(button).unwrap();

        assert!(
            field_wrapper_rect.size.width < 700.0,
            "the TextField's wrapper must shrink well below the value's \
             full 800px content width, got {}",
            field_wrapper_rect.size.width
        );
        assert!(
            button_rect.right() <= 300.0 + 0.01,
            "the sibling Button must stay inside the 300px Row viewport \
             instead of being pushed out by an unshrinkable TextField: \
             got right edge {}",
            button_rect.right()
        );
    }

    #[test]
    fn scroll_area_box_clamps_to_the_viewport_while_its_child_keeps_its_natural_height() {
        // #328: a `ScrollArea` wrapping content taller than the viewport
        // must still report its own box at the viewport's height (so a
        // sibling laid out after it, or the window itself, is not pushed
        // around) while its child keeps its full natural height — the
        // overflow a scrollbar/clip would need to act on, not something
        // silently compressed away.
        let mut tree = AppTree::new();
        let root = tree.root();
        let scroll = tree.push_scroll_area(root, "flex-1").unwrap();
        tree.push_text(
            scroll,
            "A very long line of body copy that is much taller than the tiny viewport below",
            TextVariant::Body,
            "",
        )
        .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 50.0), &measure);

        let scroll_rect = result.get(scroll).unwrap();
        assert!(
            (scroll_rect.size.height - 50.0).abs() < 0.01,
            "ScrollArea's own box must clamp to the viewport budget, got {}",
            scroll_rect.size.height
        );

        let child = result
            .iter()
            .find(|(id, _)| tree.get(*id).unwrap().parent == Some(scroll))
            .map(|(_, r)| r)
            .unwrap();
        assert!(
            child.size.height > scroll_rect.size.height,
            "the child must keep its own natural (overflowing) height \
             instead of being shrunk to fit the box: child {} vs box {}",
            child.size.height,
            scroll_rect.size.height
        );
    }

    #[test]
    fn scroll_area_child_fills_a_viewport_taller_than_its_natural_content() {
        // #328: the mirror case — content shorter than the viewport.
        // `flex-1` on the `ScrollArea` must still let it (and transitively
        // its child, via the same re-resolve-on-grow pass every other
        // container uses) fill the available height, so large-window
        // layouts are unchanged from before this promotion.
        let mut tree = AppTree::new();
        let root = tree.root();
        let scroll = tree.push_scroll_area(root, "flex-1").unwrap();
        let inner = tree.push_view(scroll, "flex-1").unwrap();
        tree.push_text(inner, "short", TextVariant::Body, "")
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 400.0), &measure);

        let scroll_rect = result.get(scroll).unwrap();
        assert!(
            (scroll_rect.size.height - 400.0).abs() < 0.01,
            "ScrollArea must still grow to fill the viewport when content is short, got {}",
            scroll_rect.size.height
        );
        let inner_rect = result.get(inner).unwrap();
        assert!(
            (inner_rect.size.height - 400.0).abs() < 0.01,
            "a flex-1 descendant inside a short ScrollArea must still fill the viewport, got {}",
            inner_rect.size.height
        );
    }

    #[test]
    fn layout_result_translate_shifts_only_the_named_node() {
        // #328: `LayoutResult::translate` is the hook a host backend uses
        // to apply a `ScrollArea`'s live scroll offset post-layout. It
        // must move only the node it's given, leaving every other
        // already-computed rect (siblings, the node's own ancestors)
        // untouched.
        let mut tree = AppTree::new();
        let root = tree.root();
        let a = tree.push_view(root, "").unwrap();
        tree.push_text(a, "a", TextVariant::Body, "").unwrap();
        let b = tree.push_view(root, "").unwrap();
        tree.push_text(b, "b", TextVariant::Body, "").unwrap();

        let measure = FakeMeasure::new();
        let mut result = compute_layout(&tree, Size::new(200.0, 200.0), &measure);
        let a_before = result.get(a).unwrap();
        let b_before = result.get(b).unwrap();

        result.translate(a, Point::new(0.0, -15.0));

        let a_after = result.get(a).unwrap();
        assert!((a_after.origin.y - (a_before.origin.y - 15.0)).abs() < 0.001);
        assert_eq!(a_after.size, a_before.size, "translate must not resize");
        assert_eq!(
            result.get(b).unwrap(),
            b_before,
            "an untranslated sibling must be unaffected"
        );
    }

    #[test]
    fn image_without_flex_grow_keeps_its_intrinsic_width_under_a_stretch_aligned_column() {
        // Regression: a `Column`'s default `Align::Stretch` hands *every*
        // child the full `inner_width` as `avail_width` regardless of
        // child kind (see `layout_column_children`) — without the
        // `flex_grow` gate in the `Image` arm, a plain `Image` dropped
        // into an ordinary column (no `flex-1`) would silently stretch to
        // the column's full width instead of staying at its own 40px
        // intrinsic size.
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = tree.push_view(root, "").unwrap(); // default direction is Column
        let image = tree
            .push_image(
                column,
                mikui_runtime::ImageSource::Texture(mikui_runtime::TextureHandle(1)),
                mikui_runtime::ImageFit::Cover,
                40,
                20,
                "",
            )
            .unwrap();
        let measure = FakeMeasure::new();
        // A viewport far wider than the 40px intrinsic width, so a bug
        // that stretches to `inner_width` is unmistakable.
        let result = compute_layout(&tree, Size::new(400.0, 300.0), &measure);
        let rect = result.get(image).unwrap();
        assert_eq!(
            rect.size.width, 40.0,
            "an Image with no flex-1 must keep its intrinsic width even under a stretch column"
        );
        assert_eq!(rect.size.height, 20.0);
    }

    /// #439 review round 4: a severe regression round 3 introduced — its
    /// `box_width = avail_width.max(pad_x * 2.0)` discarded whatever
    /// shrink-to-fit width the measurer actually returned, unconditionally
    /// reporting a `Text` leaf's own box as the *offered* width, exactly
    /// the bug the `Image` arm's `flex_grow` gate (immediately above this
    /// one) exists to prevent for images — a plain two-letter `Text::new
    /// ("hi")` under an ordinary `Align::Stretch` column (no `flex-1`) must
    /// size to its own ~16px content width (`FakeMeasure`'s 8px/char), not
    /// stretch to fill the column, the same as `image_without_flex_grow_
    /// keeps_its_intrinsic_width_under_a_stretch_aligned_column` establishes
    /// for `Image`.
    #[test]
    fn text_without_flex_grow_keeps_its_content_width_under_a_stretch_aligned_column() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = tree.push_view(root, "").unwrap(); // default direction is Column
        let text = tree.push_text(column, "hi", TextVariant::Body, "").unwrap();
        let measure = FakeMeasure::new();
        // A viewport far wider than the 16px content width, so a bug that
        // stretches to `inner_width` is unmistakable.
        let result = compute_layout(&tree, Size::new(1000.0, 300.0), &measure);
        let rect = result.get(text).unwrap();
        assert_eq!(
            rect.size.width, 16.0,
            "a Text leaf with no flex-1 must keep its own content width \
             even under a stretch column, not stretch to fill it: {rect:?}"
        );
    }

    /// Same regression as the Column case above, for a `Row` slot: a
    /// non-growing `Text` sibling next to a `flex-1` child must stay at its
    /// own content width — the row's free-space distribution hands it that
    /// as its own forced basis already, but round 3's bug would have
    /// discarded whatever width `distribute_main_axis` decided and
    /// substituted the *input* `avail_width` verbatim regardless.
    #[test]
    fn text_without_flex_grow_keeps_its_content_width_as_a_non_growing_row_slot() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let text = tree.push_text(row, "hi", TextVariant::Body, "").unwrap();
        tree.push_view(row, "flex-1").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 300.0), &measure);
        let rect = result.get(text).unwrap();
        assert_eq!(
            rect.size.width, 16.0,
            "a non-growing Text row slot must stay at its own content \
             width, not the row's free space it was never offered to grow \
             into: {rect:?}"
        );
    }

    /// Guards the review's own cited example of where a `Text` leaf's own
    /// reported box width matters downstream: `Align::Center`'s `min()`.
    /// Note this does *not* actually discriminate round 3's bug the way
    /// `text_without_flex_grow_keeps_its_content_width_under_a_stretch_
    /// aligned_column` above does — `layout_column_children`'s `Align::
    /// Center` branch already narrows the `avail_width` it hands this
    /// child to `natural_width(...).min(inner_width)` *before* the `Text`
    /// arm ever runs, so round 3's `avail_width.max(pad_x * 2.0)` lands on
    /// the same 16px here regardless. Checked empirically, not just by
    /// inspection: this test still passes against round 3's own formula.
    #[test]
    fn items_center_centers_a_non_growing_text_leaf_by_its_own_content_width() {
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = tree.push_view(root, "items-center").unwrap();
        let text = tree.push_text(column, "hi", TextVariant::Body, "").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(1000.0, 300.0), &measure);
        let rect = result.get(text).unwrap();
        assert_eq!(rect.size.width, 16.0);
        assert!(
            (rect.origin.x - 492.0).abs() < 0.01,
            "(1000 - 16) / 2 = 492, centered by the leaf's own 16px \
             content width: {rect:?}"
        );
    }

    #[test]
    fn text_leaf_padding_grows_its_box_and_shrinks_the_width_available_to_wrap_against() {
        // #432: `px-*`/`py-*` on a bare `Text` leaf now resolves the same
        // way `layout_container`'s padding does for a View/Card/
        // ScrollArea — the leaf's own box grows by the padding on both
        // axes, and the content is measured against the padding-shrunk
        // width, not the leaf's own full `avail_width`. 13 chars at
        // `FakeMeasure`'s 8px/char fits exactly one line in a 104px box
        // (`8*13 == 104`); shrinking the width `px-2` (2*4=8px each side)
        // offers the text forces a second wrapped line.
        let mut tree = AppTree::new();
        let root = tree.root();
        let plain = tree
            .push_text(root, "abcdefghijklm", TextVariant::Body, "")
            .unwrap();
        let padded = tree
            .push_text(root, "abcdefghijklm", TextVariant::Body, "px-2 py-1")
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(104.0, 200.0), &measure);

        let plain_rect = result.get(plain).unwrap();
        assert!(
            (plain_rect.size.width - 104.0).abs() < 0.01
                && (plain_rect.size.height - 20.0).abs() < 0.01,
            "unpadded sibling is the baseline: one line, no added box: {plain_rect:?}"
        );

        let padded_rect = result.get(padded).unwrap();
        // Tolerance widened past the other assertions' 0.01 (#439 review
        // round 4): this leaf's own box width stays content-based
        // (shrink-to-fit — see the `Text` arm's own doc comment), and this
        // leaf wraps (`FakeMeasure::measure_str`'s "doesn't fit" branch
        // echoes its `max_width_px` argument back exactly), whose argument
        // is `avail_width - pad_x * 2.0` plus `WIDTH_RECOVERY_EPSILON_PX`'s
        // small, deliberate slack — so the measured width lands a few
        // hundredths of a pixel above `avail_width - pad_x * 2.0`, not
        // bit-exactly on it.
        assert!(
            (padded_rect.size.width - 104.0).abs() < 0.1,
            "the padded leaf's own box must still land at (approximately) \
             the full avail_width (padding widens the box back out after \
             shrinking what the content measures against): got {padded_rect:?}"
        );
        assert!(
            (padded_rect.size.height - 48.0).abs() < 0.01,
            "px-2 (8px/side) must shrink the 104px box enough to force a \
             second wrapped line (2*20=40px text + 2*4px py-1=8px padding = \
             48px), proving the content measured against avail_width minus \
             padding, not the leaf's full avail_width: got {padded_rect:?}"
        );
    }

    #[test]
    fn text_leaf_padding_counts_toward_a_row_siblings_free_space_budget() {
        // #432: `natural_width`'s `Text` arm must add the leaf's own
        // `px-*` padding on top of its measured content width — this is
        // the basis `layout_row_children` reserves for a non-growing row
        // child *before* handing whatever free space is left to a
        // `flex-1` sibling. Missing the padding here would silently let
        // the grower eat space the padded Text actually needs, visibly
        // overlapping it.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        let grower = tree.push_view(row, "flex-1").unwrap();
        let padded_text = tree
            .push_text(row, "ab", TextVariant::Body, "px-4")
            .unwrap();

        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(200.0, 100.0), &measure);

        let grower_rect = result.get(grower).unwrap();
        let text_rect = result.get(padded_text).unwrap();

        // Text's own box: 2 chars * 8px = 16px content + 2 * 16px (px-4,
        // 4*4px per side) padding = 48px.
        assert!(
            (text_rect.size.width - 48.0).abs() < 0.01,
            "padded Text box: got {text_rect:?}"
        );
        // Row basis reserved for the Text sibling must be its full padded
        // width (48px), so the flex-1 grower only gets the rest: 200 - 48
        // = 152px. A `natural_width` that forgot the padding would
        // reserve only 16px (content only), handing the grower 184px
        // instead — wide enough to visibly overlap the Text sibling it
        // placed right after.
        assert!(
            (grower_rect.size.width - 152.0).abs() < 0.01,
            "flex-1 grower must get exactly the row's free space after the \
             padded Text's full (padding-inclusive) basis is reserved: got {grower_rect:?}"
        );
        assert!(
            (text_rect.origin.x - grower_rect.size.width).abs() < 0.01,
            "Text must sit immediately after the grower, with no overlap: \
             grower width={}, text origin.x={}",
            grower_rect.size.width,
            text_rect.origin.x
        );
    }

    #[test]
    fn text_leaf_padding_sets_a_containers_min_content_shrink_floor_via_min_content_width() {
        // #432: `min_content_width`'s `Text` arm must add the leaf's own
        // `px-*` padding on top of its widest-word floor — the floor
        // `layout_row_children` consults (through
        // `column_child_min_width_contribution`) when a `View` wrapping a
        // padded `Text` child is itself a shrinking Row child. Missing
        // the padding here would let a starved Row shrink that wrapper
        // far past what its padded content can actually fit into.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex").unwrap();
        // 6 chars * 8px = 48px, no padding — never shrinks at all in a
        // Row (`is_view` is false for a bare `Text` leaf), so it simply
        // holds its own basis regardless of what happens to `wrapper`.
        let big_text = tree
            .push_text(row, "abcdef", TextVariant::Body, "")
            .unwrap();
        // A plain `View` wrapper (shrinkable: `is_view` is true for any
        // container) around one padded `Text` child, two words — its
        // natural width (72px: the whole unwrapped "aaaa bbbb" at
        // 8px/char) and its min-content width (32px: the wider single
        // word, "aaaa" or "bbbb") genuinely differ, which is what lets
        // this test tell a padding-aware floor (112px) apart from a
        // padding-blind one (32px).
        let wrapper = tree.push_view(row, "").unwrap();
        tree.push_text(wrapper, "aaaa bbbb", TextVariant::Body, "px-10")
            .unwrap();

        let measure = FakeMeasure::new();
        // wrapper's basis (natural width): 72px content + 2*40px (px-10)
        // padding = 152px. Total basis with big_text: 48 + 152 = 200px. A
        // 140px row leaves free = 140 - 200 = -60px to shrink away — more
        // than the 40px of room between wrapper's basis (152) and its
        // padding-aware floor (112 = 32 widest-word + 2*40px padding), so
        // the wrapper must bottom out exactly at 112px, not shrink past it.
        let result = compute_layout(&tree, Size::new(140.0, 100.0), &measure);

        let big_text_rect = result.get(big_text).unwrap();
        assert!(
            (big_text_rect.size.width - 48.0).abs() < 0.01,
            "a bare Text leaf never shrinks in a Row (is_view is false for it): got {big_text_rect:?}"
        );

        let wrapper_rect = result.get(wrapper).unwrap();
        assert!(
            (wrapper_rect.size.width - 112.0).abs() < 0.01,
            "wrapper must shrink to exactly its padded child's min-content \
             floor (32px widest word + 2*40px px-10 padding = 112px), not \
             past it — a padding-blind floor (32px) would let it shrink all \
             the way down to there instead: got {wrapper_rect:?}"
        );
    }

    #[test]
    fn row_justify_around_distributes_equal_space_around_each_child() {
        // #295: CSS space-around — each child gets equal space on both
        // sides, so the gap *between* children ends up twice the gap at
        // the row's own edges. Two 100px (`w-25`) children in a 300px row
        // leave 100px of remaining space: 25px at each edge, 50px between.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex justify-around").unwrap();
        let first = tree.push_view(row, "w-25").unwrap();
        let second = tree.push_view(row, "w-25").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(300.0, 600.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();
        let leading = first_rect.origin.x;
        let between = second_rect.origin.x - first_rect.right();
        let trailing = 300.0 - second_rect.right();

        assert!((leading - 25.0).abs() < 0.01, "got {leading}");
        assert!((trailing - 25.0).abs() < 0.01, "got {trailing}");
        assert!(
            (between - 50.0).abs() < 0.01,
            "space between two children must be twice the edge space: got {between}"
        );
    }

    #[test]
    fn row_justify_evenly_distributes_equal_space_between_every_gap() {
        // #295: CSS space-evenly — every gap, including the two edges, is
        // equal. Two 100px (`w-25`) children in a 300px row leave 100px of
        // remaining space split into three equal 33.33px gaps.
        let mut tree = AppTree::new();
        let root = tree.root();
        let row = tree.push_view(root, "flex justify-evenly").unwrap();
        let first = tree.push_view(row, "w-25").unwrap();
        let second = tree.push_view(row, "w-25").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(300.0, 600.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();
        let leading = first_rect.origin.x;
        let between = second_rect.origin.x - first_rect.right();
        let trailing = 300.0 - second_rect.right();

        for (name, gap) in [
            ("leading", leading),
            ("between", between),
            ("trailing", trailing),
        ] {
            assert!(
                (gap - 100.0 / 3.0).abs() < 0.01,
                "{name} gap must equal the other two: got {gap}"
            );
        }
    }

    #[test]
    fn column_justify_around_distributes_equal_space_around_each_child() {
        // #295: the column (main-axis height) analogue of the row test
        // above. Two 100px (`h-25`) children in a 300px (`h-75`) column
        // leave 100px of remaining space: 25px at each edge, 50px between.
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = tree
            .push_view(root, "flex flex-col justify-around h-75")
            .unwrap();
        let first = tree.push_view(column, "h-25").unwrap();
        let second = tree.push_view(column, "h-25").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 600.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();
        let leading = first_rect.origin.y;
        let between = second_rect.origin.y - first_rect.bottom();
        let trailing = 300.0 - second_rect.bottom();

        assert!((leading - 25.0).abs() < 0.01, "got {leading}");
        assert!((trailing - 25.0).abs() < 0.01, "got {trailing}");
        assert!(
            (between - 50.0).abs() < 0.01,
            "space between two children must be twice the edge space: got {between}"
        );
    }

    #[test]
    fn column_justify_evenly_distributes_equal_space_between_every_gap() {
        // #295: the column analogue of the row evenly test above.
        let mut tree = AppTree::new();
        let root = tree.root();
        let column = tree
            .push_view(root, "flex flex-col justify-evenly h-75")
            .unwrap();
        let first = tree.push_view(column, "h-25").unwrap();
        let second = tree.push_view(column, "h-25").unwrap();
        let measure = FakeMeasure::new();
        let result = compute_layout(&tree, Size::new(400.0, 600.0), &measure);

        let first_rect = result.get(first).unwrap();
        let second_rect = result.get(second).unwrap();
        let leading = first_rect.origin.y;
        let between = second_rect.origin.y - first_rect.bottom();
        let trailing = 300.0 - second_rect.bottom();

        for (name, gap) in [
            ("leading", leading),
            ("between", between),
            ("trailing", trailing),
        ] {
            assert!(
                (gap - 100.0 / 3.0).abs() < 0.01,
                "{name} gap must equal the other two: got {gap}"
            );
        }
    }

    #[test]
    fn input_group_row_gives_the_editor_the_remaining_width_and_keeps_actions_inside() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        let prefix = tree
            .push_text(row, "https://", TextVariant::Body, "text-sm")
            .unwrap();
        let field = tree
            .push_text_field(row, "", "domain", "", false, false, None)
            .unwrap();
        let action = tree
            .push_button(row, "Go", ButtonVariant::Ghost, "", None)
            .unwrap();
        for width in [300.0_f32, 120.0] {
            let result = compute_layout(&tree, Size::new(width, 200.0), &FakeMeasure::new());
            let (prefix, field, action) = (
                result.get(prefix).unwrap(),
                result.get(field).unwrap(),
                result.get(action).unwrap(),
            );
            // Add-on text edge 13px (12px pad + 1px border), action edge 5.8px.
            let used = prefix.size.width + action.size.width;
            assert!((field.size.width - (width - used - 13.0 - 5.8)).abs() < 0.01);
            assert!(action.origin.x + action.size.width <= width - 5.8 + 0.01);
            assert!(prefix.origin.x + prefix.size.width <= field.origin.x + 0.01);
            assert!(field.origin.x + field.size.width <= action.origin.x + 0.01);
            assert_eq!(field.size.height, 36.0);
            assert_eq!(action.size.height, 24.0);
            assert!((action.origin.y + 12.0 - (field.origin.y + 18.0)).abs() < 0.01);
        }
    }

    #[test]
    fn passive_fixed_leaves_keep_the_flexible_editor_measurable() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        let field = tree
            .push_text_field(row, "", "Search", "flex-1", false, false, None)
            .unwrap();
        let key = tree
            .push_custom(row, "hint", serde_json::json!({}), "shrink-0 w-5 h-5")
            .unwrap();
        let result = compute_layout(&tree, Size::new(280., 120.), &FakeMeasure::new());
        let editor = result.get(field).unwrap();
        assert!(editor.size.width > 160.);
        assert_eq!(editor.size.height, 36.);
        assert!(result.get(key).unwrap().origin.x >= editor.origin.x + editor.size.width);
    }

    #[test]
    fn input_group_block_rows_pad_toward_the_editor() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let start = tree
            .push_view(group, "input-group-start flex items-center gap-2")
            .unwrap();
        tree.push_text(start, "Title", TextVariant::Body, "text-sm")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        tree.push_text_field(row, "", "Name", "", false, false, None)
            .unwrap();
        let end = tree
            .push_view(group, "input-group-end flex items-center gap-2")
            .unwrap();
        tree.push_text(end, "Footer", TextVariant::Body, "text-sm")
            .unwrap();
        let result = compute_layout(&tree, Size::new(240.0, 300.0), &FakeMeasure::new());
        // As on the page: a 20px line, 8px outer and 6px inner padding, a
        // 35px input, and the group's 1px border around them.
        assert_eq!(result.get(start).unwrap().size.height, 35.0);
        assert_eq!(result.get(end).unwrap().size.height, 35.0);
        assert_eq!(result.get(row).unwrap().size.height, 35.0);
        assert_eq!(result.get(group).unwrap().size.height, 105.0);
    }

    #[test]
    fn input_group_border_surrounds_a_single_line_editor() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        let field = tree
            .push_text_field(row, "", "Amount", "", false, false, None)
            .unwrap();
        let end = tree
            .push_view(group, "input-group-end flex items-center gap-2")
            .unwrap();
        tree.push_text(end, "USD", TextVariant::Body, "text-sm")
            .unwrap();
        let result = compute_layout(&tree, Size::new(384.0, 300.0), &FakeMeasure::new());
        assert_eq!(result.get(field).unwrap().origin.y, 1.0);
        assert_eq!(result.get(end).unwrap().origin.y, 36.0);
        assert_eq!(result.get(group).unwrap().size.height, 71.0);
    }

    #[test]
    fn a_view_border_line_takes_its_own_pixel() {
        for (class, top, height) in [("border-t p-4", 17.0, 53.0), ("border-b p-4", 16.0, 53.0)] {
            let mut tree = AppTree::new();
            let footer = tree.push_view(tree.root(), class).unwrap();
            let child = tree.push_view(footer, "h-5").unwrap();
            let result = compute_layout(&tree, Size::new(200.0, 300.0), &FakeMeasure::new());
            assert_eq!(result.get(child).unwrap().origin.y, top, "{class}");
            assert_eq!(result.get(footer).unwrap().size.height, height, "{class}");
        }
    }

    #[test]
    fn a_view_minimum_height_holds_and_still_grows() {
        for (class, content, height) in [
            ("flex flex-col", "h-5", 44.0),
            ("flex flex-col", "h-12", 48.0),
            ("h-5", "h-5", 44.0),
        ] {
            let mut tree = AppTree::new();
            let row = tree.push_view(tree.root(), class).unwrap();
            tree.set_presentation(
                row,
                mikui_runtime::view_geometry::ViewGeometry {
                    min_height: Some(44),
                    ..Default::default()
                },
            );
            tree.push_view(row, content).unwrap();
            let result = compute_layout(&tree, Size::new(200.0, 300.0), &FakeMeasure::new());
            assert_eq!(result.get(row).unwrap().size.height, height);
        }
    }

    #[test]
    fn input_group_text_addon_runs_into_its_action_with_twelve_pixels() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        tree.push_text_field(row, "", "domain", "", false, false, None)
            .unwrap();
        let text = tree
            .push_text(row, ".dev", TextVariant::Body, "text-sm")
            .unwrap();
        let action = tree
            .push_button(row, "Check", ButtonVariant::Ghost, "", None)
            .unwrap();
        let result = compute_layout(&tree, Size::new(300.0, 200.0), &FakeMeasure::new());
        let (text, action) = (result.get(text).unwrap(), result.get(action).unwrap());
        assert!((action.origin.x - (text.origin.x + text.size.width + 12.0)).abs() < 0.01);
    }

    #[test]
    fn input_group_spacers_keep_editor_width_and_follow_wrapped_actions() {
        use mikui_runtime::view_geometry::ViewGeometry;

        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        let editor = tree
            .push_text_field(row, "", "Search", "flex-1", false, false, None)
            .unwrap();
        let inline_spacer = tree.push_view(row, "").unwrap();
        let go = tree
            .push_button(row, "Go", ButtonVariant::Ghost, "", None)
            .unwrap();
        let footer = tree
            .push_view(group, "input-group-end flex items-center gap-2")
            .unwrap();
        let label = tree
            .push_text(
                footer,
                "A long footer label with help text",
                TextVariant::Body,
                "",
            )
            .unwrap();
        let footer_spacer = tree.push_view(footer, "").unwrap();
        let send = tree
            .push_button(footer, "Send", ButtonVariant::Ghost, "", None)
            .unwrap();
        for spacer in [inline_spacer, footer_spacer] {
            tree.set_presentation(
                spacer,
                ViewGeometry {
                    fill: true,
                    ..Default::default()
                },
            );
        }

        let measure = FakeMeasure::new();
        for (rtl, width) in [(false, 600.0), (false, 218.0), (true, 218.0)] {
            tree.set_direction(
                group,
                Some(if rtl {
                    mikui_runtime::Direction::Rtl
                } else {
                    mikui_runtime::Direction::Ltr
                }),
            );
            let layout = compute_layout(&tree, Size::new(width, 300.0), &measure);
            let editor = layout.get(editor).unwrap();
            let go = layout.get(go).unwrap();
            assert!(editor.size.width > go.size.width);
            assert_eq!(layout.get(inline_spacer).unwrap().size.width, 0.0);
            assert!(if rtl {
                go.right() <= editor.origin.x
            } else {
                editor.right() <= go.origin.x
            });

            let label = layout.get(label).unwrap();
            let send = layout.get(send).unwrap();
            assert_eq!(send.origin.y >= label.bottom(), width < 300.0);
            let end_gap = if rtl {
                send.origin.x
            } else {
                width - send.right()
            };
            assert!(
                (end_gap - 13.0).abs() < 0.01,
                "action aligns at the inline end"
            );
        }
    }

    #[test]
    fn input_group_block_row_wraps_a_wide_label_and_action_inside_the_group() {
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let end = tree
            .push_view(group, "input-group-end flex items-center gap-2")
            .unwrap();
        let label = tree
            .push_text(
                end,
                "A footer label that is far too long",
                TextVariant::Body,
                "text-sm",
            )
            .unwrap();
        let send = tree
            .push_button(end, "Send", ButtonVariant::Ghost, "", None)
            .unwrap();
        // Wide: label and action share one line.
        let wide = compute_layout(&tree, Size::new(600.0, 300.0), &FakeMeasure::new());
        let (l, a) = (wide.get(label).unwrap(), wide.get(send).unwrap());
        assert!(
            a.origin.x >= l.origin.x + l.size.width,
            "side by side when it fits"
        );
        assert!((a.origin.y + a.size.height / 2.0 - l.origin.y - l.size.height / 2.0).abs() < 0.01);
        // Narrow: the action drops under the label and stays inside the group.
        let narrow = compute_layout(&tree, Size::new(240.0, 300.0), &FakeMeasure::new());
        let (label, send) = (narrow.get(label).unwrap(), narrow.get(send).unwrap());
        assert!(
            send.origin.y >= label.bottom(),
            "action wrapped below the label"
        );
        assert!(
            send.origin.x + send.size.width <= 240.0 - 13.0 + 0.01,
            "action inside the right padding"
        );
        assert!(
            send.origin.x >= 13.0 - 0.01,
            "action inside the left padding"
        );
        assert!(
            narrow.get(end).unwrap().size.height > 39.0,
            "row grew to hold both lines"
        );
    }

    #[test]
    fn input_group_block_action_longer_than_the_line_stays_inside_in_both_directions() {
        for rtl in [false, true] {
            let mut tree = AppTree::new();
            let group = tree
                .push_view(tree.root(), "input-group flex flex-col")
                .unwrap();
            if rtl {
                tree.set_direction(group, Some(mikui_runtime::Direction::Rtl));
            }
            let end = tree
                .push_view(group, "input-group-end flex items-center gap-2")
                .unwrap();
            let send = tree
                .push_button(
                    end,
                    "An action label that is much longer than the whole group is wide",
                    ButtonVariant::Ghost,
                    "",
                    None,
                )
                .unwrap();
            let result = compute_layout(&tree, Size::new(160.0, 300.0), &FakeMeasure::new());
            let (row, action) = (result.get(end).unwrap(), result.get(send).unwrap());
            assert_eq!(result.is_rtl(end), rtl);
            assert!(
                action.origin.x >= row.origin.x + 13.0 - 0.01,
                "rtl={rtl}: action starts inside the left padding"
            );
            assert!(
                action.origin.x + action.size.width <= row.origin.x + row.size.width - 13.0 + 0.01,
                "rtl={rtl}: action ends inside the right padding ({action:?} in {row:?})"
            );
        }
    }

    #[test]
    fn input_group_icon_button_keeps_its_square_and_nova_sets_it_in_a_lower_group() {
        use mikui_runtime::{ButtonDetails, ButtonSize, Direction, NodeKind};

        // (marker, group height, button inset from the group's edge)
        for (marker, height, inset) in [("", 36.0, 5.8), ("input-group-nova", 32.0, 4.2)] {
            for (rtl, size, side) in [
                (false, ButtonSize::IconXs, 24.0),
                (true, ButtonSize::IconXs, 24.0),
                (false, ButtonSize::IconSm, 28.0),
            ] {
                let mut tree = AppTree::new();
                let group = tree
                    .push_view(tree.root(), format!("input-group flex flex-col {marker}"))
                    .unwrap();
                if rtl {
                    tree.set_direction(group, Some(Direction::Rtl));
                }
                let row = tree
                    .push_view(group, "input-group-row flex items-center")
                    .unwrap();
                let field = tree
                    .push_text_field(row, "", "Date", "", false, false, None)
                    .unwrap();
                let action = tree
                    .push_button(row, "", ButtonVariant::Ghost, "", None)
                    .unwrap();
                let NodeKind::Button(button) = &mut tree.get_mut(action).unwrap().kind else {
                    panic!()
                };
                button.details = Some(Box::new(ButtonDetails {
                    size: Some(size),
                    ..Default::default()
                }));
                let result = compute_layout(&tree, Size::new(192.0, 200.0), &FakeMeasure::new());
                let (field, button) = (result.get(field).unwrap(), result.get(action).unwrap());
                let case = format!("nova={} rtl={rtl} side={side}", !marker.is_empty());
                assert_eq!(result.get(group).unwrap().size.height, height, "{case}");
                assert_eq!(field.size.height, height, "{case}");
                assert_eq!(button.size, Size::new(side, side), "{case}");
                assert_eq!(
                    button.origin.y - result.get(group).unwrap().origin.y,
                    (height - side) / 2.0,
                    "{case}"
                );
                let x = button.origin.x - result.get(group).unwrap().origin.x;
                let want = if rtl { inset } else { 192.0 - inset - side };
                assert!((x - want).abs() < 0.01, "{case}: x={x}, want {want}");
            }
        }
    }

    #[test]
    fn input_group_textarea_keeps_its_configured_rows_and_explicit_height() {
        use mikui_runtime::NodeKind;
        let mut tree = AppTree::new();
        let group = tree
            .push_view(tree.root(), "input-group flex flex-col")
            .unwrap();
        let row = tree
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        // Same node shape the Textarea lowering produces: a custom leaf.
        let area = tree
            .push_custom(
                row,
                "textarea",
                serde_json::json!({"value": "", "rows": 8}),
                "",
            )
            .unwrap();
        let measure = FakeMeasure::new();
        let tall = compute_layout(&tree, Size::new(1024.0, 600.0), &measure);
        assert_eq!(tall.get(area).unwrap().size.height, 8.0 * 20.0 + 24.0);
        // Growing the value must not grow the group.
        if let Some(node) = tree.get_mut(area) {
            if let NodeKind::Custom { props, .. } = &mut node.kind {
                props["value"] = serde_json::json!("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12");
            }
        }
        let grown = compute_layout(&tree, Size::new(1024.0, 600.0), &measure);
        assert_eq!(grown.get(area).unwrap().size.height, 8.0 * 20.0 + 24.0);
        // Below md the 24px lines apply.
        let phone = compute_layout(&tree, Size::new(390.0, 600.0), &measure);
        assert_eq!(phone.get(area).unwrap().size.height, 8.0 * 24.0 + 24.0);

        // A `height` prop beats `rows`; a class height beats the prop.
        if let Some(node) = tree.get_mut(area) {
            if let NodeKind::Custom { props, .. } = &mut node.kind {
                props["height"] = serde_json::json!(100.0);
            }
        }
        let prop = compute_layout(&tree, Size::new(1024.0, 600.0), &measure);
        assert_eq!(prop.get(area).unwrap().size.height, 100.0);
        let mut classed = AppTree::new();
        let group = classed
            .push_view(classed.root(), "input-group flex flex-col")
            .unwrap();
        let row = classed
            .push_view(group, "input-group-row flex items-center")
            .unwrap();
        let tall = classed
            .push_custom(
                row,
                "textarea",
                serde_json::json!({"value": "", "rows": 8, "height": 100.0}),
                "h-32",
            )
            .unwrap();
        let explicit = compute_layout(&classed, Size::new(1024.0, 600.0), &measure);
        assert_eq!(explicit.get(tall).unwrap().size.height, 128.0);

        // Configured rows are always fully visible after the 12px paddings,
        // at both line heights, with the recipe's 64px floor underneath.
        for (rows, desktop, phone) in [(3, 84.0, 96.0), (2, 64.0, 72.0), (4, 104.0, 120.0)] {
            let mut t = AppTree::new();
            let g = t.push_view(t.root(), "input-group flex flex-col").unwrap();
            let r = t.push_view(g, "input-group-row flex items-center").unwrap();
            let a = t
                .push_custom(
                    r,
                    "textarea",
                    serde_json::json!({"value": "", "rows": rows}),
                    "",
                )
                .unwrap();
            let d = compute_layout(&t, Size::new(1024.0, 600.0), &measure);
            let p = compute_layout(&t, Size::new(390.0, 600.0), &measure);
            assert_eq!(d.get(a).unwrap().size.height, desktop, "rows={rows}");
            assert_eq!(p.get(a).unwrap().size.height, phone, "rows={rows} phone");
        }
    }
}
