//! How the table of the `live_table` example is drawn: the spacing, sizes,
//! weights, lines and grounds of its rows, and what a pointer over it costs.

use std::cell::Cell;
use std::time::Duration;

use mikui_core::application::Window;
use mikui_core::components::{
    Checkbox, Mikui, ScrollArea, Table, TableCaption, TableCell, TableRow, TextField, View,
};
use mikui_runtime::{AppTree, NodeId, NodeKind, StyleClass, TableCellKind, TextVariant};
use mikui_text::{LayoutSpec, TextSystem};

use super::super::layout_store_tests::{draw, edit, redraw, Fonts};
use super::*;
use crate::transitions::tests::preference;
use crate::types::{Color, FontWeight, NodeTransform, Primitive, Rect, Text};

/// The padding of a cell.
const PAD: f32 = 8.0;
const HEAD_HEIGHT: f32 = 40.0;
const ROWS: usize = 4;
const HEADINGS: [&str; 4] = ["Name", "Price", "Updates", "Id"];
/// Far later than anything the host sets.
const END: TimerToken = TimerToken::new(100);

fn header() -> TableRow {
    HEADINGS.into_iter().fold(TableRow::new(), |row, heading| {
        row.cell(TableCell::header_text(heading))
    })
}

fn row(id: usize) -> TableRow {
    TableRow::new()
        .cell(TableCell::text(format!("Item {id:03}")))
        .cell(TableCell::text((100 + id).to_string()))
        .cell(TableCell::text("0"))
        .cell(TableCell::text(id.to_string()))
}

fn footer() -> TableRow {
    ["Total", "406", "0", "4"]
        .into_iter()
        .fold(TableRow::new(), |row, text| row.cell(TableCell::text(text)))
}

/// The View, field and ScrollArea that `live_table` puts around its table.
fn page(table: Table) -> View {
    View::new()
        .class("flex-1 gap-4 p-4")
        .child(TextField::new("").accessible_name("Filter"))
        .child(ScrollArea::new().class("flex-1 h-0").child(table))
}

fn table(rows: usize) -> Table {
    (0..rows).fold(Table::new().header(header()), |table, id| {
        table.row(row(id))
    })
}

fn shown(fonts: &Fonts, table: Table) -> WgpuApp {
    let mut app = fonts.app(Mikui::new().child(page(table)));
    app.set_surface_size(800, 600, 1.0);
    redraw(&mut app, fonts);
    app
}

struct Cell_ {
    rect: Rect,
    text: Text,
}

struct Row {
    rect: Rect,
    cells: Vec<Cell_>,
}

fn rect_of(app: &WgpuApp, node: NodeId) -> Rect {
    let found = app.layouts.iter().find(|layout| layout.node == node);
    found.expect("setup: a node without a layout").rect
}

fn node_of(tree: &AppTree, what: fn(&NodeKind) -> bool) -> NodeId {
    let found = tree.nodes().find(|node| what(&node.kind));
    found.expect("setup: no such node").id
}

fn children(tree: &AppTree, node: NodeId) -> Vec<NodeId> {
    tree.get(node).expect("setup: a node").children.clone()
}

/// The rows of the table in order, header and footer included, each cell with
/// the text that is painted for it.
fn rows(app: &WgpuApp) -> Vec<Row> {
    let core = app.core().expect("setup: a core").borrow();
    let tree = core.tree();
    let table = node_of(tree, |kind| matches!(kind, NodeKind::Table(_)));
    let cell = |node: NodeId| {
        let rect = rect_of(app, node);
        let NodeKind::Text(text) = &tree.get(children(tree, node)[0]).unwrap().kind else {
            panic!("setup: a cell without a text");
        };
        let painted = app.scene.primitives.iter().find_map(|p| match p {
            Primitive::Text(painted)
                if painted.content == text.content
                    && (rect.origin.x..rect.origin.x + rect.size.width)
                        .contains(&painted.rect.origin.x)
                    && (rect.origin.y..rect.origin.y + rect.size.height)
                        .contains(&painted.rect.origin.y) =>
            {
                Some(painted.clone())
            }
            _ => None,
        });
        let text = painted.unwrap_or_else(|| panic!("setup: {:?} not painted", text.content));
        Cell_ { rect, text }
    };
    children(tree, table)
        .into_iter()
        .flat_map(|section| children(tree, section))
        .map(|row| Row {
            rect: rect_of(app, row),
            cells: children(tree, row).into_iter().map(cell).collect(),
        })
        .collect()
}

/// The width of the one line of `text`.
fn width(fonts: &Fonts, text: &Text) -> f32 {
    let [regular, bold, medium] = fonts.ids;
    let spec = LayoutSpec {
        font_id: match text.style.weight {
            FontWeight::Regular => regular,
            FontWeight::Bold => bold,
            FontWeight::Medium => medium,
        },
        font_size_px: text.style.font_size_px,
        line_height_px: text.style.line_height_px,
        ..LayoutSpec::default()
    };
    let runs = fonts.system.layout(&text.content, &spec, None);
    let ends = runs.iter().flat_map(|run| {
        let end = |g: &mikui_text::LayoutGlyph| run.origin_x_px + g.x_px + g.x_advance_px;
        run.glyphs.iter().map(end)
    });
    ends.fold(0.0, f32::max)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5
}

