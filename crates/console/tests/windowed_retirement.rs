use std::{
    cell::{Cell, RefCell},
    num::NonZeroU32,
    rc::{Rc, Weak},
};

use mikui_console::components::{materialize_windowed_page_scoped, ScrollWindow};
use mikui_core::components::{
    Button, Component, Empty, LowerToTree, Mikui, ScrollArea, Tabs, Text,
};
use mikui_runtime::{tree::Retired, AppTree};

struct Unsupported;
impl Component for Unsupported {}

struct ReadOwner(Weak<RefCell<AppTree>>, Rc<Cell<usize>>);

impl Drop for ReadOwner {
    fn drop(&mut self) {
        let owner = self.0.upgrade().unwrap();
        let tree = owner.borrow();
        let area = tree.get(tree.root()).unwrap().children[0];
        assert_eq!(
            tree.mounted_windowed_rows(area).len(),
            usize::from(self.1.get() == 1)
        );
        self.1.set(self.1.get() + 1);
    }
}

#[test]
fn retained_rows_release_after_rollback_success_and_eviction() {
    enum Sync {
        Rows,
        Page,
        NestedRows,
        NestedPage,
    }
    for sync_kind in [Sync::Rows, Sync::Page, Sync::NestedRows, Sync::NestedPage] {
        let (tree, registry) = Mikui::new().into_parts();
        let root = tree.root();
        let owner = Rc::new(RefCell::new(tree));
        let drops = Rc::new(Cell::new(0));
        let mut rows = {
            let weak = Rc::downgrade(&owner);
            let drops = Rc::clone(&drops);
            ScrollArea::windowed(1, NonZeroU32::MIN, move |_| {
                let capture = ReadOwner(weak.clone(), Rc::clone(&drops));
                let button = Button::new("Live").on_press(move || {
                    let _ = &capture;
                });
                let row = Empty::new("Row").media(button);
                if drops.get() == 0 {
                    row.content(Unsupported)
                } else {
                    let unused = ReadOwner(weak.clone(), Rc::clone(&drops));
                    row.content(Tabs::new().on_change(move |_| {
                        let _ = &unused;
                    }))
                }
            })
        };
        let area = rows
            .lower_to_tree(&mut owner.borrow_mut(), root, &registry)
            .unwrap();
        let sync = || {
            Retired::with_borrow(&owner, |tree, retired| {
                let mut scope = retired.scope(tree);
                let scroll = ScrollWindow {
                    page_lines: 1,
                    ..Default::default()
                };
                match sync_kind {
                    Sync::Rows => scope.sync_windowed_rows(area, 0..1),
                    Sync::Page => materialize_windowed_page_scoped(&mut scope, &scroll),
                    // A legacy helper may receive a deref-coerced scoped tree.
                    Sync::NestedRows => AppTree::sync_windowed_rows(&mut scope, area, 0..1),
                    Sync::NestedPage => {
                        mikui_console::components::materialize_windowed_page(&mut scope, &scroll)
                    }
                }
            })
        };
        assert!(sync().is_err());
        assert_eq!(drops.get(), 1);
        sync().unwrap();
        assert_eq!(drops.get(), 2);
        owner.borrow_mut().set_windowed_count(area, 0);
        sync().unwrap();
        assert_eq!(drops.get(), 3);
    }
}

#[test]
fn materialization_stops_at_the_first_failed_collection() {
    let calls = Rc::new(Cell::new(0));
    let count = Rc::clone(&calls);
    let mut core = Mikui::new()
        .child(ScrollArea::windowed(1, NonZeroU32::MIN, |_| {
            Empty::new("Failed").content(Unsupported)
        }))
        .child(ScrollArea::windowed(1, NonZeroU32::MIN, move |_| {
            count.set(count.get() + 1);
            Text::new("Sibling")
        }));
    let mut retired = Retired::default();
    let scroll = ScrollWindow {
        page_lines: 1,
        ..Default::default()
    };
    assert!(
        materialize_windowed_page_scoped(&mut retired.scope(core.tree_mut()), &scroll).is_err()
    );
    assert_eq!(calls.get(), 0);
}
