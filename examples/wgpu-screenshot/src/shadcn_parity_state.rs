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

/// Fails, naming the state, unless it can be reached through input.
pub fn check_reachable(component: &str, state: &str) -> Result<(), String> {
    if REACHABLE_STATES.contains(&state) {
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

fn overlaps(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

fn primitive_rect(primitive: &Primitive) -> Option<Rect> {
    match primitive {
        Primitive::Quad(quad) => Some(quad.rect),
        Primitive::Shadow(shadow) => Some(shadow.rect),
        _ => None,
    }
}

/// Whether the two scenes differ in some quad/shadow that overlaps `rect`.
fn differs_within(idle: &Scene, focused: &Scene, rect: Rect) -> bool {
    let inside = |scene: &Scene| -> Vec<Primitive> {
        scene
            .primitives
            .iter()
            .filter(|p| primitive_rect(p).is_some_and(|r| overlaps(r, rect)))
            .cloned()
            .collect()
    };
    inside(idle) != inside(focused)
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
        let target = tree
            .nodes()
            .find(|n| matches!(&n.kind, NodeKind::TextField(f) if !f.disabled))
            .map(|n| n.id)
            .ok_or_else(|| {
                format!(
                    "component {:?} has no enabled text field to focus",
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
            "state {state:?} not reached: Tab never focused the first enabled text field of {:?}",
            config.component
        ));
    }
    app.update_frame();

    // Observe: the app reports the focus, it is the component's input, and
    // the rebuilt frame paints something the idle frame did not inside it.
    let focused = app
        .focused_node()
        .ok_or_else(|| format!("state {state:?} not observed: the app reports no focused node"))?;
    if focused != target {
        return Err(format!(
            "state {state:?} not observed: focus is on a different node than the input"
        ));
    }
    let is_input = {
        let core = app.core().ok_or("app has no tree")?.borrow();
        core.tree()
            .get(focused)
            .is_some_and(|n| matches!(n.kind, NodeKind::TextField(_)))
    };
    if !is_input {
        return Err(format!(
            "state {state:?} not observed: the focused node is not an input"
        ));
    }
    let rect = node_rect(&app, focused).ok_or_else(|| {
        format!("state {state:?} not observed: the focused input has no painted rect")
    })?;
    if !differs_within(idle.scene(), app.scene(), rect) {
        return Err(format!(
            "state {state:?} not observed: the frame is unchanged inside the focused input"
        ));
    }
    Ok(Observed {
        state: state.to_string(),
        scene: app.scene().clone(),
        via: Some("keyboard-tab"),
        focused: Some(("input", rect)),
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
        assert!(differs_within(&idle.scene, &observed.scene, rect));
        assert_ne!(idle.scene, observed.scene);
    }

    #[test]
    fn focus_visible_on_input_group_focuses_its_editor() {
        let cfg = config("input-group");
        let observed = reach_and_observe(&cfg, "focus-visible").unwrap();
        assert_eq!(observed.focused.unwrap().0, "input");
    }
}