fn right(rect: Rect) -> f32 {
    rect.origin.x + rect.size.width
}

fn bottom(rect: Rect) -> f32 {
    rect.origin.y + rect.size.height
}

fn none_of(wrong: Vec<String>) {
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn cell_text_starts_8_px_inside_its_cell_and_16_px_from_its_neighbour() {
    let fonts = Fonts::new();
    let rows = rows(&shown(&fonts, table(ROWS)));
    let mut wrong = Vec::new();
    for row in &rows {
        for cell in &row.cells {
            let inset = cell.text.rect.origin.x - cell.rect.origin.x;
            if !near(inset, PAD) {
                let text = &cell.text.content;
                wrong.push(format!(
                    "{text:?} starts {inset} px inside its cell, want {PAD}"
                ));
            }
        }
        for pair in row.cells.windows(2) {
            let [a, b] = [&pair[0].text, &pair[1].text];
            let apart = b.rect.origin.x - a.rect.origin.x - width(&fonts, a);
            if apart < 2.0 * PAD - 0.5 {
                wrong.push(format!(
                    "{:?} and {:?} are {apart} px apart, want at least {}",
                    a.content,
                    b.content,
                    2.0 * PAD
                ));
            }
        }
    }
    none_of(wrong);
}

#[test]
fn the_header_row_is_40_px_high_and_its_texts_are_medium() {
    let fonts = Fonts::new();
    let header = rows(&shown(&fonts, table(ROWS))).remove(0);
    let mut wrong = Vec::new();
    let height = header.rect.size.height;
    if !near(height, HEAD_HEIGHT) {
        wrong.push(format!(
            "the header row is {height} px high, want {HEAD_HEIGHT}"
        ));
    }
    for cell in &header.cells {
        let (text, weight) = (&cell.text.content, cell.text.style.weight);
        if weight != FontWeight::Medium {
            wrong.push(format!("{text:?} is {weight:?}, want Medium"));
        }
    }
    none_of(wrong);
}

#[test]
fn a_body_row_is_as_high_as_its_text_two_paddings_and_its_line() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(ROWS));
    let rows = rows(&app);
    let hairline = app.theme().tokens.spacing.stroke_width_hairline;
    let mut wrong = Vec::new();
    // The last row has no line.
    for row in &rows[1..ROWS] {
        let line = row.cells[0].text.style.line_height_px;
        let want = line + 2.0 * PAD + hairline;
        let height = row.rect.size.height;
        if !near(height, want) {
            wrong.push(format!(
                "a body row is {height} px high, want {want} ({line} + 2 x {PAD} + {hairline})"
            ));
        }
    }
    none_of(wrong);
}

#[test]
fn the_table_is_as_wide_as_its_parent_and_every_column_takes_a_share() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(ROWS));
    let rows = rows(&app);
    let [area, table] = {
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let area = node_of(tree, |kind| matches!(kind, NodeKind::ScrollArea(_)));
        let table = node_of(tree, |kind| matches!(kind, NodeKind::Table(_)));
        [rect_of(&app, area), rect_of(&app, table)]
    };
    // The parent's room is inside its border.
    let border = app.theme().scroll_area_container().stroke_width;
    let room = area.size.width - 2.0 * border;
    let mut wrong = Vec::new();
    if !near(table.size.width, room) {
        wrong.push(format!(
            "the table is {} px wide, its parent has {room}",
            table.size.width
        ));
    }
    let [end, want] = [right(rows[0].cells[3].rect), right(area) - border];
    if !near(end, want) {
        wrong.push(format!(
            "the last cell ends at x {end}, the parent at {want}"
        ));
    }
    for (column, heading) in HEADINGS.iter().enumerate() {
        let content = rows
            .iter()
            .map(|row| width(&fonts, &row.cells[column].text))
            .fold(0.0, f32::max);
        let wide = rows[0].cells[column].rect.size.width;
        if wide <= content + 2.0 * PAD + 0.5 {
            wrong.push(format!(
                "column {heading:?} is {wide} px wide, want more than its content and padding, {}",
                content + 2.0 * PAD
            ));
        }
    }
    none_of(wrong);
}

fn quads(app: &WgpuApp) -> impl Iterator<Item = (Rect, Color)> + '_ {
    app.scene.primitives.iter().filter_map(|p| match p {
        Primitive::Quad(quad) => Some((quad.rect, quad.fill)),
        _ => None,
    })
}

fn spans(quad: Rect, row: Rect) -> bool {
    quad.origin.x <= row.origin.x + 0.5 && right(quad) >= right(row) - 0.5
}

