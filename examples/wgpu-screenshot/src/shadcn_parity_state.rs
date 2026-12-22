//! Reaching and observing a requested interaction state for the native
//! per-component capture (#1210). No GPU is involved: the state is reached on
//! a headless [`WgpuApp`] built over the component's own tree, through the
//! app's own keyboard-focus path (Tab), and observed on the frame that app
//! rebuilds. The caller captures `Observed::scene` — the observed frame — not
//! a second walk with hand-set options.
//!
//! Only `idle` and `focus-visible` are reachable. Any other request is an
//! error that names the state, returned before anything is written.

use mikui_core::layout::Direction;
use mikui_graphics::{Primitive, Rect, Scene, WgpuApp, WgpuRendererRegistry, WgpuTheme};
use mikui_runtime::{NodeId, NodeKind};
use std::sync::Arc;

/// Interaction states this tool can reach through real input.
pub const REACHABLE_STATES: &[&str] = &["idle", "focus-visible"];

/// What a capture is built from.
pub struct Config {
    pub component: String,
    pub direction: Direction,
    pub max_w_step: u32,
    pub theme: WgpuTheme,
    pub width: u32,
    pub height: u32,
    pub text_system: Arc<dyn mikui_text::TextSystem>,
    pub font: Option<mikui_text::FontId>,
    pub font_bold: Option<mikui_text::FontId>,
    pub font_medium: Option<mikui_text::FontId>,
    /// Leave the focused text field's caret out of the observed scene.
    pub hide_caret: bool,
}

