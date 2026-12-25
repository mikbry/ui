//! Views: functions of state that run again (ADR 0026).
//!
//! A view is an owner of the engine with a function. A run builds a spare tree
//! and a record of the states declared, the states read and the components
//! placed. The record counts only once the comparison has applied the tree.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::marker::PhantomData;
use std::panic::Location;
use std::pin::Pin;
use std::rc::Rc;

use mikui_runtime::reconcile::{
    path_below, reconcile_checked, reconcile_node_checked, same_kind, Matches, NodeKey,
    ReconcileError, Step,
};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind, StyleClass};

use crate::application::RunningWindow;
use crate::components::{
    Component, DirectionProvider, LowerToTree, LoweringRegistry, ScrollArea, View,
};
use crate::state::engine::{access, contain, current, discard, Inner, Key};
use crate::state::resource::{self, Declared};
use crate::state::{expect, Resource, Scope, State, StateError, Task};

/// How many errors a window keeps for the application to take.
const ERRORS_KEPT: usize = 64;

pub(crate) type Build = Rc<dyn Fn(Cx) -> Box<dyn Component>>;
/// What tells apart the places of one owner.
#[derive(Clone, PartialEq, Eq, Hash)]
enum PlaceId {
    /// Where a component is in the output, and its key.
    Component(Vec<Step>, NodeKey),
    /// A row of `Table::rows`: the line of the call, which call from that line
    /// it was in the run, and its key. It is built before its table has a place
    /// in the output.
    Row(Call, NodeKey),
}

/// A call of `Table::rows` in a run: its line, and how many calls from that
/// line came before it.
type Call = (&'static Location<'static>, usize);

mod rows;
pub(crate) use rows::TableRows;

/// What a view function is given to declare states, resources and components.
///
/// It is `Copy`, so handlers may keep it to start tasks. It stays on the
/// interface thread. [`state`](Self::state),
/// [`resource`](Self::resource) and [`component`](Self::component) are for the
/// run of the view it was given to.
#[derive(Clone, Copy)]
pub struct Cx {
    application: u64,
    view: Key,
    local: PhantomData<*const ()>,
}

impl std::fmt::Debug for Cx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Cx").field(&self.scope()).finish()
    }
}

/// Why a view or a component did not do what it was asked to. A window keeps
/// these until [`RunningWindow::take_errors`] takes them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ViewError {
    /// Its function, one of its handlers or code of it that a comparison calls
    /// panicked, and it has ended. If the run it panicked in was discarded,
    /// which is reported too, it goes on as the run before left it.
    #[error("{component} panicked: {message}")]
    Panicked { component: String, message: String },
    /// A run was not applied. The screen is as the run before left it.
    #[error("a run of {component} was discarded: {reason}")]
    Discarded { component: String, reason: String },
    /// A run started or cancelled work, or made or closed an owner, which was
    /// refused.
    #[error(
        "{component} started or cancelled work, or made or closed an owner, while it ran; do that \
         in a handler or a task, load data with `cx.resource`, and give a part its own place with \
         `cx.component`"
    )]
    Refused { component: String },
}

/// What is kept of the last applied run of a view.
#[derive(Clone)]
pub(crate) struct ViewData {
    /// `None` for a row, which never runs without its table.
    build: Option<Build>,
    /// The view that placed it; `None` for a window's main view.
    parent: Option<Key>,
    /// The key of a component's place, which its live node has.
    key: Option<NodeKey>,
    /// The live node of a component.
    node: Option<NodeId>,
    /// Whether it can run without the view that placed it.
    alone: bool,
    applied: bool,
    states: Vec<(Key, TypeId)>,
    pub(crate) reads: BTreeSet<Key>,
    places: HashMap<PlaceId, Key>,
    /// Which table each call of `Table::rows` was made for.
    tables: HashMap<Call, usize>,
    label: Rc<str>,
}

/// A view that is running.
struct Frame {
    view: Key,
    /// The record of this run.
    next: ViewData,
    old: Option<ViewData>,
    /// The spare node under which the output is lowered.
    base: NodeId,
    /// How many children `base` had when it started.
    start: usize,
    /// How many components were being lowered when it started.
    depth: usize,
    /// The spare node of a component's output, or of a row.
    root: Option<NodeId>,
    /// Whether it is a row of `Table::rows`.
    row: bool,
    /// How often each line has called `Table::rows`.
    calls: HashMap<&'static Location<'static>, usize>,
}

impl Frame {
    fn new(view: Key, data: &ViewData, applied: bool, base: NodeId, start: usize) -> Self {
        Self {
            view,
            next: ViewData {
                alone: true,
                applied: true,
                states: Vec::new(),
                reads: BTreeSet::new(),
                places: HashMap::new(),
                tables: HashMap::new(),
                ..data.clone()
            },
            old: applied.then(|| data.clone()),
            base,
            start,
            depth: lowering_depth(),
            root: None,
            row: false,
            calls: HashMap::new(),
        }
    }
}

