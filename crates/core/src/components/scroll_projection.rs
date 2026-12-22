//! Renderer-neutral feedback from a mounted vertical scroll area.
use mikui_runtime::{AppTree, NodeId};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

pub struct ScrollSample {
    pub offset: f32,
    pub viewport: f32,
    pub width: f32,
    pub extent: f32,
    /// Top and height in content coordinates, in observation order.
    pub bounds: Vec<(f32, f32)>,
}
#[derive(Default)]
pub struct ScrollResult {
    pub target: Option<f32>,
    pub changed: bool,
}
type Apply = dyn Fn(&mut AppTree, ScrollSample) -> ScrollResult;
type WakeListener = Weak<dyn Fn()>;
#[derive(Clone, Default)]
pub struct ScrollWake(Rc<RefCell<Option<WakeListener>>>);
impl ScrollWake {
    pub fn subscribe(&self, callback: &Rc<dyn Fn()>) {
        *self.0.borrow_mut() = Some(Rc::downgrade(callback));
    }
    pub fn request(&self) {
        let callback = self.0.borrow().as_ref().and_then(Weak::upgrade);
        if let Some(callback) = callback {
            callback();
        }
    }
}
#[derive(Clone)]
pub struct ScrollProjection {
    pub viewport: NodeId,
    pub content: NodeId,
    pub items: Vec<NodeId>,
    pub outputs: Vec<NodeId>,
    pub wake: ScrollWake,
    pub(crate) apply: Rc<Apply>,
}
impl PartialEq for ScrollProjection {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.apply, &other.apply)
    }
}
impl ScrollProjection {
    pub fn observe(&self, tree: &mut AppTree, sample: ScrollSample) -> ScrollResult {
        if sample.viewport <= 0.
            || sample.bounds.len() != self.items.len()
            || tree.get(self.viewport).is_none()
        {
            return ScrollResult::default();
        }
        (self.apply)(tree, sample)
    }
}
