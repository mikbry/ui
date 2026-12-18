#![cfg(all(feature = "winit", not(target_arch = "wasm32")))]

use std::cell::Cell;
use std::rc::Rc;

use mikui_core::components::{
    Accordion, AccordionItem, Button, Card, Checkbox, Collapsible, Component, Empty, LowerToTree,
    Mikui, ScrollArea, Table, TableCell, TableRow, Tabs, View,
};
use mikui_graphics::{sidebar::WgpuSidebar, WgpuApp, WgpuRendererRegistry};
use mikui_runtime::{ClassParseError, NodeKind};

struct Unsupported;
impl Component for Unsupported {}

struct OnDrop(Box<dyn Fn()>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        (self.0)();
    }
}

fn failed_empty(button: Button) -> Empty {
    Empty::new("No files").media(button).content(Unsupported)
}

fn unvisited_card_button(button: Button) -> Empty {
    Empty::new("Outer").content(Card::new().child(Unsupported).child(button))
}

fn failed_card_child(button: Button) -> Empty {
    Empty::new("Outer").content(Card::new().child(failed_empty(button)))
}

#[test]
fn failed_empty_callbacks_can_read_the_retained_tree_on_drop() {
    let calls = Rc::new(Cell::new(0));
    let pressed = Rc::clone(&calls);
    let core =
        Mikui::new().child(Button::new("Keep").on_press(move || pressed.set(pressed.get() + 1)));
    let existing = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    assert!(app.update_frame());
    assert!(app.focus_node(existing));
    let owner = app.core().unwrap();
    let registry = owner.borrow().registry().clone();
    let (root, action, handler) = {
        let core = owner.borrow();
        let tree = core.tree();
        let root = tree.root();
        let NodeKind::Button(button) = &tree.get(existing).unwrap().kind else {
            panic!("expected existing button");
        };
        let action = button.on_press.unwrap();
        (root, action, Rc::clone(tree.actions().get(action).unwrap()))
    };
    let dropped = Rc::new(Cell::new(0));
    let probe = || {
        let owner = Rc::clone(owner);
        let dropped = Rc::clone(&dropped);
        OnDrop(Box::new(move || {
            let core = owner.borrow();
            assert_eq!(core.children_len(), 1);
            assert_eq!(core.tree().actions().len(), 1);
            dropped.set(dropped.get() + 1);
        }))
    };

    let button = || {
        let capture = probe();
        Button::new("Browse").on_press(move || {
            let _keep = &capture;
        })
    };
    let content = probe();
    let cases = [
        Empty::new("Media").media(button()).content(Unsupported),
        Empty::new("Content")
            .content(Checkbox::new().on_change(move |_| {
                let _keep = &content;
            }))
            .content(Unsupported),
        Empty::new("Unvisited action")
            .content(Unsupported)
            .action(button()),
        Empty::new("Nested").content(Empty::new("Inner").media(button()).content(Unsupported)),
        unvisited_card_button(button()),
        failed_card_child(button()),
    ];
    for (index, mut empty) in cases.into_iter().enumerate() {
        let result = empty.lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry);
        assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
        assert_eq!(dropped.get(), index);
        assert_eq!(app.focused_node(), Some(existing));
        drop(empty);
        assert_eq!(dropped.get(), index + 1);
    }

    let core = owner.borrow();
    let actions = core.tree().actions();
    assert!(Rc::ptr_eq(&handler, actions.get(action).unwrap()));
    actions.fire(action);
    assert_eq!(calls.get(), 1);
}

fn check_retained_parent<C: LowerToTree>(wrap: impl FnOnce(Button) -> C) {
    let app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap();
    let mut registry = owner.borrow().registry().clone();
    registry.register::<C>();
    let dropped = Rc::new(Cell::new(false));
    let capture = {
        let owner = Rc::clone(owner);
        let dropped = Rc::clone(&dropped);
        OnDrop(Box::new(move || {
            // The parent may have added its own nodes, but the failed
            // Empty must not leave the staged button in the live tree.
            assert!(!owner.borrow().tree().nodes().any(|node| {
                matches!(&node.kind, NodeKind::Button(button) if button.label == "Browse")
            }));
            dropped.set(true);
        }))
    };
    let mut parent = wrap(Button::new("Browse").on_press(move || {
        let _keep = &capture;
    }));
    {
        let mut core = owner.borrow_mut();
        let root = core.tree().root();
        let result = registry.lower(&mut parent, core.tree_mut(), root);
        assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
        assert!(!dropped.get());
    }
    drop(parent);
    assert!(dropped.get());
}

