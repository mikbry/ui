//! What is selected and copied follows what is on screen and what the last
//! input asked for.

use std::num::NonZeroU32;

use mikui_core::components::overlay::Edge;
use mikui_core::components::{
    context_menu::ContextEntry, navigation_menu::NavigationMenuGroup, LowerToTree, LoweringRegistry,
};
use mikui_core::components::{
    Accordion, AccordionItem, AlertDialog, AlertDialogSize, Button, Collapsible,
    CollapsibleContent, CollapsibleTrigger, Component, ContextMenu, Dialog, Drawer, DropdownMenu,
    HoverCard, MenuEntry, Mikui, NavigationMenu, NavigationMenuLink, Popover, Questionnaire,
    QuestionnaireLayout, ScrollArea, Table, TableCell, TableRow, Tabs, Text, TextField,
    ToastViewport, Tooltip, View,
};
use mikui_core::headless::questionnaire::{Choice, Item};
use mikui_runtime::{reconcile::reconcile, AppTree, NodeKind};

use super::*;
use crate::types::Size;

fn popover() -> Popover {
    Popover::new("Show", "popover title").child(Text::new("popover body"))
}

fn around_popover() -> Window {
    window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(popover())
                .child(Text::new("after")),
        ),
    )
}

#[test]
fn a_closed_popover_is_not_copied_and_an_open_one_is() {
    let mut w = around_popover();
    w.click(w.start("before"));
    w.select_all();
    assert_eq!(w.copy().as_deref(), Some("before\nafter"), "closed");

    w.click(w.start("Show"));
    // A press elsewhere would close it; the focus is on its trigger.
    w.select_all();
    assert_eq!(
        w.copy().as_deref(),
        Some("before\npopover title\npopover body\nafter"),
        "open"
    );

    // Closed again, with no frame in between.
    assert!(w.app.apply_escape_press());
    assert_eq!(w.copy().as_deref(), Some("before\nafter"), "closed again");
}

#[test]
fn a_popover_that_opens_joins_the_selection_around_it() {
    let mut w = around_popover();
    w.click(w.start("before"));
    w.select_all();
    let closed = w.highlights();
    let parts = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let parts = tree
            .nodes()
            .find_map(|node| mikui_core::components::popover::Parts::for_trigger(tree, node.id));
        parts.unwrap()
    };
    let core = w.core.clone().unwrap();
    w.app.popovers.open(core.borrow().tree(), parts);
    // No frame yet.
    assert_eq!(
        w.copy().as_deref(),
        Some("before\npopover title\npopover body\nafter")
    );
    w.app.rebuild_scene_from_tree();
    assert_eq!(w.highlights(), closed + 2);
}

