//! What a Table's cells give to the texts and controls in them.

use mikui_core::components::{
    Badge, Button, Card, DirectionProvider, DropdownMenu, Icon, IconLabel, MenuEntry, Mikui, Table,
    TableCell, TableRow, Text, View,
};
use mikui_runtime::reconcile::reconcile_node;
use mikui_runtime::rich_text::RichText;
use mikui_runtime::tree::Retired;
use mikui_runtime::{
    AppTree, ColorRole, Direction, NodeId, NodeKind, StyleClass, TableCellKind, TableSectionKind,
    TextVariant,
};
use mikui_style::measured::shadcn_nova::table_cell::{TABLE_FONT_SIZE, TABLE_LINE_HEIGHT};

use super::super::layout_store_tests::{edit, Fonts};
use super::*;
use crate::types::{Color, FontWeight, Primitive, Rect, Text as Painted, TextAlign};
use crate::walker::color_role_foreground;

fn shown(fonts: &Fonts, table: Table) -> WgpuApp {
    let mut app = fonts.app(Mikui::new().child(table));
    app.set_surface_size(800, 600, 1.0);
    // The walk that keeps what it painted, as a running window does.
    app.rebuild_scene_from_tree();
    app
}

fn cell(content: &str) -> TableCell {
    TableCell::text(content.to_string())
}

fn painted(app: &WgpuApp, content: &str) -> Painted {
    let found = app.scene.primitives.iter().find_map(|p| match p {
        Primitive::Text(text) if text.content == content => Some(text.clone()),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("{content:?} not painted"))
}

/// The first node that `is`, by the content of its text.
fn text_id(app: &WgpuApp, content: &str) -> NodeId {
    edit(app, |tree| {
        tree.nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
            .expect("setup: a text")
            .id
    })
}

fn above(app: &WgpuApp, mut id: NodeId, is: fn(&NodeKind) -> bool) -> NodeId {
    edit(app, |tree| loop {
        id = tree.get(id).unwrap().parent.expect("setup: no such parent");
        if is(&tree.get(id).unwrap().kind) {
            return id;
        }
    })
}

fn rect_of(app: &WgpuApp, node: NodeId) -> Rect {
    let found = app.layouts.iter().find(|layout| layout.node == node);
    found.expect("setup: a node without a layout").rect
}

fn restyle(app: &mut WgpuApp, node: NodeId, class: &str) {
    edit(app, |tree| assert!(tree.set_class(node, class).unwrap()));
    app.rebuild_scene_from_tree();
}

fn colour_of(app: &WgpuApp, content: &str) -> Color {
    painted(app, content).style.color
}

/// A body text behind a wrapper, whose own revision no change above it moves.
fn wrapped() -> Table {
    Table::new()
        .header(TableRow::new().cell(TableCell::header_text("A heading for the column")))
        .row(TableRow::new().cell(TableCell::new().child(View::new().child(Text::new("value")))))
}

#[test]
fn a_change_of_class_above_a_text_reaches_its_next_draw() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, wrapped());
    let text = text_id(&app, "value");
    let cell = above(&app, text, |kind| matches!(kind, NodeKind::TableCell(_)));
    let row = above(&app, text, |kind| matches!(kind, NodeKind::TableRow(_)));
    for node in [cell, row] {
        let before = painted(&app, "value");
        assert_eq!(before.style.weight, FontWeight::Regular);
        // The side moves no box, so only the change itself can repaint.
        restyle(&mut app, node, "text-right");
        let right = painted(&app, "value");
        assert_eq!(right.rect, before.rect);
        assert_eq!(right.style.align, TextAlign::End);
        restyle(&mut app, node, "font-medium");
        let medium = painted(&app, "value");
        assert_eq!(medium.style.weight, FontWeight::Medium);
        assert_eq!(medium.style.align, TextAlign::Start);
        restyle(&mut app, node, "");
        assert_eq!(painted(&app, "value").style.weight, FontWeight::Regular);
    }
}

