//! The retained Calendar painted in a native scene.
use std::collections::HashMap;

use mikui_core::components::{calendar, Calendar, Mikui, View};
use mikui_core::headless::{CalendarDate, CalendarLocale, CalendarRange};
use mikui_graphics::bridge::WgpuRendererRegistry;
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::types::{Primitive, Rect, Size, Text};
use mikui_graphics::walker::{walk_app_tree, WalkOptions};
use mikui_graphics::BlendSpace;
use mikui_runtime::{declared_access_semantics, AppTree, Node, NodeKind};
use mikui_text::BitmapTextSystem;

fn date(year: u16, month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(year, month, day).unwrap()
}

fn calendar() -> Calendar {
    Calendar::new(date(2026, 12, 21))
}

struct Painted {
    tree: AppTree,
    boxes: HashMap<mikui_runtime::NodeId, Rect>,
    texts: Vec<Text>,
}

impl Painted {
    fn new(calendar: Calendar, width: f32) -> Self {
        let (tree, _) = Mikui::new().child(calendar).into_parts();
        Self::walk(tree, width)
    }

    fn walk(tree: AppTree, width: f32) -> Self {
        let offsets = HashMap::new();
        let text = BitmapTextSystem;
        let options = WalkOptions {
            viewport: Size::new(width, 1200.0),
            theme: WgpuTheme::default(),
            text_system: &text,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::Linear,
        };
        let walked =
            walk_app_tree(&tree, &WgpuRendererRegistry::with_defaults(), &options).unwrap();
        let boxes = walked.layouts.iter().map(|l| (l.node, l.rect)).collect();
        let texts = walked
            .scene
            .primitives
            .into_iter()
            .filter_map(|primitive| match primitive {
                Primitive::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        Self { tree, boxes, texts }
    }

    fn root(&self) -> Rect {
        self.all("calendar-root")[0]
    }

    /// Boxes of the nodes with `token`, in tree order, from the root's corner.
    fn all(&self, token: &str) -> Vec<Rect> {
        let mut pending = vec![self.tree.root()];
        let mut found = Vec::new();
        let origin = self
            .tree
            .nodes()
            .find(|node| calendar::is_root(node))
            .and_then(|node| self.boxes.get(&node.id))
            .map(|rect| rect.origin)
            .unwrap();
        while let Some(node) = pending.pop().and_then(|id| self.tree.get(id)) {
            pending.extend(node.children.iter().rev());
            if let Some(&rect) = self.boxes.get(&node.id) {
                if calendar::has_token(node, token) {
                    let mut rect = rect;
                    if token != "calendar-root" {
                        rect.origin.x -= origin.x;
                        rect.origin.y -= origin.y;
                    }
                    found.push(rect);
                }
            }
        }
        found
    }

    fn text(&self, content: &str) -> &Text {
        self.texts.iter().find(|t| t.content == content).unwrap()
    }
}

fn at(rect: Rect) -> [f32; 4] {
    [
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    ]
}

#[test]
fn one_month_is_its_grid_inside_the_padding_and_the_border() {
    let painted = Painted::new(calendar().bordered(true), 1000.0);
    assert_eq!(painted.root().size.width, 214.0);
    assert_eq!(
        at(painted.all("calendar-previous-month")[0]),
        [9., 9., 28., 28.]
    );
    assert_eq!(
        at(painted.all("calendar-next-month")[0]),
        [177., 9., 28., 28.]
    );
    let weekdays = painted.all("calendar-weekday");
    for (column, weekday) in weekdays.iter().enumerate() {
        assert_eq!(weekday.origin.y, 53.);
        assert!((weekday.origin.x - 9. - 28. * column as f32).abs() < 0.1);
        assert!((weekday.size.width - 28.).abs() < 0.1);
    }
    let text = painted.text("Su");
    assert_eq!(text.style.font_size_px, 12.8);
    assert!((text.style.line_height_px - 19.2).abs() < 0.02);
    let first = painted.all("calendar-day")[0];
    assert!((first.origin.y - 80.2).abs() < 0.05, "{first:?}");
}

#[test]
fn two_months_stand_under_each_other_until_768_pixels() {
    let two = || calendar().months(2).bordered(true);
    let narrow = Painted::new(two(), 420.0);
    assert_eq!(narrow.root().size.width, 214.0);
    let months = narrow.all("calendar-month");
    assert_eq!(months[1].origin.x, months[0].origin.x);
    assert_eq!(
        months[1].origin.y,
        months[0].origin.y + months[0].size.height + 16.0
    );
    // One Next, in the first month's header.
    assert_eq!(narrow.all("calendar-next-month").len(), 1);
    assert_eq!(
        at(narrow.all("calendar-next-month")[0]),
        [177., 9., 28., 28.]
    );

    let wide = Painted::new(two(), 1000.0);
    assert_eq!(wide.root().size.width, 426.0);
    assert_eq!(wide.all("calendar-previous-month").len(), 1);
    assert_eq!(wide.all("calendar-next-month").len(), 1);
    assert_eq!(at(wide.all("calendar-next-month")[0]), [389., 9., 28., 28.]);
}

#[test]
fn pickers_are_as_wide_as_the_chosen_label_and_centred() {
    let years = CalendarRange::new(date(2000, 1, 1), date(2026, 12, 31)).unwrap();
    let painted = Painted::new(calendar().caption_dropdown(years), 1000.0);
    let month = painted.all("calendar-month-picker")[0];
    let year = painted.all("calendar-year-picker")[0];
    assert_eq!(month.size.height, 26.0);
    assert!(
        month.size.width < year.size.width,
        "Dec is shorter than 2026"
    );
    assert_eq!(year.origin.x, month.origin.x + month.size.width + 6.0);
    let middle = (month.origin.x + year.origin.x + year.size.width) / 2.0;
    assert!((middle - painted.root().size.width / 2.0).abs() < 0.01);
}

#[test]
fn presets_wrap_inside_the_width_of_the_grid() {
    let day = date(2026, 12, 21);
    let painted = Painted::new(
        ["Today", "Tomorrow", "In 3 days", "In a week", "In 2 weeks"]
            .iter()
            .fold(calendar().cell_size(38).padding(0), |calendar, label| {
                calendar.preset(*label, day)
            }),
        1000.0,
    );
    assert_eq!(painted.root().size.width, 266.0);
    let presets = painted.all("calendar-preset");
    assert!(presets.iter().all(|p| p.origin.x + p.size.width <= 266.0));
    assert!(presets.last().unwrap().origin.y > presets[0].origin.y);
    assert_eq!(painted.all("calendar-day")[0].size.width, 38.0);
}

#[test]
fn week_numbers_have_two_digits_in_the_middle_of_a_cell() {
    let painted = Painted::new(
        calendar().month(date(2026, 1, 12)).week_numbers(true),
        1000.0,
    );
    let number = painted.all("calendar-week-number")[0];
    assert_eq!([number.size.width, number.size.height], [28., 28.]);
    let text = painted.text("01");
    assert_eq!(text.style.font_size_px, 12.8);
    let root = painted.root();
    let middle = text.rect.origin.y - root.origin.y + text.rect.size.height / 2.0;
    assert!((middle - (number.origin.y + 14.0)).abs() < 0.05);
    assert_eq!(painted.all("calendar-weekday")[0].origin.x, 36.0);
}

#[test]
fn right_to_left_mirrors_the_arrows_and_the_days() {
    let painted = Painted::new(calendar().locale(CalendarLocale::Arabic), 1000.0);
    assert!(
        painted.all("calendar-previous-month")[0].origin.x
            > painted.all("calendar-next-month")[0].origin.x
    );
    let days = painted.all("calendar-day");
    assert!(days[0].origin.x > days[1].origin.x);
}

#[test]
fn cells_grow_from_768_pixels() {
    let custom = || calendar().cell_size(40).wide_cell_size(48);
    for (width, side) in [(767.0, 40.0), (768.0, 48.0)] {
        let painted = Painted::new(custom(), width);
        assert_eq!(painted.all("calendar-day")[0].size, Size::new(side, side));
        assert_eq!(painted.root().size.width, 7.0 * side + 16.0);
    }
}

#[test]
fn days_beyond_the_reachable_months_leave_their_cells_empty() {
    let empty = |calendar: Calendar| {
        let painted = Painted::new(calendar, 1000.0);
        let tree = &painted.tree;
        let days = tree
            .nodes()
            .filter(|node: &&Node| calendar::has_token(node, "calendar-day"));
        let mut count = 0;
        for node in days {
            let empty = matches!(&node.kind, NodeKind::Button(button) if button.label.is_empty());
            let access = declared_access_semantics(tree, node, Default::default());
            assert_eq!(access.is_none(), empty, "only empty cells are left out");
            count += usize::from(empty);
        }
        count
    };
    let years = CalendarRange::new(date(2000, 1, 1), date(2026, 12, 31)).unwrap();
    // The sixth week, which December 2026 does not show, is always empty.
    assert_eq!(empty(calendar()), 7);
    // January 1 and 2, 2027 cannot be reached.
    assert_eq!(empty(calendar().caption_dropdown(years)), 9);
}

#[test]
fn a_column_that_centres_its_children_centres_the_calendar() {
    let (tree, _) = Mikui::new()
        .child(
            View::new()
                .class("flex flex-col items-center w-100")
                .child(calendar()),
        )
        .into_parts();
    let root = Painted::walk(tree, 1000.0).root();
    assert_eq!([root.origin.x, root.size.width], [94.0, 212.0]);
}