type Extra = (&'static str, bool, fn() -> View);

/// Each with whether its panel holds `SECRET` in texts of the tree. The others
/// keep it in buttons or in what their host owns.
fn closed_panels() -> Vec<Extra> {
    fn of(child: impl Component + 'static) -> View {
        View::new().child(child)
    }
    vec![
        ("popover", true, || of(popover_with("SECRET"))),
        ("composed popover", true, || {
            of(Popover::with_trigger(Button::new("p"))
                .title("SECRET title")
                .description("SECRET description")
                .child(Text::new("SECRET")))
        }),
        ("hover card", true, || {
            of(HoverCard::new("h")
                .title("SECRET title")
                .content("SECRET content")
                .child(Text::new("SECRET")))
        }),
        ("hover card with a trigger", true, || {
            of(HoverCard::with_trigger(Button::new("h")).child(Text::new("SECRET")))
        }),
        ("tooltip", true, || {
            of(Tooltip::description(Button::new("t"), "SECRET"))
        }),
        ("tooltip with a trigger", false, || {
            of(Tooltip::new("SECRET").trigger(Button::new("t")))
        }),
        ("navigation menu", true, || {
            of(NavigationMenu::new("nav").group(
                NavigationMenuGroup::new("g")
                    .links([NavigationMenuLink::new("SECRET", "/x").description("SECRET")]),
            ))
        }),
        ("context menu", false, || {
            of(ContextMenu::new("c").item("SECRET"))
        }),
        ("rich context menu", false, || {
            of(ContextMenu::new("c").entries([ContextEntry::new("SECRET")]))
        }),
        ("dropdown menu", true, || {
            of(DropdownMenu::new(Button::new("m")).entries([MenuEntry::new("SECRET")]))
        }),
        ("dialog", true, || {
            of(Dialog::new("d", "SECRET")
                .description("SECRET")
                .child(Text::new("SECRET")))
        }),
        ("alert dialog", true, || {
            of(AlertDialog::new("a").title("SECRET").description("SECRET"))
        }),
        ("sized alert dialog with a link", true, || {
            of(AlertDialog::new("a")
                .title("SECRET")
                .description_link("SECRET ", "SECRET", "/x", " SECRET")
                .size(AlertDialogSize::Default))
        }),
        ("drawer", true, || {
            of(Drawer::new(Button::new("w"), "SECRET")
                .description("SECRET")
                .child(Text::new("SECRET"))
                .footer(Text::new("SECRET")))
        }),
        ("sheet", true, || {
            of(Drawer::new(Button::new("s"), "SECRET")
                .side(Edge::Right)
                .child(Text::new("SECRET")))
        }),
        ("collapsible", true, || {
            of(Collapsible::new("f").child(Text::new("SECRET")))
        }),
        ("accordion", true, || {
            of(Accordion::new().item(AccordionItem::new("i").child(Text::new("SECRET"))))
        }),
        ("tabs", true, || {
            of(Tabs::new()
                .tab("one", Text::new("seen"))
                .tab("two", Text::new("SECRET")))
        }),
        ("toast", false, || of(ToastViewport::default())),
        ("questionnaire dialog", true, || {
            of(
                Questionnaire::new(vec![Item::new("SECRET").choice(Choice::new("SECRET"))])
                    .layout(QuestionnaireLayout::Dialog),
            )
        }),
    ]
}

fn popover_with(text: &str) -> Popover {
    Popover::new("Show", text).child(Text::new(text.to_owned()))
}

/// Every component that keeps the text of a panel in the tree while the panel
/// is not on screen.
#[test]
fn no_closed_panel_is_copied() {
    let height = NonZeroU32::new(96).unwrap();
    let mut wrong = Vec::new();
    for (name, in_texts, extra) in closed_panels() {
        for width in [500.0, 1200.0] {
            let mut w =
                window(Mikui::new().child(column().child(Text::new("row 0")).child(extra())));
            w.app.resize_scene_viewport(Size::new(width, 600.0));
            let holds = w.core.as_ref().unwrap().borrow().tree().nodes().any(|node| {
                matches!(&node.kind, NodeKind::Text(text) if text.content.contains("SECRET"))
            });
            if holds != in_texts {
                wrong.push(format!("{name}: texts in the tree: {holds}"));
            }
            w.click(w.start("row 0"));
            w.select_all();
            let mounted = w.copy().unwrap_or_default();
            assert!(mounted.contains("row 0"), "{name}: {mounted:?}");

            let mut w = window(
                Mikui::new().child(
                    column().child(
                        ScrollArea::windowed(60, height, move |index| {
                            View::new()
                                .class("flex gap-4")
                                .child(Text::new(format!("row {index}")))
                                .child(extra())
                        })
                        .class("h-96"),
                    ),
                ),
            );
            w.app.resize_scene_viewport(Size::new(width, 600.0));
            w.click(w.start("row 0"));
            w.select_all();
            let rows = w.copy().unwrap_or_default();
            assert!(rows.contains("row 59"), "{name}: {rows:?}");
            if mounted.contains("SECRET") {
                wrong.push(format!("{name} (mounted, {width}) copied"));
            }
            if rows.contains("SECRET") {
                wrong.push(format!("{name} (rows, {width}) copied"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// An outer collection whose one kind of row holds a collection of its own.
fn nested() -> (Window, NodeId) {
    let mut w = window(
        Mikui::new().child(
            column().child(
                ScrollArea::windowed(3, NonZeroU32::new(120).unwrap(), |outer| {
                    View::new().class("flex flex-col").child(
                        ScrollArea::windowed(100, NonZeroU32::new(24).unwrap(), move |index| {
                            Text::new(format!("item {outer}.{index}"))
                        })
                        .class("h-24"),
                    )
                })
                .class("h-96"),
            ),
        ),
    );
    let inner = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let item = w.node("item 0.0");
        let mut id = item;
        while tree.windowed_rows(id).is_none() {
            id = tree.get(id).unwrap().parent.unwrap();
        }
        id
    };
    w.app.interaction.scroll_offsets.insert(inner, 15.0 * 24.0);
    w.app.rebuild_scene_from_tree();
    (w, inner)
}

fn first_mounted(w: &Window, inner: NodeId) -> usize {
    let core = w.core.as_ref().unwrap().borrow();
    core.tree().mounted_windowed_rows(inner)[0].0
}

fn items(rows: std::ops::RangeInclusive<usize>) -> String {
    rows.map(|row| format!("item 0.{row}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_selection_from_the_first_mounted_inner_row_starts_there() {
    let (mut w, inner) = nested();
    let first = first_mounted(&w, inner);
    assert!(first > 0, "scrolled");
    let from = format!("item 0.{first}");
    let to = format!("item 0.{}", first + 3);
    let container = {
        let core = w.core.as_ref().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    let ends = [(w.node(&from), 0), (w.node(&to), usize::MAX)];
    {
        let core = w.core.clone().unwrap();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let [from, to] =
            ends.map(|(node, offset)| TextPosition::at(tree, container, node, offset).unwrap());
        assert!(w
            .app
            .interaction
            .set_text_selection(tree, container, from, to));
    }
    w.app.rebuild_scene_from_tree();
    assert_eq!(w.copy(), Some(items(first..=first + 3)));
}

#[test]
fn a_selection_up_to_the_first_mounted_inner_row_keeps_the_rows_above() {
    let (mut w, inner) = nested();
    let first = first_mounted(&w, inner);
    let container = {
        let core = w.core.as_ref().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    let node = w.node(&format!("item 0.{first}"));
    {
        // The end as a drag gives it, after a start in the row above the view.
        let core = w.core.clone().unwrap();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let outer = tree
            .nodes()
            .map(|node| node.id)
            .find(|&id| id != inner && tree.windowed_rows(id).is_some_and(|r| r.count == 3))
            .unwrap();
        let from = TextPosition::row_start(outer, 0);
        let to = TextPosition::at(tree, container, node, 0).unwrap();
        assert!(w
            .app
            .interaction
            .set_text_selection(tree, container, from, to));
    }
    w.app.rebuild_scene_from_tree();
    let copied = w.copy().unwrap_or_default();
    assert_eq!(copied.trim_end(), items(0..=first - 1));
}

fn labels(selectable: Option<bool>) -> (Window, NodeId) {
    let mut outer = View::new().class("flex flex-col").child(
        View::new()
            .class("flex flex-col")
            .child(Text::new("alpha beta"))
            .child(Text::new("gamma")),
    );
    if let Some(selectable) = selectable {
        outer = outer.selectable(selectable);
    }
    let w = window(Mikui::new().child(outer));
    let container = {
        let core = w.core.as_ref().unwrap().borrow();
        core.tree().get(core.tree().root()).unwrap().children[0]
    };
    (w, container)
}

fn drag_across(w: &mut Window) -> Option<String> {
    w.drag(w.start("alpha beta"), w.end("gamma"));
    w.copy()
}

/// What a view run does when the setting it gives changes.
#[test]
fn a_view_that_changes_the_setting_reaches_texts_that_did_not_change() {
    let page = |selectable: bool| {
        View::new()
            .class("flex flex-col")
            .selectable(selectable)
            .child(
                View::new()
                    .class("flex flex-col")
                    .child(Text::new("alpha beta"))
                    .child(Text::new("gamma")),
            )
    };
    let mut w = window(Mikui::new().child(page(false)));
    let run = |w: &mut Window, selectable| {
        let mut spare = AppTree::new();
        let root = spare.root();
        page(selectable)
            .lower_to_tree(&mut spare, root, &LoweringRegistry::default())
            .unwrap();
        w.edit_tree(|tree| {
            let mut retired = Default::default();
            let parent = tree.root();
            reconcile(tree, parent, spare, root, &mut retired).unwrap();
        });
    };
    let text = w.node("gamma");
    assert_eq!(drag_across(&mut w), None);
    for selectable in [true, false, true] {
        run(&mut w, selectable);
        assert_eq!(w.node("gamma"), text, "the text is kept");
        w.click(w.start("alpha beta"));
        assert_eq!(w.app.text_selection.has_texts(), selectable);
        let copied = selectable.then(|| "alpha beta\ngamma".to_owned());
        assert_eq!(drag_across(&mut w), copied);
    }
}

#[test]
fn enabling_the_setting_reaches_texts_that_did_not_change() {
    let (mut w, container) = labels(None);
    assert_eq!(drag_across(&mut w), None);
    w.edit_tree(|tree| {
        tree.set_selectable(container, Some(true));
    });
    assert_eq!(drag_across(&mut w).as_deref(), Some("alpha beta\ngamma"));
}

#[test]
fn disabling_the_setting_reaches_texts_that_did_not_change() {
    let (mut w, container) = labels(Some(true));
    w.moved(w.start("alpha beta"));
    assert_eq!(w.current_cursor, PointerCursor::Text);
    w.edit_tree(|tree| {
        tree.set_selectable(container, Some(false));
    });
    w.app.update_cursor_icon();
    assert!(!w.app.text_selection.has_texts());
    assert_eq!(w.current_cursor, PointerCursor::Default);
    assert_eq!(drag_across(&mut w), None);
}

fn classed(first: &str, last: &str) -> Window {
    window(
        Mikui::new().child(
            column()
                .child(Text::new("top").class(first.to_owned()))
                .child(Text::new("middle"))
                .child(Text::new("bottom").class(last.to_owned())),
        ),
    )
}

#[test]
fn a_drag_ends_on_a_text_that_shows_at_this_width_only() {
    let mut w = classed("hidden md:block", "hidden md:block");
    w.app.resize_scene_viewport(Size::new(1000.0, 600.0));
    w.drag(w.start("top"), w.end("bottom"));
    assert_eq!(w.copy().as_deref(), Some("top\nmiddle\nbottom"));
    // Above and below the container.
    w.drag(w.end("middle"), Point::new(1.0, -50.0));
    assert_eq!(w.copy().as_deref(), Some("top\nmiddle"));
    w.drag(w.start("middle"), Point::new(999.0, 5000.0));
    assert_eq!(w.copy().as_deref(), Some("middle\nbottom"));
}

#[test]
fn a_drag_past_the_container_skips_a_text_hidden_at_this_width() {
    let mut w = classed("md:hidden", "md:hidden");
    w.app.resize_scene_viewport(Size::new(1000.0, 600.0));
    w.drag(w.start("middle"), Point::new(999.0, 5000.0));
    assert_eq!(w.copy().as_deref(), Some("middle"));
    let (mut anchor, mut focus) = (None, None);
    if let Some(core) = &w.core {
        let selection = w
            .app
            .interaction
            .text_selection(core.borrow().tree())
            .cloned();
        anchor = selection.as_ref().map(|selection| selection.anchor);
        focus = selection.map(|selection| selection.focus);
    }
    let middle = w.node("middle");
    for end in [anchor, focus] {
        assert!(matches!(end, Some(TextPosition::Node { node, .. }) if node == middle));
    }
}

fn two_containers() -> Window {
    window(
        Mikui::new()
            .child(column().child(Text::new("a one")).child(Text::new("a two")))
            .child(
                column()
                    .child(Text::new("b one"))
                    .child(Button::new("act").on_press(|| {}))
                    .child(Text::new("b two")),
            ),
    )
}

#[test]
fn select_all_takes_the_focus_that_came_after_a_selection() {
    let mut w = two_containers();
    w.drag(w.start("a one"), w.end("a two"));
    assert!(w.app.apply_tab_press(false));
    assert_eq!(w.focused_node, Some(w.node("act")));
    w.select_all();
    assert_eq!(w.copy().as_deref(), Some("b one\nb two"));
}

#[test]
fn select_all_takes_the_press_that_came_after_a_focus() {
    for drag in [false, true] {
        let mut w = two_containers();
        assert!(w.app.apply_tab_press(false));
        if drag {
            w.drag(w.start("a one"), w.end("a one"));
        } else {
            w.click(w.start("a one"));
        }
        w.select_all();
        assert_eq!(w.copy().as_deref(), Some("a one\na two"), "drag: {drag}");
    }
}

fn cells(texts: [&str; 3]) -> TableRow {
    texts
        .into_iter()
        .fold(TableRow::new(), |row, text| row.cell(TableCell::text(text)))
}

fn bare() -> TableRow {
    (0..3).fold(TableRow::new(), |row, _| row.cell(TableCell::new()))
}

/// Rows 1 to 3 are empty, with and without text nodes, and row 4 is hidden.
fn sheet_row(index: usize) -> TableRow {
    match index {
        1 | 3 => cells(["", "", ""]),
        2 => bare(),
        4 => bare().class("hidden"),
        _ => cells([
            &format!("a{index}"),
            &format!("b{index}"),
            &format!("c{index}"),
        ]),
    }
}

const SHEET: &str = "a0\tb0\tc0\n\t\t\n\t\t\n\t\t\na5\tb5\tc5";

#[test]
fn empty_table_rows_keep_their_places() {
    let table = (0..6).fold(Table::new(), |table, index| table.row(sheet_row(index)));
    let mut w = window(
        Mikui::new().child(
            column()
                .child(table)
                .child(Text::new(""))
                .child(Text::new("end")),
        ),
    );
    w.drag(w.start("a0"), w.end("end"));
    assert_eq!(w.copy(), Some(format!("{SHEET}\nend")));
    let selected = w.selected();
    assert_eq!(selected, Some(format!("{SHEET}\nend")), "mounted only");
}

#[test]
fn empty_table_rows_keep_their_places_in_rows_out_of_view() {
    let mut w = window(
        Mikui::new().child(
            column().child(
                ScrollArea::windowed(60, NonZeroU32::new(24).unwrap(), |index| {
                    // The same six rows, ten times.
                    Table::new().row(sheet_row(index % 6))
                })
                .class("h-24"),
            ),
        ),
    );
    w.click(w.start("a0"));
    w.select_all();
    assert_eq!(w.copy(), Some([SHEET; 10].join("\n")));
}

#[test]
fn a_double_click_on_a_combining_mark_takes_the_word() {
    let word = "cafe\u{301}s";
    let mut w = window(Mikui::new().child(column().child(Text::new(format!("{word} au lait")))));
    let node = {
        let core = w.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| matches!(node.kind, NodeKind::Text(_)))
            .unwrap()
            .id;
        id
    };
    let rect = w.rect(node);
    let y = rect.origin.y + rect.size.height / 2.0;
    let mut seen = Vec::new();
    // Every few pixels across the word.
    for step in 0..12 {
        let point = Point::new(rect.origin.x + 1.0 + step as f32 * 3.0, y);
        let Some((_, offset)) = w.app.text_at(point) else {
            continue;
        };
        if offset >= word.len() {
            break;
        }
        w.press(point);
        w.release(point);
        w.press_again(point);
        w.release(point);
        seen.push((offset, w.selected()));
    }
    for (offset, selected) in seen {
        assert_eq!(selected.as_deref(), Some(word), "at {offset}");
    }
}

#[test]
fn a_drag_past_the_container_stops_at_a_closed_popover() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(popover())
                .child(Text::new("middle"))
                .child(popover()),
        ),
    );
    w.drag(w.start("middle"), Point::new(999.0, 5000.0));
    assert_eq!(w.copy().as_deref(), Some("middle"));
    w.drag(w.end("middle"), Point::new(1.0, -50.0));
    assert_eq!(w.copy().as_deref(), Some("middle"));
}

#[test]
fn a_drag_at_a_narrow_width_ends_on_the_texts_that_show_there() {
    let mut w = classed("md:hidden", "md:hidden");
    w.app.resize_scene_viewport(Size::new(500.0, 600.0));
    w.drag(w.start("top"), w.end("bottom"));
    assert_eq!(w.copy().as_deref(), Some("top\nmiddle\nbottom"));

    let mut w = classed("hidden md:block", "hidden md:block");
    w.app.resize_scene_viewport(Size::new(500.0, 600.0));
    w.drag(w.start("middle"), Point::new(499.0, 5000.0));
    assert_eq!(w.copy().as_deref(), Some("middle"));
}

#[test]
fn a_toast_is_no_part_of_the_text_around_its_viewport() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(ToastViewport::default()),
        ),
    );
    let mount = {
        let core = w.core.as_ref().unwrap().borrow();
        let id = core
            .tree()
            .nodes()
            .find(|node| ToastViewport::placement(core.tree(), node.id).is_some())
            .unwrap()
            .id;
        id
    };
    w.app
        .push_toast(
            mount,
            mikui_core::headless::toast::ToastVariant::Info,
            "SECRET",
            None,
        )
        .unwrap();
    w.app.rebuild_scene_from_tree();
    w.click(w.start("before"));
    w.select_all();
    assert_eq!(w.copy().as_deref(), Some("before"));
}

#[test]
fn a_closed_mobile_sidebar_is_not_copied() {
    let navigation = column()
        .child(Text::new("first place"))
        .child(Text::new("second place"));
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            navigation,
            View::new(),
        ))
        .into_app();
    let clipboard = Rc::new(Clipboard::default());
    app.set_platform_host(clipboard.clone());
    app.resize_scene_viewport(Size::new(500.0, 600.0));
    let mut w = Window {
        app,
        actions: Vec::new(),
        clipboard,
        now: Instant::now(),
    };
    let (trigger, close) = {
        let sidebar = w.app.sidebar.as_ref().unwrap();
        (sidebar.trigger, sidebar.close)
    };
    let press = |w: &mut Window, node| {
        let center = w.rect(node).center();
        w.click(center);
    };
    press(&mut w, trigger);
    let open = |w: &Window| w.sidebar.as_ref().unwrap().is_open();
    assert!(open(&w));
    w.drag(w.start("first place"), w.end("second place"));
    assert_eq!(w.copy().as_deref(), Some("first place\nsecond place"));
    press(&mut w, close);
    assert!(!open(&w));
    assert_eq!(w.copy(), None);
    assert_eq!(w.selected(), None);
}

/// A display class of the caller on a closed panel shows it at that width, and
/// what shows is copied.
#[test]
fn a_closed_panel_that_a_class_shows_is_copied_where_it_shows() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(Collapsible::composed(
                    View::new()
                        .child(CollapsibleTrigger::new(Button::new("f")))
                        .child(
                            CollapsibleContent::new()
                                .class("md:flex")
                                .child(Text::new("inside")),
                        ),
                )),
        ),
    );
    for (width, copied) in [(500.0, "before"), (1200.0, "before\ninside")] {
        w.app.resize_scene_viewport(Size::new(width, 600.0));
        let inside = w.node("inside");
        let painted = w.layouts.iter().any(|layout| layout.node == inside);
        assert_eq!(painted, width > 1000.0, "{width}");
        w.click(w.start("before"));
        w.select_all();
        assert_eq!(w.copy().as_deref(), Some(copied), "{width}");
    }
}

