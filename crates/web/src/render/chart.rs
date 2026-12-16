use std::{cell::RefCell, rc::Rc};

use mikui_core::components::chart::{model, select, ChartModel};
use mikui_core::headless::{ChartKind, ChartSelection};
use mikui_runtime::{AppTree, Node};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, KeyboardEvent, MouseEvent};

fn svg(doc: &Document, tag: &str) -> Result<Element, JsValue> {
    doc.create_element_ns(Some("http://www.w3.org/2000/svg"), tag)
}

fn color([r, g, b]: [u8; 3]) -> String {
    format!("rgb({r},{g},{b})")
}

fn plot(doc: &Document, chart: &ChartModel) -> Result<Element, JsValue> {
    let data = &chart.data;
    let plot = svg(doc, "svg")?;
    plot.set_attribute("viewBox", "0 0 640 200")?;
    plot.set_attribute("preserveAspectRatio", "none")?;
    plot.set_attribute("aria-hidden", "true")?;
    plot.set_attribute(
        "style",
        "display:block;width:100%;height:clamp(120px,24vw,260px);overflow:hidden;cursor:crosshair",
    )?;
    let zero = 200. * data.y(0.);
    for y in [50., 100., 150., zero] {
        let grid = svg(doc, "path")?;
        grid.set_attribute("d", &format!("M0 {y}H640"))?;
        grid.set_attribute("stroke", "currentColor")?;
        grid.set_attribute("opacity", if y == zero { "0.55" } else { "0.12" })?;
        plot.append_child(&grid)?;
    }
    let cursor = svg(doc, "rect")?;
    cursor.set_attribute("data-cursor", "")?;
    cursor.set_attribute("fill", "currentColor")?;
    cursor.set_attribute("opacity", "0.09")?;
    cursor.set_attribute("width", &(640. * data.band()).to_string())?;
    cursor.set_attribute("height", "200")?;
    plot.append_child(&cursor)?;
    for (column, series) in data.series().iter().enumerate() {
        let group = svg(doc, "g")?;
        group.set_attribute("data-series", &series.key)?;
        let ink = color(series.color);
        group.set_attribute("fill", &ink)?;
        if chart.kind == ChartKind::Bar {
            for (i, &v) in series.values.iter().enumerate() {
                let y = data.y(v) * 200.;
                let (x, w) = data.bar(i, column);
                let bar = svg(doc, "rect")?;
                bar.set_attribute("x", &(x * 640.).to_string())?;
                bar.set_attribute("y", &y.min(zero).to_string())?;
                bar.set_attribute("width", &(w * 640.).to_string())?;
                bar.set_attribute("height", &(zero - y).abs().to_string())?;
                bar.set_attribute("rx", "4")?;
                bar.set_attribute("fill", &color(chart.mark_color(i, column)))?;
                group.append_child(&bar)?;
            }
        } else {
            let points = chart.curve.points(data, column);
            let path = points
                .iter()
                .map(|(x, y)| format!("{},{}", x * 640., y * 200.))
                .collect::<Vec<_>>()
                .join(" ");
            if chart.kind == ChartKind::Area {
                let area = svg(doc, "polygon")?;
                let start = 640. * data.center(0);
                let end = 640. * data.center(series.values.len() - 1);
                area.set_attribute("points", &format!("{start},{zero} {path} {end},{zero}"))?;
                area.set_attribute("opacity", "0.4")?;
                group.append_child(&area)?;
            }
            let line = svg(doc, "polyline")?;
            line.set_attribute("points", &path)?;
            line.set_attribute("fill", "none")?;
            line.set_attribute("stroke", &ink)?;
            line.set_attribute("stroke-width", "2")?;
            line.set_attribute("vector-effect", "non-scaling-stroke")?;
            group.append_child(&line)?;
            let dot = svg(doc, "circle")?;
            dot.set_attribute("r", "4")?;
            group.append_child(&dot)?;
        }
        plot.append_child(&group)?;
    }
    Ok(plot)
}

fn update(root: &Element, chart: &ChartModel, row: usize) -> Result<(), JsValue> {
    root.set_attribute("data-selected", &row.to_string())?;
    if let Some(cursor) = root.query_selector("[data-cursor]")? {
        cursor.set_attribute("x", &(640. * chart.data.band() * row as f32).to_string())?;
    }
    if chart.kind != ChartKind::Bar {
        for (column, series) in chart.data.series().iter().enumerate() {
            if let Some(dot) =
                root.query_selector(&format!("g:nth-of-type({}) circle", column + 1))?
            {
                dot.set_attribute("cx", &(chart.data.center(row) * 640.).to_string())?;
                dot.set_attribute("cy", &(chart.data.y(series.values[row]) * 200.).to_string())?;
            }
        }
    } else if chart.nonpositive_bar_color.is_some() {
        for column in 0..chart.data.series().len() {
            let selector = format!("[data-slot=chart-legend] > :nth-child({})", column + 1);
            if let Some(label) = root.query_selector(&selector)? {
                label.set_attribute("style", &swatch(chart.mark_color(row, column)))?;
            }
        }
    }
    if let Some(output) = root.query_selector("output")? {
        output.set_text_content(Some(&chart.data.tooltip(row)));
    }
    Ok(())
}