/// The run of one view, with those of the components inside it.
#[derive(Default)]
pub(crate) struct Run {
    frames: Vec<Frame>,
    done: Vec<Frame>,
    /// Rows that are built and not yet lowered, with their places.
    suspended: HashMap<Key, (PlaceId, Frame)>,
    /// Owners that are not to be kept, because their table has moved.
    forget: HashSet<Key>,
    /// Every view whose function was called, whatever came of it.
    built: Vec<Key>,
    /// Those opened inside the run, to look them up.
    opened: HashSet<Key>,
    /// Closed or freed again when the run is discarded.
    made_states: Vec<Key>,
    made_views: Vec<Key>,
    /// Those of a view that is not applied are dropped once the run is over.
    resources: Vec<Declared>,
    /// The slots of those that start.
    starting: HashSet<Key>,
    /// The views that have read each state in this run.
    readers: HashMap<Key, Vec<Key>>,
    /// Owners of rows that came from another call for the same table.
    taken: HashSet<Key>,
    /// Why the run cannot be applied.
    failure: Option<ViewError>,
    reports: Vec<ViewError>,
    /// Refused futures, dropped once the run is over.
    refused: Vec<Pin<Box<dyn Future<Output = ()>>>>,
    /// Frames that count for nothing, until [`drop_frames`] drops them.
    dropped: Vec<Frame>,
}

impl Run {
    fn label(&self) -> String {
        let frame = self.frames.last();
        frame.map_or_else(String::new, |frame| frame.next.label.to_string())
    }

    fn fail(&mut self, reason: impl Into<String>) {
        let component = self.label();
        self.failure.get_or_insert(ViewError::Discarded {
            component,
            reason: reason.into(),
        });
    }

    pub(crate) fn record_read(&mut self, state: Key) {
        if let Some(frame) = self.frames.last_mut() {
            if frame.next.reads.insert(state) {
                self.readers.entry(state).or_default().push(frame.view);
            }
        }
    }

    /// Whether this run gave `resource` its first key or a new one.
    pub(crate) fn starts(&self, resource: Key) -> bool {
        self.starting.contains(&resource)
    }

    /// Note that work was started or cancelled during the run.
    pub(crate) fn refuse(&mut self, future: Option<Pin<Box<dyn Future<Output = ()>>>>) {
        let component = self.label();
        self.reports.push(ViewError::Refused { component });
        self.refused.extend(future);
    }

    /// A frame for what the top frame has at `id`: with the owner it had there
    /// in the last applied run, or a new one. The caller puts it on the stack.
    #[allow(clippy::too_many_arguments)]
    fn open(
        &mut self,
        engine: &Inner,
        id: &PlaceId,
        build: Option<Build>,
        key: Option<NodeKey>,
        label: String,
        base: NodeId,
        start: usize,
    ) -> Option<Frame> {
        let top = self.frames.last()?;
        let parent = top.view;
        let kept = top.old.as_ref().and_then(|old| old.places.get(id));
        let kept = kept
            .copied()
            .filter(|view| engine.has_owner(*view) && !self.forget.contains(view))
            .filter(|view| !self.taken.contains(view));
        let view = match kept {
            Some(view) => view,
            None => {
                // Its owner is open, as it is running.
                let view = engine.child(parent)?;
                self.made_views.push(view);
                view
            }
        };
        let old = engine.core.borrow().views.get(&view).cloned();
        let data = ViewData {
            build,
            parent: Some(parent),
            key,
            node: old.as_ref().and_then(|old| old.node),
            alone: true,
            applied: old.is_some(),
            states: Vec::new(),
            reads: BTreeSet::new(),
            places: HashMap::new(),
            tables: HashMap::new(),
            label: label.into(),
        };
        let mut frame = Frame::new(view, &data, false, base, start);
        frame.old = old;
        self.built.push(view);
        self.opened.insert(view);
        Some(frame)
    }

    /// The frame at `at` has given `root`.
    fn leave(&mut self, at: usize, root: NodeId) {
        if let Some(mut frame) = self.finish(at) {
            frame.root = Some(root);
            self.done.push(frame);
        }
    }

    /// The frame at `at` panicked, when `done` frames were finished. It and
    /// what is inside it end, and nothing else does.
    fn panicked(&mut self, at: usize, done: usize, message: String) {
        self.drop_above(at);
        self.dropped.extend(self.done.drain(done..));
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.reports.push(ViewError::Panicked {
            component: frame.next.label.to_string(),
            message,
        });
        if let Some(top) = self.frames.last_mut() {
            top.next.places.retain(|_, &mut other| other != frame.view);
        }
        self.dropped.push(frame);
    }

    /// Leave no frame above the one at `at`.
    fn drop_above(&mut self, at: usize) {
        let above = (at + 1).min(self.frames.len());
        self.dropped.extend(self.frames.drain(above..));
    }

    /// Finish the frames from `at` on; only the last one is returned.
    fn finish(&mut self, at: usize) -> Option<Frame> {
        self.drop_above(at);
        let frame = self.frames.pop()?;
        let declared = |data: &ViewData| data.states.len();
        if frame
            .old
            .as_ref()
            .is_some_and(|old| declared(old) != declared(&frame.next))
        {
            let component = frame.next.label.to_string();
            self.failure.get_or_insert(order_changed(component));
        }
        Some(frame)
    }
}