#[test]
fn every_body_row_but_the_last_has_a_line_under_it() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(ROWS));
    let rows = rows(&app);
    let hairline = app.theme().tokens.spacing.stroke_width_hairline;
    let mut wrong = Vec::new();
    for (i, row) in rows[1..].iter().enumerate() {
        let lines = quads(&app)
            .filter(|&(quad, _)| {
                near(quad.size.height, hairline)
                    && spans(quad, row.rect)
                    && (bottom(row.rect) - hairline - 0.5..=bottom(row.rect) + 0.5)
                        .contains(&quad.origin.y)
            })
            .count();
        let want = usize::from(i + 1 < ROWS);
        if lines != want {
            wrong.push(format!(
                "body row {i} of {ROWS} has {lines} lines under it, want {want}"
            ));
        }
    }
    none_of(wrong);
}

/// Whether a quad of `fill` covers `row`, its line aside.
fn has_ground(app: &WgpuApp, row: Rect, fill: Color) -> bool {
    quads(app).any(|(quad, colour)| {
        colour == fill
            && spans(quad, row)
            && quad.origin.y <= row.origin.y + 1.5
            && bottom(quad) >= bottom(row) - 1.5
    })
}

/// `bg-muted/50`, the ground of a footer and of a row under the pointer.
fn half_muted(app: &WgpuApp) -> Color {
    app.theme().tokens.muted.with_alpha(0.5)
}

#[test]
fn the_footer_row_has_a_ground_and_medium_texts() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(ROWS).footer_row(footer()));
    let footer = rows(&app).pop().expect("setup: a footer");
    let want = half_muted(&app);
    let mut wrong = Vec::new();
    if !has_ground(&app, footer.rect, want) {
        let found: Vec<Color> = quads(&app)
            .filter(|&(quad, _)| {
                spans(quad, footer.rect) && near(quad.origin.y, footer.rect.origin.y)
            })
            .map(|(_, colour)| colour)
            .collect();
        wrong.push(format!(
            "the footer row has the grounds {found:?}, want {want:?}"
        ));
    }
    for cell in &footer.cells {
        let (text, weight) = (&cell.text.content, cell.text.style.weight);
        if weight != FontWeight::Medium {
            wrong.push(format!("{text:?} is {weight:?}, want Medium"));
        }
    }
    none_of(wrong);
}

/// The top of every line as wide as a row, downwards.
fn line_tops(app: &WgpuApp) -> Vec<f32> {
    let hairline = app.theme().tokens.spacing.stroke_width_hairline;
    let mut tops: Vec<f32> = quads(app)
        .filter(|&(quad, _)| near(quad.size.height, hairline) && quad.size.width > 100.0)
        .map(|(quad, _)| quad.origin.y)
        .collect();
    tops.sort_by(f32::total_cmp);
    tops
}

/// The rows that are shown, those of nested tables included, in tree order.
fn row_rects(app: &WgpuApp) -> Vec<Rect> {
    let core = app.core().expect("setup: a core").borrow();
    let is_row = |node: &&mikui_runtime::Node| matches!(node.kind, NodeKind::TableRow(_));
    let mut rects: Vec<Rect> = core
        .tree()
        .nodes()
        .filter(is_row)
        .filter_map(|node| app.layouts.iter().find(|layout| layout.node == node.id))
        .map(|layout| layout.rect)
        .collect();
    rects.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    rects
}

/// The app of `table` with a footer of two rows, which the builder has no
/// method for.
fn with_two_footer_rows(fonts: &Fonts, table: Table) -> WgpuApp {
    let mut app = shown(fonts, table.footer_row(footer()));
    edit(&app, |tree| {
        let section = tree
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::TableSection(_)))
            .last()
            .expect("setup: a footer")
            .id;
        let added = tree.push_table_row_unchecked(section, StyleClass::from_str(String::new()));
        for text in ["Tax", "0", "0", "0"] {
            let cell = tree.push_table_cell_unchecked(
                added,
                TableCellKind::Data,
                StyleClass::from_str(String::new()),
            );
            tree.push_text_unchecked(
                cell,
                text,
                TextVariant::Body,
                StyleClass::from_str(String::new()),
            );
        }
    });
    redraw(&mut app, fonts);
    app
}

/// Where the lines are, against where the reference has them: under each row of
/// `under`, counted among the shown rows.
fn check_lines(app: &WgpuApp, under: &[usize], what: &str) {
    let rows = row_rects(app);
    let want: Vec<f32> = under.iter().map(|&row| bottom(rows[row])).collect();
    let found = line_tops(app);
    assert!(
        found.len() == want.len() && found.iter().zip(&want).all(|(&a, &b)| near(a, b)),
        "{what}: lines at {found:?}, want {want:?}"
    );
}

#[test]
fn a_footer_has_a_line_over_it_and_none_under_its_last_row() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(2).footer_row(footer()));
    check_lines(&app, &[0, 1, 2], "one footer row");
    let app = with_two_footer_rows(&fonts, table(2));
    check_lines(&app, &[0, 1, 2, 3], "two footer rows");
}

#[test]
fn a_hidden_row_or_footer_leaves_no_line_behind_it() {
    let fonts = Fonts::new();
    let app = shown(&fonts, table(2).row(row(2).class("hidden")));
    check_lines(&app, &[0, 1], "a hidden last row");
    let app = shown(&fonts, table(2).footer_row(footer().class("hidden")));
    check_lines(&app, &[0, 1], "a hidden footer row");
}