/// What both copy paths give for all of a column that holds `table`.
fn copy_of(table: Table) -> [Option<String>; 2] {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("top"))
                .child(table)
                .child(Text::new("end")),
        ),
    );
    w.click(w.start("top"));
    w.select_all();
    [w.selected(), w.copy()]
}

fn both(text: &str) -> [Option<String>; 2] {
    let text = format!("top\n{text}\nend");
    [Some(text.clone()), Some(text)]
}

/// One row of two cells without text.
fn empty_table() -> Table {
    Table::new().row(
        TableRow::new()
            .cell(TableCell::new())
            .cell(TableCell::new()),
    )
}

fn holding(child: impl Component + 'static) -> TableCell {
    TableCell::new().child(child)
}

fn around(middle: TableCell) -> TableRow {
    TableRow::new()
        .cell(TableCell::text("a"))
        .cell(middle)
        .cell(TableCell::text("b"))
}

#[test]
fn an_empty_table_in_a_cell_does_not_split_the_row_around_it() {
    let table = Table::new().row(around(holding(empty_table())));
    assert_eq!(copy_of(table), both("a\t\tb"));
}

#[test]
fn a_table_with_text_in_a_cell_has_lines_of_its_own() {
    let lines = |inner: Table| copy_of(Table::new().row(around(holding(inner))));
    let pair = |first: &str, second: &str| {
        TableRow::new()
            .cell(TableCell::text(first))
            .cell(TableCell::text(second))
    };
    let inner = Table::new().row(pair("x", "y"));
    assert_eq!(lines(inner), both("a\t\t\nx\ty\n\t\tb"));
    // Its own empty rows keep their places, at its start and end too.
    let blank = || {
        TableRow::new()
            .cell(TableCell::new())
            .cell(TableCell::new())
    };
    let inner = Table::new()
        .row(pair("x", "y"))
        .row(blank())
        .row(pair("z", "w"));
    assert_eq!(lines(inner), both("a\t\t\nx\ty\n\t\nz\tw\n\t\tb"));
    let inner = Table::new().row(blank()).row(pair("x", "y")).row(blank());
    assert_eq!(lines(inner), both("a\t\t\n\t\nx\ty\n\t\n\t\tb"));
}

