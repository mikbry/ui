//! The elements of Tabs. Core makes the wrapper, list, triggers and panels
//! ordinary views; this is what a document needs beyond that.
use mikui_core::components::{
    tabs::{self, TabsPart},
    view_input::ViewEvent,
};
use mikui_runtime::{view_geometry::ElementAttributes, AppTree, NodeId};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use web_sys::{Document, Element, Event, HtmlElement, KeyboardEvent, MouseEvent};

use super::{view_input::Projection, windowed::listen_for_element};
pub(super) use tabs::part;

/// Whether a stylesheet alone draws this node, so that the sizes the tree has
/// for other renderers are not written inline.
pub(super) fn styled(tree: &AppTree, id: NodeId) -> bool {
    part(tree, id).is_some()
}

/// Whether `node` is the label or the icon of a trigger.
pub(super) fn in_trigger(tree: &AppTree, node: &mikui_runtime::Node) -> bool {
    node.parent
        .is_some_and(|parent| part(tree, parent) == Some(TabsPart::Trigger))
}

/// The class of a part's element: a hook for the stylesheet, then what the
/// caller asked for. Core's own layout tokens stay out, or a utility of theirs
/// could win over one of the caller's by its place in the page's stylesheet.
pub(super) fn class(tree: &AppTree, id: NodeId) -> Option<String> {
    let raw = tree.get(id)?.class.raw();
    let (hook, own) = match part(tree, id)? {
        TabsPart::Root => {
            let core = match tabs::read(tree, id)?.orientation {
                tabs::Orientation::Horizontal => "flex flex-col gap-2",
                tabs::Orientation::Vertical => "flex gap-2",
            };
            ("tabs", raw.strip_prefix(core).unwrap_or(raw))
        }
        TabsPart::List => ("tabs-list", ""),
        TabsPart::Trigger => ("tabs-trigger", ""),
        TabsPart::Panel if super::class_has_token(raw, "hidden") => ("", "hidden"),
        TabsPart::Panel => ("", ""),
    };
    Some(format!("{hook} {}", own.trim()).trim().to_owned())
}