#[test]
fn hiding_the_last_row_takes_the_line_of_the_one_before_at_once() {
    let fonts = Fonts::new();
    let fixed = |id| row(id).class("h-12");
    let mut app = shown(
        &fonts,
        Table::new().header(header()).row(fixed(0)).row(fixed(1)),
    );
    check_lines(&app, &[0, 1], "before");
    edit(&app, |tree| {
        let last = tree
            .nodes()
            .filter(|node| matches!(node.kind, NodeKind::TableRow(_)))
            .last()
            .expect("setup: a row")
            .id;
        tree.set_class(last, "hidden").expect("setup: a class");
    });
    redraw(&mut app, &fonts);
    check_lines(&app, &[0], "after");
}

#[test]
fn a_table_with_one_section_has_its_outer_line_in_its_own_box() {
    let fonts = Fonts::new();
    for (table, edge, height) in [
        (Table::new().header(header()), "bottom", 40.5),
        (Table::new().footer_row(footer()), "top", 37.0),
    ] {
        let app = shown(&fonts, table);
        let row = row_rects(&app)[0];
        let table = {
            let core = app.core().unwrap().borrow();
            let id = node_of(core.tree(), |kind| matches!(kind, NodeKind::Table(_)));
            rect_of(&app, id)
        };
        assert!(
            near(table.size.height, height),
            "{edge}: {} high",
            table.size.height
        );
        let [line] = line_tops(&app)[..] else {
            panic!("{edge}: lines at {:?}", line_tops(&app));
        };
        // On a whole pixel at 1x, as Chrome has it: half a pixel down from
        // where it is centred, if that is between two.
        let want = if edge == "top" {
            table.origin.y
        } else {
            bottom(row)
        };
        assert!(
            near(line, want),
            "{edge}: the line is at {line}, not {want}"
        );
    }
}

#[test]
fn a_nested_table_has_its_lines_for_itself() {
    let fonts = Fonts::new();
    let inner = Table::new().row(row(0)).row(row(1));
    let outer = Table::new()
        .row(TableRow::new().cell(TableCell::new().child(inner)))
        .row(row(2));
    let app = shown(&fonts, outer);
    let lines = line_tops(&app).len();
    assert_eq!(lines, 2, "one in the inner table, one in the outer");
}

#[test]
fn a_footer_s_ground_is_under_its_rows_and_over_by_a_class_or_a_selection() {
    let fonts = Fonts::new();
    let mut app = with_two_footer_rows(&fonts, table(2));
    let mut wrong = Vec::new();
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        redraw(&mut app, &fonts);
        let rows = row_rects(&app);
        let want = half_muted(&app);
        let found: Vec<bool> = rows
            .iter()
            .map(|&row| has_ground(&app, row, want))
            .collect();
        if found != [false, false, false, true, true] {
            wrong.push(format!("{mode:?}: rows with the ground are {found:?}"));
        }
        check_lines(&app, &[0, 1, 2, 3], "with a footer");
    }
    none_of(wrong);
}

#[test]
fn a_selected_last_row_has_its_ground_and_no_line() {
    let fonts = Fonts::new();
    let chosen = |id: &'static str, checked| {
        let checkbox = Checkbox::new().id(id).default_checked(checked);
        TableRow::new().cell(TableCell::new().child(checkbox.select_table_row()))
    };
    let table = Table::new()
        .row(chosen("one", false))
        .row(chosen("two", true));
    let app = shown(&fonts, table);
    check_lines(&app, &[0], "a selected last row");
    let rows = row_rects(&app);
    let muted = app.theme().tokens.muted;
    assert!(!has_ground(&app, rows[0], muted));
    assert!(has_ground(&app, rows[1], muted));
}

/// The node of the last footer section.
fn footer_section(app: &WgpuApp) -> NodeId {
    let core = app.core().expect("setup: a core").borrow();
    let sections = core
        .tree()
        .nodes()
        .filter(|node| matches!(node.kind, NodeKind::TableSection(_)));
    sections.last().expect("setup: a footer").id
}

#[test]
fn a_class_on_the_footer_takes_the_place_of_its_ground() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(2).footer_row(footer()));
    let section = footer_section(&app);
    edit(&app, |tree| tree.set_class(section, "bg-muted")).expect("setup: a class");
    redraw(&mut app, &fonts);
    let row = row_rects(&app)[3];
    assert!(has_ground(&app, row, app.theme().tokens.muted));
    assert!(!has_ground(&app, row, half_muted(&app)));
}

#[test]
fn a_footer_row_s_own_ground_is_painted_over_the_footer_s() {
    let fonts = Fonts::new();
    let own = footer().class("bg-muted");
    let app = shown(&fonts, table(2).footer_row(own));
    let row = row_rects(&app)[3];
    let muted = app.theme().tokens.muted;
    let at = |fill| quads(&app).position(|(quad, colour)| colour == fill && spans(quad, row));
    let under = at(half_muted(&app)).expect("the footer's ground");
    let over = at(muted).expect("the row's ground");
    assert!(under < over, "{under} is painted after {over}");
}