#[test]
fn an_empty_table_in_the_last_cell_adds_no_line_before_the_next_row() {
    let table = Table::new()
        .row(
            TableRow::new()
                .cell(TableCell::text("a"))
                .cell(TableCell::text("b"))
                .cell(holding(empty_table())),
        )
        .row(cells(["c", "d", "e"]));
    assert_eq!(copy_of(table), both("a\tb\t\nc\td\te"));
}

#[test]
fn an_empty_row_that_holds_an_empty_table_is_one_line() {
    let middle = TableRow::new()
        .cell(TableCell::new())
        .cell(holding(empty_table()))
        .cell(TableCell::new());
    let table = Table::new()
        .row(cells(["a", "b", "c"]))
        .row(middle)
        .row(cells(["d", "e", "f"]));
    assert_eq!(copy_of(table), both("a\tb\tc\n\t\t\nd\te\tf"));
}

#[test]
fn an_empty_table_in_a_cell_of_a_row_out_of_view_does_not_split_it() {
    let mut w = window(
        Mikui::new().child(
            column().child(
                ScrollArea::windowed(40, NonZeroU32::new(96).unwrap(), |_| {
                    Table::new().row(around(holding(empty_table())))
                })
                .class("h-24"),
            ),
        ),
    );
    w.click(w.start("a"));
    w.select_all();
    assert_eq!(w.copy(), Some(["a\t\tb"; 40].join("\n")));
}

/// The copy of three rows, the middle one holding only `child`.
fn around_only(child: impl Fn() -> View) -> [Option<String>; 2] {
    let row = |text: &str| TableRow::new().cell(TableCell::text(text));
    copy_of(
        Table::new()
            .row(row("a"))
            .row(TableRow::new().cell(holding(child())))
            .row(row("c")),
    )
}

fn items_of(count: usize) -> ScrollArea {
    ScrollArea::windowed(count, NonZeroU32::new(24).unwrap(), |index| {
        Text::new(format!("item {index}"))
    })
    .class("h-24")
}

#[test]
fn a_row_whose_collection_can_add_no_text_keeps_its_line() {
    type Child = fn() -> View;
    let cases: [(&str, Child); 4] = [
        ("hidden", || {
            View::new().child(items_of(3).class("hidden h-24"))
        }),
        ("in a hidden view", || {
            View::new().child(View::new().class("hidden").child(items_of(3)))
        }),
        ("not selectable", || {
            View::new().child(View::new().selectable(false).child(items_of(3)))
        }),
        ("without rows", || View::new().child(items_of(0))),
    ];
    for (name, child) in cases {
        assert_eq!(around_only(child), both("a\n\nc"), "{name}");
    }
}

/// Two selectable views, the first with a button.
fn two_columns() -> View {
    View::new()
        .class("flex flex-col")
        .child(
            column()
                .child(Button::new("act").on_press(|| {}))
                .child(Text::new("a one")),
        )
        .child(column().child(Text::new("b one")).child(Text::new("b two")))
}

fn open_sidebar(navigation: View) -> Window {
    let mut app = crate::Mikui::new()
        .unwrap()
        .with_sidebar(crate::sidebar::WgpuSidebar::new(
            "Navigation",
            navigation,
            View::new(),
        ))
        .into_app();
    let clipboard = Rc::new(Clipboard::default());
    app.set_platform_host(clipboard.clone());
    app.resize_scene_viewport(Size::new(500.0, 600.0));
    let mut w = Window {
        app,
        actions: Vec::new(),
        clipboard,
        now: Instant::now(),
    };
    let trigger = w.sidebar.as_ref().unwrap().trigger;
    let center = w.rect(trigger).center();
    w.click(center);
    assert!(w.sidebar.as_ref().unwrap().is_open());
    w
}