#[test]
fn a_change_of_weight_reaches_the_width_of_the_column() {
    let fonts = Fonts::new();
    let table = Table::new().row(
        TableRow::new()
            .cell(cell("Wide words in a column"))
            .cell(cell("x")),
    );
    let mut app = shown(&fonts, table);
    let text = text_id(&app, "Wide words in a column");
    let cell = above(&app, text, |kind| matches!(kind, NodeKind::TableCell(_)));
    let regular = rect_of(&app, cell).size.width;
    restyle(&mut app, cell, "font-bold");
    assert_eq!(
        painted(&app, "Wide words in a column").style.weight,
        FontWeight::Bold
    );
    let bold = rect_of(&app, cell).size.width;
    assert!(bold > regular, "{bold} is not wider than {regular}");
}

#[test]
fn texts_have_the_measured_size_and_the_nearest_class_decides_the_rest() {
    let fonts = Fonts::new();
    let table = Table::new()
        .class("font-bold")
        .header(
            TableRow::new()
                .cell(TableCell::header_text("head"))
                .cell(TableCell::header_text("plain head").class("font-normal")),
        )
        .row(
            TableRow::new()
                .class("font-medium")
                .cell(cell("from the row"))
                .cell(
                    TableCell::new()
                        .class("font-normal")
                        .child(View::new().child(Text::new("own").class("font-semibold"))),
                ),
        );
    let app = shown(&fonts, table);
    for (content, weight) in [
        // A head's own weight is nearer than a class on the table.
        ("head", FontWeight::Medium),
        ("plain head", FontWeight::Regular),
        ("from the row", FontWeight::Medium),
        ("own", FontWeight::Bold),
    ] {
        let style = painted(&app, content).style;
        assert_eq!(style.weight, weight, "{content}");
        assert_eq!(style.font_size_px, TABLE_FONT_SIZE, "{content}");
        assert_eq!(style.line_height_px, TABLE_LINE_HEIGHT, "{content}");
    }
}

#[test]
fn defaults_and_components_that_keep_their_own_type() {
    let fonts = Fonts::new();
    let table = Table::new()
        .header(TableRow::new().cell(TableCell::header_text("head")))
        .row(
            TableRow::new()
                .cell(TableCell::row_header_text("row header"))
                .cell(
                    TableCell::new()
                        .class("font-medium text-right")
                        .child(Text::new("title").variant(TextVariant::Heading3))
                        .child(Button::new("press")),
                ),
        )
        .footer_row(TableRow::new().cell(cell("foot")));
    let app = shown(&fonts, table);
    for (content, weight) in [
        ("head", FontWeight::Medium),
        ("row header", FontWeight::Medium),
        ("foot", FontWeight::Medium),
        ("title", FontWeight::Regular),
    ] {
        assert_eq!(painted(&app, content).style.weight, weight, "{content}");
    }
    assert_eq!(painted(&app, "title").style.align, TextAlign::End);
}

/// The table, section, row and cell above the text `content`.
fn levels(app: &WgpuApp, content: &str) -> [NodeId; 4] {
    let text = text_id(app, content);
    let cell = above(app, text, |kind| matches!(kind, NodeKind::TableCell(_)));
    let row = above(app, text, |kind| matches!(kind, NodeKind::TableRow(_)));
    let section = above(app, text, |kind| matches!(kind, NodeKind::TableSection(_)));
    let table = above(app, text, |kind| matches!(kind, NodeKind::Table(_)));
    [table, section, row, cell]
}

fn typed(app: &WgpuApp, content: &str) -> (FontWeight, TextAlign, Color) {
    let style = painted(app, content).style;
    (style.weight, style.align, style.color)
}

/// A column head, a row header beside a plain cell, and a footer.
fn three_sections() -> Table {
    Table::new()
        .header(
            TableRow::new().cell(TableCell::header().child(View::new().child(Text::new("head")))),
        )
        .row(
            TableRow::new()
                .cell(TableCell::row_header().child(View::new().child(Text::new("row header"))))
                .cell(TableCell::new().child(View::new().child(Text::new("body")))),
        )
        .footer_row(
            TableRow::new().cell(TableCell::new().child(View::new().child(Text::new("foot")))),
        )
}

const CLASSES: &str = "font-bold text-right text-destructive";

