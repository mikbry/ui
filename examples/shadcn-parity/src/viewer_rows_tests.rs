use mikui_core::components::Mikui;

#[test]
fn only_the_selected_examples_mount() {
    let descriptor =
        r#"[{"id":"a","height":40},{"id":"b","height":48},{"id":"c","height":56}]"#;
    let mut rows = super::Rows::new(descriptor);
    rows.only = Some(vec!["b".into(), "c".into()]);
    let rows = ["a", "b", "c"].into_iter().fold(rows, |rows, id| {
        rows.sample(id, mikui_core::components::Text::new(id))
    });
    let app = Mikui::new().child(rows.finish());
    let ids: Vec<_> = app
        .tree()
        .nodes()
        .filter_map(|node| {
            let mut classes = node.class.raw().split_whitespace();
            classes.find_map(|class| class.strip_prefix("sample-id-"))
        })
        .collect();
    assert_eq!(ids, ["b", "c"]);
}