/// A window with a modal panel that the button "open" opens.
fn open_panel(panel: impl Component + 'static) -> Window {
    let mut w = window(Mikui::new().child(View::new().child(panel)));
    w.click(w.rect(w.node("open")).center());
    // The panel takes the height that its first frame measured.
    w.app.rebuild_scene_from_tree();
    assert!(
        w.app.text_at(w.start("b one")).is_some(),
        "the panel is on screen"
    );
    w
}

fn kept_focus_windows() -> Vec<(&'static str, Window)> {
    vec![
        ("sidebar", open_sidebar(two_columns())),
        (
            "drawer",
            open_panel(Drawer::new(Button::new("open"), "title").child(two_columns())),
        ),
        (
            "sheet",
            open_panel(
                Drawer::new(Button::new("open"), "title")
                    .side(Edge::Right)
                    .child(two_columns()),
            ),
        ),
    ]
}

fn all_of_the_press(w: &mut Window) -> Option<String> {
    w.select_all();
    w.copy()
}

fn tab_to(w: &mut Window, node: NodeId) {
    for _ in 0..8 {
        assert!(w.app.apply_tab_press(false));
        if w.focused_node == Some(node) {
            return;
        }
    }
    panic!("no Tab stop");
}

#[test]
fn select_all_takes_the_last_of_the_focus_and_the_press_on_text() {
    let a = Some("a one".to_owned());
    let b = Some("b one\nb two".to_owned());
    for (name, mut w) in kept_focus_windows() {
        let act = w.node("act");
        for drag in [false, true] {
            tab_to(&mut w, act);
            assert_eq!(all_of_the_press(&mut w), a, "{name}: the focus");
            if drag {
                w.drag(w.start("b one"), w.end("b one"));
            } else {
                w.click(w.start("b one"));
            }
            assert_eq!(all_of_the_press(&mut w), b, "{name}, drag {drag}");
            assert_eq!(all_of_the_press(&mut w), b, "{name}: again");
            // Away from the button and back to it.
            tab_to(&mut w, act);
            assert_eq!(all_of_the_press(&mut w), a, "{name}: Tab");
        }
        // A press on the button that has the focus.
        w.click(w.start("b one"));
        w.click(w.rect(act).center());
        if w.focused_node == Some(act) {
            assert_eq!(all_of_the_press(&mut w), a, "{name}: the button");
        }
    }
}

/// With one Tab stop, Tab goes to the node that has the focus.
#[test]
fn a_focus_move_to_the_node_that_has_it_is_after_the_press() {
    let mut w = open_sidebar(two_columns());
    let act = w.node("act");
    tab_to(&mut w, act);
    w.click(w.start("b one"));
    w.app.focus_node(act);
    assert_eq!(all_of_the_press(&mut w).as_deref(), Some("a one"));
}

/// The press that leaves a field of the sidebar also moves the focus to the
/// close button, which is no choice of the user's.
#[test]
fn a_press_on_text_that_leaves_a_field_of_the_sidebar_wins() {
    let mut w = open_sidebar(two_columns().child(column().child(TextField::new("typed"))));
    w.click(w.at("typed", 8.0));
    w.click(w.start("b one"));
    assert_eq!(all_of_the_press(&mut w).as_deref(), Some("b one\nb two"));
}

fn one_row(text: Option<&str>) -> Table {
    let cell = text.map_or_else(TableCell::new, TableCell::text);
    Table::new().row(TableRow::new().cell(cell))
}

/// Rows that are tables of their own, as in a collection, are still rows of
/// what the cell holds.
#[test]
fn an_empty_table_between_tables_with_text_in_a_cell_keeps_its_line() {
    let stacked = || {
        View::new()
            .class("flex flex-col")
            .child(one_row(Some("x")))
            .child(one_row(None))
            .child(one_row(Some("y")))
    };
    let table = Table::new().row(around(holding(stacked())));
    assert_eq!(copy_of(table), both("a\t\t\nx\n\ny\n\t\tb"), "stacked");

    let area = ScrollArea::windowed(3, NonZeroU32::new(24).unwrap(), |index| {
        one_row([Some("x"), None, Some("y")][index])
    })
    .class("h-24");
    let table = Table::new().row(around(holding(area)));
    assert_eq!(copy_of(table), both("a\t\t\nx\n\ny\n\t\tb"), "a collection");
}

#[test]
fn an_empty_table_after_plain_text_in_a_cell_does_not_split_the_row() {
    let middle = View::new()
        .class("flex flex-col")
        .child(Text::new("x"))
        .child(empty_table());
    let table = Table::new().row(
        TableRow::new()
            .cell(holding(middle))
            .cell(TableCell::text("b")),
    );
    assert_eq!(copy_of(table), both("x\tb"));
}

fn open(mut w: Window) -> Window {
    w.click(w.rect(w.node("open")).center());
    // The panel takes the height that its first frame measured.
    w.app.rebuild_scene_from_tree();
    w
}

/// A selectable View around `panel`, with page text before and after it.
fn page_around(panel: impl Component + 'static) -> Window {
    window(
        Mikui::new().child(
            column()
                .child(Text::new("page above"))
                .child(panel)
                .child(Text::new("page below")),
        ),
    )
}

fn body() -> View {
    View::new()
        .class("flex flex-col")
        .child(Text::new("b one"))
        .child(Text::new("b two"))
}

/// The dialog texts below what is in view, in an area scrolled to them.
fn scrolled_body() -> ScrollArea {
    ScrollArea::new()
        .class("h-24")
        .child(View::new().class("flex flex-col h-96"))
        .child(Text::new("b one"))
        .child(Text::new("b two"))
        .child(View::new().class("flex flex-col h-96"))
}

fn scrolled_to_body(mut w: Window) -> Window {
    let area = {
        let core = w.core.as_ref().unwrap().borrow();
        let mut id = w.node("b one");
        while !w.scroll_viewports.contains_key(&id) {
            id = core.tree().get(id).unwrap().parent.unwrap();
        }
        id
    };
    w.app.interaction.scroll_offsets.insert(area, 380.0);
    w.app.rebuild_scene_from_tree();
    w
}

fn drawer(child: impl Component + 'static) -> Window {
    open(page_around(
        Drawer::new(Button::new("open"), "title").child(child),
    ))
}

fn dialog(child: impl Component + 'static) -> Window {
    open(page_around(Dialog::new("open", "title").child(child)))
}

fn drawers() -> Vec<(&'static str, Window)> {
    vec![
        ("drawer", drawer(body())),
        ("scrolled drawer", scrolled_to_body(drawer(scrolled_body()))),
    ]
}

fn dialogs() -> Vec<(&'static str, Window)> {
    vec![
        ("dialog", dialog(body())),
        ("scrolled dialog", scrolled_to_body(dialog(scrolled_body()))),
    ]
}

#[test]
fn the_text_of_a_drawer_in_a_selectable_view_is_selected_by_a_drag() {
    for (name, mut w) in drawers() {
        w.drag(w.start("b one"), w.end("b two"));
        assert_eq!(w.copy().as_deref(), Some("b one\nb two"), "{name}");
    }
}

