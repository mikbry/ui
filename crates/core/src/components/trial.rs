//! Trial of the comparison: run a view again and apply the result.
//!
//! Tests and measurements share this, so there is one way to do it. A view is
//! a plain function from a value to a component.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::reconcile::{reconcile, ReconcileError};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId, RuntimeCtx};

use super::{Component, LoweringRegistry};

pub mod table;

/// What a view that runs again needs, however the differences are found.
///
/// [`Compared`] builds a spare tree and compares it (way A).
/// [`table::DescribedTable`] compares what the view declared (way B).
pub trait Update<Input> {
    /// Bring the live tree to `input`.
    fn update(&mut self, input: Input) -> Result<(), ReconcileError>;

    /// The live tree.
    fn trial(&self) -> &Trial;
}

/// Way A for any component: `view` turns the input into one.
pub struct Compared<Input, Output> {
    trial: Trial,
    view: fn(&Input) -> Output,
}

impl<Input, Output: Component> Compared<Input, Output> {
    pub fn new(view: fn(&Input) -> Output) -> Self {
        Self {
            trial: Trial::default(),
            view,
        }
    }
}

impl<Input, Output: Component> Update<Input> for Compared<Input, Output> {
    fn update(&mut self, input: Input) -> Result<(), ReconcileError> {
        self.trial.run((self.view)(&input))
    }

    fn trial(&self) -> &Trial {
        &self.trial
    }
}

/// A live tree whose root has the view's output as its children.
#[derive(Default)]
pub struct Trial {
    pub live: Rc<RefCell<AppTree>>,
    registry: LoweringRegistry,
}

/// A view's output that is not applied yet. Dropping it throws the run away.
pub struct Spare(pub AppTree);

impl Trial {
    /// A trial that has applied `view` once.
    pub fn new(view: impl Component) -> Self {
        let trial = Self::default();
        trial.run(view).expect("the first run applies");
        trial
    }

    /// Lower a view's output into a tree of its own.
    ///
    /// # Panics
    /// If the component's type is not registered.
    pub fn build(&self, view: impl Component) -> Spare {
        let mut tree = AppTree::new();
        let root = tree.root();
        self.registry
            .lower_boxed(Box::new(view), &mut tree, root)
            .expect("a registered component");
        Spare(tree)
    }

    pub fn apply(&self, spare: Spare) -> Result<(), ReconcileError> {
        let root = self.root();
        let spare_root = spare.0.root();
        Retired::with_borrow(&self.live, |live, retired| {
            reconcile(live, root, spare.0, spare_root, retired)
        })
    }

    /// Build and apply.
    pub fn run(&self, view: impl Component) -> Result<(), ReconcileError> {
        self.apply(self.build(view))
    }

    /// What a host does after it has routed an event: fire the queued
    /// reports, then run the view if a decided component was asked to change.
    /// Returns whether it ran.
    pub fn answer<C: Component>(&self, view: impl FnOnce() -> C) -> Result<bool, ReconcileError> {
        loop {
            // No borrow is held while a handler runs.
            let Some((id, value)) = self.live.borrow_mut().take_action_report() else {
                break;
            };
            let action = self.live.borrow().actions().get(id).cloned();
            let mut context = RuntimeCtx::with_value(value);
            if let Some(action) = action {
                if let Ok(mut handler) = action.try_borrow_mut() {
                    handler(&mut context);
                };
            }
        }
        if !self.live.borrow_mut().take_run_request() {
            return Ok(false);
        }
        let applied = self.run(view());
        if applied.is_err() {
            self.live.borrow_mut().request_run();
        }
        applied.map(|()| true)
    }

    pub fn root(&self) -> NodeId {
        self.live.borrow().root()
    }
}