#[test]
fn a_hidden_footer_has_no_ground_and_no_line() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(2).footer_row(footer()));
    let section = footer_section(&app);
    edit(&app, |tree| tree.set_class(section, "hidden")).expect("setup: a class");
    redraw(&mut app, &fonts);
    check_lines(&app, &[0, 1], "a hidden footer");
    let ground = half_muted(&app);
    assert!(quads(&app).all(|(_, colour)| colour != ground));
}

/// Move the pointer into `row`, or out of the window, and draw the frame the
/// host would draw.
fn point_at(app: &mut WgpuApp, row: Option<Rect>) {
    match row {
        Some(row) => {
            let scale = app.cursor_scale_factor();
            app.pointer.update_cursor_raw(
                f64::from(row.origin.x + row.size.width / 2.0) * scale,
                f64::from(row.origin.y + row.size.height / 2.0) * scale,
            );
        }
        None => {
            app.pointer.on_cursor_left();
        }
    }
    app.update_hovered_node();
    app.update_frame();
}

#[test]
fn the_row_under_the_pointer_alone_has_a_ground_until_it_leaves() {
    let _lock = preference();
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(ROWS));
    let now = Rc::new(Cell::new(Instant::now()));
    let read = Rc::clone(&now);
    app.clock = Clock(Some(Rc::new(move || read.get())));
    // Draws, then lets any transition of the ground end.
    let settle = |app: &mut WgpuApp| {
        now.set(now.get() + Duration::from_secs(1));
        app.update_frame();
    };
    let mut wrong = Vec::new();
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        app.set_theme_mode(mode);
        redraw(&mut app, &fonts);
        let rects: Vec<Rect> = rows(&app).iter().map(|row| row.rect).collect();
        let want = half_muted(&app);
        let grounds = |app: &WgpuApp| -> Vec<usize> {
            (0..rects.len())
                .filter(|&i| has_ground(app, rects[i], want))
                .collect()
        };
        for (over, &rect) in rects.iter().enumerate().skip(1) {
            point_at(&mut app, Some(rect));
            settle(&mut app);
            let found = grounds(&app);
            if found != [over] {
                wrong.push(format!(
                    "{mode:?}, pointer over row {over}: rows with {want:?} are {found:?}, want [{over}]"
                ));
            }
        }
        point_at(&mut app, None);
        settle(&mut app);
        let found = grounds(&app);
        if !found.is_empty() {
            wrong.push(format!(
                "{mode:?}, pointer gone: rows with {want:?} are {found:?}, want none"
            ));
        }
    }
    none_of(wrong);
}

const MANY: usize = 300;

/// The body rows the window shows whole.
fn in_view(app: &WgpuApp) -> Vec<Rect> {
    let area = {
        let core = app.core().unwrap().borrow();
        let area = node_of(core.tree(), |kind| matches!(kind, NodeKind::ScrollArea(_)));
        rect_of(app, area)
    };
    let shown: Vec<Rect> = rows(app)
        .into_iter()
        .skip(1)
        .map(|row| row.rect)
        .take_while(|&row| bottom(row) <= bottom(area))
        .collect();
    assert!(shown.len() > 5, "setup: {} rows in view", shown.len());
    shown
}

/// Runs of the view and of its rows while the pointer goes down a table of a
/// view: before it moves, and after.
fn runs_of_a_view() -> [(u32, u32); 2] {
    let application = Application::new();
    let records = application.state((0..MANY).collect::<Vec<usize>>());
    let runs = Rc::new(Cell::new((0, 0)));
    let counted = Rc::clone(&runs);
    let window = Window::new().view(move |cx| {
        let (view, rows) = counted.get();
        counted.set((view + 1, rows));
        let counted = Rc::clone(&counted);
        page(records.read(|records| {
            Table::new().header(header()).rows(
                cx,
                records.iter(),
                |&&id| id as u64,
                move |_, &id| {
                    let (view, rows) = counted.get();
                    counted.set((view, rows + 1));
                    row(id)
                },
            )
        }))
    });
    let mut shell = Shell::new().expect("a host");
    let cell = RefCell::new(Shared::default());
    let before = Rc::new(Cell::new(None));
    let noted = Rc::clone(&before);
    let seen = Rc::clone(&runs);
    let mut step = 0;
    application
        .window(window)
        .run_on(&mut TestPlatform::new(), move |mut context| {
            let id = context.shared.window_ids()[0];
            let window = context.windows.get_mut(id).expect("open");
            if *context.event == PlatformEvent::Timer(END) {
                step += 1;
                if step == 1 {
                    noted.set(Some(seen.get()));
                    shell.lend_app(window, |app| {
                        app.set_surface_size(800, 600, 1.0);
                        app.rebuild_scene_from_tree();
                        for row in in_view(app) {
                            point_at(app, Some(row));
                        }
                    });
                }
            }
            if step < 2
                && matches!(
                    context.event,
                    PlatformEvent::Started | PlatformEvent::Timer(END)
                )
            {
                context.platform.set_timer(Duration::from_secs(1), END);
            }
            shell.handle(&mut context, &cell);
        })
        .expect("run");
    [before.get().expect("setup: no step ran"), runs.get()]
}

