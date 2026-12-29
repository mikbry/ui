use super::*;
use mikui_runtime::tree::Retired;

type DomListener = Box<dyn std::any::Any>;

/// A trigger owns this store even when handlers are installed after render.
#[derive(Clone, Default)]
pub(super) struct DeferredListeners(Rc<RefCell<Vec<DomListener>>>);

impl DeferredListeners {
    pub(super) fn keep<T: AsRef<JsValue> + 'static>(
        &self,
        target: &web_sys::EventTarget,
        event: &'static str,
        listener: T,
    ) {
        self.0
            .borrow_mut()
            .push(Box::new(AttachedListener::new(target, event, listener)));
    }
}

pub(super) struct AttachedListener {
    target: web_sys::EventTarget,
    event: &'static str,
    owner: Option<Element>,
    capture: bool,
    callback: js_sys::Function,
    _listener: DomListener,
}

impl AttachedListener {
    pub(super) fn attach<T: AsRef<JsValue> + 'static>(
        target: &web_sys::EventTarget,
        event: &'static str,
        capture: bool,
        listener: T,
    ) -> Result<Self, JsValue> {
        let mut listener = Self::new(target, event, listener);
        listener.capture = capture;
        target.add_event_listener_with_callback_and_bool(event, &listener.callback, capture)?;
        Ok(listener)
    }

    fn new<T: AsRef<JsValue> + 'static>(
        target: &web_sys::EventTarget,
        event: &'static str,
        listener: T,
    ) -> Self {
        Self {
            target: target.clone(),
            event,
            owner: None,
            capture: false,
            callback: listener
                .as_ref()
                .unchecked_ref::<js_sys::Function>()
                .clone(),
            _listener: Box::new(listener),
        }
    }

    pub(super) fn capture<T: AsRef<JsValue> + 'static>(
        target: &web_sys::EventTarget,
        event: &'static str,
        listener: T,
    ) -> Result<Self, JsValue> {
        Self::attach(target, event, true, listener)
    }
}

impl Drop for AttachedListener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.event,
            &self.callback,
            self.capture,
        );
    }
}

pub(super) fn keep_event_listener<T: AsRef<JsValue> + 'static>(
    target: &web_sys::EventTarget,
    event: &'static str,
    listener: T,
) {
    keep_listener(AttachedListener::new(target, event, listener));
}

/// Keep a document or window listener with the component that installed it.
pub(super) fn listen_for_element<T: AsRef<JsValue> + 'static>(
    owner: &Element,
    target: &web_sys::EventTarget,
    event: &'static str,
    capture: bool,
    listener: T,
) -> Result<(), JsValue> {
    let mut listener = AttachedListener::attach(target, event, capture, listener)?;
    listener.owner = Some(owner.clone());
    keep_listener(listener);
    Ok(())
}

struct MountedRow {
    element: Element,
    _listeners: Vec<DomListener>,
}

thread_local! {
    static ROW_LISTENERS: RefCell<Option<Vec<DomListener>>> = const { RefCell::new(None) };
}

/// Event handlers are released with their captured row or render scope.
pub(super) fn keep_listener<T: 'static>(listener: T) {
    ROW_LISTENERS.with_borrow_mut(|current| {
        if let Some(listeners) = current {
            listeners.push(Box::new(listener));
        } else {
            // Preserve listener ownership for the eager renderer.
            std::mem::forget(listener);
        }
    });
}

/// Register cleanup in the current row or ordinary render scope.
pub(super) fn on_row_dispose(cleanup: impl FnOnce() + 'static) {
    struct Cleanup<F: FnOnce()>(Option<F>);
    impl<F: FnOnce()> Drop for Cleanup<F> {
        fn drop(&mut self) {
            if let Some(cleanup) = self.0.take() {
                cleanup();
            }
        }
    }
    ROW_LISTENERS.with_borrow_mut(|current| {
        if let Some(listeners) = current {
            listeners.push(Box::new(Cleanup(Some(cleanup))));
        }
    });
}