/// The state actually reached, and the frame it was observed on.
pub struct Observed {
    pub state: String,
    pub scene: Scene,
    /// How the state was reached: `None` for idle, `"keyboard-tab"` otherwise.
    pub via: Option<&'static str>,
    /// Role and rect of the focused node (focus-visible only).
    pub focused: Option<(&'static str, Rect)>,
}

/// The families with a documented focus target.
const FOCUSABLE_COMPONENTS: &[&str] = &["button", "input", "input-group"];

/// Fails, naming the state, unless it can be reached through input.
pub fn check_reachable(component: &str, state: &str) -> Result<(), String> {
    if state == "focus-visible" && !FOCUSABLE_COMPONENTS.contains(&component) {
        Err(format!(
            "cannot reach state {state:?} for component {component:?}: it has no focus target"
        ))
    } else if REACHABLE_STATES.contains(&state) {
        Ok(())
    } else {
        Err(format!(
            "cannot reach state {state:?} for component {component:?}: only idle and \
             focus-visible are reachable through input"
        ))
    }
}

fn build_app(config: &Config) -> Result<WgpuApp, String> {
    let root = shadcn_parity::native_component_root(
        &config.component,
        true,
        config.direction,
        config.max_w_step,
    )
    .ok_or_else(|| format!("unsupported native component {:?}", config.component))?;
    let core = mikui_core::components::Mikui::new().child(root);
    let mut app = WgpuApp::with_app_tree_and_text_system(
        core,
        WgpuRendererRegistry::with_defaults(),
        config.text_system.clone(),
    );
    #[cfg(feature = "slug")]
    {
        app.set_slug_font_id(config.font);
        app.set_slug_font_id_bold(config.font_bold);
        app.set_slug_font_id_medium(config.font_medium);
    }
    app.set_theme(config.theme);
    app.set_surface_size(config.width, config.height, 1.0);
    if !app.update_frame() {
        return Err(format!(
            "component {:?} produced no frame",
            config.component
        ));
    }
    Ok(app)
}

/// How far (logical px) the focus halo must reach beyond the field's rect on
/// every side: the halo is drawn outside the field, so a border-colour change
/// on the field's own rect never counts as the ring.
const HALO_OUTSET_PX: f32 = 1.0;

/// The fixture's documented focus target for the Input row: the field the
/// browser capture focuses (`?focus=input`).
const FOCUS_TARGET_CLASS: &str = "parity-input-focus-target";

/// Whether `outer` reaches at least [`HALO_OUTSET_PX`] beyond `inner` on
/// every side.
fn encloses(outer: Rect, inner: Rect) -> bool {
    outer.origin.x <= inner.origin.x - HALO_OUTSET_PX
        && outer.origin.y <= inner.origin.y - HALO_OUTSET_PX
        && outer.origin.x + outer.size.width >= inner.origin.x + inner.size.width + HALO_OUTSET_PX
        && outer.origin.y + outer.size.height >= inner.origin.y + inner.size.height + HALO_OUTSET_PX
}

/// A visible focus halo drawn around `field`: a stroked quad or a shadow
/// whose rect reaches beyond the field's on every side. A caret, a mark
/// inside the field or a border-colour change on the field's own rect never
/// matches.
fn is_ring_around(primitive: &Primitive, field: Rect) -> bool {
    match primitive {
        Primitive::Quad(quad) => {
            quad.stroke
                .is_some_and(|s| s.width > 0.0 && s.color.a > 0.0)
                && encloses(quad.rect, field)
        }
        Primitive::Shadow(shadow) => shadow.color.a > 0.0 && encloses(shadow.rect, field),
        _ => false,
    }
}

/// Whether the focused frame paints a halo around `field` that the idle
/// frame does not have.
fn ring_appears(idle: &Scene, focused: &Scene, field: Rect) -> bool {
    focused
        .primitives
        .iter()
        .any(|p| is_ring_around(p, field) && !idle.primitives.contains(p))
}

/// Widest quad taken for a caret, in logical px.
const CARET_MAX_WIDTH_PX: f32 = 2.0;

/// Remove the caret of the focused `field` from `focused`, so that the text
/// line can be measured. The caret is the one narrow, unstroked quad inside
/// the field that the idle frame does not have; anything else is an error
/// rather than a guess.
fn remove_caret(idle: &Scene, focused: &mut Scene, field: Rect) -> Result<(), String> {
    let inside = |r: Rect| {
        r.origin.x >= field.origin.x
            && r.origin.y >= field.origin.y
            && r.origin.x + r.size.width <= field.origin.x + field.size.width
            && r.origin.y + r.size.height <= field.origin.y + field.size.height
    };
    let carets: Vec<usize> = focused
        .primitives
        .iter()
        .enumerate()
        .filter(|(_, p)| match p {
            Primitive::Quad(quad) => {
                quad.stroke.is_none()
                    && quad.rect.size.width <= CARET_MAX_WIDTH_PX
                    && inside(quad.rect)
                    && !idle.primitives.contains(p)
            }
            _ => false,
        })
        .map(|(index, _)| index)
        .collect();
    match carets[..] {
        [caret] => {
            focused.primitives.remove(caret);
            Ok(())
        }
        _ => Err(format!(
            "cannot hide the caret: found {} caret-like quads in the focused field, expected 1",
            carets.len()
        )),
    }
}

/// Whether `rect` lies inside the `width` x `height` capture viewport.
fn within_viewport(rect: Rect, width: u32, height: u32) -> bool {
    rect.size.width > 0.0
        && rect.size.height > 0.0
        && rect.origin.x >= 0.0
        && rect.origin.y >= 0.0
        && rect.origin.x + rect.size.width <= width as f32
        && rect.origin.y + rect.size.height <= height as f32
}

fn has_class(node: &mikui_runtime::Node, class: &str) -> bool {
    node.class.raw().split_whitespace().any(|c| c == class)
}

fn is_enabled_field(node: &mikui_runtime::Node) -> bool {
    matches!(&node.kind, NodeKind::TextField(f) if !f.disabled)
}

/// Whether `node` is `ancestor` or sits under it.
fn at_or_under(tree: &mikui_runtime::AppTree, node: NodeId, ancestor: NodeId) -> bool {
    let mut current = Some(node);
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = tree.get(id).and_then(|n| n.parent);
    }
    false
}

/// The fixture's focus target for the Button row, the one the browser capture
/// focuses (`?focus=button`).
pub const BUTTON_FOCUS_TARGET_CLASS: &str = "parity-btn-focus-target";

fn is_enabled_button(node: &mikui_runtime::Node) -> bool {
    matches!(&node.kind, NodeKind::Button(b) if !b.disabled)
}