// There is no counter of table layouts, so this cannot say that the columns
// are not computed again.
#[test]
fn the_pointer_going_down_300_rows_runs_no_view_and_lays_out_no_text() {
    let _lock = preference();
    let [before, after] = runs_of_a_view();
    assert!(
        before.0 >= 1 && before.1 >= MANY as u32,
        "setup: runs {before:?}"
    );
    assert_eq!(after, before, "runs of the view and of its rows");

    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(MANY));
    let rects = in_view(&app);
    let revision = |app: &WgpuApp| edit(app, |tree| tree.subtree_revision(tree.root()));
    let unchanged = revision(&app);
    let counted = fonts.counted(|| {
        for &row in &rects {
            // A frame even where the hover asks for none.
            app.tree_repaint = true;
            point_at(&mut app, Some(row));
            draw(&mut app, &fonts);
        }
    });
    assert_eq!(counted, (0, 0), "text layouts, and texts laid out");
    assert_eq!(revision(&app), unchanged, "revision of the tree");
}

#[test]
fn a_caption_is_painted_muted_and_a_class_on_it_wins() {
    let fonts = Fonts::new();
    let painted = |class: &str| {
        let table = table(1)
            .class("text-destructive")
            .caption(TableCaption::text("Invoices").class(class));
        let app = shown(&fonts, table);
        let colour = app.scene.primitives.iter().find_map(|p| match p {
            Primitive::Text(text) if text.content == "Invoices" => Some(text.style.color),
            _ => None,
        });
        let tokens = &app.theme().tokens;
        let colour = colour.expect("the caption, painted");
        (colour, tokens.muted_foreground, tokens.destructive)
    };
    let (colour, muted, _) = painted("");
    assert_eq!(colour, muted);
    let (colour, _, destructive) = painted("text-destructive");
    assert_eq!(colour, destructive);
}

#[path = "table_hover_tests.rs"]
mod hover;

/// The rows' boxes, and the grounds and lines as wide as a row, of `table` in
/// the dark theme at `ratio` device pixels to a CSS pixel. With `half`, a table
/// of 76.5 px over it puts its edges on half pixels.
fn grounds_and_lines(table: Table, half: bool, ratio: f32) -> (Vec<Rect>, Vec<(Rect, Color)>) {
    let fonts = Fonts::new();
    let above = Table::new().header(header()).row(row(9));
    let view = View::new().class("p-4");
    let view = if half { view.child(above) } else { view };
    let mut app = fonts.app(Mikui::new().child(view.child(table)));
    app.set_surface_size((800.0 * ratio) as u32, (600.0 * ratio) as u32, ratio);
    app.set_theme_mode(ThemeMode::Dark);
    redraw(&mut app, &fonts);
    let mut rows: Vec<_> = {
        let core = app.core().expect("setup: a core").borrow();
        app.layouts
            .iter()
            .filter(|layout| {
                let node = core.tree().get(layout.node);
                node.is_some_and(|node| matches!(node.kind, NodeKind::TableRow(_)))
            })
            .map(|layout| layout.rect)
            .collect()
    };
    rows.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    let rows = rows.split_off(if half { 2 } else { 0 });
    let width = rows[0].size.width;
    let found = quads(&app)
        .filter(|(quad, colour)| {
            near(quad.size.width, width) && colour.a > 0.0 && quad.origin.y >= rows[0].origin.y
        })
        .collect();
    (rows, found)
}

fn selected_row() -> TableRow {
    let select = Checkbox::new().default_checked(true).select_table_row();
    TableRow::new()
        .cell(TableCell::new().child(select))
        .cell(TableCell::text("a"))
        .cell(TableCell::text("b"))
        .cell(TableCell::text("c"))
}

#[test]
fn a_ground_ends_on_whole_device_pixels_and_a_line_is_solved_for_what_it_covers() {
    let table = || {
        Table::new()
            .header(header())
            .row(row(0))
            .row(selected_row())
            .footer_row(footer())
    };
    let line_at = |found: &[(Rect, Color)], edge: f32, ratio: f32| {
        let y = ((edge - 0.5) * ratio + 0.5).floor() / ratio;
        let lines: Vec<_> = found
            .iter()
            .filter(|(quad, _)| {
                (quad.size.height - 1.0).abs() < 0.01 && (quad.origin.y - y).abs() < 0.01
            })
            .collect();
        assert_eq!(lines.len(), 1, "{ratio}x: lines at {y}");
        lines[0].1
    };
    // At 1x on whole pixels the line under a row lies on the row that follows.
    let (rows, found) = grounds_and_lines(table(), false, 1.0);
    let on_page = line_at(&found, bottom(rows[0]), 1.0);
    let on_selected = line_at(&found, bottom(rows[1]), 1.0);
    assert_ne!(on_page, on_selected, "setup: lines solved for their ground");

    for ratio in [1.0, 2.0] {
        let snap = |y: f32| (y * ratio + 0.5).floor() / ratio;
        // On half pixels it starts on its own row.
        let (rows, found) = grounds_and_lines(table(), true, ratio);
        let [_, first, selected, foot] = [0, 1, 2, 3].map(|i| rows[i]);
        assert!(
            (foot.origin.y.fract() - 0.5).abs() < 0.01,
            "setup: {rows:?}"
        );
        let grounds: Vec<_> = found
            .iter()
            .filter(|(quad, _)| quad.size.height > 2.0)
            .map(|(quad, _)| [quad.origin.y, bottom(*quad)])
            .collect();
        let of = |row: Rect| [snap(row.origin.y), snap(bottom(row))];
        // The selected row and the footer's section.
        assert_eq!(grounds, [of(selected), of(foot)], "{ratio}x");
        assert_eq!(line_at(&found, bottom(first), ratio), on_page, "{ratio}x");
        assert_eq!(
            line_at(&found, foot.origin.y, ratio),
            on_selected,
            "{ratio}x"
        );

        // No row follows the header's line: on a whole edge it starts on the
        // page at 1x, and half on the header row at 2x.
        let header_only = Table::new().header(selected_row());
        let (rows, found) = grounds_and_lines(header_only, true, ratio);
        assert!(bottom(rows[0]).fract().abs() < 0.01, "setup: {rows:?}");
        let want = if ratio == 1.0 { on_page } else { on_selected };
        assert_eq!(line_at(&found, bottom(rows[0]), ratio), want, "{ratio}x");
    }
}