#[test]
fn view_keeps_the_failed_empty_alive_across_the_tree_borrow() {
    for build in [failed_empty, unvisited_card_button, failed_card_child] {
        check_retained_parent(|button| View::new().child(build(button)));
    }
}

#[test]
fn sidebar_keeps_the_failed_empty_alive_in_either_slot() {
    for build in [failed_empty, unvisited_card_button, failed_card_child] {
        check_retained_parent(|button| WgpuSidebar::new("Menu", build(button), View::new()));
        check_retained_parent(|button| WgpuSidebar::new("Menu", View::new(), build(button)));
    }
}

#[test]
fn composite_children_keep_failed_builders_and_unvisited_siblings_alive() {
    check_retained_parent(|button| {
        Empty::new("Scroll").content(ScrollArea::new().child(Unsupported).child(button))
    });
    check_retained_parent(|button| {
        Empty::new("Disclosure").content(Collapsible::new("Details").child(failed_empty(button)))
    });
    check_retained_parent(|button| {
        Empty::new("Accordion").content(
            Accordion::new()
                .item(AccordionItem::new("First").child(Unsupported))
                .item(AccordionItem::new("Later").child(button)),
        )
    });
    check_retained_parent(|button| {
        Empty::new("Tabs").content(Tabs::new().tab("First", Unsupported).tab("Later", button))
    });
    check_retained_parent(|button| {
        Empty::new("Table").content(
            Table::new().row(TableRow::new().cell(TableCell::new().child(failed_empty(button)))),
        )
    });
}

fn check_unused<C: LowerToTree>(build: impl Fn(OnDrop) -> C) {
    let app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap();
    let registry = owner.borrow().registry().clone();
    let probe = || {
        let dropped = Rc::new(Cell::new(0));
        let capture = {
            let owner = Rc::clone(owner);
            let dropped = Rc::clone(&dropped);
            OnDrop(Box::new(move || {
                assert!(owner.borrow().tree().actions().is_empty());
                dropped.set(dropped.get() + 1);
            }))
        };
        (build(capture), dropped)
    };
    let (mut direct, dropped) = probe();
    let root = owner.borrow().tree().root();
    direct
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    assert_eq!(dropped.get(), 0);
    drop(direct);
    assert_eq!(dropped.get(), 1);

    for fail in [false, true] {
        let (control, dropped) = probe();
        let empty = Empty::new("Unused").content(control);
        let mut parent = View::new().child(if fail {
            empty.content(Unsupported)
        } else {
            empty
        });
        {
            let mut core = owner.borrow_mut();
            let root = core.tree().root();
            let result = registry.lower(&mut parent, core.tree_mut(), root);
            assert_eq!(result.is_err(), fail);
            assert_eq!(parent.children_len(), usize::from(fail));
            assert_eq!(dropped.get(), 0);
        }
        drop(parent);
        assert_eq!(dropped.get(), 1);
    }
}

#[test]
fn unused_accordion_handler_survives_commit_and_rollback() {
    check_unused(|capture| {
        Accordion::new().on_toggle(move |_| {
            let _keep = &capture;
        })
    });
}

#[test]
fn unused_tabs_handler_survives_commit_and_rollback() {
    check_unused(|capture| {
        Tabs::new().on_change(move |_| {
            let _keep = &capture;
        })
    });
}

#[test]
fn field_group_retires_unused_handlers_after_the_tree_borrow() {
    use mikui_core::components::{Field, FieldGroup, Select};

    check_unused(|capture| {
        FieldGroup::new().child(Field::new(
            "Language",
            Select::new().on_change(move |_| {
                let _keep = &capture;
            }),
        ))
    });
}