/// Core's ids are unique within one tree; the tree's address, which a mount
/// keeps, tells two mounts of a page apart.
pub(super) fn attributes<'a>(
    tree: &AppTree,
    current: &[(&'a str, String)],
) -> Vec<(&'a str, String)> {
    let mount = std::ptr::from_ref(tree) as usize;
    current
        .iter()
        .map(|(name, value)| match *name {
            "id" | "aria-controls" | "aria-labelledby" => (*name, format!("{value}-{mount:x}")),
            _ => (*name, value.clone()),
        })
        .collect()
}

/// The id that the element of a trigger or a panel has.
fn dom_id(tree: &AppTree, id: NodeId) -> Option<String> {
    let current = &tree.presentation::<ElementAttributes>(id)?.0;
    attributes(tree, current)
        .into_iter()
        .find_map(|(name, value)| (name == "id").then_some(value))
}

/// The icon of a trigger is its `svg`, a child of the button itself.
pub(super) fn icon(
    document: &Document,
    node: &mikui_runtime::Node,
    icon: &mikui_runtime::IconProps,
) -> Result<Element, JsValue> {
    let svg = super::icon::build_svg(document, icon.size, &icon.image.to_document())?;
    if !node.class.raw().is_empty() {
        svg.set_attribute("class", node.class.raw())?;
    }
    Ok(svg)
}

/// The elements of the parts, in the order of the tree.
fn parts(tree: &AppTree, wrapper: NodeId, root: &Element) -> Vec<(NodeId, Element)> {
    let mut found = vec![(wrapper, root.clone())];
    let mut at = 0;
    // The wrapper's children, then the list's.
    while let Some((id, element)) = found.get(at).cloned() {
        at += 1;
        if !matches!(part(tree, id), Some(TabsPart::Root | TabsPart::List)) {
            continue;
        }
        let children = element.children();
        for (index, &child) in tree.get(id).iter().flat_map(|n| &n.children).enumerate() {
            found.extend(children.item(index as u32).map(|element| (child, element)));
        }
    }
    found
}

/// Write the classes, attributes and shown panel of every part.
pub(super) fn project(tree: &AppTree, wrapper: NodeId, root: &Element) -> Result<(), JsValue> {
    for (id, element) in parts(tree, wrapper, root) {
        if let Some(class) = class(tree, id) {
            if element.class_name() != class {
                element.set_class_name(&class);
            }
        }
        super::view_geometry::project(tree, id, &element)?;
        match part(tree, id) {
            Some(TabsPart::Panel) => {
                let hidden = tree.get(id).is_some_and(|node| node.resolved.hidden);
                if hidden || element.has_attribute("hidden") {
                    super::set_hidden_display(&element, hidden)?;
                }
            }
            // As the first render, so that a utility of the caller can win.
            Some(TabsPart::Root) => {
                let raw = tree.get(id).map_or("", |node| node.class.raw());
                if super::class_has_token(raw, "hidden") {
                    element.set_attribute("hidden", "")?;
                } else {
                    element.remove_attribute("hidden")?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// What a part holds, to know whether a run changed it. A comparison leaves
/// the revision of what it did not change, typed text included.
fn content(tree: &AppTree, id: NodeId) -> Content {
    let children = tree.get(id).into_iter().flat_map(|node| &node.children);
    children
        .map(|&child| (child, tree.subtree_revision(child)))
        .collect()
}

type Content = Vec<(NodeId, Option<u64>)>;

/// Where the focus was before a run.
enum Focus {
    Trigger {
        id: NodeId,
        label: String,
        /// How many tabs before it have the same label.
        nth: usize,
    },
    /// The places of the elements from a panel down to the focused one.
    Panel { panel: String, path: Vec<u32> },
}

/// What a mounted Tabs showed before a run.
pub(crate) struct Shown {
    /// The id and the content of each trigger and panel.
    content: Vec<(String, Content)>,
    focus: Option<Focus>,
}

pub(crate) fn shown(tree: &AppTree, wrapper: NodeId, root: &Element) -> Option<Shown> {
    let found = tabs::read(tree, wrapper)?;
    let parts = parts(tree, wrapper, root);
    let content = found
        .triggers
        .iter()
        .chain(found.panels.iter().flatten())
        .filter_map(|&id| Some((dom_id(tree, id)?, content(tree, id))))
        .collect();
    let focused = crate::live_update::focused_element(root);
    let focus = focused.and_then(|focused| {
        parts
            .iter()
            .find_map(|(id, element)| match part(tree, *id)? {
                TabsPart::Trigger if element.contains(Some(&focused)) => {
                    let at = found.triggers.iter().position(|trigger| trigger == id)?;
                    let label = found.labels[at].clone();
                    let nth = found.labels[..at].iter().filter(|&l| *l == label).count();
                    Some(Focus::Trigger {
                        id: *id,
                        label,
                        nth,
                    })
                }
                TabsPart::Panel if element.contains(Some(&focused)) => {
                    let mut path = Vec::new();
                    let mut at = focused.clone();
                    while at != *element {
                        let parent = at.parent_element()?;
                        let children = parent.children();
                        path.push(
                            (0..children.length())
                                .find(|&i| children.item(i).as_ref() == Some(&at))?,
                        );
                        at = parent;
                    }
                    path.reverse();
                    Some(Focus::Panel {
                        panel: element.id(),
                        path,
                    })
                }
                _ => None,
            })
    });
    Some(Shown { content, focus })
}

/// The triggers and panels that the run dropped or changed. The caller removes
/// them while it holds no borrow, as a removal can run a `blur` handler.
pub(crate) fn stale(
    tree: &AppTree,
    wrapper: NodeId,
    root: &Element,
    shown: &Shown,
) -> Vec<Element> {
    let Some(found) = tabs::read(tree, wrapper) else {
        return Vec::new();
    };
    let kept: Vec<String> = found
        .triggers
        .iter()
        .chain(found.panels.iter().flatten())
        .filter_map(|&id| {
            let dom = dom_id(tree, id)?;
            let now = content(tree, id);
            shown
                .content
                .iter()
                .any(|(old, held)| *old == dom && *held == now)
                .then_some(dom)
        })
        .collect();
    let Some(list) = root.first_element_child() else {
        return Vec::new();
    };
    super::element_children(&list)
        .into_iter()
        .chain(super::element_children(root).into_iter().skip(1))
        .filter(|element| !kept.contains(&element.id()))
        .collect()
}

/// Put `elements` into `parent` in this order. The one with the focus stays
/// where it is, and the others move around it.
fn place(parent: &Element, elements: &[Element]) -> Result<(), JsValue> {
    let focused = crate::live_update::focused_element(parent);
    let pivot = elements
        .iter()
        .position(|element| element.contains(focused.as_ref().map(AsRef::as_ref)))
        .unwrap_or(0);
    let Some(mut next) = elements.get(pivot).cloned() else {
        return Ok(());
    };
    let inside = |element: &Element| element.parent_element().as_ref() == Some(parent);
    if !inside(&next) {
        parent.append_child(&next)?;
    }
    let mut previous = next.clone();
    for element in elements[..pivot].iter().rev() {
        if !inside(element) || element.next_element_sibling().as_ref() != Some(&next) {
            parent.insert_before(element, Some(&next))?;
        }
        next = element.clone();
    }
    for element in &elements[pivot + 1..] {
        if previous.next_element_sibling().as_ref() != Some(element) {
            parent.insert_before(element, previous.next_sibling().as_ref())?;
        }
        previous = element.clone();
    }
    Ok(())
}

/// A part that a run added or changed, with what the first render gives its
/// content: overlays, and tables that follow their width.
fn render(
    tree: &AppTree,
    id: NodeId,
    document: &Document,
    owner: &Rc<RefCell<AppTree>>,
) -> Result<Element, JsValue> {
    super::windowed::render_scope(|| {
        super::overlay::capture_subtree(tree, owner, id, || {
            let registry = super::WebRendererRegistry::new();
            let mut tables = Vec::new();
            let element = super::render_node(tree, id, document, &registry, owner, &mut tables)?;
            for (id, table) in tables {
                super::observe_table_resize(owner, id, &table, document);
            }
            Ok(element)
        })
    })
}

/// Bring the mounted elements up to the tree after a run: add what is missing,
/// order, write, and give the focus back.
pub(crate) fn follow(
    tree: &AppTree,
    wrapper: NodeId,
    root: &Element,
    owner: &Rc<RefCell<AppTree>>,
    shown: &Shown,
) -> Result<(), JsValue> {
    let (Some(found), Some(document), Some(list)) = (
        tabs::read(tree, wrapper),
        root.owner_document(),
        root.first_element_child(),
    ) else {
        return Ok(());
    };
    let children = |parent: &Element, ids: &[NodeId]| -> Result<Vec<Element>, JsValue> {
        let present = super::element_children(parent);
        ids.iter()
            .map(|&id| {
                let dom = dom_id(tree, id);
                match present.iter().find(|el| Some(el.id()) == dom) {
                    Some(element) => Ok(element.clone()),
                    None => render(tree, id, &document, owner),
                }
            })
            .collect()
    };
    place(&list, &children(&list, &found.triggers)?)?;
    let panels: Vec<NodeId> = found.panels.iter().flatten().copied().collect();
    let mut inner = vec![list.clone()];
    inner.extend(children(root, &panels)?);
    place(root, &inner)?;
    project(tree, wrapper, root)?;
    let target = match &shown.focus {
        None => None,
        Some(Focus::Trigger { id, label, nth }) => {
            let at = found
                .triggers
                .iter()
                .zip(&found.labels)
                .position(|(trigger, now)| trigger == id && now == label)
                .or_else(|| {
                    let same = found.labels.iter().enumerate().filter(|(_, l)| *l == label);
                    same.map(|(at, _)| at).nth(*nth)
                })
                .or_else(|| found.triggers.iter().position(|trigger| trigger == id))
                .or(found.tab_stop);
            at.and_then(|at| list.children().item(at as u32))
        }
        Some(Focus::Panel { panel, path }) => super::element_children(root)
            .into_iter()
            .find(|element| element.id() == *panel)
            .and_then(|panel| path.iter().try_fold(panel, |at, &i| at.children().item(i))),
    };
    if let Some(element) = target.and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        // The tree is borrowed, so this focus is not reported back.
        if crate::live_update::focused_element(&element).as_ref() != Some(element.as_ref()) {
            element.focus()?;
        }
    }
    Ok(())
}

/// The trigger that an event of the list is for.
fn trigger_at(projection: &Projection, list: &Element, event: &Event) -> Option<(NodeId, Element)> {
    let mut at = event.target()?.dyn_into::<Element>().ok()?;
    while at.parent_element().as_ref() != Some(list) {
        at = at.parent_element()?;
    }
    let tree = projection.owner.try_borrow().ok()?;
    let found = tabs::read(&tree, projection.id)?;
    let id = found
        .triggers
        .into_iter()
        .find(|&id| dom_id(&tree, id) == Some(at.id()))?;
    Some((id, at))
}

/// Input, heard on the list, so that triggers can come and go.
pub(super) fn wire(projection: &Rc<Projection>) -> Result<(), JsValue> {
    let Some(list) = projection.root.first_element_child() else {
        return Ok(());
    };
    for kind in ["click", "keydown", "keyup", "focus", "mousedown"] {
        let p = projection.clone();
        let inside = list.clone();
        let listener = Closure::<dyn FnMut(Event)>::new(move |event: Event| {
            let Some((id, trigger)) = trigger_at(&p, &inside, &event) else {
                return;
            };
            let own = event.target().as_ref() == Some(trigger.as_ref());
            let disabled = super::view_input::is_disabled(&trigger);
            match kind {
                // A disabled tab holds the focus and does no more.
                "click" if !disabled => {
                    p.change(ViewEvent::Activate(id));
                }
                "keydown" if own => {
                    if let Some(key) = event.dyn_ref::<KeyboardEvent>() {
                        super::view_input::on_key(&p, id, key);
                    }
                }
                // Some browsers click a button when Space comes up, whatever
                // became of its keydown.
                "keyup" if own => {
                    if event
                        .dyn_ref::<KeyboardEvent>()
                        .is_some_and(|key| key.key() == " ")
                    {
                        event.prevent_default();
                    }
                }
                // Focus can move during an update.
                "focus" if own && p.owner.try_borrow_mut().is_ok() => {
                    p.change(ViewEvent::Focus(id));
                }
                // Before the focus that the press gives: it chooses nothing.
                "mousedown"
                    if !disabled
                        && event
                            .dyn_ref::<MouseEvent>()
                            .is_some_and(|press| press.button() != 0) =>
                {
                    p.change(ViewEvent::SecondaryPress(id));
                }
                // A press on a disabled tab leaves the focus on no element.
                "mousedown" if disabled && event.dyn_ref::<MouseEvent>().is_some() => {
                    event.prevent_default();
                    if let Some(focused) = crate::live_update::focused_element(&trigger)
                        .and_then(|at| at.dyn_into::<HtmlElement>().ok())
                    {
                        let _ = focused.blur();
                    }
                }
                _ => {}
            }
        });
        // `focus` does not bubble.
        listen_for_element(&projection.root, &list, kind, kind == "focus", listener)?;
    }
    Ok(())
}