/// The transforms open at the one line on `edge`.
fn transforms_at_line(app: &WgpuApp, edge: f32) -> Vec<NodeTransform> {
    let hairline = app.theme().tokens.spacing.stroke_width_hairline;
    let mut open = Vec::new();
    let mut found = Vec::new();
    for primitive in &app.scene.primitives {
        match primitive {
            Primitive::PushTransform(transform) => open.push(*transform),
            Primitive::PopTransform => {
                open.pop();
            }
            Primitive::Quad(quad)
                if near(quad.rect.size.height, hairline)
                    && quad.rect.size.width > 100.0
                    && (quad.rect.origin.y - edge).abs() <= hairline + 0.5 =>
            {
                found.push(open.clone());
            }
            _ => {}
        }
    }
    assert_eq!(found.len(), 1, "setup: one line at {edge}");
    found.remove(0)
}

fn row_ids(app: &WgpuApp) -> Vec<NodeId> {
    let core = app.core().expect("setup: a core").borrow();
    let rows = core.tree().nodes();
    rows.filter(|node| matches!(node.kind, NodeKind::TableRow(_)))
        .map(|node| node.id)
        .collect()
}

#[test]
fn a_row_s_line_is_under_its_row_s_transform() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(4));
    let ids = row_ids(&app);
    let rects = row_rects(&app);
    // The second body row, which has one more after it.
    let (row, rect) = (ids[2], rects[2]);
    edit(&app, |tree| {
        tree.set_opacity(row, 0.0);
        tree.set_scale(row, 0.5);
        tree.set_rotation(row, 0.1);
    });
    app.rebuild_scene_from_tree();
    let want = NodeTransform {
        pivot: rect.center(),
        rotation: 0.1,
        scale: 0.5,
        opacity: 0.0,
    };
    assert_eq!(transforms_at_line(&app, bottom(rect)), vec![want]);
    assert_eq!(transforms_at_line(&app, bottom(rects[1])), vec![]);
    assert_eq!(transforms_at_line(&app, bottom(rects[3])), vec![]);
    assert_eq!(transforms_at_line(&app, bottom(rects[0])), vec![]);

    edit(&app, |tree| tree.set_opacity(row, 0.25));
    app.rebuild_scene_from_tree();
    let want = NodeTransform {
        opacity: 0.25,
        ..want
    };
    assert_eq!(transforms_at_line(&app, bottom(rect)), vec![want]);
}

#[test]
fn the_line_over_a_footer_row_is_under_that_row_s_transform() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(2).footer_row(footer()));
    let row = row_ids(&app)[3];
    let rects = row_rects(&app);
    edit(&app, |tree| tree.set_opacity(row, 0.5));
    app.rebuild_scene_from_tree();
    let want = NodeTransform {
        pivot: rects[3].center(),
        rotation: 0.0,
        scale: 1.0,
        opacity: 0.5,
    };
    assert_eq!(transforms_at_line(&app, rects[3].origin.y), vec![want]);
    assert_eq!(transforms_at_line(&app, bottom(rects[1])), vec![]);
}

#[test]
fn a_row_s_line_is_under_its_section_s_transform_too() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, table(3));
    let row = row_ids(&app)[1];
    let rects = row_rects(&app);
    let (section, body) = {
        let core = app.core().expect("setup: a core").borrow();
        let section = core.tree().get(row).and_then(|row| row.parent);
        let section = section.expect("setup: a section");
        (section, rect_of(&app, section))
    };
    edit(&app, |tree| {
        tree.set_opacity(section, 0.0);
        tree.set_scale(row, 0.5);
    });
    app.rebuild_scene_from_tree();
    let outer = NodeTransform {
        pivot: body.center(),
        rotation: 0.0,
        scale: 1.0,
        opacity: 0.0,
    };
    let inner = NodeTransform {
        pivot: rects[1].center(),
        rotation: 0.0,
        scale: 0.5,
        opacity: 1.0,
    };
    assert_eq!(
        transforms_at_line(&app, bottom(rects[1])),
        vec![outer, inner]
    );
    assert_eq!(transforms_at_line(&app, bottom(rects[2])), vec![outer]);
    assert_eq!(transforms_at_line(&app, bottom(rects[0])), vec![]);
}