/// The node to focus. Button: the documented focus target button. Otherwise
/// the enabled text field at or under the documented focus target when the
/// tree has one, else the first enabled text field.
pub fn focus_target(tree: &mikui_runtime::AppTree, component: &str) -> Option<NodeId> {
    if component == "button" {
        return tree
            .nodes()
            .find(|n| is_enabled_button(n) && has_class(n, BUTTON_FOCUS_TARGET_CLASS))
            .map(|n| n.id);
    }
    match tree.nodes().find(|n| has_class(n, FOCUS_TARGET_CLASS)) {
        Some(marker) => tree
            .nodes()
            .find(|n| is_enabled_field(n) && at_or_under(tree, n.id, marker.id))
            .map(|n| n.id),
        None => tree.nodes().find(|n| is_enabled_field(n)).map(|n| n.id),
    }
}

/// Reach `state` for the configured component and observe it, or fail.
pub fn reach_and_observe(config: &Config, state: &str) -> Result<Observed, String> {
    check_reachable(&config.component, state)?;
    let idle = build_app(config)?;
    if state == "idle" {
        return Ok(Observed {
            state: "idle".into(),
            scene: idle.scene().clone(),
            via: None,
            focused: None,
        });
    }

    let mut app = build_app(config)?;
    let (target, stops) = {
        let core = app.core().ok_or("app has no tree")?.borrow();
        let tree = core.tree();
        let target = focus_target(tree, &config.component).ok_or_else(|| {
            format!(
                "component {:?} has no enabled control to focus",
                config.component
            )
        })?;
        (target, tree.nodes().count())
    };
    let mut reached = false;
    for _ in 0..stops {
        app.apply_tab_press(false);
        if app.focused_node() == Some(target) {
            reached = true;
            break;
        }
    }
    if !reached {
        return Err(format!(
            "state {state:?} not reached: Tab never focused the target control of {:?}",
            config.component
        ));
    }
    app.update_frame();

    // Observe: the app reports the focus, it is the component's input, the
    // input lies inside the captured image, and the rebuilt frame paints a
    // ring around it that the idle frame does not have.
    let focused = app
        .focused_node()
        .ok_or_else(|| format!("state {state:?} not observed: the app reports no focused node"))?;
    if focused != target {
        return Err(format!(
            "state {state:?} not observed: focus is on a different node than the input"
        ));
    }
    let role = {
        let core = app.core().ok_or("app has no tree")?.borrow();
        match core.tree().get(focused).map(|n| &n.kind) {
            Some(NodeKind::TextField(_)) => "input",
            Some(NodeKind::Button(_)) if config.component == "button" => "button",
            _ => {
                return Err(format!(
                    "state {state:?} not observed: the focused node is not the expected control"
                ))
            }
        }
    };
    let rect = node_rect(&app, focused).ok_or_else(|| {
        format!("state {state:?} not observed: the focused {role} has no painted rect")
    })?;
    if !within_viewport(rect, config.width, config.height) {
        return Err(format!(
            "state {state:?} not observed: the focused {role} at ({}, {}) {}x{} is not inside \
             the {}x{} capture viewport",
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
            config.width,
            config.height
        ));
    }
    if !ring_appears(idle.scene(), app.scene(), rect) {
        return Err(format!(
            "state {state:?} not observed: the frame paints no focus ring around the focused {role}"
        ));
    }
    let mut scene = app.scene().clone();
    if config.hide_caret && role == "input" {
        remove_caret(idle.scene(), &mut scene, rect)?;
    }
    Ok(Observed {
        state: state.to_string(),
        scene,
        via: Some("keyboard-tab"),
        focused: Some((role, rect)),
    })
}

