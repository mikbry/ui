use std::{cell::RefCell, rc::Rc};

use mikui_core::components::chart::{
    format_number, model, select, select_key, select_series, ChartIndicator, ChartModel,
    ChartTooltip,
};
use mikui_core::headless::{ChartKind, ChartSelection};
use mikui_runtime::{AppTree, Direction, Node, NodeKind};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, KeyboardEvent, MouseEvent};

fn svg(doc: &Document, tag: &str) -> Result<Element, JsValue> {
    doc.create_element_ns(Some("http://www.w3.org/2000/svg"), tag)
}

fn color([r, g, b]: [u8; 3]) -> String {
    format!("rgb({r},{g},{b})")
}

fn plot(doc: &Document, chart: &ChartModel, rtl: bool) -> Result<Element, JsValue> {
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
    for y in [0., 50., 100., 150., zero].into_iter().filter(|y| {
        chart
            .display
            .as_ref()
            .map_or(*y != 0., |display| display.grid)
    }) {
        let grid = svg(doc, "path")?;
        grid.set_attribute("d", &format!("M0 {y}H640"))?;
        grid.set_attribute("stroke", "currentColor")?;
        grid.set_attribute("vector-effect", "non-scaling-stroke")?;
        grid.set_attribute(
            "opacity",
            if y == zero && chart.display.is_none() {
                "0.55"
            } else {
                "0.12"
            },
        )?;
        plot.append_child(&grid)?;
    }
    let cursor = svg(doc, "rect")?;
    cursor.set_attribute("data-cursor", "")?;
    cursor.set_attribute("fill", "currentColor")?;
    cursor.set_attribute("opacity", "0.09")?;
    cursor.set_attribute("width", &(640. * data.band()).to_string())?;
    cursor.set_attribute("height", "200")?;
    if chart.display.as_ref().is_none_or(|display| display.tooltip) {
        plot.append_child(&cursor)?;
    }
    for (column, series) in data.series().iter().enumerate() {
        let group = svg(doc, "g")?;
        group.set_attribute("data-series", &series.key)?;
        group.set_attribute("data-series-index", &column.to_string())?;
        let ink = color(series.color);
        group.set_attribute("fill", &ink)?;
        if chart.kind == ChartKind::Bar {
            for (i, &v) in series.values.iter().enumerate() {
                let y = data.y(v) * 200.;
                let (x, w) = chart.bar(i, column, rtl);
                let bar = svg(doc, "rect")?;
                bar.set_attribute("x", &(x * 640.).to_string())?;
                bar.set_attribute("y", &y.min(zero).to_string())?;
                bar.set_attribute("width", &(w * 640.).to_string())?;
                bar.set_attribute("height", &(zero - y).abs().to_string())?;
                if chart
                    .display
                    .as_ref()
                    .is_none_or(|display| display.rounded_bars)
                {
                    bar.set_attribute("rx", "4")?;
                    bar.set_attribute("ry", "4")?;
                }
                bar.set_attribute("fill", &color(chart.mark_color(i, column)))?;
                group.append_child(&bar)?;
            }
        } else {
            let points = chart.curve.points(data, column);
            let path = points
                .iter()
                .map(|(x, y)| format!("{},{}", (if rtl { 1. - x } else { *x }) * 640., y * 200.))
                .collect::<Vec<_>>()
                .join(" ");
            if chart.kind == ChartKind::Area {
                let area = svg(doc, "polygon")?;
                let start = 640. * chart.center(0, rtl);
                let end = 640. * chart.center(series.values.len() - 1, rtl);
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
    if chart.display.is_some() {
        let rtl = owner.borrow().direction(node.id) == Direction::Rtl;
        render_display(doc, owner, node, &root, &chart, rtl)?;
        return Ok(root);
    }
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
    let plot = plot(doc, &chart, false)?;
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

pub(super) fn render_tooltip(
    doc: &Document,
    props: &serde_json::Value,
) -> Result<Element, JsValue> {
    let tooltip = doc.create_element("div")?;
    tooltip.set_attribute("data-slot", "chart-tooltip-box")?;
    if let Some(payload) = ChartTooltip::from_props(props) {
        fill_tooltip(doc, &tooltip, &payload)?;
    }
    Ok(tooltip)
}

fn fill_tooltip(doc: &Document, tooltip: &Element, payload: &ChartTooltip) -> Result<(), JsValue> {
    tooltip.set_text_content(None);
    if let Some(label) = &payload.label {
        let title = doc.create_element("strong")?;
        title.set_text_content(Some(label));
        tooltip.append_child(&title)?;
    }
    for item in &payload.items {
        let row = doc.create_element("div")?;
        row.set_attribute("data-slot", "chart-tooltip-value")?;
        let marker = doc.create_element("span")?;
        marker.set_attribute("aria-hidden", "true")?;
        let indicator = match payload.indicator {
            ChartIndicator::Dot => "dot",
            ChartIndicator::Line => "line",
            ChartIndicator::Dashed => "dashed",
        };
        marker.set_attribute("data-indicator", indicator)?;
        marker.set_attribute("style", &format!("--chart-swatch:{}", color(item.color)))?;
        row.append_child(&marker)?;
        let name = doc.create_element("span")?;
        name.set_text_content(Some(&item.name));
        row.append_child(&name)?;
        let value = doc.create_element("span")?;
        value.set_text_content(Some(&format_number(item.value)));
        row.append_child(&value)?;
        tooltip.append_child(&row)?;
    }
    Ok(())
}

fn display_summary(doc: &Document, chart: &ChartModel, summary: &str) -> Result<Element, JsValue> {
    let header = doc.create_element("div")?;
    header.set_attribute("data-slot", "chart-summary")?;
    let caption = doc.create_element("div")?;
    let title = doc.create_element("strong")?;
    title.set_text_content(Some(&chart.title));
    let description = doc.create_element("p")?;
    description.set_text_content(Some(summary));
    caption.append_child(&title)?;
    caption.append_child(&description)?;
    header.append_child(&caption)?;
    let picker = doc.create_element("div")?;
    picker.set_attribute("data-slot", "chart-series-picker")?;
    for (column, series) in chart.data.series().iter().enumerate() {
        let button = doc.create_element("button")?;
        button.set_attribute("type", "button")?;
        button.set_attribute("data-chart-series", &column.to_string())?;
        let name = doc.create_element("span")?;
        name.set_text_content(Some(&series.label));
        let total = doc.create_element("strong")?;
        total.set_text_content(Some(&format_number(series.values.iter().sum())));
        button.append_child(&name)?;
        button.append_child(&total)?;
        picker.append_child(&button)?;
    }
    header.append_child(&picker)?;
    Ok(header)
}

fn display_ticks(doc: &Document, chart: &ChartModel, rtl: bool) -> Result<Element, JsValue> {
    let axis = doc.create_element("div")?;
    axis.set_attribute("data-slot", "chart-axis")?;
    axis.set_attribute("aria-hidden", "true")?;
    let count = chart.data.categories().len();
    let interval = (count / 6).max(1);
    for row in (0..count).step_by(interval) {
        let tick = doc.create_element("span")?;
        let center = chart.center(row, rtl) * 100.;
        tick.set_attribute("style", &format!("left:clamp(16px,{center}%,100% - 16px)"))?;
        tick.set_text_content(Some(&chart.tick(row)));
        axis.append_child(&tick)?;
    }
    Ok(axis)
}

fn display_legend(doc: &Document, chart: &ChartModel) -> Result<Element, JsValue> {
    let legend = doc.create_element("div")?;
    legend.set_attribute("data-slot", "chart-legend")?;
    for series in chart.data.series() {
        let item = doc.create_element("span")?;
        item.set_attribute("style", &format!("--chart-swatch:{}", color(series.color)))?;
        item.set_text_content(Some(&series.label));
        legend.append_child(&item)?;
    }
    Ok(legend)
}

fn sync_display(
    doc: &Document,
    root: &Element,
    chart: &ChartModel,
    rtl: bool,
    show: bool,
) -> Result<(), JsValue> {
    root.set_attribute("data-selected", &chart.selected.to_string())?;
    root.set_attribute("data-active-series", &chart.active_series.to_string())?;
    for column in 0..chart.data.series().len() {
        let active = chart.visible_series().contains(&column);
        if let Some(group) = root.query_selector(&format!("[data-series-index=\"{column}\"]"))? {
            group.set_attribute("display", if active { "inline" } else { "none" })?;
        }
        if let Some(button) = root.query_selector(&format!("[data-chart-series=\"{column}\"]"))? {
            button.set_attribute("aria-pressed", if active { "true" } else { "false" })?;
        }
    }
    let center = chart.center(chart.selected, rtl);
    if let Some(cursor) = root.query_selector("[data-cursor]")? {
        cursor.set_attribute(
            "x",
            &((center - chart.data.band() * 0.5) * 640.).to_string(),
        )?;
        cursor.set_attribute("visibility", if show { "visible" } else { "hidden" })?;
    }
    if let Some(output) = root.query_selector("output")? {
        output.set_text_content(Some(&chart.data.tooltip(chart.selected)));
    }
    if let Some(tooltip) = root.query_selector("[data-slot=chart-tooltip-box]")? {
        if show {
            tooltip.remove_attribute("hidden")?;
            tooltip.set_attribute("style", &format!("--chart-anchor:{}%", center * 100.))?;
            fill_tooltip(doc, &tooltip, &chart.tooltip(chart.selected))?;
        } else {
            tooltip.set_attribute("hidden", "")?;
        }
    }
    Ok(())
}

fn render_display(
    doc: &Document,
    owner: &Rc<RefCell<AppTree>>,
    node: &Node,
    root: &Element,
    chart: &ChartModel,
    rtl: bool,
) -> Result<(), JsValue> {
    let display = chart.display.as_ref().expect("compact chart display");
    root.set_attribute("data-chart-display", "")?;
    if let Some(summary) = &display.summary {
        root.set_attribute("data-chart-interactive", "")?;
        root.append_child(&display_summary(doc, chart, summary)?.into())?;
    }
    let body = doc.create_element("div")?;
    body.set_attribute("data-slot", "chart-body")?;
    let stage = doc.create_element("div")?;
    stage.set_attribute("data-slot", "chart-stage")?;
    let plot = plot(doc, chart, rtl)?;
    plot.remove_attribute("style")?;
    stage.append_child(&plot)?;
    if display.tooltip {
        let tooltip = doc.create_element("div")?;
        tooltip.set_attribute("data-slot", "chart-tooltip-box")?;
        tooltip.set_attribute("role", "tooltip")?;
        stage.append_child(&tooltip)?;
    }
    body.append_child(&stage)?;
    if display.axis {
        body.append_child(&display_ticks(doc, chart, rtl)?.into())?;
    }
    if display.legend {
        body.append_child(&display_legend(doc, chart)?.into())?;
    }
    let announcement = doc.create_element("output")?;
    announcement.set_attribute("data-slot", "chart-announcement")?;
    announcement.set_attribute("aria-live", "polite")?;
    body.append_child(&announcement)?;
    root.append_child(&body)?;
    sync_display(doc, root, chart, rtl, false)?;

    let owner = owner.clone();
    let doc = doc.clone();
    let id = node.id;
    let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
        let Some(root) = event
            .current_target()
            .and_then(|el| el.dyn_into::<Element>().ok())
        else {
            return;
        };
        let mut tree = owner.borrow_mut();
        let Some(initial) = tree.get(id).and_then(|node| match &node.kind {
            NodeKind::Custom { props, .. } => model(props),
            _ => None,
        }) else {
            return;
        };
        let show = match event.type_().as_str() {
            "pointerleave" | "focusout" => false,
            "keydown" => {
                let Some(key) = event.dyn_ref::<KeyboardEvent>() else {
                    return;
                };
                if key.alt_key() || key.ctrl_key() || key.meta_key() {
                    return;
                }
                if key.key() == "Escape" {
                    false
                } else if select_key(&mut tree, id, &key.key()) {
                    event.prevent_default();
                    true
                } else {
                    return;
                }
            }
            "click" | "pointermove" => {
                if event.type_() == "click" {
                    if let Some(column) = event
                        .target()
                        .and_then(|target| target.dyn_into::<Element>().ok())
                        .and_then(|target| target.closest("[data-chart-series]").ok().flatten())
                        .and_then(|button| button.get_attribute("data-chart-series"))
                        .and_then(|column| column.parse::<usize>().ok())
                    {
                        select_series(&mut tree, id, column);
                        if let Some(NodeKind::Custom { props, .. }) =
                            tree.get(id).map(|node| &node.kind)
                        {
                            if let Some(chart) = model(props) {
                                let _ = sync_display(&doc, &root, &chart, rtl, false);
                            }
                        }
                        return;
                    }
                }
                let Some(mouse) = event.dyn_ref::<MouseEvent>() else {
                    return;
                };
                let Ok(Some(plot)) = root.query_selector("svg") else {
                    return;
                };
                let bounds = plot.get_bounding_client_rect();
                let y = f64::from(mouse.client_y());
                if y < bounds.top() || y >= bounds.bottom() {
                    false
                } else {
                    let x = (f64::from(mouse.client_x()) - bounds.left()) / bounds.width();
                    let Some(row) = initial.row_at(x as f32, rtl) else {
                        return;
                    };
                    select(&mut tree, id, ChartSelection::Row(row));
                    true
                }
            }
            _ => return,
        };
        let Some(NodeKind::Custom { props, .. }) = tree.get(id).map(|node| &node.kind) else {
            return;
        };
        if let Some(chart) = model(props) {
            let _ = sync_display(&doc, &root, &chart, rtl, show);
        }
    });
    for event in [
        "pointermove",
        "pointerleave",
        "click",
        "keydown",
        "focusout",
    ] {
        root.add_event_listener_with_callback(event, listener.as_ref().unchecked_ref())?;
    }
    super::windowed::keep_listener(listener);
    Ok(())
}
