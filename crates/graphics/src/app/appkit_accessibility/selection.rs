//! Which published elements have a text that is selected, and which part of it.

use super::{AccessibilityNode, AccessibilityRole, AccessibilityValue, ControlValues, WgpuApp};
use mikui_a11y::native::NativeSnapshot;
use mikui_core::text_selection::takes_part;
use mikui_runtime::{AppTree, NodeKind};
use std::collections::HashMap;
use std::ops::Range;

/// The selected bytes of the name of each element that shows selectable text,
/// empty where nothing of it is selected.
///
/// An element whose name is not its text as it is has no entry: the range of
/// the selection would not fit it.
pub(super) fn parts(
    app: &WgpuApp,
    tree: &AppTree,
    snapshot: &NativeSnapshot,
    nodes: &[AccessibilityNode],
    values: &ControlValues,
) -> HashMap<u64, Range<usize>> {
    if !app.text_selection.has_texts() {
        return HashMap::new();
    }
    let sources: HashMap<_, _> = snapshot
        .iter()
        .filter_map(|node| Some((node.id.value(), node.source?)))
        .collect();
    nodes
        .iter()
        .filter(|node| {
            node.role == AccessibilityRole::StaticText
                && matches!(
                    values.get(&node.id),
                    None | Some(AccessibilityValue::Heading(_))
                )
        })
        .filter_map(|node| {
            let source = *sources.get(&node.id)?;
            let NodeKind::Text(text) = &tree.get(source)?.kind else {
                return None;
            };
            (node.name.as_deref() == Some(&*text.content) && takes_part(tree, source)).then(|| {
                let part = app.interaction.selected_range(tree, source);
                (node.id, part.unwrap_or(0..0))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::app::appkit_accessibility::{plan, Plan};
    use crate::{WgpuApp, WgpuRendererRegistry};
    use mikui_core::components::popover::Parts;
    use mikui_core::components::{
        Mikui, Popover, ScrollArea, Table, TableCell, TableRow, Text, View,
    };
    use mikui_core::text_selection::{selection_container, TextPosition};
    use mikui_runtime::{AppTree, NodeId, NodeKind, TextVariant};
    use std::cell::RefCell;
    use std::num::NonZeroU32;
    use std::rc::Rc;

    fn app(core: Mikui) -> Rc<RefCell<WgpuApp>> {
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        app.set_surface_size(400, 600, 1.0);
        Rc::new(RefCell::new(app))
    }

    fn frame(app: &Rc<RefCell<WgpuApp>>) -> Plan {
        let (_, walk) = WgpuApp::update_owner_frame(app, || {}, || {});
        plan(&app.borrow(), None, walk.unwrap()).unwrap()
    }

    /// The name of each element with a selection answer, and the selected
    /// part of it.
    fn parts(app: &Rc<RefCell<WgpuApp>>) -> Vec<(String, String)> {
        let plan = frame(app);
        plan.nodes
            .iter()
            .filter_map(|node| {
                let range = plan.selection.get(&node.id)?;
                let name = node.name.clone().unwrap();
                let part = name[range.clone()].to_owned();
                Some((name, part))
            })
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        expected
            .iter()
            .map(|&(name, part)| (name.to_owned(), part.to_owned()))
            .collect()
    }

    fn text(tree: &AppTree, content: &str) -> NodeId {
        tree.nodes()
            .find(|node| matches!(&node.kind, NodeKind::Text(text) if text.content == content))
            .unwrap()
            .id
    }

    /// Select from byte `from.1` of the text `from.0` to byte `to.1` of `to.0`.
    fn select(app: &Rc<RefCell<WgpuApp>>, from: (&str, usize), to: (&str, usize)) {
        let core = app.borrow().core().unwrap().clone();
        let mut core = core.borrow_mut();
        let tree = core.tree_mut();
        let (first, last) = (text(tree, from.0), text(tree, to.0));
        let container = selection_container(tree, first).unwrap();
        let anchor = TextPosition::at(tree, container, first, from.1).unwrap();
        let focus = TextPosition::at(tree, container, last, to.1).unwrap();
        assert!(app
            .borrow_mut()
            .interaction
            .set_text_selection(tree, container, anchor, focus));
        tree.mark_dirty();
    }

    fn column() -> View {
        View::new().class("flex flex-col").selectable(true)
    }

    #[test]
    fn each_element_of_a_selection_over_three_texts_has_its_own_part() {
        let app = app(Mikui::new()
            .child(
                column()
                    .child(Text::new("one 😀 two"))
                    .child(Text::new("thrée"))
                    .child(Text::new("four"))
                    .child(Text::new("five")),
            )
            .child(Text::new("outside")));
        frame(&app);
        let none = pairs(&[
            ("one 😀 two", ""),
            ("thrée", ""),
            ("four", ""),
            ("five", ""),
        ]);
        assert_eq!(parts(&app), none);
        select(&app, ("one 😀 two", 4), ("four", 2));
        assert_eq!(
            parts(&app),
            pairs(&[
                ("one 😀 two", "😀 two"),
                ("thrée", "thrée"),
                ("four", "fo"),
                ("five", ""),
            ])
        );
        app.borrow_mut().interaction.clear_text_selection();
        let core = app.borrow().core().unwrap().clone();
        core.borrow_mut().tree_mut().mark_dirty();
        assert_eq!(parts(&app), none);
    }

    #[test]
    fn headings_table_cells_wrapped_and_right_to_left_texts() {
        let long = "a long line that has to wrap, ".repeat(6);
        let arabic = "السلام عليكم";
        let mut tree = AppTree::new();
        let root = tree.push_view(tree.root(), "flex flex-col w-64").unwrap();
        tree.set_selectable(root, Some(true));
        tree.push_text(root, "Title", TextVariant::Heading2, "")
            .unwrap();
        tree.push_text(root, long.as_str(), TextVariant::Body, "")
            .unwrap();
        tree.push_text(root, arabic, TextVariant::Body, "").unwrap();
        let app = app(Mikui::with_tree(tree));
        frame(&app);
        select(&app, ("Title", 0), (arabic, 12));
        assert_eq!(
            parts(&app),
            pairs(&[("Title", "Title"), (&long, &long), (arabic, &arabic[..12]),])
        );

        let app = self::app(
            Mikui::new().child(
                column().child(
                    Table::new().row(
                        TableRow::new()
                            .cell(TableCell::text("name"))
                            .cell(TableCell::text("value")),
                    ),
                ),
            ),
        );
        frame(&app);
        select(&app, ("name", 2), ("value", 3));
        assert_eq!(parts(&app), pairs(&[("name", "me"), ("value", "val")]));
    }

    #[test]
    fn a_shortened_text_gives_all_of_its_source_and_the_range_fits_it() {
        let long = "a line far too long for its narrow box, so that it is cut";
        let app = app(Mikui::new().child(column().child(Text::new(long).class("w-24 truncate"))));
        frame(&app);
        select(&app, (long, 2), (long, long.len()));
        assert_eq!(parts(&app), pairs(&[(long, &long[2..])]));
    }

    #[test]
    fn a_selection_that_ends_out_of_view_is_answered_for_the_mounted_rows() {
        let app = app(Mikui::new().child(
            column().child(
                ScrollArea::windowed(200, NonZeroU32::new(24).unwrap(), |index| {
                    Table::new().row(TableRow::new().cell(TableCell::text(format!("row {index}"))))
                })
                .class("h-48"),
            ),
        ));
        frame(&app);
        let core = app.borrow().core().unwrap().clone();
        let (area, built) = {
            let core = core.borrow();
            let tree = core.tree();
            let area = tree
                .nodes()
                .map(|node| node.id)
                .find(|&id| tree.windowed_rows(id).is_some())
                .unwrap();
            (area, tree.nodes().count())
        };
        {
            let mut core = core.borrow_mut();
            let tree = core.tree_mut();
            let container = selection_container(tree, area).unwrap();
            assert!(app.borrow_mut().interaction.select_all(tree, container));
            tree.mark_dirty();
        }
        let shown = parts(&app);
        assert!(!shown.is_empty() && shown.len() < 20, "{shown:?}");
        assert!(shown.iter().all(|(name, part)| name == part), "{shown:?}");
        assert_eq!(core.borrow().tree().nodes().count(), built);
    }

    #[test]
    fn nothing_of_the_text_of_a_closed_popover_is_selected() {
        let app = app(Mikui::new().child(
            column()
                .child(Text::new("before"))
                .child(Popover::new("Show", "popover title").child(Text::new("body")))
                .child(Text::new("after")),
        ));
        frame(&app);
        let core = app.borrow().core().unwrap().clone();
        let popover = {
            let core = core.borrow();
            let tree = core.tree();
            let popover = tree
                .nodes()
                .find_map(|node| Parts::for_trigger(tree, node.id));
            popover.unwrap()
        };
        app.borrow_mut()
            .popovers
            .open(core.borrow().tree(), popover);
        core.borrow_mut().tree_mut().mark_dirty();
        frame(&app);
        select(&app, ("before", 0), ("after", 5));
        let all = parts(&app);
        assert!(all.contains(&("body".into(), "body".into())), "{all:?}");

        assert!(app.borrow_mut().popovers.close().is_some());
        core.borrow_mut().tree_mut().mark_dirty();
        let shown = parts(&app);
        assert!(
            shown.iter().all(|(name, part)| {
                !matches!(&**name, "popover title" | "body") || part.is_empty()
            }),
            "{shown:?}"
        );
        assert!(
            shown.contains(&("after".into(), "after".into())),
            "{shown:?}"
        );
    }

    #[test]
    fn an_app_without_selectable_text_has_no_selection_answers() {
        let app = app(Mikui::new().child(Text::new("plain")));
        assert!(frame(&app).selection.is_empty());
    }
}
