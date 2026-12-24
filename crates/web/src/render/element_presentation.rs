use mikui_core::components::element_command::{
    self, Animation, ButtonState, CopyRequest, CopyState, Effect,
};
use mikui_core::platform::PlatformHost;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_style::element::{
    DecorationLength, HoverUnderline, Paint, PreformattedText, Surface, TextRun, Underline,
};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, HtmlElement};

pub(super) fn paint(value: Paint) -> String {
    match value {
        Paint::Themed { light, dark } => format!(
            "light-dark({}, {})",
            super::recipe::css_color(light, false),
            super::recipe::css_color(dark, true),
        ),
        Paint::Primary=>"var(--primary)".into(),
        Paint::PrimaryTone { light, dark, chroma_scale } => {
            // Compare ink and inverse surface lightness without requiring
            // color-scheme. The premultiplied mix weights the surface by
            // its alpha, so transparent black cannot masquerade as dark mode.
            let polarity = "color-mix(in oklab, \
                oklab(from var(--foreground, currentColor) l 0 0 / 1), \
                oklab(from var(--background, transparent) calc(1 - l) 0 0))";
            // Missing channels are carried over before interpolation: the
            // primary supplies chroma, hue and alpha, the palette chooses L.
            format!(
                "color-mix(in oklch, oklch(from var(--primary) none calc(c * {chroma_scale}) h), \
                 oklch(from {polarity} calc({light} + ({dark} - {light}) * round(l, 1)) none none / none))"
            )
        },
        Paint::PrimaryForeground=>"var(--primary-foreground)".into(),
        Paint::Secondary=>"var(--secondary)".into(),
        Paint::SecondaryForeground=>"var(--secondary-foreground)".into(),
        Paint::Background=>"var(--background)".into(),
        Paint::Foreground => "var(--foreground)".into(),
        Paint::MutedForeground => "var(--muted-foreground)".into(),
        Paint::Muted => "var(--muted)".into(),
        Paint::InputTint(alpha) => format!("color-mix(in oklab,var(--input, var(--border)) {}%,transparent)", alpha * 100.0),
        Paint::MutedTint(alpha) => format!("color-mix(in srgb,var(--muted) {}%,transparent)", alpha * 100.0),
        Paint::Border => "var(--border)".into(),
        Paint::Destructive => "var(--destructive)".into(),
        Paint::ForegroundTint(alpha) => format!("color-mix(in srgb,var(--foreground) {}%,transparent)", alpha * 100.0),
        Paint::BackgroundTint { light, dark } => format!(
            "light-dark(color-mix(in srgb,var(--background) {}%,transparent),color-mix(in srgb,var(--background) {}%,transparent))",
            light * 100.0, dark * 100.0,
        ),
        Paint::DestructiveTint { light, dark } => format!(
            "light-dark(color-mix(in srgb,var(--destructive) {}%,transparent),color-mix(in srgb,var(--destructive) {}%,transparent))",
            light * 100.0, dark * 100.0,
        ),
        Paint::Srgb { light: [r, g, b], dark: [dr, dg, db] } => format!("light-dark(rgb({r} {g} {b}),rgb({dr} {dg} {db}))"),
    }
}

fn element_id(mount: usize, id: NodeId) -> String {
    format!("mikui-element-{mount}-{}-{}", id.index(), id.generation())
}

pub(super) fn dashed_border(
    el: &Element,
    border: &mikui_style::element::DashedBorder,
) -> Result<(), JsValue> {
    let css = el.unchecked_ref::<HtmlElement>().style();
    css.set_property("border-radius", &format!("{}px", border.radius))?;
    css.set_property(
        "outline",
        &format!("{}px dashed {}", border.width, paint(border.color)),
    )?;
    css.set_property("outline-offset", &format!("{}px", -border.width))
}

fn css_length(length: DecorationLength) -> String {
    match length {
        DecorationLength::Auto => "auto".into(),
        DecorationLength::Px(px) => format!("{px}px"),
    }
}

/// An underline that is always shown.
pub(super) fn underline(el: &Element, line: Underline) -> Result<(), JsValue> {
    let css = super::table_element_style(el)?;
    css.set_property("text-decoration-line", "underline")?;
    css.set_property("text-decoration-thickness", &css_length(line.thickness))?;
    css.set_property("text-underline-offset", &css_length(line.offset))
}

