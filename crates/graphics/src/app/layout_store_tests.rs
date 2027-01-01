//! What a redraw lays out, and what is freed, on a text system of each test's
//! own: the default one is shared by all tests.

use std::sync::Arc;

use mikui_core::components::{Mikui, ScrollArea, Table, TableCell, TableRow, Text, View};
use mikui_runtime::{NodeId, NodeKind, TextVariant};
use mikui_text::{CompositeTextSystem, HintingMode, LayoutStore};
use mikui_vector::{SlugBlobCache, SlugConfig};

use super::*;
use crate::types::Primitive;

const ROWS: usize = 300;

pub(super) struct Fonts {
    pub(super) system: Arc<CompositeTextSystem>,
    pub(super) ids: [FontId; 3],
}

impl Fonts {
    pub(super) fn new() -> Self {
        let fonts = crate::default_fonts();
        let ids = [fonts.regular, fonts.bold, fonts.medium];
        let system = Arc::new(fonts.text_system);
        system.layout_store().unwrap().count_layouts();
        Self { system, ids }
    }

    fn store(&self) -> &LayoutStore {
        self.system.layout_store().unwrap()
    }

    pub(super) fn app(&self, core: Mikui) -> WgpuApp {
        let mut app = WgpuApp::with_app_tree_and_text_system(
            core,
            WgpuRendererRegistry::with_defaults(),
            self.system.clone(),
        );
        let [regular, bold, medium] = self.ids;
        app.set_slug_font_id(Some(regular));
        app.set_slug_font_id_bold(Some(bold));
        app.set_slug_font_id_medium(Some(medium));
        redraw(&mut app, self);
        app
    }

    /// Layouts done by `work`, and the different texts among them.
    pub(super) fn counted<T>(&self, work: impl FnOnce() -> T) -> (u64, usize) {
        self.store().count_layouts();
        work();
        self.store().counted()
    }
}

/// The walk, then the text layout of the draw. What the walk painted and the
/// glyphs the draw made of it.
pub(super) fn redraw(app: &mut WgpuApp, fonts: &Fonts) -> [Vec<Primitive>; 2] {
    edit(app, |tree| tree.mark_dirty());
    app.rebuild_scene_from_tree();
    let glyphs = draw(app, fonts);
    [app.scene.primitives.clone(), glyphs]
}

/// The text layout of the draw: the glyphs it makes of the scene.
pub(super) fn draw(app: &mut WgpuApp, fonts: &Fonts) -> Vec<Primitive> {
    let _text = app.text_draw_scope();
    let [regular, bold, medium] = fonts.ids;
    crate::slug_text::expand_slug_text(
        &app.scene.primitives,
        Some(regular),
        Some(bold),
        Some(medium),
        HintingMode::None,
        1.0,
        fonts.system.as_ref(),
        &mut SlugBlobCache::new(SlugConfig::new(4, 4, 1)),
    )
}

pub(super) fn edit<T>(app: &WgpuApp, change: impl FnOnce(&mut mikui_runtime::AppTree) -> T) -> T {
    change(app.core().unwrap().borrow_mut().tree_mut())
}

/// The columns of `live_table`. A row below the first ten has the longest
/// price.
fn table() -> Mikui {
    let row = |id: usize| {
        let price = if id == 20 { 10_000_000 } else { 100 + id };
        TableRow::new()
            .cell(TableCell::text(format!("Item {id:03}")))
            .cell(TableCell::text(price.to_string()))
            .cell(TableCell::text("0"))
            .cell(TableCell::text(id.to_string()))
    };
    let header = TableRow::new()
        .cell(TableCell::header_text("Name"))
        .cell(TableCell::header_text("Price"));
    let table = (0..ROWS).fold(Table::new().header(header), |table, id| table.row(row(id)));
    Mikui::new().child(table)
}

/// The text node that shows `content`.
fn text_node(app: &WgpuApp, content: &str) -> NodeId {
    edit(app, |tree| {
        tree.nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
            .unwrap_or_else(|| panic!("no text {content:?}"))
            .id
    })
}

#[test]
fn ten_cells_of_new_values_lay_out_ten_texts() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    let prices: Vec<NodeId> = (0..10)
        .map(|id| text_node(&app, &(100 + id).to_string()))
        // The `Id` column shows 100 to 109 too, further down.
        .collect();
    let (layouts, texts) = fonts.counted(|| {
        edit(&app, |tree| {
            for (i, &node) in prices.iter().enumerate() {
                assert!(tree.set_text(node, &(1000 + i).to_string()));
            }
        });
        redraw(&mut app, &fonts);
    });
    println!("10 changed cells: {layouts} layouts of {texts} texts");
    assert_eq!(texts, 10);
    // Unbounded to measure, as a cell's text does not wrap, and once to draw.
    assert_eq!(layouts, 20);
}