fn order_changed(component: String) -> ViewError {
    ViewError::Discarded {
        component,
        reason: "the calls of `cx.state` and `cx.resource` differ from the last run; they must \
                 not depend on a condition or a loop"
            .into(),
    }
}

thread_local! {
    /// The types of the components being lowered, outermost first.
    static LOWERING: RefCell<Vec<TypeId>> = const { RefCell::new(Vec::new()) };
}

pub(crate) struct Lowering;

impl Drop for Lowering {
    fn drop(&mut self) {
        let _ = LOWERING.try_with(|types| types.borrow_mut().pop());
    }
}

/// Note that a component of this type is lowered until the guard is dropped.
pub(crate) fn lowering(component: TypeId) -> Lowering {
    let _ = LOWERING.try_with(|types| types.borrow_mut().push(component));
    Lowering
}

fn lowering_depth() -> usize {
    LOWERING.with(|types| types.borrow().len())
}

/// Whether every component lowered since `depth` leaves what is inside it as
/// it was lowered, so that a part of it can run again alone.
fn leaves_children_since(depth: usize) -> bool {
    let safe = [
        TypeId::of::<View>(),
        TypeId::of::<ScrollArea>(),
        TypeId::of::<DirectionProvider>(),
        TypeId::of::<Placed>(),
    ];
    LOWERING.with(|types| types.borrow().iter().skip(depth).all(|t| safe.contains(t)))
}

/// Drop the frames that count for nothing. What they hold is the
/// application's, so no borrow is held; the run goes on meanwhile, so that a
/// destructor can no more close an owner than the view can.
fn drop_frames(engine: &Inner) {
    let mut run = engine.run.borrow_mut();
    let frames = run.as_mut().map(|run| std::mem::take(&mut run.dropped));
    drop(run);
    frames.into_iter().flatten().for_each(discard);
}

/// Run application code for the top frame. A panic ends that frame and gives
/// nothing; otherwise this also gives where the frame is, to leave it.
fn within<R>(engine: &Inner, code: impl FnOnce() -> R) -> Option<(usize, R)> {
    let (at, done) = {
        let run = engine.run.borrow();
        let run = run.as_ref().expect("running");
        (run.frames.len() - 1, run.done.len())
    };
    match contain(code) {
        Ok(value) => Some((at, value)),
        Err(message) => {
            if let Some(run) = engine.run.borrow_mut().as_mut() {
                run.panicked(at, done, message);
            }
            drop_frames(engine);
            None
        }
    }
}

impl Cx {
    fn new(application: u64, view: Key) -> Self {
        Self {
            application,
            view,
            local: PhantomData,
        }
    }

    /// The owner of this view or component.
    pub fn scope(self) -> Scope {
        Scope::new(self.application, self.view)
    }

    #[track_caller]
    fn running(self) -> Rc<Inner> {
        let engine = expect(access(self.application));
        let ours = engine.run.borrow().as_ref().is_some_and(|run| {
            run.frames
                .last()
                .is_some_and(|frame| frame.view == self.view)
        });
        if !ours {
            expect::<()>(Err(StateError::OutsideViewRun));
        }
        engine
    }

    /// Take the next place among the states and resources of this view. Gives
    /// the place, and what the last run declared there.
    fn declare(self, engine: &Inner, kind: TypeId) -> (usize, Option<Key>) {
        let mut run = engine.run.borrow_mut();
        let run = run.as_mut().expect("running");
        let frame = run.frames.last_mut().expect("running");
        let index = frame.next.states.len();
        let old = frame.old.as_ref().map(|old| old.states.get(index).copied());
        let kept = match old {
            Some(Some((state, old))) if old == kind => Some(state),
            _ => None,
        };
        let changed = old.is_some() && kept.is_none();
        frame.next.states.push((kept.unwrap_or(Key::NONE), kind));
        if changed {
            let component = frame.next.label.to_string();
            run.failure.get_or_insert(order_changed(component));
        }
        (index, kept)
    }

    /// Note the slot that was made for the place `index`.
    fn made(run: &mut Run, index: usize, slot: Key) {
        run.made_states.push(slot);
        if let Some(frame) = run.frames.last_mut() {
            frame.next.states[index].0 = slot;
        }
    }

