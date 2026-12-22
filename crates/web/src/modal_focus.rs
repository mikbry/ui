//! Live DOM focus queries shared by owned modal projections.
use wasm_bindgen::JsCast;
use web_sys::HtmlElement;

pub(crate) fn focusable(element: &HtmlElement) -> bool {
    element.is_connected()
        && !element
            .matches(":disabled, [aria-disabled=true], [inert], [inert] *")
            .unwrap_or(true)
        && element.get_client_rects().length() > 0
        && element
            .owner_document()
            .and_then(|d| d.default_view())
            .and_then(|w| w.get_computed_style(element).ok().flatten())
            .is_some_and(|style| {
                style
                    .get_property_value("visibility")
                    .is_ok_and(|v| v != "hidden" && v != "collapse")
            })
}

pub(crate) fn tabbable(element: &HtmlElement) -> bool {
    // Chrome reports tabIndex 0 even for an anchor whose destination
    // was filtered out. It has no implicit Tab stop without an href.
    if element.is_instance_of::<web_sys::HtmlAnchorElement>()
        && !element.has_attribute("href")
        && !element.has_attribute("tabindex")
        && !editing_host(element)
    {
        return false;
    }
    // tabIndex reflects native HTML controls (including summary and embedded
    // content), but editing hosts have an implicit stop even when it is -1.
    // isContentEditable resolves empty/plaintext-only/invalid values and
    // inheritance, including contenteditable=false boundaries. Nested editable
    // descendants only get their own stop with an explicit nonnegative index.
    if !(element.tab_index() >= 0 || editing_host(element)) || !focusable(element) {
        return false;
    }
    exposed_in_details(element)
}

pub(crate) fn exposed_in_details(element: &HtmlElement) -> bool {
    // Descendants of closed details can still have layout rects in Chrome.
    // Only the first summary subtree remains available to keyboard navigation.
    let mut ancestor = element.parent_element();
    while let Some(parent) = ancestor {
        if parent.matches("details:not([open])").unwrap_or(false) {
            let summary = parent.query_selector(":scope > summary").ok().flatten();
            if !summary.is_some_and(|s| s.contains(Some(element))) {
                return false;
            }
        }
        ancestor = parent.parent_element();
    }
    true
}

pub(crate) fn editing_host(element: &HtmlElement) -> bool {
    !element.has_attribute("tabindex")
        && element.is_content_editable()
        && !element
            .parent_element()
            .and_then(|p| p.dyn_into::<HtmlElement>().ok())
            .is_some_and(|p| p.is_content_editable())
}