/// The attribute and variables `styles.css` reads for a [`HoverUnderline`].
pub(super) fn hover_underline(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    let Some(HoverUnderline(line)) = tree.presentation::<HoverUnderline>(id) else {
        return Ok(());
    };
    el.set_attribute("data-mikui-hover-underline", "")?;
    let css = super::table_element_style(el)?;
    css.set_property("--mikui-underline-offset", &css_length(line.offset))?;
    css.set_property("--mikui-underline-thickness", &css_length(line.thickness))
}

/// The variables `styles.css` reads for a button whose colours are shared
/// presentations.
pub(super) fn button_tone(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    use mikui_style::element::{Foreground, HoverFill, HoverForeground, Underline};
    let css = super::table_element_style(el)?;
    // A colour the control's own class sets stays. The page may define any
    // utility, so the class is read as written.
    let class = tree.get(id).map_or("", |node| node.class.raw());
    let own_label = sets_color(class, "text-");
    if let (Some(rest), Some(hover), false) = (
        tree.presentation::<Foreground>(id),
        tree.presentation::<HoverForeground>(id),
        own_label,
    ) {
        el.set_attribute("data-mikui-tone", "")?;
        css.set_property("--mikui-tone", &tone(rest.0))?;
        if !sets_color(class, "hover:text-") {
            el.set_attribute("data-mikui-tone-hover", "")?;
            css.set_property("--mikui-tone-hover", &tone(hover.0))?;
        }
    }
    if let Some(fill) = tree
        .presentation::<HoverFill>(id)
        .filter(|_| !sets_color(class, "hover:bg-"))
    {
        el.set_attribute(
            "data-mikui-tone-fill",
            if *fill == HoverFill::NONE { "none" } else { "" },
        )?;
        css.set_property("--mikui-tone-fill", &tone(fill.0))?;
    }
    if let Some(line) = tree.presentation::<Underline>(id) {
        underline(el, *line)?;
    }
    Ok(())
}

/// Whether `class` has a colour utility with this prefix. `text-` also
/// starts the utilities for size, alignment and wrapping.
fn sets_color(class: &str, prefix: &str) -> bool {
    class
        .split_whitespace()
        .filter_map(|token| token.strip_prefix(prefix))
        .any(|value| {
            !matches!(
                value,
                "xs" | "sm"
                    | "base"
                    | "lg"
                    | "left"
                    | "center"
                    | "right"
                    | "justify"
                    | "start"
                    | "end"
                    | "wrap"
                    | "nowrap"
                    | "balance"
                    | "pretty"
                    | "ellipsis"
                    | "clip"
            ) && !value.ends_with("xl")
                && !value.starts_with(|c: char| c.is_ascii_digit())
                && !value
                    .strip_prefix('[')
                    .is_some_and(|size| size.starts_with(|c: char| c.is_ascii_digit() || c == '.'))
        })
}

/// [`paint`], with the default theme's value where the page defines no token.
fn tone(value: Paint) -> String {
    use mikui_style::recipe::{Color, Token};
    let token = match value {
        Paint::Foreground => Token::Foreground,
        Paint::MutedForeground => Token::MutedForeground,
        Paint::Muted => Token::Muted,
        Paint::Destructive => Token::Destructive,
        _ => return paint(value),
    };
    paint(Paint::Themed {
        light: Color::Token(token),
        dark: Color::Token(token),
    })
}

/// The thumb's ring; [`surface`] composes it with the element's stroke.
pub(super) fn hover_ring(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    let Some(ring) = tree.presentation::<mikui_style::element::HoverRing>(id) else {
        return Ok(());
    };
    el.set_attribute("data-mikui-hover-ring", "")?;
    super::table_element_style(el)?.set_property(
        "--mikui-hover-ring",
        &format!("0 0 0 {}px {}", ring.0.width, paint(ring.0.color)),
    )
}

