//! High-level [`Mikui`] entry point for the web backend.
//!
//! Sprint 4: holds the `mikui_core::Mikui` (and thus the runtime
//! `AppTree`) plus the [`WebRendererRegistry`] used to dispatch custom
//! components. `run` walks the tree and produces DOM via
//! [`crate::render::render_tree`].
//!
//! ## Action dispatch and the redraw flag
//!
//! `wasm_bindgen` closures must own their captures (`'static`), so we
//! can't borrow `&AppTree` into each button's onclick. `run()` builds the
//! tree, wraps it in an `Rc<RefCell<AppTree>>`, and hands that handle down
//! through [`crate::render::render_tree`]; each button's onclick closure
//! clones its own strong reference from it (see `crate::render::fire_action`
//! for the ownership/drop contract this gives us — in particular, why that
//! replaced an earlier `thread_local!`-based design that resolved every
//! mount's buttons against whichever tree was *most recently* mounted,
//! misrouting a first app's clicks once a second app mounted and happened
//! to reuse the same raw `ActionId` (#305)). **Crucially we capture the
//! returned `RuntimeCtx`** — `ActionRegistry::fire` produces `dirty` +
//! `RuntimeSignal::RequestRedraw` on the way out, and dropping that context
//! (the round-7 anti-pattern) means the renderer never knows when to
//! redraw. We mark the tree dirty and emit a debug log per `RequestRedraw`;
//! full re-render is a Sprint 5+ follow-up (the substrate carries the
//! signal correctly now).

use crate::app::WebApp;
use crate::render::{render_tree, WebRendererRegistry};
use mikui_core::components::Component;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

/// High-level web app entry point.
pub struct Mikui {
    app: Rc<RefCell<WebApp>>,
    core: mikui_core::components::Mikui,
    registry: WebRendererRegistry,
}

impl Mikui {
    pub fn new() -> Result<Self, JsValue> {
        let app = Rc::new(RefCell::new(WebApp::new("app")?));
        Ok(Self {
            app,
            core: mikui_core::components::Mikui::new(),
            registry: WebRendererRegistry::with_defaults(),
        })
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.core = self.core.child(child);
        self
    }

    /// Register a custom component for the web renderer. The Sprint 4 minimum
    /// has no built-in custom components; user code may still plug in its
    /// own via the runtime's `NodeKind::Custom` extension slot.
    pub fn register<T: crate::render::CustomWebRenderable>(mut self, component: T) -> Self {
        self.registry.register(component);
        self
    }

    pub fn fallback<F>(mut self, f: F) -> Self
    where
        F: Fn(
                &web_sys::Document,
                &serde_json::Value,
                &WebRendererRegistry,
                &mikui_runtime::AppTree,
            ) -> Result<web_sys::Element, JsValue>
            + 'static,
    {
        self.registry.set_fallback(f);
        self
    }

    pub fn run(self) -> Result<(), JsValue> {
        // Clear the loading message
        self.app.borrow().renderer().clear();

        self.app.borrow().mount()?;

        let document = crate::utils::document();
        let (tree, _registry_unused) = self.core.into_parts();
        let tree_rc = Rc::new(RefCell::new(tree));

        let wrapper = {
            let tree_ref = tree_rc.borrow();
            render_tree(
                &tree_ref,
                &document,
                &self.registry,
                "min-h-screen flex flex-col bg-background text-foreground",
                &tree_rc,
            )?
        };

        self.app.borrow().renderer().append_child(&wrapper)?;

        // #581 review round 11: "A panel with visible text and a
        // button hidden by a host `display: none` rule has no
        // reachable descendant... The focusability check needs to
        // account for visibility after mount." `render_tree` above
        // builds (and `wire_tabs_panel_aria` decides every Tabs panel's
        // own `tabindex`) entirely detached from the live document —
        // see `recheck_tabs_panel_focusability_after_mount`'s own doc
        // for why that pass can only ever see the bundled stylesheet's
        // `hidden` *attribute*, never a host's own arbitrary CSS rule.
        // Right here, immediately after `append_child` above, is the
        // one point in this whole pipeline where `getComputedStyle`
        // can finally resolve every author rule correctly.
        crate::render::recheck_tabs_panel_focusability_after_mount(&wrapper);

        // #581 review round 12: a later, in-place change to an
        // *already active* panel's only focusable control (a window
        // resize crossing a responsive breakpoint, a host class
        // toggle) is invisible to both the one-shot call above (runs
        // once, right here) and `apply_tabs_selection`'s own reconcile
        // (runs only on an actual selection *change*) — neither one
        // ever revisits a panel that stays selected the whole time. An
        // earlier draft of this fix hooked each trigger's own
        // `onkeydown` for a forward `"Tab"` press landing on it, but
        // that only ever sees Tab moving *off* a trigger — a Shift+Tab
        // pressed on something *below* the active panel (one of its
        // own descendants, or a doubly-nested `Tabs`'s own trigger)
        // never targets the trigger at all, so that handler never ran.
        // One capture-phase `keydown` listener on `document` instead
        // sees every Tab press anywhere on the page, in either
        // direction, strictly before the browser's own default focus
        // navigation — same ordering guarantee, not scoped to one
        // element. Reconciling every panel on every such press (this
        // function's own full sweep, not just whichever one the press
        // happens to be near) is simplest and correct: a stale decision
        // can exist on any panel, not only the one nearest the key
        // press. `wrapper.is_connected()` guards against a listener an
        // already-torn-down `Mikui` (or an earlier test run in the same
        // browser page) left behind reconciling a detached tree.
        let wrapper_for_tab_listener = wrapper.clone();
        let on_tab_keydown = Closure::wrap(Box::new(move |event: web_sys::KeyboardEvent| {
            if event.key() == "Tab" && wrapper_for_tab_listener.is_connected() {
                crate::render::recheck_tabs_panel_focusability_after_mount(
                    &wrapper_for_tab_listener,
                );
            }
        }) as Box<dyn FnMut(web_sys::KeyboardEvent)>);
        let _ = document.add_event_listener_with_callback_and_bool(
            "keydown",
            on_tab_keydown.as_ref().unchecked_ref(),
            true,
        );
        on_tab_keydown.forget();

        Ok(())
    }
}