    /// A state of this view or component. `value` gives it on the first run;
    /// later runs get the same state. States and resources are told apart by
    /// the order of these calls, which must not depend on a condition or a loop.
    ///
    /// # Panics
    ///
    /// Outside a run of this `Cx`.
    #[track_caller]
    pub fn state<T: 'static>(self, value: impl FnOnce() -> T) -> State<T> {
        let engine = self.running();
        let (index, kept) = self.declare(&engine, TypeId::of::<T>());
        if let Some(state) = kept {
            return State::from_parts(self.application, state);
        }
        // Application code, so no borrow is held.
        let value = value();
        let state = expect(State::insert(&engine, self.view, value));
        if let Some(run) = engine.run.borrow_mut().as_mut() {
            Self::made(run, index, state.key());
        }
        state
    }

    /// Data that this view or component loads by itself. [`resource_for`] with
    /// a key that never changes.
    ///
    /// # Panics
    ///
    /// Outside a run of this `Cx`.
    ///
    /// [`resource_for`]: Self::resource_for
    #[track_caller]
    pub fn resource<T, E, F>(self, load: impl Fn() -> F + 'static) -> Resource<T, E>
    where
        T: 'static,
        E: 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        self.resource_for((), move |()| load())
    }

    /// Data that this view or component loads by itself, and again when `key`
    /// changes. `load` is called as a task of this owner once the run is
    /// applied, so a discarded run loads nothing.
    ///
    /// A run that gives a new key reads the resource as loading, without the
    /// old value and error. The request for the old key is cancelled, and its
    /// result never shows. [`Resource::reload`] keeps the value.
    ///
    /// It is for reading: its work may be cancelled or repeated. Resources and
    /// states are told apart by the order of the calls that declare them, which
    /// must not depend on a condition or a loop.
    ///
    /// # Panics
    ///
    /// Outside a run of this `Cx`.
    #[track_caller]
    pub fn resource_for<K, T, E, F>(self, key: K, load: impl Fn(K) -> F + 'static) -> Resource<T, E>
    where
        K: Clone + Eq + 'static,
        T: 'static,
        E: 'static,
        F: Future<Output = Result<T, E>> + 'static,
    {
        let engine = self.running();
        let kind = TypeId::of::<resource::Kind<K, T, E>>();
        let (index, kept) = self.declare(&engine, kind);
        // Compares the keys, which is application code, so no borrow is held.
        let declared = resource::declare(&engine, self.view, kept, key, load);
        let (resource, mut declared) = expect(declared);
        if let Some(run) = engine.run.borrow_mut().as_mut() {
            if kept.is_none() {
                Self::made(run, index, declared.slot);
            }
            let early = run.readers.get(&declared.slot).into_iter().flatten();
            declared.early = early.copied().collect();
            if declared.starts {
                run.starting.insert(declared.slot);
            }
            run.resources.push(declared);
        }
        resource
    }

    /// A component with a place of its own, told apart from its siblings by
    /// `key`. Its states and tasks, and the focus and scroll position inside
    /// it, move with the key and are freed when it goes.
    ///
    /// It lowers to exactly one node, which the key names. Put a [`View`]
    /// around several.
    ///
    /// # Panics
    ///
    /// Outside a run of this `Cx`.
    #[track_caller]
    pub fn component<C: Component>(
        self,
        key: impl Into<NodeKey>,
        component: impl Fn(Cx) -> C + 'static,
    ) -> impl Component {
        self.running();
        Placed {
            key: key.into(),
            origin: crate::origin::Origin::caller(),
            owner: self,
            build: Rc::new(move |cx| Box::new(component(cx))),
        }
    }

    /// [`Scope::spawn`] for this owner. Not while the view runs.
    pub fn spawn(self, future: impl Future<Output = ()> + 'static) -> Task {
        self.scope().spawn(future)
    }

    /// [`Scope::spawn_named`] for this owner. Not while the view runs.
    pub fn spawn_named(
        self,
        name: impl Into<String>,
        future: impl Future<Output = ()> + 'static,
    ) -> Task {
        self.scope().spawn_named(name, future)
    }
}

/// What [`Cx::component`] returns.
pub(crate) struct Placed {
    key: NodeKey,
    owner: Cx,
    build: Build,
    pub(crate) origin: crate::origin::Origin,
}

impl Component for Placed {}

/// The key of a component that has a place of its own. A container that puts
/// each child in a node of its own gives that node the key before it lowers
/// the child.
pub(crate) fn place_key(component: &dyn Component) -> Option<NodeKey> {
    let component: &dyn Any = component;
    component
        .downcast_ref::<Placed>()
        .map(|placed| placed.key.clone())
}

fn outside_its_run() -> ClassParseError {
    ClassParseError::UnknownToken("<a component of `cx.component` outside its run>".into())
}

/// What stands where a component has no output.
fn placeholder(
    tree: &mut AppTree,
    parent: NodeId,
    key: NodeKey,
) -> Result<NodeId, ClassParseError> {
    let id = tree.push_view(parent, "hidden")?;
    tree.set_key(id, key);
    Ok(id)
}

/// Whether `root` is all that was built under `parent` after its first `start`
/// children.
fn is_only_root(tree: &AppTree, parent: NodeId, start: usize, root: NodeId) -> bool {
    let children = tree.get(parent).map(|node| node.children.get(start..));
    children.flatten() == Some(&[root])
}

/// Rows are matched by the key of one node, so another root would stay behind
/// when its row moves.
const ONE_ROOT: &str =
    "a component with a key lowers to exactly one root; put a `View` around several";