#[test]
fn a_head_keeps_its_type_under_a_class_above_its_cell() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, three_sections());
    let foreground = color_role_foreground(ColorRole::Foreground, app.theme());
    let own = (FontWeight::Medium, TextAlign::Start, foreground);
    let changed = (
        FontWeight::Bold,
        TextAlign::End,
        app.theme().tokens.destructive,
    );
    for content in ["head", "row header"] {
        assert_eq!(typed(&app, content), own, "{content}");
        let [table, section, row, cell] = levels(&app, content);
        for node in [table, section, row] {
            restyle(&mut app, node, CLASSES);
            assert_eq!(typed(&app, content), own, "{content}");
            restyle(&mut app, node, "");
        }
        let text = text_id(&app, content);
        let inner = edit(&app, |tree| tree.get(text).unwrap().parent.unwrap());
        for node in [cell, inner] {
            restyle(&mut app, node, CLASSES);
            assert_eq!(typed(&app, content), changed, "{content}");
            restyle(&mut app, node, "");
        }
    }
}

#[test]
fn a_plain_cell_inherits_from_every_level() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, three_sections());
    let changed = (
        FontWeight::Bold,
        TextAlign::End,
        app.theme().tokens.destructive,
    );
    for node in levels(&app, "body") {
        restyle(&mut app, node, CLASSES);
        assert_eq!(typed(&app, "body"), changed);
        restyle(&mut app, node, "");
    }
}

#[test]
fn the_footers_weight_stands_on_the_footer_itself() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, three_sections());
    let weight = |app: &WgpuApp| painted(app, "foot").style.weight;
    assert_eq!(weight(&app), FontWeight::Medium);
    let [table, section, row, cell] = levels(&app, "foot");
    restyle(&mut app, table, "font-bold text-right");
    assert_eq!(weight(&app), FontWeight::Medium);
    // Its side is still the table's.
    assert_eq!(painted(&app, "foot").style.align, TextAlign::End);
    restyle(&mut app, table, "");
    let text = text_id(&app, "foot");
    let inner = edit(&app, |tree| tree.get(text).unwrap().parent.unwrap());
    for node in [section, row, cell, inner] {
        restyle(&mut app, node, "font-bold");
        assert_eq!(weight(&app), FontWeight::Bold);
        restyle(&mut app, node, "");
    }
}

#[test]
fn a_class_around_a_table_colours_its_body_and_not_its_head() {
    let fonts = Fonts::new();
    let table = Table::new()
        .header(TableRow::new().cell(TableCell::header_text("head")))
        .row(TableRow::new().cell(cell("body")));
    let mut app =
        fonts.app(Mikui::new().child(View::new().class("text-muted-foreground").child(table)));
    app.set_surface_size(800, 600, 1.0);
    app.rebuild_scene_from_tree();
    let muted = app.theme().tokens.muted_foreground;
    let foreground = color_role_foreground(ColorRole::Foreground, app.theme());
    // A head has the foreground whatever is around the Table.
    assert_eq!(colour_of(&app, "head"), foreground);
    assert_eq!(colour_of(&app, "body"), muted);
}

#[test]
fn rich_text_inherits_as_plain_text_does() {
    let fonts = Fonts::new();
    let table =
        Table::new().row(TableRow::new().cell(cell("rich").class("font-medium text-right")));
    let mut app = shown(&fonts, table);
    let text = text_id(&app, "rich");
    edit(&app, |tree| {
        assert!(tree.set_rich_text(text, RichText::from_markup("some `code` here")));
    });
    app.rebuild_scene_from_tree();
    let runs: Vec<_> = app
        .scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::PositionedText { run, origin, .. } => Some((run, origin)),
            _ => None,
        })
        .collect();
    let (first, _) = runs.first().expect("rich text");
    assert_eq!(first.font_id, fonts.ids[2], "the medium face");
    let cell = above(&app, text, |kind| matches!(kind, NodeKind::TableCell(_)));
    let cell = rect_of(&app, cell);
    let end = runs
        .iter()
        .flat_map(|(run, origin)| {
            run.glyphs
                .iter()
                .map(|g| origin.x + run.origin_x_px + g.x_px + g.x_advance_px)
        })
        .fold(0.0, f32::max);
    assert!(
        (cell.origin.x + cell.size.width - 8.0 - end).abs() <= 0.5,
        "the text ends at {end}, its cell at {cell:?}"
    );
}