fn capture_listeners<T>(render: impl FnOnce() -> T) -> (T, Vec<DomListener>) {
    let previous = ROW_LISTENERS.with(|listeners| listeners.replace(Some(Vec::new())));
    let result = render();
    let captured = ROW_LISTENERS.with(|listeners| listeners.replace(previous));
    (result, captured.unwrap_or_default())
}

thread_local! {
    static SCOPES: RefCell<Vec<MountedRow>> = const { RefCell::new(Vec::new()) };
}

/// Ordinary renders need the same disposal ownership as virtual rows.
pub(super) fn render_scope(
    render: impl FnOnce() -> Result<Element, JsValue>,
) -> Result<Element, JsValue> {
    let (result, listeners) = capture_listeners(render);
    let element = result?;
    SCOPES.with_borrow_mut(|scopes| {
        scopes.push(MountedRow {
            element: element.clone(),
            _listeners: listeners,
        })
    });
    Ok(element)
}

struct Subscription {
    area: Element,
    window: Rc<RefCell<Window>>,
    scroll: Closure<dyn FnMut(web_sys::Event)>,
    resize: web_sys::ResizeObserver,
    _on_resize: ResizeObserverCallback,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.resize.disconnect();
        let _ = self
            .area
            .remove_event_listener_with_callback("scroll", self.scroll.as_ref().unchecked_ref());
    }
}

thread_local! {
    static SUBSCRIPTIONS: RefCell<Vec<Subscription>> = const { RefCell::new(Vec::new()) };
}

/// Release row and ordinary render listeners, timers, and collection/Table
/// subscriptions under a rendered wrapper or supported ordinary subtree.
///
/// Call this before discarding a detached render or when taking a mounted
/// wrapper out of service. A disposed wrapper cannot resume windowing.
pub fn dispose_windowed_collections(root: &Element) {
    // Take resources out before dropping them: captured payload destructors
    // may mount/dispose another owner or update a surviving sibling.
    let disposed = SCOPES.with_borrow_mut(|scopes| {
        let mut disposed = Vec::new();
        scopes.retain_mut(|scope| {
            if shadow_including_contains(root, &scope.element) {
                disposed.append(&mut scope._listeners);
                return false;
            }
            disposed.extend(scope._listeners.extract_if(.., |listener| {
                listener
                    .downcast_ref::<AttachedListener>()
                    .and_then(|listener| {
                        listener
                            .owner
                            .as_ref()
                            .map(AsRef::as_ref)
                            .or_else(|| listener.target.dyn_ref::<web_sys::Node>())
                    })
                    .is_some_and(|owner| shadow_including_contains(root, owner))
            }));
            true
        });
        disposed
    });
    drop(disposed);
    dispose_table_resize_subscriptions(root);
    super::scroll_area::dispose(root);
    dispose_window_subscriptions(root);
}

fn dispose_window_subscriptions(root: &Element) {
    SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions.retain(|subscription| !shadow_including_contains(root, &subscription.area));
    });
}

/// Refresh a mounted tree after changing a collection's logical count.
pub fn refresh_windowed_collections(owner: &Rc<RefCell<AppTree>>) -> Result<(), JsValue> {
    let windows: Vec<_> = SUBSCRIPTIONS.with_borrow(|subscriptions| {
        subscriptions
            .iter()
            .filter(|subscription| Rc::ptr_eq(owner, &subscription.window.borrow().owner))
            .map(|subscription| Rc::clone(&subscription.window))
            .collect()
    });
    for window in windows {
        Retired::with_borrow(&window, Window::update)?;
    }
    super::select_list::refresh(owner);
    Ok(())
}