impl Placed {
    /// Start the run of this component, or say why there is none.
    fn enter(&self, engine: &Inner, tree: &AppTree, parent: NodeId) -> Option<Result<Key, ()>> {
        let mut run = engine.run.borrow_mut();
        let run = run.as_mut()?;
        let top = run.frames.last()?;
        if top.view != self.owner.view {
            return None;
        }
        if parent == top.base && top.next.parent.is_some() {
            run.fail(
                "a component cannot be the whole output of another one; put a `View` around it",
            );
            return Some(Err(()));
        }
        let path = path_below(tree, parent, top.base, top.start);
        let at: Vec<_> = path.iter().map(Step::to_string).collect();
        let at = match at.as_slice() {
            [] => String::new(),
            at => format!(" at {}", at.join("/")),
        };
        let label = format!("component {}{at} in {}", self.key, top.next.label);
        let id = PlaceId::Component(path, self.key.clone());
        if top.next.places.contains_key(&id) {
            run.fail(format!("two components under one parent have {}", self.key));
            return Some(Err(()));
        }
        let alone = top.next.alone && leaves_children_since(top.depth);
        let build = Some(Rc::clone(&self.build));
        let key = Some(self.key.clone());
        let start = tree.built_mark(parent).0;
        let mut frame = run.open(engine, &id, build, key, label, parent, start)?;
        frame.next.alone = alone;
        let view = frame.view;
        run.frames.last_mut()?.next.places.insert(id, view);
        run.frames.push(frame);
        Some(Ok(view))
    }
}

impl LowerToTree for Placed {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let engine = access(self.owner.application).map_err(|_| outside_its_run())?;
        let view = match self.enter(&engine, tree, parent) {
            Some(Ok(view)) => view,
            // The run is discarded, but lowering goes on.
            Some(Err(())) => return placeholder(tree, parent, self.key.clone()),
            None => return Err(outside_its_run()),
        };
        let mark = tree.built_mark(parent);
        let cx = Cx::new(self.owner.application, view);
        let lowered = within(&engine, || {
            let component = (self.build)(cx);
            registry.lower_boxed(component, tree, parent)
        });
        match lowered {
            Some((at, Ok(root))) => {
                if let Some(run) = engine.run.borrow_mut().as_mut() {
                    if !is_only_root(tree, parent, mark.0, root) {
                        run.fail(ONE_ROOT);
                    }
                    run.leave(at, root);
                }
                drop_frames(&engine);
                tree.set_key(root, self.key.clone());
                Ok(root)
            }
            Some((_, Err(error))) => Err(error),
            None => {
                tree.discard_built(parent, mark);
                placeholder(tree, parent, self.key.clone())
            }
        }
    }
}

/// The view, component or row whose run is lowering, if one is.
pub(crate) fn running_view() -> Option<Scope> {
    let engine = current()?;
    let run = engine.run.try_borrow().ok()?;
    let view = run.as_ref()?.frames.last()?.view;
    Some(Scope::new(engine.id, view))
}

/// Ask for another run of a view. A state write does the same for each view
/// that read it. A closed view, or one of another application, is refused.
pub(crate) fn request_run(view: Scope) -> bool {
    access(view.application()).is_ok_and(|engine| engine.request(view.key()))
}

/// The record of a window's main view, before its first run.
pub(crate) fn declare_main(engine: &Inner, window: Scope, build: Build) -> Key {
    let view = window.child().key();
    let data = ViewData {
        build: Some(build),
        parent: None,
        key: None,
        node: None,
        alone: true,
        applied: false,
        states: Vec::new(),
        reads: BTreeSet::new(),
        places: HashMap::new(),
        tables: HashMap::new(),
        label: "the main view".into(),
    };
    engine.core.borrow_mut().views.insert(view, data);
    view
}

pub(crate) fn report(errors: &mut Vec<ViewError>, error: ViewError) {
    if errors.len() == ERRORS_KEPT {
        errors.remove(0);
    }
    errors.push(error);
}

/// End views: their nodes go and their owners close, in the order given.
/// `retired` is dropped by the caller.
fn end(engine: &Inner, tree: &mut AppTree, views: &[Key], retired: &mut Retired) {
    let mut gone = Vec::new();
    // The ones that go from each view above them.
    let mut places: HashMap<Key, HashSet<Key>> = HashMap::new();
    for &view in views {
        let core = engine.core.borrow();
        let Some(data) = core.views.get(&view) else {
            continue;
        };
        match data.parent {
            None => gone.extend(tree.get(tree.root()).into_iter().flat_map(|r| &r.children)),
            Some(parent) => {
                gone.extend(data.node);
                places.entry(parent).or_default().insert(view);
            }
        }
    }
    let mut live = retired.scope(tree);
    // A header checkbox counts the rows below it, so each table is synced,
    // once, when its rows are gone.
    let table_above = |&node: &NodeId| {
        std::iter::successors(live.get(node), |node| live.get(node.parent?))
            .skip(1)
            .find(|node| matches!(node.kind, NodeKind::Table(_)))
            .map(|node| node.id)
    };
    let mut seen = HashSet::new();
    let tables: Vec<_> = gone.iter().filter_map(table_above).collect();
    live.remove_nodes(&gone);
    for table in tables.into_iter().filter(|&table| seen.insert(table)) {
        if live.get(table).is_some() {
            crate::components::checkbox::sync_table_selection(&mut live, table);
        }
    }
    drop(live);
    for (parent, ended) in places {
        if let Some(data) = engine.core.borrow_mut().views.get_mut(&parent) {
            data.places.retain(|_, other| !ended.contains(other));
        }
    }
    for &view in views {
        engine.close_owner(view);
    }
}

