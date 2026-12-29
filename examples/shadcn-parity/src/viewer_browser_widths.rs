//! Widths that a browser gives an input by itself. They follow the system's
//! font metrics and its 12- or 24-hour clock, so an example that stands in for
//! such an input measures it in the browser it runs in.

/// A `w-64` View that leaves its child the width of the reference's Combobox
/// field, which is as wide as its input.
pub(super) const FIELD: &str = "browser-field-width";
/// An empty View that is as wide as a time field at its narrowest.
#[cfg(any(test, feature = "webgpu-canvas"))]
pub(super) const TIME: &str = "browser-time-floor";

/// The width with the 16 px text below the `md` breakpoint, and with the 14 px
/// text from it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Widths {
    pub(super) narrow: f32,
    pub(super) wide: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BrowserWidths {
    pub(super) field: Widths,
    #[cfg(any(test, feature = "webgpu-canvas"))]
    pub(super) time: Widths,
}

/// Gives the marked Views of a canvas tree the measured widths.
#[cfg(any(test, feature = "webgpu-canvas"))]
pub(super) fn apply(tree: &mut mikui_runtime::AppTree, widths: BrowserWidths) {
    use mikui_runtime::view_geometry::{Spacing, SpacingAt};
    /// `w-64`.
    const FRAME: f32 = 256.0;
    let marked = |class: &str| -> Vec<_> {
        tree.nodes()
            .filter(|node| node.class.raw().split_whitespace().any(|c| c == class))
            .map(|node| node.id)
            .collect()
    };
    let (fields, times) = (marked(FIELD), marked(TIME));
    let at = |inline: f32| SpacingAt {
        inline: inline.max(0.0),
        ..Default::default()
    };
    let spacing = |narrow, wide| Spacing {
        from: 768.0,
        narrow: at(narrow),
        wide: at(wide),
    };
    let Widths { narrow, wide } = widths.field;
    for id in fields {
        let beside = spacing((FRAME - narrow) / 2.0, (FRAME - wide) / 2.0);
        tree.set_presentation(id, beside);
    }
    let Widths { narrow, wide } = widths.time;
    for id in times {
        tree.set_presentation(id, spacing(narrow / 2.0, wide / 2.0));
    }
}

/// Lays out the reference's two inputs, hidden, and reads their widths. The
/// page's fonts must be loaded.
#[cfg(target_arch = "wasm32")]
pub(super) fn measure(
    document: &web_sys::Document,
) -> Result<BrowserWidths, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    // The styles of the reference's `InputGroup` with a button at its end, and
    // of its time `Input`. The button takes 24 px, and its place 3.2 px more.
    // A `width: 100%` input counts in its parent as it does there.
    const STYLE: &str = "<style>
        .browser-width-probe input { appearance: none; box-sizing: border-box; width: 100%;
            min-width: 0; margin: 0; font-family: inherit; }
        .browser-width-probe ::-webkit-calendar-picker-indicator { display: none; }
        .browser-width-probe ::-webkit-datetime-edit { display: inline-flex; }
        .browser-width-probe ::-webkit-datetime-edit-fields-wrapper { padding: 0; }
        </style>";
    let host = document.create_element("div")?;
    host.set_class_name("browser-width-probe");
    host.set_attribute("aria-hidden", "true")?;
    host.set_attribute(
        "style",
        "position: absolute; visibility: hidden; font-family: var(--font-sans)",
    )?;
    let field = |size: u8| {
        format!(
            r#"<div style="display: flex; width: max-content; border: 1px solid"><input
            style="flex: 1; border: 0; padding: 4px 6px 4px 10px; font-size: {size}px"><span
            style="flex: none; width: 27.2px"></span></div>"#
        )
    };
    let time = |size: u8| {
        format!(
            r#"<div style="width: min-content"><input type="time" step="1" value="10:30:00"
            style="border: 1px solid; padding: 4px 10px; font-size: {size}px"></div>"#
        )
    };
    host.set_inner_html(&[STYLE, &field(16), &field(14), &time(16), &time(14)].concat());
    document
        .body()
        .ok_or_else(|| JsValue::from_str("missing document body"))?
        .append_child(&host)?;
    let boxes = host.query_selector_all(":scope > div")?;
    let width = |index: u32| -> Result<f32, JsValue> {
        use wasm_bindgen::JsCast;
        let element: web_sys::Element = boxes
            .item(index)
            .ok_or_else(|| JsValue::from_str("missing width probe"))?
            .dyn_into()?;
        Ok(element.get_bounding_client_rect().width() as f32)
    };
    let widths = BrowserWidths {
        field: Widths {
            narrow: width(0)?,
            wide: width(1)?,
        },
        #[cfg(any(test, feature = "webgpu-canvas"))]
        time: Widths {
            narrow: width(2)?,
            wide: width(3)?,
        },
    };
    host.remove();
    Ok(widths)
}

