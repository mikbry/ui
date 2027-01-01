use super::live_view::Output;
use super::{render_tree, WebRendererRegistry, COLUMN_MEASUREMENTS, COLUMN_PLAN_ATTRIBUTE};
use mikui_core::components::{Mikui, Table, TableCell, TableRow};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen_test::wasm_bindgen_test;

/// A retained view's update takes a table from one layout to the other, and a
/// table without a plan is never measured.
#[wasm_bindgen_test]
fn a_table_is_measured_only_while_it_has_a_column_plan() {
    if web_sys::window().is_none() {
        return;
    }
    let app = Mikui::new().child(
        Table::new().row(
            TableRow::new()
                .cell(TableCell::text("a"))
                .cell(TableCell::text("b")),
        ),
    );
    let tree = Rc::new(RefCell::new(app.into_parts().0));
    let document = crate::utils::document();
    let registry = WebRendererRegistry::with_defaults();
    let measured = COLUMN_MEASUREMENTS.get();
    let wrapper = render_tree(&tree.borrow(), &document, &registry, "", &tree).expect("render");
    document.body().unwrap().append_child(&wrapper).unwrap();
    let table = wrapper.query_selector("table").unwrap().expect("a table");
    let root = tree.borrow().root();
    let table_id = tree.borrow().get(root).unwrap().children[0];
    let cell = (0..3).fold(table_id, |id, _| tree.borrow().get(id).unwrap().children[0]);
    let output =
        Output::mount(&tree.borrow(), &tree, table_id, &table, table_id).expect("an output");
    let resize = || {
        let event = web_sys::Event::new("resize").unwrap();
        web_sys::window().unwrap().dispatch_event(&event).unwrap();
    };
    let colgroup = || table.query_selector(":scope > colgroup").unwrap();

    output.sync(&tree.borrow()).expect("sync");
    resize();
    assert_eq!(COLUMN_MEASUREMENTS.get(), measured);

    tree.borrow_mut().set_class(cell, "flex-1").unwrap();
    output.sync(&tree.borrow()).expect("sync");
    assert!(COLUMN_MEASUREMENTS.get() > measured);
    assert!(colgroup().is_some());
    assert!(table.has_attribute(COLUMN_PLAN_ATTRIBUTE));

    tree.borrow_mut().set_class(cell, "").unwrap();
    let measured = COLUMN_MEASUREMENTS.get();
    output.sync(&tree.borrow()).expect("sync");
    resize();
    assert_eq!(COLUMN_MEASUREMENTS.get(), measured);
    assert!(colgroup().is_none());
    assert!(!table.has_attribute(COLUMN_PLAN_ATTRIBUTE));
    assert_eq!(table.get_attribute("style").unwrap_or_default(), "");
    wrapper.remove();
}