#[test]
fn controls_without_actionable_items_retire_their_handlers() {
    use mikui_core::components::{
        Breadcrumb, Command, ContextMenu, MenuList, Menubar, Pagination, RadioGroup,
        SegmentedSelect, Select, SelectOption,
    };
    fn unused<T>(capture: OnDrop) -> impl Fn(T) {
        move |_| {
            let _keep = &capture;
        }
    }
    check_unused(|c| Breadcrumb::new().item("Current").on_select(unused(c)));
    check_unused(|c| {
        mikui_core::components::Combobox::new("Filter")
            .item_disabled("Unavailable")
            .on_select(unused(c))
    });
    check_unused(|c| MenuList::new().on_select(unused(c)));
    check_unused(|c| Menubar::new("Menu").on_select(unused(c)));
    check_unused(|c| Pagination::new(1, 1).on_select(unused(c)));
    check_unused(|c| Command::new().on_select(unused(c)));
    check_unused(|c| ContextMenu::new("Menu").on_select(unused(c)));
    check_unused(|c| RadioGroup::new().on_change(unused(c)));
    check_unused(|c| Select::new().on_change(unused(c)));
    check_unused(|capture| {
        Select::native("Language")
            .item(SelectOption::new("rs", "Rust").disabled(true))
            .on_value_change(move |_| {
                let _keep = &capture;
            })
    });
    check_unused(|c| SegmentedSelect::new().on_change(unused(c)));
}

#[test]
fn failed_window_releases_generated_builders_and_inserted_actions_after_the_walk() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = Rc::clone(app.core().unwrap());
    let registry = owner.borrow().registry().clone();
    let dropped = Rc::new(Cell::new(0));
    let unused = Rc::new(Cell::new(0));
    let fail = Rc::new(Cell::new(true));
    let mut area = {
        let owner = Rc::downgrade(&owner);
        let dropped = Rc::clone(&dropped);
        let unused = Rc::clone(&unused);
        let fail = Rc::clone(&fail);
        ScrollArea::windowed(2, std::num::NonZeroU32::new(32).unwrap(), move |index| {
            let discarded = {
                let owner = owner.clone();
                let unused = Rc::clone(&unused);
                OnDrop(Box::new(move || {
                    let owner = owner.upgrade().unwrap();
                    let _core = owner.borrow();
                    unused.set(unused.get() + 1);
                }))
            };
            let owner = owner.clone();
            let dropped = Rc::clone(&dropped);
            let capture = OnDrop(Box::new(move || {
                // Record only drops that can observe the reconciled tree.
                if owner.upgrade().is_some_and(|owner| {
                    owner.try_borrow().is_ok_and(|core| {
                        !core
                            .tree()
                            .nodes()
                            .any(|node| matches!(node.kind, NodeKind::Button(_)))
                    })
                }) {
                    dropped.set(dropped.get() + 1);
                }
            }));
            let button = Button::new("Browse").on_press(move || {
                let _keep = &capture;
            });
            let row = Empty::new("Row")
                .media(button)
                .content(Tabs::new().on_change(move |_| {
                    let _keep = &discarded;
                }));
            if index == 1 && fail.get() {
                row.content(Unsupported)
            } else {
                row
            }
        })
        .class("h-48")
    };
    let root = owner.borrow().tree().root();
    let id = area
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    assert!(!app.update_frame());
    assert_eq!(unused.get(), 2);
    assert_eq!(dropped.get(), 2);
    assert!(owner.borrow().tree().mounted_windowed_rows(id).is_empty());
    fail.set(false);
    assert!(app.update_frame());
    assert_eq!(unused.get(), 4);
    let actions: Vec<_> = owner
        .borrow()
        .tree()
        .nodes()
        .filter_map(|node| match &node.kind {
            NodeKind::Button(button) => button.on_press,
            _ => None,
        })
        .collect();
    assert_eq!(actions.len(), 2);
    assert!(actions
        .iter()
        .all(|&id| owner.borrow().tree().actions().get(id).is_some()));
    assert_eq!(dropped.get(), 2);
    owner.borrow_mut().tree_mut().set_windowed_count(id, 0);
    assert!(app.update_frame());
    assert_eq!(dropped.get(), 4);
    assert!(actions
        .iter()
        .all(|&id| owner.borrow().tree().actions().get(id).is_none()));
}