/// Gives the page the field's widths, which `viewer-layout.css` applies.
#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn publish(document: &web_sys::Document) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::JsCast;
    let Widths { narrow, wide } = measure(document)?.field;
    let root: web_sys::HtmlElement = document
        .document_element()
        .ok_or_else(|| wasm_bindgen::JsValue::from_str("missing document element"))?
        .dyn_into()?;
    let style = root.style();
    style.set_property("--browser-field-narrow", &format!("{narrow}px"))?;
    style.set_property("--browser-field-wide", &format!("{wide}px"))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_graphics::walker::WgpuLeafMeasure;
    use mikui_runtime::{AppTree, NodeKind};

    /// The widths of the nodes that `pick` takes, in a window of `viewport`.
    fn widths(tree: &AppTree, viewport: f32, pick: impl Fn(&NodeKind) -> bool) -> Vec<f32> {
        let theme = mikui_graphics::WgpuTheme::default();
        // The canvas's own font: a time field is at least as wide as its text.
        const LATO: &[u8] =
            include_bytes!("../../../crates/text/tests/fixtures/lato/Lato-Regular.ttf");
        let mut text_system = mikui_text::CompositeTextSystem::new();
        let lato = text_system
            .register_sfnt_face(std::sync::Arc::from(LATO), 0)
            .expect("Lato registers");
        let layout = mikui_layout::compute_layout(
            tree,
            mikui_layout::Size::new(viewport, 4000.0),
            &WgpuLeafMeasure {
                theme: &theme,
                text_system: &text_system,
                slug_font_id: Some(lato),
                slug_font_id_bold: None,
                slug_font_id_medium: None,
                viewport_width: viewport,
            },
        );
        tree.nodes()
            .filter(|node| pick(&node.kind))
            .map(|node| layout.get(node.id).expect("laid out").size.width)
            .collect()
    }

    fn browser(field: [f32; 2], time: [f32; 2]) -> BrowserWidths {
        let pair = |[narrow, wide]: [f32; 2]| Widths { narrow, wide };
        BrowserWidths {
            field: pair(field),
            time: pair(time),
        }
    }

    /// Chrome's widths on macOS with a 24-hour clock, and on Linux with a
    /// 12-hour one.
    fn systems() -> [BrowserWidths; 2] {
        [
            browser([213.3, 192.0], [92.0, 84.0]),
            browser([246.2, 223.2], [124.0, 112.0]),
        ]
    }

    #[test]
    fn combobox_fields_have_the_width_of_the_browsers_input() {
        for system in systems() {
            let mut app = Mikui::new().child(crate::viewer_combobox::examples());
            apply(app.tree_mut(), system);
            for (viewport, expected) in [(330.0, system.field.narrow), (900.0, system.field.wide)] {
                let found = widths(
                    app.tree(),
                    viewport,
                    |kind| matches!(kind, NodeKind::Custom { type_name, .. } if type_name == "combobox"),
                );
                let fitting = found.iter().filter(|w| (*w - expected).abs() < 0.1);
                // Demo, basic, clear, groups, custom, invalid, disabled and
                // auto-highlight.
                assert_eq!(fitting.count(), 8, "{viewport}: {expected} in {found:?}");
            }
        }
    }

    #[test]
    fn the_time_field_is_no_narrower_than_the_browsers() {
        for system in systems() {
            let mut app = Mikui::new().child(crate::viewer_date_picker::examples());
            apply(app.tree_mut(), system);
            for (viewport, floor) in [(330.0, system.time.narrow), (900.0, system.time.wide)] {
                let found = widths(app.tree(), viewport, |kind| {
                    matches!(kind, NodeKind::TextField(field)
                        if field.kind == mikui_runtime::TextFieldKind::Time)
                });
                // The reference's row: up to 320 px, a gap of 20 px, and two
                // columns that shrink from the row's width and from 128 px.
                let row = (viewport - 16.0).min(320.0);
                let shrunk = 128.0 - 148.0 * 128.0 / (row + 128.0);
                let expected = shrunk.max(floor);
                assert_eq!(found.len(), 1);
                assert!(
                    (found[0] - expected).abs() <= 1.0,
                    "{viewport}: {found:?}, expected {expected}"
                );
            }
        }
    }
}