/// The views that a run has built, and why it was discarded, if it was.
type Ran = (Vec<Key>, Result<(), ViewError>);

/// Run one view and apply what it gives to `tree`. Returns the views that were
/// built, and an error when the run was discarded. Panics and refused calls go
/// to `errors`.
pub(crate) fn run_view(
    engine: &Inner,
    registry: &LoweringRegistry,
    tree: &mut AppTree,
    view: Key,
    errors: &mut Vec<ViewError>,
) -> Ran {
    let mut forget = HashSet::new();
    loop {
        match attempt(engine, registry, tree, view, errors, forget) {
            Ok(done) => return done,
            Err(moved) => forget = moved,
        }
    }
}

/// One build of a view. `Err` asks for another one, without the owners it
/// names, which only the first build does.
fn attempt(
    engine: &Inner,
    registry: &LoweringRegistry,
    tree: &mut AppTree,
    view: Key,
    errors: &mut Vec<ViewError>,
    forget: HashSet<Key>,
) -> Result<Ran, HashSet<Key>> {
    let Some(data) = engine.core.borrow().views.get(&view).cloned() else {
        return Ok((Vec::new(), Ok(())));
    };
    // Every view that is asked to run has one.
    let Some(build) = data.build.clone() else {
        return Ok((Vec::new(), Ok(())));
    };
    let again = !forget.is_empty();
    let mut spare = AppTree::new();
    let mut retired = Retired::default();
    let root = spare.root();
    // A component may read the direction above it while it is lowered. Only a
    // View holds one, so a part that runs alone is lowered under a View.
    let above = data.node.and_then(|node| tree.get(node)?.parent);
    let base = match above {
        Some(above) => {
            let base = spare.push_view_unchecked(root, StyleClass::default());
            spare.set_direction(base, Some(tree.direction(above)));
            base
        }
        None => root,
    };
    let frame = Frame::new(view, &data, data.applied, base, 0);
    *engine.run.borrow_mut() = Some(Run {
        frames: vec![frame],
        built: vec![view],
        forget,
        ..Run::default()
    });
    let cx = Cx::new(engine.id, view);
    let lowered = contain(|| {
        let mut spare = retired.scope(&mut spare);
        let component = build(cx);
        registry.lower_boxed(component, &mut spare, base)
    });
    // From here on nothing is "in a run".
    let mut run = engine.run.borrow_mut().take().expect("running");
    let mut result = Ok(());
    match lowered {
        Err(message) => {
            report(
                errors,
                ViewError::Panicked {
                    component: data.label.to_string(),
                    message,
                },
            );
            abandon(engine, &run);
            end(engine, tree, &[view], &mut retired);
            discard(spare);
        }
        Ok(lowered) => {
            let place = data.parent.is_some();
            if (lowered.as_ref()).is_ok_and(|&one| place && !is_only_root(&spare, base, 0, one)) {
                run.fail(ONE_ROOT);
            }
            let main = run.finish(0).expect("the view's frame");
            let applied = match (run.failure.take(), lowered) {
                (Some(failure), _) => {
                    // Its values are the application's, as after a panic.
                    discard(spare);
                    Err(Unapplied::Discarded(failure))
                }
                (None, Err(error)) => {
                    discard(spare);
                    Err(Unapplied::Discarded(ViewError::Discarded {
                        component: data.label.to_string(),
                        reason: error.to_string(),
                    }))
                }
                (None, Ok(output)) => {
                    apply(engine, tree, spare, output, main, &mut run, &mut retired)
                }
            };
            result = match applied {
                Ok(()) => Ok(()),
                // What this build reported counts for nothing.
                Err(Unapplied::Moved(moved)) if !again => {
                    abandon(engine, &run);
                    discard(run);
                    discard(data);
                    discard(retired);
                    return Err(moved);
                }
                Err(unapplied) => {
                    abandon(engine, &run);
                    Err(match unapplied {
                        Unapplied::Discarded(error) => error,
                        Unapplied::Moved(_) => ViewError::Discarded {
                            component: data.label.to_string(),
                            reason: "a table moved again while it was built again".into(),
                        },
                    })
                }
            };
        }
    }
    for error in run.reports.drain(..) {
        report(errors, error);
    }
    let built = std::mem::take(&mut run.built);
    discard(run);
    discard(data);
    discard(retired);
    Ok((built, result))
}

/// Why a built tree did not become the live one.
enum Unapplied {
    Discarded(ViewError),
    /// Rows whose table is matched to another node than they had.
    Moved(HashSet<Key>),
}

/// Free what a discarded run made.
fn abandon(engine: &Inner, run: &Run) {
    for &view in &run.made_views {
        engine.close_owner(view);
    }
    for &state in &run.made_states {
        engine.free_slot(state);
    }
}

