//! A disabled control looks as CSS `opacity` shows it, which blends in encoded
//! sRGB, in a target that blends in either space.

use super::WgpuApp;
use crate::components::{composite_over, BlendSpace};
use crate::rect_contains;
use crate::{Color, Point, Primitive, Size, WgpuRendererRegistry, WgpuTheme};
use mikui_core::components::{select, Label, Mikui, Select, SelectOption, Slider, Switch, View};
use std::time::Duration;

const OPACITY: f32 = 0.5;

fn walked(app: &WgpuApp, theme: WgpuTheme, page: Color, space: BlendSpace) -> Vec<Primitive> {
    let registry = app.registry.as_ref().unwrap();
    let core = app.core().unwrap();
    let offsets = std::collections::HashMap::new();
    let options = crate::walker::WalkOptions {
        viewport: Size::new(600., 500.),
        theme,
        text_system: app.text_system.as_ref(),
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &offsets,
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: Some(page),
        blend_space: space,
    };
    let mut primitives = Vec::new();
    // The second frame is past every entrance.
    for millis in [0, 10_000] {
        registry.begin_frame(Duration::from_millis(millis));
        let (output, _) = crate::walker::walk_app_tree_windowed_with_capabilities(
            core.borrow_mut().tree_mut(),
            registry,
            &options,
            None,
            true,
        )
        .expect("walks");
        registry.commit_frame();
        primitives = output.scene.primitives;
    }
    primitives
}

/// What `target` shows in the middle of a shape, or in the letters of `text`,
/// and what is under it.
fn shown(
    primitives: &[Primitive],
    at: Result<Point, &str>,
    page: Color,
    space: BlendSpace,
) -> (Color, Color) {
    let covers = rect_contains;
    let mut opacity = vec![1.0f32];
    // Each layer starts transparent and is composited as one.
    let mut layers = vec![(page, 1.0f32)];
    let mut under = page;
    for primitive in primitives {
        let alpha = *opacity.last().unwrap();
        let paint = |color: Color, layers: &mut Vec<(Color, f32)>| {
            let top = &mut layers.last_mut().unwrap().0;
            *top = composite_over(color.multiply_alpha(alpha), *top, space);
        };
        match primitive {
            Primitive::PushTransform(transform) => opacity.push(alpha * transform.opacity),
            Primitive::PopTransform => {
                opacity.pop();
            }
            Primitive::PushLayer(marker) => layers.push((Color::TRANSPARENT, marker.opacity)),
            Primitive::PopLayer => {
                let (color, group) = layers.pop().unwrap();
                let top = &mut layers.last_mut().unwrap().0;
                *top = composite_over(color.multiply_alpha(group), *top, space);
            }
            Primitive::Quad(quad) => {
                let Ok(at) = at else { continue };
                if covers(quad.rect, at) {
                    under = layers.last().unwrap().0;
                    paint(quad.fill, &mut layers);
                }
            }
            Primitive::Text(text) if at == Err(text.content.as_str()) => {
                // The panel or the page the letters are on.
                under = primitives
                    .iter()
                    .rev()
                    .find_map(|p| match p {
                        Primitive::Quad(q)
                            if q.fill.a >= 1.0 && rect_contains(q.rect, text.rect.center()) =>
                        {
                            Some(q.fill)
                        }
                        _ => None,
                    })
                    .unwrap_or(page);
                let color = composite_over(text.style.color.multiply_alpha(alpha), under, space);
                return (color, under);
            }
            _ => {}
        }
    }
    (layers[0].0, under)
}

/// CSS `opacity` over an opaque colour.
fn css(color: Color, under: Color) -> Color {
    composite_over(color.multiply_alpha(OPACITY), under, BlendSpace::SrgbDirect)
}

fn apart(a: Color, b: Color) -> f32 {
    [a.r - b.r, a.g - b.g, a.b - b.b]
        .into_iter()
        .fold(0.0f32, |most, d| most.max(d.abs() * 255.))
}

/// The page, and where to look: the middle of a quad of a size, or a text.
fn case(name: &str, disabled: bool) -> WgpuApp {
    let view = View::new().class("p-8 flex flex-col");
    let view = match name {
        "slider" => view.child(
            Slider::new()
                .max(100.)
                .step(1.)
                .value(50.)
                .disabled(disabled),
        ),
        "switch" => view.child(Switch::new().checked(true).disabled(disabled)),
        "label" => view.child(Label::new("Terms").disabled(disabled)),
        _ => view.child(
            Select::new()
                .aria_label("Fruit")
                .align_item_with_trigger(false)
                .item(SelectOption::new("apple", "Apple"))
                .item(SelectOption::new("banana", "Banana").disabled(disabled)),
        ),
    };
    let app = WgpuApp::with_app_tree(
        Mikui::new().child(view),
        WgpuRendererRegistry::with_defaults(),
    );
    if name == "select" {
        let mut core = app.core().unwrap().borrow_mut();
        let root = core.tree().root();
        let mut ids = vec![root];
        let id = loop {
            let id = ids.pop().expect("a Select");
            if !select::list_items(core.tree(), id).is_empty() {
                break id;
            }
            ids.extend(&core.tree().get(id).unwrap().children);
        };
        select::open(core.tree_mut(), id);
    }
    app
}

/// The places of a case: the middle of each quad of the enabled control, or a
/// text.
fn places(name: &str, primitives: &[Primitive]) -> Vec<Result<Point, &'static str>> {
    match name {
        "label" => vec![Err("Terms")],
        "select" => vec![Err("Banana")],
        _ => primitives
            .iter()
            .filter_map(|p| match p {
                Primitive::Quad(q) if q.fill.a > 0. => Some(Ok(q.rect.center())),
                _ => None,
            })
            .collect(),
    }
}

#[test]
fn a_disabled_control_is_as_css_opacity_shows_it() {
    let mut off = Vec::new();
    for name in ["slider", "switch", "label", "select"] {
        for (theme_name, theme, page) in [
            ("light", WgpuTheme::light(), Color::rgb(1., 1., 1.)),
            (
                "dark",
                WgpuTheme::dark(),
                Color::rgb(10. / 255., 10. / 255., 10. / 255.),
            ),
        ] {
            for space in [BlendSpace::Linear, BlendSpace::SrgbDirect] {
                let enabled = walked(&case(name, false), theme, page, space);
                let disabled = walked(&case(name, true), theme, page, space);
                let places = places(name, &enabled);
                assert!(!places.is_empty(), "{name}");
                for at in places {
                    let (look, _) = shown(&enabled, at, page, space);
                    let (found, _) = shown(&disabled, at, page, space);
                    // A list's item is over the panel, which is not faded.
                    let under = match at {
                        Err("Banana") => shown(&disabled, at, page, space).1,
                        _ => page,
                    };
                    let want = css(look, under);
                    if apart(found, want) > 1.0 {
                        off.push(format!(
                            "{name} {theme_name} {space:?} {at:?}: {found:?}, not {want:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(off.is_empty(), "{}", off.join("\n"));
}