fn node_rect(app: &WgpuApp, node: NodeId) -> Option<Rect> {
    app.hit_test_entries()
        .iter()
        .find(|entry| entry.node == node)
        .map(|entry| entry.rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(component: &str) -> Config {
        Config {
            component: component.into(),
            direction: Direction::Ltr,
            max_w_step: 80,
            theme: shadcn_parity::light_theme(),
            width: 600,
            height: 700,
            text_system: Arc::new(mikui_text::BitmapTextSystem::new()),
            font: None,
            font_bold: None,
            font_medium: None,
            hide_caret: false,
        }
    }

    #[test]
    fn unreachable_states_fail_naming_the_state() {
        for state in ["hover", "active", "focus", "pressed", "no-such-state"] {
            let err = reach_and_observe(&config("input"), state)
                .err()
                .expect("must fail");
            assert!(err.contains(state), "{err}");
            assert!(err.contains("cannot reach state"), "{err}");
        }
    }

    #[test]
    fn idle_is_observed_without_input() {
        let observed = reach_and_observe(&config("input"), "idle").unwrap();
        assert_eq!(observed.state, "idle");
        assert!(observed.via.is_none() && observed.focused.is_none());
    }

    #[test]
    fn focus_visible_on_input_focuses_the_input_and_paints_the_ring() {
        let cfg = config("input");
        let idle = reach_and_observe(&cfg, "idle").unwrap();
        let observed = reach_and_observe(&cfg, "focus-visible").unwrap();
        assert_eq!(observed.state, "focus-visible");
        assert_eq!(observed.via, Some("keyboard-tab"));
        let (role, rect) = observed.focused.unwrap();
        assert_eq!(role, "input");
        assert!(ring_appears(&idle.scene, &observed.scene, rect));
        assert_ne!(idle.scene, observed.scene);
    }

    #[test]
    fn hiding_the_caret_removes_that_one_quad_and_keeps_the_ring() {
        let shown = reach_and_observe(&config("input"), "focus-visible").unwrap();
        let cfg = Config {
            hide_caret: true,
            ..config("input")
        };
        let idle = reach_and_observe(&cfg, "idle").unwrap();
        let mut hidden = reach_and_observe(&cfg, "focus-visible").unwrap();
        let (_, field) = hidden.focused.unwrap();
        assert!(ring_appears(&idle.scene, &hidden.scene, field));
        let gone: Vec<_> = shown
            .scene
            .primitives
            .iter()
            .filter(|p| !hidden.scene.primitives.contains(p))
            .collect();
        assert_eq!(gone.len(), 1);
        assert_eq!(
            shown.scene.primitives.len(),
            hidden.scene.primitives.len() + 1
        );
        assert!(matches!(gone[0], Primitive::Quad(q) if q.rect.size.width <= 2.0));
        // With no caret left to find it fails instead of removing something else.
        let err = remove_caret(&idle.scene, &mut hidden.scene, field).unwrap_err();
        assert!(err.contains("found 0"), "{err}");
    }

    #[test]
    fn hiding_the_caret_does_not_touch_a_focused_button() {
        let shown = reach_and_observe(&config("button"), "focus-visible").unwrap();
        let cfg = Config {
            hide_caret: true,
            ..config("button")
        };
        let hidden = reach_and_observe(&cfg, "focus-visible").unwrap();
        assert_eq!(shown.scene, hidden.scene);
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            origin: mikui_graphics::Point { x, y },
            size: mikui_graphics::Size {
                width: w,
                height: h,
            },
        }
    }

    fn stroked(r: Rect, alpha: f32) -> Primitive {
        Primitive::Quad(mikui_graphics::Quad {
            rect: r,
            fill: mikui_graphics::Color::TRANSPARENT,
            corner_radii: mikui_graphics::CornerRadii::all(6.0),
            stroke: Some(mikui_graphics::Stroke {
                color: mikui_graphics::Color {
                    r: 0.5,
                    g: 0.5,
                    b: 0.5,
                    a: alpha,
                },
                width: 3.0,
            }),
        })
    }

    fn scene(primitives: Vec<Primitive>) -> Scene {
        Scene {
            viewport: mikui_graphics::Size {
                width: 600.0,
                height: 700.0,
            },
            primitives,
        }
    }

    #[test]
    fn a_caret_alone_is_not_a_focus_ring() {
        let field = rect(24.0, 100.0, 320.0, 36.0);
        let border = stroked(field, 1.0);
        let idle = scene(vec![border.clone()]);
        // Focused frame differs only by a thin caret quad inside the field.
        let caret = Primitive::Quad(mikui_graphics::Quad {
            rect: rect(36.0, 108.0, 1.0, 20.0),
            fill: mikui_graphics::Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            },
            corner_radii: mikui_graphics::CornerRadii::all(0.0),
            stroke: None,
        });
        let focused = scene(vec![border.clone(), caret]);
        assert!(!ring_appears(&idle, &focused, field));
        // A stroked mark inside the field, smaller than it, does not count.
        let inner = stroked(rect(40.0, 104.0, 100.0, 28.0), 1.0);
        assert!(!ring_appears(
            &idle,
            &scene(vec![border.clone(), inner]),
            field
        ));
        // A ring around the field present in both frames does not count.
        assert!(!ring_appears(&idle, &idle, field));
        // An invisible ring does not count.
        let faded = stroked(field.expand(3.0), 0.0);
        assert!(!ring_appears(
            &idle,
            &scene(vec![border.clone(), faded]),
            field
        ));
        // A border-colour switch on the field's own rect is not the halo.
        let focused_border = stroked(field, 0.9);
        assert_ne!(focused_border, border);
        assert!(!ring_appears(&idle, &scene(vec![focused_border]), field));
        // The outset halo around the field counts.
        let halo = stroked(field.expand(3.0), 0.5);
        assert!(ring_appears(&idle, &scene(vec![border, halo]), field));
    }

    #[test]
    fn a_field_outside_the_viewport_fails_naming_the_state() {
        // The Keyboard focus row sits well below the first 40 px.
        let cfg = Config {
            height: 40,
            ..config("input")
        };
        let err = reach_and_observe(&cfg, "focus-visible")
            .err()
            .expect("must fail");
        assert!(err.contains("\"focus-visible\""), "{err}");
        assert!(err.contains("viewport"), "{err}");
        let cfg = Config {
            width: 1,
            ..config("input")
        };
        let err = reach_and_observe(&cfg, "focus-visible")
            .err()
            .expect("must fail");
        assert!(err.contains("\"focus-visible\""), "{err}");
        assert!(err.contains("viewport"), "{err}");
    }

    #[test]
    fn focus_visible_on_input_focuses_the_fixture_focus_target() {
        let cfg = config("input");
        let app = build_app(&cfg).unwrap();
        let observed = reach_and_observe(&cfg, "focus-visible").unwrap();
        let (_, focused_rect) = observed.focused.unwrap();
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        let marker = tree
            .nodes()
            .find(|n| has_class(n, FOCUS_TARGET_CLASS))
            .expect("the Input fixture carries its focus target")
            .id;
        let target = focus_target(tree, "input").unwrap();
        assert!(at_or_under(tree, target, marker));
        // Not the first (Email) field.
        let first = tree.nodes().find(|n| is_enabled_field(n)).unwrap().id;
        assert_ne!(target, first);
        // The observed focus is that node's rect, and the ring is around it.
        assert_eq!(node_rect(&app, target), Some(focused_rect));
        let first_rect = node_rect(&app, first).unwrap();
        assert!(first_rect.origin.y < focused_rect.origin.y);
    }

    #[test]
    fn focus_visible_on_button_tabs_to_the_fixture_target_and_paints_the_ring() {
        let cfg = config("button");
        let app = build_app(&cfg).unwrap();
        let idle = reach_and_observe(&cfg, "idle").unwrap();
        let observed = reach_and_observe(&cfg, "focus-visible").unwrap();
        assert_eq!(observed.via, Some("keyboard-tab"));
        let (role, rect) = observed.focused.unwrap();
        assert_eq!(role, "button");
        assert!(ring_appears(&idle.scene, &observed.scene, rect));
        let core = app.core().unwrap().borrow();
        let target = focus_target(core.tree(), "button").unwrap();
        assert!(has_class(
            core.tree().get(target).unwrap(),
            BUTTON_FOCUS_TARGET_CLASS
        ));
        assert_eq!(node_rect(&app, target), Some(rect));
    }

    #[test]
    fn a_family_without_a_focus_target_cannot_reach_focus_visible() {
        for component in ["card", "badge", "scroll", "toggle"] {
            let err = reach_and_observe(&config(component), "focus-visible")
                .err()
                .expect("must fail");
            assert!(err.contains("focus-visible"), "{err}");
        }
    }

    #[test]
    fn focus_visible_on_input_group_focuses_its_editor() {
        let cfg = config("input-group");
        let observed = reach_and_observe(&cfg, "focus-visible").unwrap();
        assert_eq!(observed.focused.unwrap().0, "input");
    }
}