/// Compare the spare tree with the live one, and keep the record of the run.
fn apply(
    engine: &Inner,
    tree: &mut AppTree,
    mut spare: AppTree,
    output: NodeId,
    mut main: Frame,
    run: &mut Run,
    retired: &mut Retired,
) -> Result<(), Unapplied> {
    let discarded = |reason: String| {
        Unapplied::Discarded(ViewError::Discarded {
            component: main.next.label.to_string(),
            reason,
        })
    };
    let place = main.next.parent.is_some();
    if place {
        main.root = Some(output);
    }
    // As where it is placed, over a key that the component gave its root.
    if let Some(key) = main.next.key.clone() {
        spare.set_key(output, key);
    }
    // Each component's and row's output, the live node it has to end up in,
    // and the owner of a row.
    let expected: Vec<_> = (run.done.iter().chain([&main]))
        .filter_map(|frame| {
            let node = frame.old.as_ref().and_then(|old| old.node);
            Some((frame.root?, node, frame.row.then_some(frame.view)))
        })
        .collect();
    let moved = RefCell::new(HashSet::new());
    let check = |live: &AppTree, spare: &AppTree, matches: &Matches| {
        let mut own = true;
        for &(root, node, row) in &expected {
            let kept = matches.get(&root).is_some_and(|&found| {
                let Some(old) = node.and_then(|node| live.get(node)) else {
                    return true;
                };
                match found {
                    Some(found) => found == old.id,
                    None => spare.get(root).is_some_and(|new| !same_kind(old, new)),
                }
            });
            if !kept {
                own = false;
                moved.borrow_mut().extend(row);
            }
        }
        own
    };
    let applied = if place {
        let node = main.next.node.filter(|&node| tree.get(node).is_some());
        let Some(node) = node else {
            discard(spare);
            return Err(discarded("its node is gone".into()));
        };
        reconcile_node_checked(tree, node, spare, output, retired, &check)
    } else {
        let root = tree.root();
        let spare_root = spare.root();
        reconcile_checked(tree, root, spare, spare_root, retired, &check)
    };
    let (nodes, panics) = match applied {
        Ok(outcome) => (outcome.nodes, outcome.panics),
        Err(ReconcileError::Panicked { at, message }) => {
            // Nothing is written. The holder is named, and goes on.
            let frames = || run.done.iter().chain([&main]);
            let holder = at
                .iter()
                .find_map(|&node| frames().find(|frame| frame.root == Some(node)));
            let component = holder.unwrap_or(&main).next.label.to_string();
            run.reports.push(ViewError::Panicked {
                component,
                message: message.clone(),
            });
            return Err(discarded(format!("it panicked: {message}")));
        }
        Err(error) => {
            let moved = moved.into_inner();
            return Err(if moved.is_empty() {
                discarded(format!("{error:?}"))
            } else {
                Unapplied::Moved(moved)
            });
        }
    };

    let applied_view = main.view;
    let mut ran = HashSet::new();
    let mut left = Vec::new();
    let mut stale = Vec::new();
    let mut replaced = Vec::new();
    for mut frame in run.done.drain(..).chain([main]) {
        let view = frame.view;
        // The record of a closed view is not kept.
        if !engine.has_owner(view) {
            continue;
        }
        if let Some(root) = frame.root {
            frame.next.node = nodes.get(&root).copied();
        }
        let mut core = engine.core.borrow_mut();
        let core = &mut *core;
        let old = core.views.remove(&view);
        if let Some(old) = &old {
            for &read in &old.reads {
                if let Some(slot) = core.slots.get_mut(read) {
                    slot.readers.remove(&view);
                }
            }
            let kept: HashSet<_> = frame.next.places.values().collect();
            let gone = old.places.values().filter(|&other| !kept.contains(other));
            left.extend(gone.copied());
        }
        for &read in &frame.next.reads {
            match core.slots.get_mut(read) {
                Some(slot) => {
                    slot.readers.insert(view);
                }
                None => stale.push(view),
            }
        }
        core.views.insert(view, frame.next);
        replaced.extend([old, frame.old]);
        ran.insert(view);
    }
    // Components that were made and then dropped again, after a panic.
    let unused = run.made_views.iter().filter(|view| !ran.contains(view));
    left.extend(unused.copied());
    for view in left {
        engine.close_owner(view);
    }
    for view in stale {
        engine.request(view);
    }
    // With the records written, and before anything of theirs starts.
    end_panicked(
        engine,
        tree,
        applied_view,
        panics,
        &mut run.reports,
        retired,
    );
    // The old work is over, so the new work starts.
    let declared = std::mem::take(&mut run.resources);
    let (applied, lost): (Vec<_>, Vec<_>) = (declared.into_iter())
        .partition(|resource| ran.contains(&resource.view) && engine.has_owner(resource.view));
    run.resources = lost;
    for resource in applied {
        resource.commit(engine, &ran);
    }
    discard(replaced);
    Ok(())
}

/// The main view above `view`, and how many views are above it.
fn main_of(engine: &Inner, view: Key) -> Option<(Key, usize)> {
    let core = engine.core.borrow();
    let mut at = view;
    let mut depth = 0;
    while let Some(parent) = core.views.get(&at)?.parent {
        at = parent;
        depth += 1;
    }
    Some((at, depth))
}