#[test]
fn generated_row_failure_inside_an_edit_retires_unvisited_controls() {
    use mikui_core::components::LoweringRegistry;
    use mikui_runtime::{AppTree, NodeId};

    struct FirstPage(ScrollArea);
    impl Component for FirstPage {}
    impl LowerToTree for FirstPage {
        fn lower_to_tree(
            &mut self,
            tree: &mut AppTree,
            parent: NodeId,
            registry: &LoweringRegistry,
        ) -> Result<NodeId, ClassParseError> {
            let area = self.0.lower_to_tree(tree, parent, registry)?;
            mikui_runtime::tree::Retired::default()
                .scope(tree)
                .sync_windowed_rows(area, 0..1)?;
            Ok(area)
        }
    }

    let core = Mikui::new().register::<FirstPage>();
    let app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap();
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    let dropped = Rc::new(Cell::new(0));
    let rows = {
        let owner = Rc::downgrade(owner);
        let dropped = Rc::clone(&dropped);
        ScrollArea::windowed(1, std::num::NonZeroU32::MIN, move |_| {
            let owner = owner.clone();
            let dropped = Rc::clone(&dropped);
            let capture = OnDrop(Box::new(move || {
                assert_eq!(owner.upgrade().unwrap().borrow().children_len(), 0);
                dropped.set(dropped.get() + 1);
            }));
            View::new()
                .child(Unsupported)
                .child(Button::new("Later").on_press(move || {
                    let _keep = &capture;
                }))
        })
    };
    let mut empty = Empty::new("Window").content(FirstPage(rows));
    let result = registry.lower(&mut empty, owner.borrow_mut().tree_mut(), root);
    assert!(matches!(result, Err(ClassParseError::UnknownToken(_))));
    assert_eq!(dropped.get(), 0);
    assert!(!owner.borrow().tree().has_windowed_rows());
    drop(empty);
    assert_eq!(dropped.get(), 1);
}

#[test]
fn tab_releases_each_skipped_row_before_probing_the_next() {
    for fail in [false, true] {
        let core = Mikui::new().child(Button::new("Live").on_press(|| panic!()));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let owner = Rc::clone(app.core().unwrap());
        let registry = owner.borrow().registry().clone();
        let root = owner.borrow().tree().root();
        let handler = {
            let core = owner.borrow();
            let tree = core.tree();
            let NodeKind::Button(button) =
                &tree.get(tree.get(root).unwrap().children[0]).unwrap().kind
            else {
                unreachable!()
            };
            Rc::downgrade(tree.actions().get(button.on_press.unwrap()).unwrap())
        };
        let live = Rc::new(Cell::new(0));
        let built = Rc::new(Cell::new(0));
        let bound = Rc::new(Cell::new(usize::MAX));
        let mut rows = {
            let owner = Rc::downgrade(&owner);
            let live = Rc::clone(&live);
            let built = Rc::clone(&built);
            let bound = Rc::clone(&bound);
            ScrollArea::windowed(1000, std::num::NonZeroU32::new(32).unwrap(), move |index| {
                assert!(live.get() <= bound.get());
                assert_eq!(handler.strong_count(), 1);
                assert_eq!(built.get(), index);
                built.set(index + 1);
                live.set(live.get() + 1);
                let capture = {
                    let owner = owner.clone();
                    let live = Rc::clone(&live);
                    OnDrop(Box::new(move || {
                        if let Some(owner) = owner.upgrade() {
                            assert!(owner.try_borrow().is_ok());
                        }
                        live.set(live.get() - 1);
                    }))
                };
                let row = Empty::new("Row").content(
                    Button::new("Disabled").disabled(true).on_press(move || {
                        let _ = &capture;
                    }),
                );
                if fail && index > 10 {
                    row.content(Unsupported)
                } else {
                    row
                }
            })
            .class("h-24")
        };
        let area = rows
            .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
            .unwrap();
        let sibling = Button::new("Sibling")
            .on_press(|| panic!())
            .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
            .unwrap();
        assert!(app.update_frame());
        let mounted = owner.borrow().tree().mounted_windowed_rows(area).to_vec();
        assert_eq!(live.get(), mounted.len());
        bound.set(mounted.len());
        assert!(app.focus_node(area));
        assert!(app.apply_tab_press(false));
        assert_eq!(app.focused_node(), Some(sibling));
        assert_eq!(built.get(), 1000);
        assert_eq!(live.get(), mounted.len());
        assert_eq!(owner.borrow().tree().mounted_windowed_rows(area), mounted);
    }
}
