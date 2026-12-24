//! Trial of the comparison: run a view again and apply the result.
//!
//! Tests and measurements share this, so there is one way to do it. A view is
//! a plain function from a value to a component.

use std::cell::RefCell;
use std::rc::Rc;

use mikui_runtime::reconcile::{reconcile, ReconcileError};
use mikui_runtime::tree::Retired;
use mikui_runtime::{AppTree, NodeId};

use super::{Component, LoweringRegistry};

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

    pub fn root(&self) -> NodeId {
        self.live.borrow().root()
    }
}

/// What hosts run after rows of a selectable table came or went.
pub fn sync_table_selection(tree: &mut AppTree, table: NodeId) {
    super::checkbox::sync_table_selection(tree, table);
}