/// The nearest view from `view` up that can run by itself.
fn runner(engine: &Inner, tree: &AppTree, mut view: Key) -> Option<Key> {
    let core = engine.core.borrow();
    loop {
        let data = core.views.get(&view)?;
        let Some(parent) = data.parent else {
            return Some(view);
        };
        if data.alone && data.node.is_some_and(|node| tree.get(node).is_some()) {
            return Some(view);
        }
        view = parent;
    }
}

/// Run the views that are due, parents before children. Each is built at most
/// once.
pub(crate) fn run_due(engine: &Inner, registry: &LoweringRegistry, windows: &mut [RunningWindow]) {
    let mut runners = BTreeSet::new();
    for view in engine.take_due() {
        let Some((main, _)) = main_of(engine, view) else {
            continue;
        };
        let window = windows.iter().position(|window| window.view == Some(main));
        let Some(index) = window else {
            continue;
        };
        if let Some(view) = runner(engine, &windows[index].tree, view) {
            if let Some((_, depth)) = main_of(engine, view) {
                runners.insert((depth, view, index));
            }
        }
    }
    // Whether the run that built a view was applied.
    let mut built: HashMap<Key, bool> = HashMap::new();
    for (_, view, index) in runners {
        if let Some(&applied) = built.get(&view) {
            if !applied {
                // It was thrown away with the run above it, so it is still due.
                // This wake has built it, so the next one runs it alone.
                engine.request(view);
            }
            continue;
        }
        let window = &mut windows[index];
        let (views, result) =
            run_view(engine, registry, &mut window.tree, view, &mut window.errors);
        built.extend(views.into_iter().map(|view| (view, result.is_ok())));
        if let Err(error) = result {
            report(&mut window.errors, error);
        }
        window.interaction.prune(&window.tree);
    }
}

/// For each node, the innermost view, component or row of the window of `main`
/// that holds it: `main` where no other does, and `None` for a node that is
/// gone.
fn holders(engine: &Inner, tree: &AppTree, main: Key, nodes: &[NodeId]) -> Vec<Option<Key>> {
    let views: Vec<_> = engine
        .core
        .borrow()
        .views
        .iter()
        .filter_map(|(&view, data)| Some((view, data.node?)))
        .collect();
    let mut places = HashMap::new();
    for (view, node) in views {
        if let Some((_, depth)) = main_of(engine, view).filter(|&(of, _)| of == main) {
            let deepest = places.entry(node).or_insert((depth, view));
            *deepest = (*deepest).max((depth, view));
        }
    }
    let holder = |&node: &NodeId| {
        let above = |node: &&mikui_runtime::Node| node.parent.and_then(|parent| tree.get(parent));
        let mut chain = std::iter::successors(Some(tree.get(node)?), above);
        let found = chain.find_map(|node| places.get(&node.id));
        Some(found.map_or(main, |&(_, view)| view))
    };
    nodes.iter().map(holder).collect()
}

fn label_of(engine: &Inner, view: Key) -> Option<String> {
    let core = engine.core.borrow();
    core.views.get(&view).map(|data| data.label.to_string())
}

/// Code panicked while the run of `ran` was written: report it, and end what
/// holds each of the nodes, once.
fn end_panicked(
    engine: &Inner,
    tree: &mut AppTree,
    ran: Key,
    panics: Vec<(NodeId, String)>,
    reports: &mut Vec<ViewError>,
    retired: &mut Retired,
) {
    if panics.is_empty() {
        return;
    }
    let Some((main, _)) = main_of(engine, ran) else {
        return;
    };
    let nodes: Vec<_> = panics.iter().map(|&(node, _)| node).collect();
    // All are found before the first one goes, with its nodes.
    let found = holders(engine, tree, main, &nodes);
    let mut seen = HashSet::new();
    let mut ending = Vec::new();
    for (holder, (_, message)) in found.into_iter().zip(panics) {
        // A node that a later hook removed has nothing left to hold it: the
        // panic is reported for the view that ran, and nothing ends.
        if holder.is_some_and(|view| !seen.insert(view)) {
            continue;
        }
        let Some(component) = label_of(engine, holder.unwrap_or(ran)) else {
            continue;
        };
        reports.push(ViewError::Panicked { component, message });
        ending.extend(holder);
    }
    end(engine, tree, &ending, retired);
}

/// A handler of `node` panicked: the innermost component that holds the node
/// ends.
pub(crate) fn end_at(engine: &Inner, window: &mut RunningWindow, node: NodeId, message: String) {
    let Some(main) = window.view else {
        return;
    };
    let found = holders(engine, &window.tree, main, &[node]);
    let view = found.into_iter().flatten().next().unwrap_or(main);
    let Some(label) = label_of(engine, view) else {
        return;
    };
    report(
        &mut window.errors,
        ViewError::Panicked {
            component: label,
            message,
        },
    );
    let mut retired = Retired::default();
    end(engine, &mut window.tree, &[view], &mut retired);
    window.interaction.prune(&window.tree);
    discard(retired);
}

#[cfg(test)]
mod tests;