/// Each control of one wide cell: how far it is from the two sides of the
/// cell's inside.
fn gaps(class: &str, direction: Direction) -> Vec<(f32, f32)> {
    let fonts = Fonts::new();
    let table =
        Table::new()
            .header(TableRow::new().cell(TableCell::header_text(
                "a heading that is much wider than any control below it",
            )))
            .row(TableRow::new().cell(TableCell::new().class(class).child(Button::new("Go"))))
            .row(TableRow::new().cell(TableCell::new().class(class).child(Badge::new("New"))))
            .row(TableRow::new().cell(
                TableCell::new().class(class).child(
                    DropdownMenu::new(Button::new("Menu")).entries([MenuEntry::new("Copy")]),
                ),
            ))
            .row(
                TableRow::new().cell(
                    TableCell::new()
                        .class(class)
                        .child(View::new().child(Button::new("Wrapped"))),
                ),
            )
            .row(
                TableRow::new().cell(
                    TableCell::new()
                        .class(class)
                        .child(View::new().class("flex").child(Button::new("In a row"))),
                ),
            );
    let scope = DirectionProvider::new().direction(direction).child(table);
    let mut app = fonts.app(Mikui::new().child(scope));
    app.set_surface_size(800, 600, 1.0);
    app.rebuild_scene_from_tree();
    let controls: Vec<(NodeId, NodeId)> = edit(&app, |tree| {
        tree.nodes()
            .filter(|node| match &node.kind {
                NodeKind::Button(button) => button.label != "Copy",
                NodeKind::Custom { type_name, .. } => type_name == "badge",
                _ => false,
            })
            .map(|node| {
                let mut at = node.id;
                while !matches!(tree.get(at).unwrap().kind, NodeKind::TableCell(_)) {
                    at = tree.get(at).unwrap().parent.unwrap();
                }
                (node.id, at)
            })
            .collect()
    });
    assert_eq!(controls.len(), 5);
    controls
        .into_iter()
        .map(|(control, cell)| {
            let (control, cell) = (rect_of(&app, control), rect_of(&app, cell));
            let left = control.origin.x - cell.origin.x - 8.0;
            let right = cell.size.width - 16.0 - control.size.width - left;
            (left, right)
        })
        .collect()
}

#[test]
fn a_side_class_moves_inline_controls_and_leaves_a_flex_row() {
    let near = |a: f32, b: f32| (a - b).abs() <= 0.5;
    for direction in [Direction::Ltr, Direction::Rtl] {
        let rtl = direction == Direction::Rtl;
        for (class, side) in [
            ("", if rtl { 1.0 } else { 0.0 }),
            ("text-left", 0.0),
            ("text-center", 0.5),
            ("text-right", 1.0),
        ] {
            let found = gaps(class, direction);
            for (i, &(left, right)) in found[..4].iter().enumerate() {
                assert!(
                    near(left, (left + right) * side),
                    "{direction:?} {class:?} control {i}: {left} left of it, {right} right"
                );
            }
            // The flex row starts at the inline start whatever the class.
            let (left, right) = found[4];
            assert!(
                near(if rtl { right } else { left }, 0.0),
                "{direction:?} {class:?} in a row: {left} left of it, {right} right"
            );
        }
    }
}

/// The tree of [`wrapped`], as a view builds it again.
fn again(cell_class: &str, head: TableCellKind) -> (AppTree, NodeId) {
    let mut tree = AppTree::new();
    let class = |names: &str| StyleClass::from_str(names.to_string());
    let table = tree.push_table_unchecked(tree.root(), class(""));
    for (section, kind, text) in [
        (TableSectionKind::Header, head, "A heading for the column"),
        (TableSectionKind::Body, TableCellKind::Data, "value"),
    ] {
        let section = tree.push_table_section_unchecked(table, section, class(""));
        let row = tree.push_table_row_unchecked(section, class(""));
        let body = kind == TableCellKind::Data && text == "value";
        let names = if body { cell_class } else { "" };
        let mut cell = tree.push_table_cell_unchecked(row, kind, class(names));
        if body {
            cell = tree.push_view(cell, "").unwrap();
        }
        tree.push_text(cell, text, TextVariant::Body, "").unwrap();
    }
    (tree, table)
}

