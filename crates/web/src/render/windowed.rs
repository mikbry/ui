use super::*;

type DomListener = Box<dyn std::any::Any>;

struct MountedRow {
    element: Element,
    _listeners: Vec<DomListener>,
}

thread_local! {
    static ROW_LISTENERS: RefCell<Option<Vec<DomListener>>> = const { RefCell::new(None) };
}

/// Event handlers for lazy rows are released with their mounted DOM.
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

fn capture_listeners<T>(render: impl FnOnce() -> T) -> (T, Vec<DomListener>) {
    let previous = ROW_LISTENERS.with(|listeners| listeners.replace(Some(Vec::new())));
    let result = render();
    let captured = ROW_LISTENERS.with(|listeners| listeners.replace(previous));
    (result, captured.unwrap_or_default())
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

pub(crate) fn dispose_windowed_subscriptions(root: &Element) {
    SUBSCRIPTIONS.with_borrow_mut(|subscriptions| {
        subscriptions.retain(|subscription| !root.contains(Some(&subscription.area)));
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
        window.borrow_mut().update()?;
    }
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

    let update = Rc::new(RefCell::new(Window {
        id,
        area: area.clone(),
        rail,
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
                dispose_windowed_subscriptions(&area);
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

fn refresh(window: &RefCell<Window>) {
    if let Err(error) = window.borrow_mut().update() {
        web_sys::console::error_1(&error);
    }
}

struct Window {
    id: NodeId,
    area: Element,
    rail: Element,
    document: Document,
    registry: WebRendererRegistry,
    owner: Rc<RefCell<AppTree>>,
    elements: HashMap<NodeId, MountedRow>,
}

impl Window {
    fn update(&mut self) -> Result<(), JsValue> {
        if !self.area.is_connected() {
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
        self.owner
            .borrow_mut()
            .sync_windowed_rows(self.id, range)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let rows = self.owner.borrow().mounted_windowed_rows(self.id).to_vec();
        let active: std::collections::HashSet<_> = rows.iter().map(|(_, id)| *id).collect();
        self.elements.retain(|id, mounted| {
            if active.contains(id) {
                return true;
            }
            dispose_table_resize_subscriptions(&mounted.element);
            dispose_windowed_subscriptions(&mounted.element);
            mounted.element.remove();
            false
        });

        let mut before: Option<Element> = None;
        let mut tables = Vec::new();
        // Keep surviving DOM nodes in place, including the browser's focus
        // and any live input state. Insert entering nodes in document order.
        let tree = self.owner.borrow();
        for (index, id) in rows.into_iter().rev() {
            let mounted = match self.elements.entry(id) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let (row, listeners) = capture_listeners(|| {
                        render_node(
                            &tree,
                            id,
                            &self.document,
                            &self.registry,
                            &self.owner,
                            &mut tables,
                        )
                    });
                    let row = row?;
                    let height = spec.row_height.get();
                    row.set_attribute("style", &format!(
                        "position:absolute; inset-inline:0; top:{}px; height:{height}px; overflow:clip",
                        spec.row_top(index)
                    ))?;
                    self.rail
                        .insert_before(&row, before.as_ref().map(|el| el.as_ref()))?;
                    install_tabs_keydown(&self.document, &row)?;
                    recheck_tabs_panel_focusability_after_mount(&row);
                    entry.insert(MountedRow {
                        element: row,
                        _listeners: listeners,
                    })
                }
            };
            // Store an owned handle so the next insertion can borrow the map.
            before = Some(mounted.element.clone());
        }
        for (id, table) in tables {
            observe_table_resize(&self.owner, id, &table, &self.document);
        }
        Ok(())
    }
}