fn swatch(rgb: [u8; 3]) -> String {
    format!(
        "border-left:0.6rem solid {};padding-left:0.4rem",
        color(rgb)
    )
}

pub(super) fn render(
    node: &Node,
    props: &serde_json::Value,
    doc: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    let root = doc.create_element("div")?;
    let Some(chart) = model(props) else {
        return Ok(root);
    };
    root.set_class_name(node.class.raw());
    root.set_attribute("data-slot", "chart")?;
    root.set_attribute(
        "data-chart",
        &format!("chart-{}-{}", node.id.index(), node.id.generation()),
    )?;
    root.set_attribute(
        "style",
        "min-width:0;outline-offset:3px;overflow-wrap:anywhere",
    )?;
    root.set_attribute("aria-roledescription", "chart")?;
    let title = doc.create_element("strong")?;
    title.set_text_content(Some(&chart.title));
    root.append_child(&title)?;
    let legend = doc.create_element("div")?;
    legend.set_attribute("data-slot", "chart-legend")?;
    legend.set_attribute(
        "style",
        "display:flex;flex-wrap:wrap;gap:1rem;margin:0.6rem 0;font-size:0.875rem",
    )?;
    for series in chart.data.series() {
        let label = doc.create_element("span")?;
        label.set_attribute("style", &swatch(series.color))?;
        label.set_text_content(Some(&series.label));
        legend.append_child(&label)?;
    }
    root.append_child(&legend)?;
    let plot = plot(doc, &chart)?;
    root.append_child(&plot)?;
    let ticks = doc.create_element("div")?;
    // SVG x coordinates and hit bands follow source order even inside RTL.
    // Isolate only the axis, leaving the surrounding text in its own scope.
    ticks.set_attribute("dir", "ltr")?;
    ticks.set_attribute("aria-hidden", "true")?;
    ticks.set_attribute(
        "style",
        "display:flex;font-size:0.75rem;text-align:center;margin:0.25rem 0",
    )?;
    for category in chart.data.categories() {
        let tick = doc.create_element("span")?;
        tick.set_attribute(
            "style",
            "flex:1;min-width:0;overflow:hidden;white-space:nowrap",
        )?;
        tick.set_text_content(Some(&category.chars().take(3).collect::<String>()));
        ticks.append_child(&tick)?;
    }
    root.append_child(&ticks)?;
    // Dock the tooltip below the plot so it never occludes another mark
    // or extends beyond the card in a narrow viewport.
    let output = doc.create_element("output")?;
    output.set_attribute("data-slot", "chart-tooltip")?;
    output.set_attribute("aria-live", "polite")?;
    output.set_attribute(
        "style",
        "display:block;font-variant-numeric:tabular-nums;white-space:pre-wrap;font-size:0.875rem",
    )?;
    root.append_child(&output)?;
    update(&root, &chart, chart.selected)?;

    // Read the live bounding box on input. Resizing the SVG needs no
    // observer or remount, and the focus target stays in the document.
    let id = node.id;
    let owner = Rc::clone(owner);
    let listener = Closure::wrap(Box::new(move |event: Event| {
        let Some(root) = event
            .current_target()
            .and_then(|el| el.dyn_into::<Element>().ok())
        else {
            return;
        };
        let selection = if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
            if key.alt_key() || key.ctrl_key() || key.meta_key() {
                return;
            }
            let Some(step) = ChartSelection::key(&key.key()) else {
                return;
            };
            event.prevent_default();
            step
        } else if let Some(mouse) = event.dyn_ref::<MouseEvent>() {
            let Ok(Some(plot)) = root.query_selector("svg") else {
                return;
            };
            let rect = plot.get_bounding_client_rect();
            let y = f64::from(mouse.client_y());
            if y < rect.top() || y >= rect.bottom() {
                return;
            }
            let fraction = (f64::from(mouse.client_x()) - rect.left()) / rect.width();
            let Some(row) = chart.data.hit(fraction as f32) else {
                return;
            };
            if root.get_attribute("data-selected").as_deref() == Some(&row.to_string()) {
                return;
            }
            ChartSelection::Row(row)
        } else {
            return;
        };
        if let Some(row) = select(&mut owner.borrow_mut(), id, selection) {
            if root.get_attribute("data-selected").as_deref() != Some(&row.to_string()) {
                let _ = update(&root, &chart, row);
            }
        }
    }) as Box<dyn FnMut(_)>);
    for event in ["pointermove", "click", "keydown"] {
        root.add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())?;
    }
    super::windowed::keep_listener(listener);
    Ok(root)
}
