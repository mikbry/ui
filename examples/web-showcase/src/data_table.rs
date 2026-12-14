use std::{cell::RefCell, rc::Rc};

use mikui::TableSort;
use mikui_web::{
    document,
    render::{dispose_windowed_collections, render_tree},
    WebRendererRegistry,
};
use showcase_common::data_table::{CoreMikui, Payments, Projection};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Element, Event, HtmlElement, HtmlInputElement};

fn render(core: CoreMikui) -> Result<Element, JsValue> {
    let owner = Rc::new(RefCell::new(core.into_parts().0));
    let tree = owner.borrow();
    render_tree(
        &tree,
        &document(),
        &WebRendererRegistry::with_defaults(),
        "",
        &owner,
    )
}

fn find(root: &Element, selector: &str) -> Result<Element, JsValue> {
    root.query_selector(selector)?
        .ok_or_else(|| JsValue::from_str(selector))
}

fn update(host: &Element, payments: &Payments) -> Result<(), JsValue> {
    let results = render(CoreMikui::new().child(payments.results(Projection::Dom)))?;
    let table = find(&results, "table")?;
    table.set_attribute("aria-label", "Payments")?;
    find(&table, "#payment-page")?.set_attribute("aria-label", "Select all on this page")?;
    let sort = find(&table, "thead button")?;
    sort.set_id("payment-sort");
    let direction = match payments.model.sort() {
        TableSort::Unsorted => "none",
        TableSort::Ascending => "ascending",
        TableSort::Descending => "descending",
    };
    sort.closest("th")?
        .unwrap()
        .set_attribute("aria-sort", direction)?;
    for payment in payments.model.visible() {
        let input = find(&table, &format!("#payment-{}", payment.id))?;
        input.set_attribute("aria-label", &format!("Select {}", payment.email))?;
        let row = input.closest("tr")?.unwrap();
        row.set_attribute("data-row-id", payment.id)?;
        if payments.model.is_selected(payment.id) {
            row.set_attribute("data-state", "selected")?;
        }
    }
    find(&results, "table + p")?.set_attribute("role", "status")?;
    // The filter stays mounted so editing retains its selection and IME.
    let mut focus = None;
    if let Some(old) = host.first_element_child() {
        if let Some(active) = document()
            .active_element()
            .filter(|el| old.contains(Some(el)))
        {
            focus = if active.id().is_empty() {
                results.query_selector("button.btn-outline:enabled")?
            } else {
                results.query_selector(&format!("#{}", active.id()))?
            };
        }
        dispose_windowed_collections(&old);
        old.remove();
    }
    host.append_child(&results)?;
    if let Some(el) = focus {
        el.dyn_into::<HtmlElement>()?.focus()?;
    }
    Ok(())
}

pub(super) fn mount() -> Result<(), JsValue> {
    let Some(host) = document().get_element_by_id("data-table-example") else {
        return Ok(());
    };
    let mut payments = Payments::default();
    let filter = render(CoreMikui::new().child(payments.filter()))?;
    find(&filter, "input")?.set_attribute("aria-label", "Filter emails")?;
    host.append_child(&filter)?;
    let results = document().create_element("div")?;
    host.append_child(&results)?;
    update(&results, &payments)?;

    // Consume the target control's action after its listener has returned.
    let listener = Closure::<dyn FnMut(Event) -> Result<(), JsValue>>::new(move |event: Event| {
        let changed = if event.type_() == "input" {
            event
                .target()
                .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
                .is_some_and(|input| {
                    input.id() == "payment-filter" && payments.model.set_filter(&input.value())
                })
        } else {
            payments.flush()
        };
        if changed {
            update(&results, &payments)?;
        }
        Ok(())
    });
    let callback = listener.into_js_value();
    for event in ["click", "input", "change"] {
        host.add_event_listener_with_callback(event, callback.unchecked_ref())?;
    }
    Ok(())
}