pub(super) fn observe(
    area: &Element,
    id: NodeId,
    document: &Document,
    registry: &WebRendererRegistry,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<(), JsValue> {
    let area_html: &web_sys::HtmlElement = area.unchecked_ref();
    area_html.style().set_property("overflow-y", "auto")?;
    area_html.style().set_property("overflow-anchor", "none")?;
    // The scrollbar sees the full rail even when the window is empty.
    let rail = document.create_element("div")?;
    rail.set_attribute(
        "style",
        "position:relative; flex:none; width:100%; overflow:clip",
    )?;
    area.append_child(&rail)?;

    let before = document.create_element("span")?;
    let after = document.create_element("span")?;
    before.set_attribute("hidden", "")?;
    after.set_attribute("hidden", "")?;
    rail.append_child(&before)?;
    rail.append_child(&after)?;
    TAB_LISTENER.with(|listener| {
        document.add_event_listener_with_callback("keydown", listener.as_ref().unchecked_ref())
    })?;

    let update = Rc::new(RefCell::new(Window {
        id,
        area: area.clone(),
        rail,
        before,
        after,
        document: document.clone(),
        registry: registry.clone(),
        owner: Rc::clone(owner),
        elements: HashMap::new(),
    }));

    let scroll = Closure::<dyn FnMut(web_sys::Event)>::new({
        let update = Rc::clone(&update);
        move |_| refresh(&update)
    });
    let on_resize: ResizeObserverCallback = Closure::new({
        let update = Rc::clone(&update);
        let area = area.clone();
        let mut was_connected = false;
        move |_, _| {
            if area.is_connected() {
                was_connected = true;
                refresh(&update);
            } else if was_connected {
                dispose_window_subscriptions(&area);
            }
        }
    });
    let resize = web_sys::ResizeObserver::new(on_resize.as_ref().unchecked_ref())?;
    area.add_event_listener_with_callback("scroll", scroll.as_ref().unchecked_ref())?;
    resize.observe(area);
    SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions.push(Subscription {
            area: area.clone(),
            window: update,
            scroll,
            resize,
            _on_resize: on_resize,
        });
    });
    Ok(())
}

thread_local! {
    static TAB_LISTENER: Closure<dyn FnMut(web_sys::KeyboardEvent)> =
        Closure::new(|event: web_sys::KeyboardEvent| {
            if event.key() != "Tab" || event.default_prevented()
                || event.ctrl_key() || event.alt_key() || event.meta_key() {
                return;
            }
            if let Err(error) = tab(&event) {
                web_sys::console::error_1(&error);
            }
        });
}

pub(super) const TAB_CANDIDATES: &str = ":is(a[href], area[href], button, input, select, textarea, iframe, summary, audio[controls], video[controls], [tabindex], [contenteditable]:not([contenteditable=false])):not(:disabled)";

pub(super) fn tabbable(element: &Element) -> Option<web_sys::HtmlElement> {
    let html = element.dyn_ref::<web_sys::HtmlElement>()?;
    let index = html.tab_index();
    if (index < 0 && (html.has_attribute("tabindex") || !html.is_content_editable()))
        || html.closest("[inert]").ok()?.is_some()
        || html.get_client_rects().length() == 0
    {
        return None;
    }
    let style = crate::utils::window().get_computed_style(html).ok()??;
    (style.get_property_value("visibility").ok()? == "visible").then(|| html.clone())
}

fn named_radio(element: &Element) -> Option<(&web_sys::HtmlInputElement, String, JsValue)> {
    let input = element.dyn_ref::<web_sys::HtmlInputElement>()?;
    let name = input.name();
    if input.type_() != "radio" || name.is_empty() {
        return None;
    }
    let form = js_sys::Reflect::get(input, &JsValue::from_str("form")).ok()?;
    Some((input, name, form))
}

