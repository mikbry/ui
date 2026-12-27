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
//! redraw. Actions propagate the dirty signal; arbitrary captured application
//! state is not automatically projected into props. [`Mikui::mount`] returns
//! a retained [`crate::DomMount`] for explicit Text and Button updates and sibling
//! permutations and supported child insertion/removal (#296).

use crate::app::WebApp;
use crate::render::{render_tree, WebRendererRegistry};
use mikui_core::components::Component;
use std::cell::RefCell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// High-level web app entry point.
pub struct Mikui {
    app: Rc<RefCell<WebApp>>,
    core: mikui_core::components::Mikui,
    registry: WebRendererRegistry,
    title: Option<String>,
}

impl Mikui {
    pub fn new() -> Result<Self, JsValue> {
        Self::new_in("app")
    }

    /// Build an independent DOM app in the element with this ID. Mounting
    /// clears only that surface, just as `new` does for the default `#app`.
    pub fn new_in(root_id: &str) -> Result<Self, JsValue> {
        let app = Rc::new(RefCell::new(WebApp::new(root_id)?));
        Ok(Self {
            app,
            core: mikui_core::components::Mikui::new(),
            registry: WebRendererRegistry::with_defaults(),
            title: None,
        })
    }

    /// Wrap a pre-built [`mikui_core::components::Mikui`], mounted like
    /// [`Mikui::new`] in the element with the ID `app`.
    pub fn from_core(core: mikui_core::components::Mikui) -> Result<Self, JsValue> {
        let mut mikui = Self::new()?;
        mikui.core = core;
        Ok(mikui)
    }

    /// Set the page's `document.title` when the app mounts. Without it the
    /// title is left alone.
    pub fn with_window_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        self.core = self.core.child(child);
        self
    }

    /// Application settings owner. Capture a clone before `run`/`mount` to
    /// change document preferences from a control callback without remounting.
    pub fn app(&self) -> Rc<RefCell<WebApp>> {
        self.app.clone()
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
        self.mount_with_capture(false)?.persist();
        Ok(())
    }

    /// Mount with a retained owner for scoped DOM updates and disposal.
    /// Keep the returned handle alive while the UI is in use.
    pub fn mount(self) -> Result<crate::DomMount, JsValue> {
        self.mount_with_capture(true)
    }

    fn mount_with_capture(self, retain_controls: bool) -> Result<crate::DomMount, JsValue> {
        // Clear the loading message
        self.app.borrow().renderer().clear_for_mount();

        self.app.borrow().mount()?;

        let document = crate::utils::document();
        if let Some(title) = &self.title {
            document.set_title(title);
        }
        let (mut tree, _registry_unused) = self.core.into_parts();
        mikui_core::components::overlay::keep_select_inline(&mut tree);
        let tree_rc = Rc::new(RefCell::new(tree));

        let (wrapper, targets) =
            crate::live_update::capture_targets(&tree_rc, retain_controls, || {
                let tree_ref = tree_rc.borrow();
                render_tree(
                    &tree_ref,
                    &document,
                    &self.registry,
                    "min-h-screen flex flex-col bg-background text-foreground",
                    &tree_rc,
                )
            });
        let mounted = crate::DomMount::new(
            tree_rc.clone(),
            wrapper?,
            targets,
            self.app.borrow().renderer().root().clone(),
        );
        let wrapper = mounted.root();

        self.app.borrow().renderer().append_child(wrapper)?;
        crate::render::refresh_windowed_collections(&tree_rc)?;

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
        crate::render::recheck_tabs_panel_focusability_after_mount(wrapper);

        Ok(mounted)
    }
}
