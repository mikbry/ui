use mikui_core::components::{Button, Carousel, Component, LoweringRegistry};
use mikui_runtime::{tree::Retired, AppTree};
use std::{cell::RefCell, rc::Rc};

#[test]
fn failed_lowering_retires_unvisited_slide_builders_after_borrow() {
    struct Unknown;
    impl Component for Unknown {}
    struct Last(Rc<RefCell<AppTree>>);
    impl Component for Last {}
    impl Drop for Last {
        fn drop(&mut self) {
            assert!(self.0.try_borrow().is_ok());
        }
    }
    let owner = Rc::new(RefCell::new(AppTree::new()));
    let carousel = Carousel::new(Button::new("Prev"), Button::new("Next"))
        .slide(Unknown)
        .slide(Last(owner.clone()));
    Retired::with_borrow(&owner, |tree, retired| {
        let root = tree.root();
        let registry = LoweringRegistry::with_defaults();
        assert!(registry
            .lower_boxed(Box::new(carousel), &mut retired.scope(tree), root)
            .is_err());
    });
}