fn tab_stops(
    candidates: web_sys::NodeList,
    active: Option<&Element>,
    reverse: bool,
) -> Vec<web_sys::HtmlElement> {
    let active_radio = active.and_then(named_radio);
    let mut groups = HashMap::<String, Vec<(JsValue, usize)>>::new();
    let mut stops = Vec::new();
    for index in 0..candidates.length() {
        let index = if reverse {
            candidates.length() - 1 - index
        } else {
            index
        };
        let Some(element) = candidates
            .item(index)
            .and_then(|node| node.dyn_into::<Element>().ok())
        else {
            continue;
        };
        let Some(stop) = tabbable(&element) else {
            continue;
        };
        if let Some((input, name, form)) = named_radio(&element) {
            if active_radio
                .as_ref()
                .is_some_and(|(_, active_name, active_form)| {
                    name == *active_name && form == *active_form
                })
            {
                continue;
            }
            let group = groups.entry(name).or_default();
            if let Some((_, position)) = group.iter_mut().find(|(owner, _)| *owner == form) {
                if !input.checked() {
                    continue;
                }
                // Keep the checked radio at its own position in document order.
                stops[*position] = None;
                *position = stops.len();
            } else {
                group.push((form, stops.len()));
            }
        }
        stops.push(Some(stop));
    }
    stops.into_iter().flatten().collect()
}

fn precedes(first: &Element, second: &Element, reverse: bool) -> bool {
    let direction = if reverse {
        web_sys::Node::DOCUMENT_POSITION_PRECEDING
    } else {
        web_sys::Node::DOCUMENT_POSITION_FOLLOWING
    };
    first.compare_document_position(second) & direction != 0
}

struct Gap {
    anchor: Element,
    window: Rc<RefCell<Window>>,
    range: std::ops::Range<usize>,
}

fn tab(event: &web_sys::KeyboardEvent) -> Result<(), JsValue> {
    let Some(document) = event
        .current_target()
        .and_then(|target| target.dyn_into::<Document>().ok())
    else {
        return Ok(());
    };
    let Some(active) = document.active_element() else {
        return Ok(());
    };
    let reverse = event.shift_key();
    let active_index = active
        .dyn_ref::<web_sys::HtmlElement>()
        .map_or(0, |html| html.tab_index())
        .max(0);
    if active_index > 0 && reverse {
        return Ok(());
    }
    let from_edge = active_index > 0
        || document
            .body()
            .is_some_and(|body| body.is_same_node(Some(&active)));
    let follows_active = |element: &Element| from_edge || precedes(&active, element, reverse);
    let mut gaps = SUBSCRIPTIONS.with_borrow(|subscriptions| {
        let mut gaps = Vec::new();
        for subscription in subscriptions {
            let Ok(window) = subscription.window.try_borrow() else {
                continue;
            };
            if !window.area.is_connected()
                || window.area.get_client_rects().length() == 0
                || window.area.closest("[inert]").ok().flatten().is_some()
            {
                continue;
            }
            if !window.document.is_same_node(Some(&document)) {
                continue;
            }
            let tree = window.owner.borrow();
            let Some(spec) = tree.windowed_rows(window.id) else {
                continue;
            };
            let rows = tree.mounted_windowed_rows(window.id);
            let ranges = match (rows.first(), rows.last()) {
                (Some(&(first, _)), Some(&(last, _))) => [0..first, last + 1..spec.count],
                _ => [0..spec.count, 0..0],
            };
            for (anchor, range) in [window.before.clone(), window.after.clone()]
                .into_iter()
                .zip(ranges)
            {
                if !range.is_empty() && follows_active(&anchor) {
                    gaps.push(Gap {
                        anchor,
                        window: Rc::clone(&subscription.window),
                        range,
                    });
                }
            }
        }
        gaps
    });
    if gaps.is_empty() {
        return Ok(());
    }

    // Off-window rows occupy their natural document order. Leave mounted
    // controls and the rest of the page to the browser's default action.
    let mounted = tab_stops(
        document.query_selector_all(TAB_CANDIDATES)?,
        Some(&active),
        reverse,
    );
    if active_index > 0
        && mounted.iter().any(|candidate| {
            candidate.tab_index() > active_index
                || (candidate.tab_index() == active_index && precedes(&active, candidate, false))
        })
    {
        return Ok(());
    }
    gaps.sort_by(|a, b| {
        if precedes(&a.anchor, &b.anchor, reverse) {
            std::cmp::Ordering::Less
        } else {
            std::cmp::Ordering::Greater
        }
    });
    for gap in gaps {
        if mounted.iter().any(|candidate| {
            candidate.tab_index() <= 0
                && follows_active(candidate)
                && precedes(candidate, &gap.anchor, reverse)
                && !candidate.is_same_node(Some(&active))
        }) {
            break;
        }
        let target = gap.tab_into(reverse)?;
        if let Some(target) = target {
            target.focus()?;
            event.prevent_default();
            break;
        }
    }
    Ok(())
}