/// The attribute and variables for a control's built-in action buttons.
pub(super) fn action_hover(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    let Some(tone) = tree.presentation::<mikui_style::element::ActionHover>(id) else {
        return Ok(());
    };
    el.set_attribute("data-mikui-action-hover", "")?;
    let css = super::table_element_style(el)?;
    css.set_property("--mikui-action", &paint(tone.foreground))?;
    css.set_property("--mikui-action-hover", &paint(tone.hover_foreground))?;
    css.set_property("--mikui-action-fill", &paint(tone.hover_fill))?;
    css.set_property("--mikui-action-opacity", &tone.rest_opacity.to_string())
}

pub(super) fn foreground(tree: &AppTree, id: NodeId, el: &Element) -> Result<(), JsValue> {
    if let Some(color) = tree.presentation::<mikui_style::element::Foreground>(id) {
        let property = if tree
            .presentation::<mikui_style::element::HoverForeground>(id)
            .is_some()
        {
            "--mikui-rest-color"
        } else {
            "color"
        };
        super::table_element_style(el)?.set_property(property, &paint(color.0))?;
    }
    Ok(())
}

pub(super) fn surface(el: &Element, style: &Surface) -> Result<(), JsValue> {
    let css = el.unchecked_ref::<HtmlElement>().style();
    if el.has_attribute("data-mikui-hover-fill") || el.has_attribute("data-mikui-expanded-fill") {
        css.set_property(
            "background",
            &format!("var(--mikui-active-fill, {})", paint(style.fill)),
        )?;
    } else {
        css.set_property("background", &paint(style.fill))?;
    }
    let ring = el
        .has_attribute("data-mikui-hover-ring")
        .then_some("var(--mikui-active-ring)");
    if let Some((color, width)) = style.stroke {
        let mut shadow = format!("inset 0 0 0 {width}px {}", paint(color));
        if let Some(ring) = ring {
            shadow = format!("{shadow}, {ring}");
        }
        css.set_property("box-shadow", &shadow)?;
    } else if let Some(ring) = ring {
        css.set_property("box-shadow", ring)?;
    } else {
        css.remove_property("box-shadow")?;
    }
    css.set_property("border-radius", &format!("{}px", style.radius))?;
    css.set_property("overflow", "hidden")?;
    css.set_property("min-width", "0")?;
    Ok(())
}

pub(super) fn render_text(
    document: &Document,
    el: &Element,
    id: NodeId,
    mount: usize,
    text: &PreformattedText,
) -> Result<(), JsValue> {
    el.set_text_content(None);
    el.set_attribute("id", &element_id(mount, id))?;
    el.set_attribute("tabindex", "0")?;
    el.set_attribute("data-wrap", &text.wrap.to_string())?;
    el.set_attribute("dir", "ltr")?;
    let style = el.unchecked_ref::<HtmlElement>().style();
    style.set_property("font-family", "ui-monospace,monospace")?;
    style.set_property("font-size", &format!("{}px", text.font_size))?;
    style.set_property("line-height", &format!("{}px", text.line_height))?;
    style.set_property("margin", "0")?;
    style.set_property("min-width", "0")?;
    style.set_property("padding-block-start", &format!("{}px", text.padding_top))?;
    style.set_property("padding-block-end", &format!("{}px", text.padding_bottom))?;
    style.set_property("overflow-x", if text.wrap { "hidden" } else { "auto" })?;
    style.set_property(
        "overflow-y",
        if text.vertical_scroll {
            "auto"
        } else {
            "hidden"
        },
    )?;
    style.set_property("text-align", "start")?;
    style.set_property("scrollbar-width", "thin")?;
    style.set_property("white-space", if text.wrap { "pre-wrap" } else { "pre" })?;
    style.set_property(
        "overflow-wrap",
        if text.wrap { "anywhere" } else { "normal" },
    )?;
    style.set_property(
        "max-height",
        &text
            .max_height
            .map_or_else(|| "none".into(), |h| format!("{h}px")),
    )?;
    let content = document.create_element("code")?;
    content.set_attribute(
        "style",
        if text.wrap {
            "display:block;font:inherit"
        } else {
            "display:block;font:inherit;width:max-content;min-width:100%"
        },
    )?;
    for row in &text.rows {
        let line = document.create_element("span")?;
        if let Some(part) = text.row_part {
            line.set_attribute("data-slot", part)?;
        }
        let line_style = line.unchecked_ref::<HtmlElement>().style();
        line_style.set_property("display", "block")?;
        line_style.set_property("position", "relative")?;
        line_style.set_property("min-height", "1lh")?;
        line_style.set_property(
            "padding-inline-start",
            &format!("{}px", text.padding + text.gutter),
        )?;
        line_style.set_property("padding-inline-end", &format!("{}px", text.padding))?;
        if let Some(fill) = row.fill {
            line_style.set_property("background", &paint(fill))?;
        }
        if let Some(label) = row.label {
            line.set_attribute("data-line", &label.to_string())?;
        }
        if !row.gutter.is_empty() {
            let gutter = document.create_element("span")?;
            gutter.set_attribute("aria-hidden", "true")?;
            gutter.set_attribute(
                "style",
                &format!(
                    "position:absolute;inset-inline-start:{}px;user-select:none",
                    if row.label.is_some() {
                        text.padding
                    } else {
                        4.0
                    }
                ),
            )?;
            for run in &row.gutter {
                append_run(document, &gutter, run)?;
            }
            line.append_child(&gutter)?;
        }
        for run in &row.runs {
            append_run(document, &line, run)?;
        }
        content.append_child(&line)?;
    }
    el.append_child(&content)?;
    Ok(())
}