#[test]
fn a_view_built_again_with_other_classes_repaints_its_texts() {
    let fonts = Fonts::new();
    let mut app = shown(&fonts, Table::new());
    let mut table = edit(&app, |tree| {
        tree.nodes()
            .find(|node| matches!(node.kind, NodeKind::Table(_)))
            .expect("setup: a table")
            .id
    });
    let mut build = |app: &mut WgpuApp, class: &str| {
        let (spare, root) = again(class, TableCellKind::ColumnHeader);
        table = edit(app, |tree| {
            let mut retired = Retired::default();
            let done = reconcile_node(tree, table, spare, root, &mut retired);
            done.expect("setup: reconciled");
            tree.nodes()
                .find(|node| matches!(node.kind, NodeKind::Table(_)))
                .expect("setup: a table")
                .id
        });
        app.rebuild_scene_from_tree();
    };
    // The first build replaces what is there; the later ones keep it.
    build(&mut app, "");
    let text = text_id(&app, "value");
    for (class, align) in [("text-right", TextAlign::End), ("", TextAlign::Start)] {
        build(&mut app, class);
        assert_eq!(text_id(&app, "value"), text, "setup: the node is kept");
        assert_eq!(painted(&app, "value").style.align, align);
    }
}

#[test]
fn a_card_in_a_head_keeps_its_colour() {
    let fonts = Fonts::new();
    let table = Table::new().header(
        TableRow::new().cell(TableCell::header().child(Card::new().child(Text::new("in a card")))),
    );
    let app = shown(&fonts, table);
    let want = color_role_foreground(ColorRole::CardForeground, app.theme());
    assert_eq!(colour_of(&app, "in a card"), want);
}

#[test]
fn two_controls_in_one_cell_move_and_stay_apart() {
    let fonts = Fonts::new();
    for class in ["text-right", "flex text-right"] {
        let table = Table::new()
            .header(TableRow::new().cell(TableCell::header_text(
                "a heading that is much wider than both controls below it",
            )))
            .row(
                TableRow::new().cell(
                    TableCell::new()
                        .class(class)
                        .child(Button::new("one"))
                        .child(Button::new("two")),
                ),
            );
        let app = shown(&fonts, table);
        let buttons: Vec<NodeId> = edit(&app, |tree| {
            tree.nodes()
                .filter(|node| matches!(node.kind, NodeKind::Button(_)))
                .map(|node| node.id)
                .collect()
        });
        let [one, two] = [rect_of(&app, buttons[0]), rect_of(&app, buttons[1])];
        let apart = one.origin.x + one.size.width <= two.origin.x
            || two.origin.x + two.size.width <= one.origin.x
            || one.origin.y + one.size.height <= two.origin.y
            || two.origin.y + two.size.height <= one.origin.y;
        assert!(apart, "{class:?}: {one:?} and {two:?} overlap");
    }
}

#[test]
fn an_icon_in_a_head_has_the_colour_of_its_text() {
    let fonts = Fonts::new();
    let icon = || {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="6" fill="currentColor"/></svg>"#;
        let document = mikui_svg::parse_svg(svg).expect("setup: an icon");
        Icon::from_document(document, IconLabel::Decorative)
    };
    let table = Table::new().header(
        TableRow::new()
            .class("text-destructive")
            .cell(TableCell::header().child(icon())),
    );
    let app = shown(&fonts, table);
    let fills: Vec<_> = app
        .scene
        .primitives
        .iter()
        .filter_map(|p| match p {
            Primitive::VectorPath(path) => path.fill_color,
            _ => None,
        })
        .collect();
    let want = color_role_foreground(ColorRole::Foreground, app.theme());
    assert_eq!(fills, [want]);
}