fn refresh(window: &RefCell<Window>) {
    if let Err(error) = Retired::with_borrow(window, Window::update) {
        web_sys::console::error_1(&error);
    }
}

struct Window {
    id: NodeId,
    area: Element,
    rail: Element,
    before: Element,
    after: Element,
    document: Document,
    registry: WebRendererRegistry,
    owner: Rc<RefCell<AppTree>>,
    elements: HashMap<NodeId, MountedRow>,
}

impl Gap {
    fn tab_into(mut self, reverse: bool) -> Result<Option<web_sys::HtmlElement>, JsValue> {
        loop {
            let step = Retired::with_borrow(&self.window, |window, retired| {
                retired
                    .scope(&mut window.owner.borrow_mut())
                    .probe_windowed_focus_row(window.id, &mut self.range, reverse, |tree, row| {
                        window.row_has_stop(tree, row).unwrap_or_else(|error| {
                            web_sys::console::error_1(&error);
                            false
                        })
                    })
            });
            if let std::ops::ControlFlow::Break(index) = step {
                let Some(index) = index else { return Ok(None) };
                Retired::with_borrow(&self.window, |window, retired| {
                    window.mount_target(index, retired)
                })?;
                // Eviction handlers can refresh the collection and detach
                // the row. Resolve the live stop only after they have run.
                let window = self.window.borrow();
                if !window.area.is_connected() {
                    return Ok(None);
                }
                if let Some(target) = window.mounted_stop(index, reverse)? {
                    return Ok(Some(target));
                }
            }
        }
    }
}

impl Window {
    fn mount_target(&mut self, index: usize, retired: &mut Retired) -> Result<(), JsValue> {
        let area: &web_sys::HtmlElement = self.area.unchecked_ref();
        // A probe destructor may have changed or removed the collection.
        let Some(spec) = self.owner.borrow().windowed_rows(self.id) else {
            return Ok(());
        };
        if index >= spec.count || !self.area.is_connected() {
            return Ok(());
        }
        area.set_scroll_top(spec.row_top(index) as i32);
        self.update(retired)
    }

    fn mounted_stop(
        &self,
        index: usize,
        reverse: bool,
    ) -> Result<Option<web_sys::HtmlElement>, JsValue> {
        let tree = self.owner.borrow();
        if tree
            .windowed_rows(self.id)
            .is_none_or(|spec| index >= spec.count)
        {
            return Ok(None);
        }
        let row = tree
            .mounted_windowed_rows(self.id)
            .iter()
            .find_map(|&(key, id)| (key == index).then_some(id));
        if let Some(row) = row.and_then(|id| self.elements.get(&id)) {
            return row_tab_stop(&row.element, reverse);
        }
        Ok(None)
    }

    fn row_has_stop(&self, tree: &AppTree, id: NodeId) -> Result<bool, JsValue> {
        let (row, _listeners) = capture_listeners(|| {
            render_node(
                tree,
                id,
                &self.document,
                &self.registry,
                &self.owner,
                &mut Vec::new(),
            )
        });
        let row = row?;
        // Resolve host CSS on the probe without changing the scroll extent.
        let result = (|| {
            if row.query_selector(TAB_CANDIDATES)?.is_none() {
                return Ok(false);
            }
            row.set_attribute(
                "style",
                "position:absolute; inset-inline:0; top:0; overflow:clip",
            )?;
            self.rail.insert_before(&row, Some(&self.after))?;
            recheck_tabs_panel_focusability_after_mount(&row);
            Ok(row_tab_stop(&row, false)?.is_some())
        })();
        dispose_windowed_collections(&row);
        row.remove();
        result
    }