#[test]
fn a_price_that_widens_its_column_lays_the_column_out_again() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    let price = text_node(&app, "10000000");
    let mut painted = None;
    let (layouts, texts) = fonts.counted(|| {
        edit(&app, |tree| assert!(tree.set_text(price, "10000000000000")));
        painted = Some(redraw(&mut app, &fonts));
    });
    println!("one column widens: {layouts} layouts of {texts} texts");
    assert!(texts > ROWS, "each price and the header: {texts}");

    fonts.store().set_enabled(false);
    app.walk_cache.flush();
    let fresh = redraw(&mut app, &fonts);
    assert!(painted == Some(fresh), "as laid out anew");
}

#[test]
fn a_hundred_thousand_rows_scrolled_through_stay_under_a_bound() {
    const ROW_HEIGHT: u32 = 40;
    let fonts = Fonts::new();
    let rows = ScrollArea::windowed(
        100_000,
        std::num::NonZeroU32::new(ROW_HEIGHT).unwrap(),
        |row| Text::new(format!("Item {row}")),
    )
    .class("h-96");
    let mut app = fonts.app(Mikui::new().child(rows));
    let area = edit(&app, |tree| tree.get(tree.root()).unwrap().children[0]);
    let first = fonts.store().size().0;
    assert!(first > 0);
    fonts.store().count_layouts();
    let mut most = 0;
    for row in (0..100_000_u32).step_by(100) {
        app.scroll_offsets.insert(area, (row * ROW_HEIGHT) as f32);
        redraw(&mut app, &fonts);
        most = most.max(fonts.store().size().0);
    }
    assert!(fonts.store().counted().1 > 5_000, "new rows at each step");
    println!("100,000 rows: {first} entries at first, {most} at most");
    assert!(most <= 8 * first, "{most}, {first} at first");
}

#[test]
fn a_redraw_with_no_change_lays_out_nothing() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    let kept = fonts.store().size();
    for _ in 0..3 {
        assert_eq!(fonts.counted(|| redraw(&mut app, &fonts)), (0, 0));
    }
    assert_eq!(fonts.store().size(), kept);
    println!("the table keeps {} entries, {} bytes", kept.0, kept.1);
}

#[test]
fn a_change_of_colours_lays_out_nothing() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    let counted = fonts.counted(|| {
        app.set_theme_mode(ThemeMode::Dark);
        redraw(&mut app, &fonts);
    });
    assert_eq!(counted, (0, 0));
}

#[test]
fn each_change_that_moves_glyphs_lays_the_text_out_again() {
    let fonts = Fonts::new();
    let text = Text::new("one two three four").variant(TextVariant::Body);
    let core = Mikui::new().child(View::new().child(text));
    let mut app = fonts.app(core);
    let node = text_node(&app, "one two three four");
    let view = edit(&app, |tree| tree.get(node).unwrap().parent.unwrap());
    let mut changed = |what: &str, change: &dyn Fn(&mut mikui_runtime::AppTree)| {
        let (layouts, _) = fonts.counted(|| {
            edit(&app, change);
            redraw(&mut app, &fonts);
        });
        assert!(layouts > 0, "{what}");
    };
    changed("text", &|tree| {
        tree.set_text(node, "five six seven eight");
    });
    changed("right to left", &|tree| {
        tree.set_text(node, "אבג דהו");
    });
    changed("size", &|tree| {
        tree.set_text_props(node, "אבג דהו", TextVariant::Heading1);
    });
    changed("weight", &|tree| {
        tree.set_class(node, "font-medium").unwrap();
    });
    changed("width, so that it wraps", &|tree| {
        tree.set_class(view, "w-12").unwrap();
    });
}

#[test]
fn what_is_no_longer_shown_is_freed() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    let entries = || fonts.store().size().0;
    // Until the walk that last showed it is older than two.
    let settle = |app: &mut WgpuApp| {
        for _ in 0..3 {
            redraw(app, &fonts);
        }
    };

    let before = entries();
    let cell = text_node(&app, "Item 007");
    edit(&app, |tree| tree.remove_node(cell));
    settle(&mut app);
    assert!(entries() < before, "a cell");

    let before = entries();
    let text = text_node(&app, "Item 008");
    let row = edit(&app, |tree| {
        let cell = tree.get(text).unwrap().parent.unwrap();
        tree.get(cell).unwrap().parent.unwrap()
    });
    edit(&app, |tree| tree.remove_node(row));
    settle(&mut app);
    assert!(entries() < before, "a row");

    drop(app);
    assert_eq!(fonts.store().size(), (0, 0), "an app, at once");
}

#[test]
fn two_apps_on_one_system_keep_their_own() {
    let fonts = Fonts::new();
    let mut first = fonts.app(table());
    let alone = fonts.store().size();
    let mut second = fonts.app(Mikui::new().child(Text::new("elsewhere")));
    for _ in 0..4 {
        redraw(&mut second, &fonts);
    }
    assert_eq!(fonts.counted(|| redraw(&mut first, &fonts)), (0, 0));
    drop(second);
    assert_eq!(fonts.store().size(), alone);
    drop(first);
    assert_eq!(fonts.store().size(), (0, 0));
}

#[test]
fn a_replaced_text_system_is_given_back_its_room() {
    let fonts = Fonts::new();
    let mut app = fonts.app(table());
    app.set_text_system(Fonts::new().system);
    assert_eq!(fonts.store().size(), (0, 0));
}
