use mikui_core::components::{
    data_table::{binding, TableAction, TableController},
    Button, DataTableView, Mikui, TableCell, TableRow, TextField, ViewUpdate,
};
use mikui_core::headless::TableSort;

#[test]
fn retained_table_keeps_one_model_across_sort_page_and_filter() {
    let controller = TableController::default();
    let mut view = DataTableView::new(
        controller.clone(),
        TextField::new(""),
        Button::new("Columns"),
        TableRow::new().cell(TableCell::header_text("Name")),
    )
    .page_size(1);
    for value in ["Bravo", "Alpha", "Charlie"] {
        view = view.row(value, value, TableRow::new().cell(TableCell::text(value)));
    }
    let mut app = Mikui::new().child(view);
    let tree = app.tree_mut();
    let root = tree.get(tree.root()).unwrap().children[0];
    let input = binding(tree, root).unwrap().filter;
    controller.request(TableAction::Sort);
    controller.request(TableAction::Next);
    controller.request(TableAction::Column(0, false));
    ViewUpdate::refresh(tree, root).unwrap();
    let model = &binding(tree, root).unwrap().model;
    assert_eq!(model.sort(), TableSort::Ascending);
    assert_eq!(model.page(), 2);
    assert_eq!(model.visible().next().unwrap().key, "Bravo");
    assert!(model.hidden_columns().contains(&0));
    tree.set_text_field_value(input, "alp", 3, None);
    ViewUpdate::refresh(tree, root).unwrap();
    let model = &binding(tree, root).unwrap().model;
    assert_eq!(model.page(), 1);
    assert_eq!(model.sort(), TableSort::Ascending);
    assert!(model.hidden_columns().contains(&0));
    assert_eq!(model.visible().next().unwrap().key, "Alpha");
    tree.remove_node(root);
    assert!(ViewUpdate::refresh(tree, root).is_none());
}

#[test]
fn summary_includes_prechecked_rows_before_their_page_is_visited() {
    use mikui_core::components::Checkbox;
    let mut view = DataTableView::new(
        TableController::default(),
        TextField::new(""),
        Button::new("Columns"),
        TableRow::new().cell(TableCell::header_text("Selection")),
    )
    .page_size(1);
    for (name, checked) in [("First", false), ("Second", true)] {
        let cell =
            TableCell::new().child(Checkbox::new().select_table_row().default_checked(checked));
        view = view.row(name, name, TableRow::new().cell(cell));
    }
    let app = Mikui::new().child(view);
    let tree = app.tree();
    let root = tree.get(tree.root()).unwrap().children[0];
    assert_eq!(binding(tree, root).unwrap().model.filtered_counts(), (1, 2));
}

#[test]
fn new_text_content_keeps_a_style_the_host_has_changed() {
    use mikui_core::components::{Table, Text, View};
    use mikui_runtime::{NodeKind, TextVariant};
    let mut app = Mikui::new().child(
        View::new()
            .child(Text::new("outside"))
            .child(Table::new().row(TableRow::new().cell(TableCell::text("inside")))),
    );
    let texts: Vec<_> = app
        .tree()
        .nodes()
        .filter(|node| matches!(node.kind, NodeKind::Text(_)))
        .map(|node| node.id)
        .collect();
    assert_eq!(texts.len(), 2);
    for id in texts {
        let tree = app.tree_mut();
        tree.get_mut(id).unwrap().resolved.font_bold = true;
        assert!(tree.set_text_props(id, "new", TextVariant::Body));
        assert!(tree.get(id).unwrap().resolved.font_bold);
    }
}