fn append_run(document: &Document, parent: &Element, run: &TextRun) -> Result<(), JsValue> {
    let span = document.create_element("span")?;
    span.unchecked_ref::<HtmlElement>()
        .style()
        .set_property("color", &paint(run.color))?;
    span.set_text_content(Some(&run.text));
    parent.append_child(&span)?;
    Ok(())
}

pub(crate) fn platform_effect(
    effect: Effect,
    confirm_clipboard: impl FnOnce(String, CopyRequest),
) -> Option<Animation> {
    match effect {
        Effect::None => {}
        Effect::Animate(animation) => return Some(animation),
        Effect::Copy(text) => {
            let _ = crate::platform::WebPlatformHost::new().copy_to_clipboard(&text);
        }
        Effect::CopyWithFeedback { text, request } => confirm_clipboard(text, request),
        Effect::Download { name, text } => {
            let document = crate::utils::document();
            let link = document.create_element("a").ok()?;
            let data = String::from(js_sys::encode_uri_component(&text));
            link.set_attribute("href", &format!("data:text/plain;charset=utf-8,{data}"))
                .ok()?;
            link.set_attribute("download", &name).ok()?;
            link.unchecked_ref::<HtmlElement>().click();
        }
    }
    None
}

pub(crate) fn expire_copy_later(expire: impl FnOnce() + 'static) {
    let callback = Closure::once_into_js(expire);
    let _ = crate::utils::window().set_timeout_with_callback_and_timeout_and_arguments_0(
        callback.unchecked_ref(),
        element_command::COPY_FEEDBACK_MS,
    );
}

pub(super) fn button_state(
    el: &Element,
    tree: &AppTree,
    id: NodeId,
    mount: usize,
) -> Result<(), JsValue> {
    if let Some(state) = tree.presentation::<ButtonState>(id) {
        if let Some(expanded) = state.expanded {
            el.set_attribute("aria-controls", &element_id(mount, state.controls))?;
            el.set_attribute("aria-expanded", &expanded.to_string())?;
        }
        if let Some(pressed) = state.pressed {
            el.set_attribute("aria-pressed", &pressed.to_string())?;
        }
    }
    if let Some(state) = tree.presentation::<CopyState>(id) {
        el.set_attribute("data-copied", &state.copied.to_string())?;
    }
    Ok(())
}