    fn update(&mut self, retired: &mut Retired) -> Result<(), JsValue> {
        if !self.area.is_connected() {
            return Ok(());
        }
        // Preserve the modal's row and trap until it releases focus, even
        // when a scroll or resize would otherwise evict it.
        if self.document.active_element().is_some_and(|active| {
            self.area.contains(Some(&active))
                && active.closest("[aria-modal=true]").ok().flatten().is_some()
        }) {
            return Ok(());
        }
        let Some(spec) = self.owner.borrow().windowed_rows(self.id) else {
            return Ok(());
        };
        let rail: &web_sys::HtmlElement = self.rail.unchecked_ref();
        rail.style()
            .set_property("height", &format!("{}px", spec.content_height()))?;
        let area: &web_sys::HtmlElement = self.area.unchecked_ref();
        let css = crate::utils::window()
            .get_computed_style(area)?
            .unwrap_or_else(|| area.style());
        let padding = |side: &str| -> f64 {
            css.get_property_value(side)
                .unwrap_or_default()
                .trim()
                .trim_end_matches("px")
                .parse()
                .unwrap_or_default()
        };
        let (range, _) = spec.window(
            f64::from(area.scroll_top()),
            f64::from(area.client_height()),
            padding("padding-top"),
            padding("padding-bottom"),
        );
        retired
            .scope(&mut self.owner.borrow_mut())
            .sync_windowed_rows(self.id, range)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let rows = self.owner.borrow().mounted_windowed_rows(self.id).to_vec();
        let active: std::collections::HashSet<_> = rows.iter().map(|(_, id)| *id).collect();
        let mut unmounted_listeners = Vec::new();
        self.elements.retain(|id, mounted| {
            if active.contains(id) {
                return true;
            }
            dispose_windowed_collections(&mounted.element);
            mounted.element.remove();
            unmounted_listeners.append(&mut mounted._listeners);
            false
        });
        if !unmounted_listeners.is_empty() {
            // Modal teardown may synchronously move focus. Release listeners
            // after the window borrow ends, as we do for retired tree actions.
            retired
                .scope(&mut self.owner.borrow_mut())
                .retire(unmounted_listeners);
        }

        let mut before = self.after.clone();
        let mut tables = Vec::new();
        // Keep surviving DOM nodes in place, including the browser's focus
        // and any live input state. Insert entering nodes in document order.
        let tree = self.owner.borrow();
        for (index, id) in rows.into_iter().rev() {
            let mounted = match self.elements.entry(id) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let (row, listeners) = capture_listeners(|| {
                        overlay::capture_subtree(&tree, &self.owner, id, || {
                            render_node(
                                &tree,
                                id,
                                &self.document,
                                &self.registry,
                                &self.owner,
                                &mut tables,
                            )
                        })
                    });
                    let row = row?;
                    let height = spec.row_height.get();
                    row.set_attribute("style", &format!(
                        "position:absolute; inset-inline:0; top:{}px; height:{height}px; overflow:clip",
                        spec.row_top(index)
                    ))?;
                    self.rail.insert_before(&row, Some(&before))?;
                    install_tabs_keydown(&self.document, &row)?;
                    recheck_tabs_panel_focusability_after_mount(&row);
                    entry.insert(MountedRow {
                        element: row,
                        _listeners: listeners,
                    })
                }
            };
            // Store an owned handle so the next insertion can borrow the map.
            before = mounted.element.clone();
        }
        for (id, table) in tables {
            observe_table_resize(&self.owner, id, &table, &self.document);
        }
        Ok(())
    }
}

fn row_tab_stop(row: &Element, reverse: bool) -> Result<Option<web_sys::HtmlElement>, JsValue> {
    Ok(
        tab_stops(row.query_selector_all(TAB_CANDIDATES)?, None, reverse)
            .into_iter()
            .next(),
    )
}