#[test]
fn a_double_click_then_shift_click_and_select_all_stay_in_a_drawer() {
    for (name, mut w) in drawers() {
        let at = w.start("b one");
        w.click(at);
        w.press_again(at);
        w.release(at);
        assert_eq!(w.selected().as_deref(), Some("b"), "{name}");
        w.app.shift_held = true;
        // Short of the scrollbar at the right edge.
        w.click(w.at("b two", 200.0));
        w.app.shift_held = false;
        assert_eq!(w.copy().as_deref(), Some("b one\nb two"), "{name}");
        w.select_all();
        assert_eq!(w.copy().as_deref(), Some("title\nb one\nb two"), "{name}");
    }
}

#[test]
fn a_drag_out_of_a_drawer_takes_no_text_of_the_page() {
    for (name, mut w) in drawers() {
        let from = w.start("b one");
        for to in [
            Point::new(from.x, -50.0),
            Point::new(from.x, 5000.0),
            Point::new(-500.0, from.y),
            Point::new(5000.0, from.y),
            w.start("page above"),
            w.start("page below"),
        ] {
            w.drag(from, to);
            let copied = w.selected().unwrap_or_default();
            assert!(!copied.contains("page"), "{name} {to:?}: {copied:?}");
        }
        w.drag(from, Point::new(from.x, 5000.0));
        assert_eq!(w.selected().as_deref(), Some("b one\nb two"), "{name}");
    }
}

#[test]
fn closing_a_drawer_ends_the_selection_in_it() {
    for (name, mut w) in drawers() {
        w.drag(w.start("b one"), w.end("b two"));
        assert!(w.selected().is_some(), "{name}");
        assert!(w.app.apply_escape_press());
        w.app.rebuild_scene_from_tree();
        assert!(w.interaction.text_selection.is_none(), "{name}");
    }
    for (name, mut w) in drawers() {
        // A click leaves no range, and still names the panel.
        w.click(w.start("b one"));
        assert!(w.app.apply_escape_press());
        w.app.rebuild_scene_from_tree();
        w.select_all();
        assert_eq!(
            w.copy().as_deref(),
            Some("page above\npage below"),
            "{name}"
        );
    }
}

#[test]
fn select_all_in_an_open_dialog_takes_the_dialog_texts_only() {
    for (name, mut w) in dialogs() {
        w.select_all();
        assert_eq!(w.copy().as_deref(), Some("title\nb one\nb two"), "{name}");
        assert!(w.highlights() > 0, "{name}");
        assert!(w.app.apply_escape_press());
        w.app.rebuild_scene_from_tree();
        assert!(w.interaction.text_selection.is_none(), "{name}");
    }
}

#[test]
fn the_text_of_a_dialog_in_a_selectable_view_is_selected_by_the_pointer() {
    for (name, mut w) in dialogs() {
        let from = w.start("b one");
        w.drag(from, w.end("b two"));
        assert_eq!(w.copy().as_deref(), Some("b one\nb two"), "{name}");
        for to in [
            Point::new(from.x, -50.0),
            Point::new(from.x, 5000.0),
            Point::new(-500.0, from.y),
            Point::new(5000.0, from.y),
            w.start("page above"),
            w.start("page below"),
        ] {
            w.drag(from, to);
            let copied = w.selected().unwrap_or_default();
            assert!(!copied.contains("page"), "{name} {to:?}: {copied:?}");
        }
        w.click(from);
        w.press_again(from);
        w.release(from);
        assert_eq!(w.selected().as_deref(), Some("b"), "{name}");
        w.app.shift_held = true;
        w.click(w.at("b two", 200.0));
        w.app.shift_held = false;
        assert_eq!(w.copy().as_deref(), Some("b one\nb two"), "{name}");
        // The dialog is still open, and Escape still closes it.
        assert!(w.has_open_alert_dialog(), "{name}");
        assert!(w.app.apply_escape_press());
        w.app.rebuild_scene_from_tree();
        assert!(!w.has_open_alert_dialog(), "{name}");
        assert!(w.interaction.text_selection.is_none(), "{name}");
    }
}

/// The page is out of reach behind a dialog, its text included.
#[test]
fn a_press_beside_a_dialog_starts_no_selection() {
    let mut w = dialog(body());
    for from in [w.start("page above"), Point::new(1.0, 1.0)] {
        w.press(from);
        assert_eq!(w.text_gesture, None);
        w.moved(w.end("b two"));
        w.release(w.end("b two"));
        assert!(w.interaction.text_selection.is_none());
        assert!(w.has_open_alert_dialog());
    }
}

#[test]
fn a_drag_in_a_dialog_can_start_beside_its_text() {
    let mut w = dialog(body());
    let title = w.rect(w.node("title"));
    // In the padding of the panel.
    let from = Point::new(title.origin.x - 4.0, title.origin.y + 2.0);
    w.drag(from, w.end("b one"));
    assert_eq!(w.selected().as_deref(), Some("title\nb one"));
}

#[test]
fn the_text_of_a_dialog_in_a_plain_page_is_not_selectable() {
    let mut w = open(window(
        Mikui::new().child(View::new().child(Dialog::new("open", "title").child(body()))),
    ));
    w.drag(w.start("b one"), w.end("b two"));
    assert!(w.interaction.text_selection.is_none());
}

#[test]
fn a_click_on_the_text_of_a_dialog_leaves_a_field_in_it() {
    let field = || body().child(TextField::new("typed"));
    let mut w = dialog(field());
    w.click(w.at("typed", 8.0));
    assert!(w.editor_focused());
    w.click(w.start("b one"));
    assert!(!w.editor_focused());
    w.select_all();
    assert_eq!(w.copy().as_deref(), Some("title\nb one\nb two"));
    // Tab stays in the dialog.
    assert!(w.app.apply_tab_press(false));
    let inside = {
        let core = w.core.as_ref().unwrap().borrow();
        let focused = w.focused_node.expect("a Tab stop");
        mikui_core::components::alert_dialog::trigger_for(core.tree(), focused)
    };
    assert_eq!(inside, Some(w.node("open")));
}

#[test]
fn a_click_on_the_text_of_a_dialog_in_a_sidebar_keeps_the_focus_from_the_sidebar() {
    for drag in [false, true] {
        let content = body().child(TextField::new("typed"));
        let mut w = open_sidebar(column().child(Dialog::new("open", "title").child(content)));
        let trigger = w.node("open");
        assert!(w.app.open_alert_dialog_if_trigger(trigger));
        w.app.rebuild_scene_from_tree();
        w.click(w.at("typed", 8.0));
        assert!(w.editor_focused());
        if drag {
            w.drag(w.start("b one"), w.end("b two"));
        } else {
            w.click(w.start("b one"));
        }
        assert!(!w.editor_focused());
        let close = w.sidebar.as_ref().unwrap().close;
        assert_ne!(w.focused_node, Some(close), "drag {drag}");
    }
}

#[test]
fn an_edit_in_a_dialog_leaves_the_selection_around_it() {
    let mut w = page_around(Dialog::new("open", "title").child(body()));
    w.drag(w.start("page above"), w.end("page below"));
    let trigger = w.node("open");
    assert!(w.app.open_alert_dialog_if_trigger(trigger));
    w.app.rebuild_scene_from_tree();
    change(&mut w, "b one", "changed");
    let gone = w.node("b two");
    w.edit_tree(|tree| assert!(tree.remove_node(gone).is_some()));
    let page = Some("page above\npage below");
    assert_eq!(w.copy().as_deref(), page);
    assert!(w.app.apply_escape_press());
    w.app.rebuild_scene_from_tree();
    assert_eq!(w.copy().as_deref(), page, "closed");
    change(&mut w, "page below", "other");
    assert_eq!(w.copy(), None, "its own text still ends it");
}