fn refresh_button_feedback(
    button: &Element,
    tree: &AppTree,
    id: NodeId,
    mount: usize,
) -> Result<(), JsValue> {
    use mikui_runtime::ButtonIconPosition;

    button_state(button, tree, id, mount)?;
    let Some(position) = element_command::feedback_icon_position(tree, id) else {
        return Ok(());
    };
    let side = match position {
        ButtonIconPosition::Start => "inline-start",
        ButtonIconPosition::End => "inline-end",
    };
    let Some(old) = button.query_selector(&format!(":scope > [data-icon='{side}']"))? else {
        return Ok(());
    };
    let Some(NodeKind::Button(props)) = tree.get(id).map(|node| &node.kind) else {
        return Ok(());
    };
    let Some(details) = &props.details else {
        return Ok(());
    };
    let Some(document) = button.owner_document() else {
        return Ok(());
    };
    let size = mikui_style::button::sized(
        details.size.map(mikui_runtime::ButtonSize::as_str),
        details.has_adornments(),
    )
    .map_or(0, |metrics| metrics.icon);
    let staged = document.create_element("span")?;
    super::add_button_adornment(&document, &staged, details, position, size)?;
    if let Some(new) = staged.first_element_child() {
        button.replace_child(&new, &old)?;
    }
    Ok(())
}

fn copy_button_feedback(
    tree: &Rc<RefCell<AppTree>>,
    button: &Element,
    text: &str,
    request: CopyRequest,
) {
    let tree = Rc::downgrade(tree);
    let button = button.clone();
    crate::platform::WebPlatformHost::new().copy_to_clipboard_then(
        text,
        Box::new(move |result| {
            let Some(owner) = tree.upgrade() else { return };
            if result.is_err()
                || !button.is_connected()
                || !owner
                    .try_borrow_mut()
                    .is_ok_and(|mut tree| element_command::confirm_copy(&mut tree, request))
            {
                return;
            }
            let mount = Rc::as_ptr(&owner) as usize;
            if let Err(error) =
                refresh_button_feedback(&button, &owner.borrow(), request.button, mount)
            {
                web_sys::console::error_1(&error);
            }
            expire_copy_later(move || {
                let Some(owner) = tree.upgrade() else { return };
                if owner
                    .try_borrow_mut()
                    .is_ok_and(|mut tree| element_command::expire_copy(&mut tree, request))
                    && button.is_connected()
                {
                    if let Err(error) =
                        refresh_button_feedback(&button, &owner.borrow(), request.button, mount)
                    {
                        web_sys::console::error_1(&error);
                    }
                }
            });
        }),
    );
}

pub(super) fn dispatch(
    tree: Rc<RefCell<AppTree>>,
    id: NodeId,
    button: &Element,
) -> Result<(), JsValue> {
    let Some(result) = element_command::dispatch(&mut tree.borrow_mut(), id) else {
        return Ok(());
    };
    let scope = button.closest("[data-visual-scope]")?;
    let mount = Rc::as_ptr(&tree) as usize;
    if let Some(target) = result.changed {
        if let Some(scope) = &scope {
            refresh(&tree.borrow(), scope, target, mount)?;
        }
        let tree = tree.borrow();
        refresh_button_feedback(button, &tree, id, mount)?;
        if tree
            .presentation::<ButtonState>(id)
            .is_some_and(|state| state.expanded.is_some())
        {
            if let Some(NodeKind::Button(props)) = tree.get(id).map(|node| &node.kind) {
                button.set_text_content(Some(&props.label));
            }
        }
    }
    let animation = platform_effect(result.effect, |text, request| {
        copy_button_feedback(&tree, button, &text, request);
    });
    if let (Some(animation), Some(scope)) = (animation, scope) {
        animate(tree, scope, animation);
    }
    Ok(())
}

fn refresh(tree: &AppTree, scope: &Element, id: NodeId, mount: usize) -> Result<(), JsValue> {
    let Some(el) = scope.query_selector(&format!("#{}", element_id(mount, id)))? else {
        return Ok(());
    };
    let Some(text) = tree.presentation::<PreformattedText>(id) else {
        return Ok(());
    };
    if let Some(document) = el.owner_document() {
        render_text(&document, &el, id, mount, text)?;
    }
    Ok(())
}

fn animate(tree: Rc<RefCell<AppTree>>, scope: Element, tick: Animation) {
    let callback = Closure::once_into_js(move || {
        if scope.is_connected() && (tick.step)(&mut tree.borrow_mut(), tick.owner) {
            let _ = refresh(
                &tree.borrow(),
                &scope,
                tick.target,
                Rc::as_ptr(&tree) as usize,
            );
            animate(tree, scope, tick);
        }
    });
    let _ = crate::utils::window().request_animation_frame(callback.unchecked_ref());
}