const LONG: &str = "An unbroken line that is far wider than its column";

/// Two columns, the first cell of the one row of `class`.
fn capped(text: &str, class: &str) -> Table {
    Table::new().row(
        TableRow::new()
            .cell(TableCell::text(text.to_string()).class(class))
            .cell(TableCell::text("next")),
    )
}

/// The rect of the first cell and the plain clips open at its text.
fn clips_at_text(app: &WgpuApp, content: &str) -> (Rect, Rect, Vec<Rect>) {
    let cell = {
        let core = app.core().expect("setup: a core").borrow();
        node_of(core.tree(), |kind| matches!(kind, NodeKind::TableCell(_)))
    };
    let mut open = Vec::new();
    for primitive in &app.scene.primitives {
        match primitive {
            Primitive::PushClip(rect) => open.push(Some(*rect)),
            Primitive::PushClipRounded(..) | Primitive::PushSelectionPass(..) => open.push(None),
            Primitive::PopClip => {
                open.pop();
            }
            Primitive::Text(text) if text.content == content => {
                let clips = open.into_iter().flatten().collect();
                return (rect_of(app, cell), text.rect, clips);
            }
            _ => {}
        }
    }
    panic!("setup: {content:?} not painted");
}

#[test]
fn a_line_wider_than_its_capped_cell_is_clipped_to_the_cell() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, capped(LONG, "max-w-10 whitespace-nowrap"));
    let (cell, text, clips) = clips_at_text(&app, LONG);
    assert!(near(cell.size.width, 40.0), "setup: a cell of {cell:?}");
    assert!(right(text) > right(cell), "setup: a line that spills");
    assert_eq!(clips, vec![cell]);
    assert_eq!(clips_at_text(&app, "next").2, vec![]);

    // The clip follows a cell that widens around the same line.
    let id = {
        let core = app.core().expect("setup: a core").borrow();
        node_of(core.tree(), |kind| matches!(kind, NodeKind::TableCell(_)))
    };
    edit(&app, |tree| {
        tree.set_class(id, "max-w-20 whitespace-nowrap")
            .expect("setup: a class");
    });
    app.rebuild_scene_from_tree();
    let (cell, _, clips) = clips_at_text(&app, LONG);
    assert!(near(cell.size.width, 80.0), "setup: a cell of {cell:?}");
    assert_eq!(clips, vec![cell]);
}

#[test]
fn a_clipped_line_is_selected_only_inside_its_cell() {
    let fonts = Fonts::new();
    let table = capped(LONG, "max-w-10 whitespace-nowrap");
    let mut app = fonts.app(Mikui::new().child(View::new().selectable(true).child(table)));
    app.set_surface_size(800, 600, 1.0);
    redraw(&mut app, &fonts);
    let (cell, text) = {
        let core = app.core().expect("setup: a core").borrow();
        let cell = node_of(core.tree(), |kind| matches!(kind, NodeKind::TableCell(_)));
        let text = node_of(
            core.tree(),
            |kind| matches!(kind, NodeKind::Text(text) if text.content.as_str() == LONG),
        );
        (rect_of(&app, cell), rect_of(&app, text))
    };
    let at = |x: f32| {
        let y = text.origin.y + text.size.height / 2.0;
        app.text_at(crate::types::Point::new(x, y))
    };
    assert!(at(right(cell) - 4.0).is_some(), "the line in its cell");
    // The padding of the next cell, where the line would go on.
    assert!(right(text) > right(cell) + 4.0, "setup: a line that spills");
    assert_eq!(at(right(cell) + 4.0), None);
}

#[test]
fn a_clipped_line_keeps_its_start_right_to_left() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, capped(LONG, "max-w-10 whitespace-nowrap"));
    edit(&app, |tree| {
        let page = node_of(tree, |kind| matches!(kind, NodeKind::View(_)));
        assert!(tree.set_direction(page, Some(mikui_runtime::Direction::Rtl)));
    });
    redraw(&mut app, &fonts);
    let (cell, text, clips) = clips_at_text(&app, LONG);
    assert!(text.origin.x < cell.origin.x, "setup: {text:?} in {cell:?}");
    assert!(right(text) <= right(cell) + 0.5, "{text:?} in {cell:?}");
    assert_eq!(clips, vec![cell]);
}

#[test]
fn no_clip_where_the_line_fits_or_no_cell_is_capped() {
    let fonts = Fonts::new();
    let app = shown(&fonts, capped("ab", "max-w-10 whitespace-nowrap"));
    assert_eq!(clips_at_text(&app, "ab").2, vec![]);
    let app = shown(&fonts, capped(LONG, "whitespace-nowrap"));
    assert_eq!(clips_at_text(&app, LONG).2, vec![]);
}