/// A dialog in a row of a collection: an edit of any text of the rows, that of
/// the dialog included, ends the selection.
#[test]
fn an_edit_in_a_row_ends_the_selection_with_a_dialog_open_in_another() {
    for edited in ["row 2", "inside"] {
        let area = ScrollArea::windowed(3, NonZeroU32::new(40).unwrap(), |index| {
            let row = View::new()
                .class("flex flex-col")
                .child(Text::new(format!("row {index}")));
            if index == 1 {
                row.child(Dialog::new("open", "title").child(Text::new("inside")))
            } else {
                row
            }
        })
        .class("h-48");
        let mut w = window(Mikui::new().child(column().child(area)));
        w.drag(w.start("row 0"), w.at("row 2", 200.0));
        let trigger = w.node("open");
        assert!(w.app.open_alert_dialog_if_trigger(trigger));
        w.app.rebuild_scene_from_tree();
        assert_eq!(w.selected().as_deref(), Some("row 0\nrow 1\nrow 2"));
        change(&mut w, edited, "changed");
        assert_eq!(w.selected(), None, "{edited}");
    }
}

/// The text of a dialog that opens over a selection around it is not of it.
#[test]
fn a_dialog_that_opens_adds_nothing_to_the_selection_around_it() {
    let mut w = page_around(Dialog::new("open", "title").child(body()));
    w.drag(w.start("page above"), w.end("page below"));
    let page = Some("page above\npage below");
    assert_eq!(w.copy().as_deref(), page);
    let trigger = w.node("open");
    assert!(w.app.open_alert_dialog_if_trigger(trigger));
    w.app.rebuild_scene_from_tree();
    assert_eq!(w.selected().as_deref(), page);
    assert_eq!((w.copy().as_deref(), w.highlights()), (page, 2));

    let inner = Dialog::new("inner", "inner title").child(Text::new("inner body"));
    let mut w = drawer(
        View::new()
            .class("flex flex-col")
            .child(Text::new("b one"))
            .child(inner)
            .child(Text::new("b two")),
    );
    w.click(w.start("b one"));
    w.select_all();
    let all = Some("title\nb one\nb two");
    assert_eq!(w.copy().as_deref(), all);
    let trigger = w.node("inner");
    assert!(w.app.open_alert_dialog_if_trigger(trigger));
    w.app.rebuild_scene_from_tree();
    assert_eq!(w.copy().as_deref(), all);
}

#[test]
fn a_refused_shift_press_is_the_first_of_a_double_click() {
    let mut w = three();
    let at = w.start("one two");
    w.click(at);
    change(&mut w, "one two", "another");
    w.app.shift_held = true;
    w.press_again(at);
    assert!(matches!(w.text_gesture, Some(TextGesture::Pending { .. })));
    assert_eq!(w.selected(), None);
    w.release(at);
}

fn alert_dialogs() -> [(&'static str, AlertDialog); 2] {
    let plain = AlertDialog::new("open")
        .title("alert title")
        .description("alert description");
    let sized = AlertDialog::new("open")
        .title("alert title")
        .description_link("alert ", "link", "/x", " description")
        .size(AlertDialogSize::Default);
    [("plain", plain), ("sized", sized)]
}

#[test]
fn select_all_in_an_open_alert_dialog_takes_its_texts_only() {
    for (name, alert) in alert_dialogs() {
        let mut w = open(page_around(alert));
        w.select_all();
        let copied = w.copy().unwrap_or_default();
        assert!(copied.starts_with("alert title\n"), "{name}: {copied:?}");
        assert!(!copied.contains("page"), "{name}: {copied:?}");
    }
}

#[test]
fn a_drag_in_an_alert_dialog_stays_in_it() {
    for (name, alert) in alert_dialogs() {
        let mut w = open(page_around(alert));
        let from = w.start("alert title");
        w.drag(from, w.end("alert title"));
        assert_eq!(w.copy().as_deref(), Some("alert title"), "{name}");
        for to in [w.start("page above"), w.end("page below")] {
            w.drag(from, to);
            let copied = w.selected().unwrap_or_default();
            assert!(!copied.contains("page"), "{name}: {copied:?}");
        }
        assert!(w.has_open_alert_dialog(), "{name}");
    }
}

/// Make the View around `content` three times as large, over its neighbours.
fn enlarge(w: &mut Window, content: &str) {
    let node = w.node(content);
    w.edit_tree(|tree| {
        let view = tree.get(node).unwrap().parent.unwrap();
        assert!(tree.set_scale(view, 3.0));
    });
}

fn spacer() -> View {
    View::new().class("flex flex-col h-16")
}

fn overlapping() -> Window {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("first"))
                .child(spacer())
                .child(View::new().child(Text::new("covered text")))
                .child(Text::new("top text"))
                .child(spacer())
                .child(Text::new("last")),
        ),
    );
    enlarge(&mut w, "covered text");
    w
}

#[test]
fn a_drag_starts_in_the_topmost_of_two_overlapping_texts() {
    let mut w = overlapping();
    let over = w.start("top text");
    let top = w.node("top text");
    assert_eq!(w.app.text_at(over).map(|(node, _)| node), Some(top));
    w.drag(over, w.end("last"));
    assert_eq!(w.copy().as_deref(), Some("top text\nlast"));
}

#[test]
fn a_drag_ends_in_the_topmost_of_two_overlapping_texts() {
    let mut w = overlapping();
    w.drag(w.start("first"), w.end("top text"));
    assert_eq!(w.copy().as_deref(), Some("first\ncovered text\ntop text"));
}

/// Whether the box of `node`, three times as large, holds `point`.
fn enlarged_holds(w: &Window, node: NodeId, point: Point) -> bool {
    let rect = w.rect(node);
    let away = point.y - (rect.origin.y + rect.size.height / 2.0);
    away.abs() < rect.size.height * 1.5
}

/// Only controls and selectable texts are found under the pointer, so a View
/// with no action over a text does not keep it from a press.
#[test]
fn a_text_under_a_view_without_an_action_is_still_selected() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("under"))
                .child(View::new().child(View::new().class("flex h-5 bg-primary")))
                .child(spacer())
                .child(Text::new("last")),
        ),
    );
    let cover = {
        let core = w.core.as_ref().unwrap().borrow();
        let tree = core.tree();
        let column = tree.get(tree.root()).unwrap().children[0];
        tree.get(column).unwrap().children[1]
    };
    w.edit_tree(|tree| assert!(tree.set_scale(cover, 3.0)));
    assert!(enlarged_holds(&w, cover, w.start("under")));
    w.drag(w.start("under"), w.end("last"));
    assert_eq!(w.selected().as_deref(), Some("under\nlast"));
}

/// Nor does a text that takes no part.
#[test]
fn a_text_under_an_unselectable_text_is_still_selected() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("under"))
                .child(View::new().child(Text::new("over").selectable(false)))
                .child(spacer())
                .child(Text::new("last")),
        ),
    );
    enlarge(&mut w, "over");
    let over = {
        let core = w.core.as_ref().unwrap().borrow();
        core.tree().get(w.node("over")).unwrap().parent.unwrap()
    };
    assert!(enlarged_holds(&w, over, w.start("under")));
    w.drag(w.start("under"), w.end("last"));
    assert_eq!(w.selected().as_deref(), Some("under\nlast"));
}

fn change(w: &mut Window, from: &str, to: &str) {
    let node = w.node(from);
    w.edit_tree(|tree| assert!(tree.set_text(node, to)));
}

fn ends(w: &Window) -> Option<(TextPosition, TextPosition)> {
    let core = w.core.as_ref().unwrap().borrow();
    let selection = w.interaction.text_selection(core.tree())?;
    Some((selection.anchor, selection.focus))
}

#[test]
fn a_text_that_changes_before_the_drag_starts_is_not_selected() {
    let mut w = three();
    w.press(w.start("one two"));
    change(&mut w, "one two", "another");
    let before = ends(&w);
    w.moved(w.end("five"));
    assert_eq!(w.text_gesture, Some(TextGesture::Held));
    assert_eq!((w.selected(), ends(&w)), (None, before));
    w.moved(w.end("three four"));
    w.release(w.end("three four"));
    assert_eq!(w.selected(), None);
}

#[test]
fn a_text_that_changes_after_the_drag_came_back_is_not_selected() {
    let mut w = three();
    let from = w.start("one two");
    w.press(from);
    w.moved(w.end("five"));
    w.moved(from);
    assert_eq!(w.selected(), None);
    change(&mut w, "one two", "another");
    w.moved(w.end("five"));
    assert_eq!(w.text_gesture, Some(TextGesture::Held));
    assert_eq!(w.selected(), None);
    w.release(w.end("five"));
}

#[test]
fn a_view_that_runs_again_leaves_the_drag_unless_the_text_changed() {
    let page = |first: &str| {
        column()
            .child(Text::new(first.to_owned()))
            .child(Text::new("second"))
    };
    for (next, selected) in [("first", Some("first\nsecond")), ("other", None)] {
        let mut w = window(Mikui::new().child(page("first")));
        w.press(w.start("first"));
        let mut spare = AppTree::new();
        let root = spare.root();
        page(next)
            .lower_to_tree(&mut spare, root, &LoweringRegistry::default())
            .unwrap();
        w.edit_tree(|tree| {
            let mut retired = Default::default();
            let parent = tree.root();
            reconcile(tree, parent, spare, root, &mut retired).unwrap();
        });
        w.moved(w.end("second"));
        w.release(w.end("second"));
        assert_eq!(w.selected().as_deref(), selected, "{next}");
    }
}

#[test]
fn select_all_still_works_after_the_clicked_text_changed() {
    let mut w = three();
    w.click(w.start("one two"));
    change(&mut w, "one two", "another");
    w.select_all();
    assert_eq!(w.copy().as_deref(), Some("another\nthree four\nfive"));
}

#[test]
fn a_shift_press_after_the_clicked_text_changed_starts_anew() {
    let mut w = three();
    w.click(w.start("one two"));
    change(&mut w, "one two", "another");
    w.app.shift_held = true;
    w.press(w.start("three four"));
    let node = w.node("three four");
    let start = TextPosition::Node { node, offset: 0 };
    assert_eq!(ends(&w), Some((start, start)));
    assert!(matches!(w.text_gesture, Some(TextGesture::Pending { .. })));
    w.moved(w.end("five"));
    w.release(w.end("five"));
    assert_eq!(w.selected().as_deref(), Some("three four\nfive"));
}

#[test]
fn a_shift_press_that_starts_anew_still_acts_on_a_row() {
    let (mut w, fired) = rows();
    w.click(w.start("first row"));
    change(&mut w, "first row", "changed row");
    w.press_rows();
    w.app.shift_held = true;
    w.click(w.start("changed row"));
    assert_eq!(fired.get(), 2);
    assert_eq!(w.selected(), None);
}

#[test]
fn a_right_to_left_text_that_changes_during_a_press_is_not_selected() {
    let mut w = window(
        Mikui::new().child(
            column()
                .child(Text::new("שלום עולם"))
                .child(Text::new("מילה")),
        ),
    );
    w.edit_tree(|tree| {
        let view = tree.get(tree.root()).unwrap().children[0];
        tree.set_direction(view, Some(mikui_runtime::Direction::Rtl));
    });
    let from = w.end("שלום עולם");
    w.press(from);
    change(&mut w, "שלום עולם", "אחר");
    w.moved(w.start("מילה"));
    w.release(w.start("מילה"));
    assert_eq!(w.selected(), None);
}

#[test]
fn a_text_that_changes_in_a_scrolled_area_during_a_press_is_not_selected() {
    let mut w = window(
        Mikui::new().child(
            column().child(
                ScrollArea::new()
                    .class("h-24")
                    .child(View::new().class("flex flex-col h-16"))
                    .child(Text::new("alpha"))
                    .child(Text::new("beta"))
                    .child(View::new().class("flex flex-col h-96")),
            ),
        ),
    );
    let area = *w.scroll_viewports.keys().next().unwrap();
    w.app.interaction.scroll_offsets.insert(area, 40.0);
    w.app.rebuild_scene_from_tree();
    w.press(w.start("alpha"));
    assert!(w.text_gesture.is_some());
    change(&mut w, "alpha", "other");
    let to = w.start("beta");
    w.moved(Point::new(to.x + 30.0, to.y));
    w.release(to);
    assert_eq!(w.selected(), None);
}

/// A collection whose rows end in `suffix` when they are built.
fn suffixed() -> (Window, NodeId, Rc<std::cell::Cell<&'static str>>) {
    let suffix = Rc::new(std::cell::Cell::new(""));
    let shown = Rc::clone(&suffix);
    let w = window(
        Mikui::new().child(
            column().child(
                ScrollArea::windowed(60, NonZeroU32::new(24).unwrap(), move |index| {
                    Text::new(format!("row {index}{}", shown.get()))
                })
                .class("h-24"),
            ),
        ),
    );
    let area = *w.scroll_viewports.keys().next().unwrap();
    (w, area, suffix)
}

fn scroll(w: &mut Window, area: NodeId, offset: f32) {
    w.app.interaction.scroll_offsets.insert(area, offset);
    w.app.rebuild_scene_from_tree();
}

#[test]
fn a_shift_press_after_a_row_left_and_came_back() {
    for (changed, selected) in [("", Some("row 0\nrow 1\nrow 2")), ("!", None)] {
        let (mut w, area, suffix) = suffixed();
        w.click(w.start("row 0"));
        scroll(&mut w, area, 480.0);
        suffix.set(changed);
        scroll(&mut w, area, 0.0);
        // Left of the scroll bar, which takes its own presses.
        let end = w.end(&format!("row 2{changed}"));
        let to = crate::types::Point::new(end.x - 10.0, end.y);
        w.app.shift_held = true;
        w.click(to);
        assert_eq!(w.selected().as_deref(), selected, "{changed:?}");
    }
}

#[test]
fn a_drag_after_its_row_left_and_came_back() {
    for (changed, selected) in [("", Some("row 0\nrow 1\nrow 2")), ("!", None)] {
        let (mut w, area, suffix) = suffixed();
        w.press(w.start("row 0"));
        scroll(&mut w, area, 480.0);
        suffix.set(changed);
        scroll(&mut w, area, 0.0);
        let to = w.end(&format!("row 2{changed}"));
        w.moved(to);
        w.release(to);
        assert_eq!(w.selected().as_deref(), selected, "{changed:?}");
    }
}
