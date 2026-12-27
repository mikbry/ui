use super::*;
use mikui_core::components::{Button, Component, Empty, LowerToTree, Mikui, ScrollArea, TextField};
use mikui_runtime::tree::Retired;
use std::{num::NonZeroU32, rc::Weak};

struct Unsupported;
impl Component for Unsupported {}

#[derive(Clone, Copy)]
enum Edit {
    Remove,
    Shrink(usize),
    RemoveRow(usize),
}

struct EditOnDrop {
    edit: Edit,
    owner: Weak<RefCell<Mikui>>,
    victim: Rc<Cell<Option<NodeId>>>,
}

impl Drop for EditOnDrop {
    fn drop(&mut self) {
        let Some(id) = self.victim.take() else { return };
        let owner = self.owner.upgrade().unwrap();
        Retired::with_borrow(&owner, |core, retired| {
            let mut tree = retired.scope(core.tree_mut());
            match self.edit {
                Edit::Remove => {
                    tree.remove_node(id).unwrap();
                }
                Edit::Shrink(count) => assert!(tree.set_windowed_count(id, count)),
                Edit::RemoveRow(index) => {
                    let row = tree
                        .mounted_windowed_rows(id)
                        .iter()
                        .find(|&&(key, _)| key == index)
                        .unwrap()
                        .1;
                    tree.remove_node(row).unwrap();
                }
            }
        });
    }
}

fn empty_collection(
    app: &WgpuApp,
    fail_probe: bool,
    edit: Edit,
) -> (NodeId, Rc<Cell<Option<NodeId>>>) {
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let victim = Rc::new(Cell::new(None));
    let remove = victim.clone();
    let mut rows = ScrollArea::windowed(40, NonZeroU32::new(32).unwrap(), move |index| {
        // Row 0 retires only after the new window is accepted. A failed
        // row 30 instead retires during the temporary probe itself.
        let capture = (index == if fail_probe { 30 } else { 0 }).then(|| EditOnDrop {
            edit,
            owner: weak.clone(),
            victim: remove.clone(),
        });
        let row =
            Empty::new("Row").media(Button::new("Go").disabled(index != 30).on_press(move || {
                let _ = &capture;
            }));
        if fail_probe && index == 30 {
            row.content(Unsupported)
        } else {
            row
        }
    })
    .class("h-24")
    .with_focusable_rows([30]);
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    let area = rows
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    (area, victim)
}

fn button(app: &WgpuApp, label: &'static str) -> NodeId {
    let owner = app.core().unwrap();
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    Button::new(label)
        .on_press(|| {})
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap()
}

fn tab_past_empty(fail_probe: bool, reverse: bool, edit: Edit, with_prior: bool) {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let prior = with_prior.then(|| button(&app, "Prior"));
    let (area, victim) = empty_collection(&app, fail_probe, edit);
    let [first, second] = ["First", "Second"].map(|label| button(&app, label));
    assert!(app.update_frame());
    assert!(app.focus_node(if reverse { first } else { area }));
    assert!(app.update_frame());
    let target = if fail_probe && !reverse { first } else { area };
    victim.set(Some(target));
    assert!(app.apply_tab_press(reverse));
    assert!(victim.get().is_none());
    if matches!(edit, Edit::Remove) {
        assert!(app.core().unwrap().borrow().tree().get(target).is_none());
    }
    let expected = match (reverse, edit) {
        (true, Edit::Remove | Edit::Shrink(0)) => prior.unwrap_or(second),
        (true, _) => area,
        (false, _) if fail_probe => second,
        (false, _) => first,
    };
    assert_eq!(app.focused_node(), Some(expected));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(expected));
    let core = app.core().unwrap().borrow();
    assert!(app
        .hit_test_entries()
        .iter()
        .all(|hit| core.tree().get(hit.node).is_some()));
}

#[test]
fn tab_survives_eviction_removing_the_resolved_collection() {
    for reverse in [false, true] {
        tab_past_empty(false, reverse, Edit::Remove, false);
        tab_past_empty(false, reverse, Edit::Remove, true);
    }
}

#[test]
fn tab_rejects_rows_outside_the_live_collection_after_eviction() {
    for reverse in [false, true] {
        for edit in [
            Edit::Shrink(10),
            Edit::Shrink(30),
            Edit::Shrink(0),
            Edit::RemoveRow(30),
        ] {
            tab_past_empty(false, reverse, edit, true);
        }
    }
}

#[test]
fn tab_skips_a_sibling_removed_by_failed_empty_lowering() {
    tab_past_empty(true, false, Edit::Remove, false);
    tab_past_empty(true, false, Edit::Remove, true);
    tab_past_empty(true, true, Edit::Remove, true);
}

#[test]
fn reverse_tab_keeps_its_position_when_the_probe_removes_the_focused_sibling() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let (area, victim) = empty_collection(&app, true, Edit::Remove);
    let first = button(&app, "First");
    button(&app, "Second");
    assert!(app.update_frame());
    assert!(app.focus_node(first));
    victim.set(Some(first));
    assert!(app.apply_tab_press(true));
    assert!(victim.get().is_none());
    assert_eq!(app.focused_node(), Some(area));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(area));
}

#[test]
fn reverse_tab_past_a_failed_empty_row_retires_the_composing_combobox() {
    use mikui_core::components::Combobox;

    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let (area, victim) = empty_collection(&app, true, Edit::Remove);
    let owner = app.core().unwrap().clone();
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    let combo = Combobox::new("Filter")
        .item("One")
        .on_select(|_| panic!("retired option fired"))
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    button(&app, "After");
    assert!(app.update_frame());
    let editor = owner.borrow().tree().get(combo).unwrap().children[0];
    assert!(app.focus_node(editor));
    app.rebuild_scene_from_tree();
    assert!(app.combobox_key(KeyCode::ArrowDown.into(), false, false));
    app.rebuild_scene_from_tree();
    app.ime_target = Some(editor);
    app.apply_text_field_ime(Ime::Enabled);
    assert!(app.apply_text_field_ime(Ime::Preedit("a".into(), Some((0, 1)))));

    victim.set(Some(combo));
    assert!(app.apply_tab_press(true));
    assert!(owner.borrow().tree().get(editor).is_none());
    assert_eq!(app.focused_node(), Some(area));
    assert_eq!(owner.borrow().tree().focused_text_field(), None);
    assert!(app.preedit.is_none());
    assert!(!app.apply_text_field_ime(Ime::Commit("queued".into())));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(area));
    assert!(!app.hit_test_entries().iter().any(|hit| hit.node == editor));
}

#[test]
fn reverse_tab_continues_the_same_gap_when_probe_retirement_shrinks_it() {
    reverse_tab_after_shrink(30);
}

#[test]
fn reverse_tab_continues_the_same_gap_when_eviction_shrinks_it() {
    reverse_tab_after_shrink(0);
}

fn reverse_tab_after_shrink(shrink_at: usize) {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let victim = Rc::new(Cell::new(None));
    let shrink = victim.clone();
    let probes = Rc::new(RefCell::new(Vec::new()));
    let built = probes.clone();
    let mut rows = ScrollArea::windowed(40, NonZeroU32::new(32).unwrap(), move |index| {
        if index >= 20 {
            built.borrow_mut().push(index);
        }
        let capture = (index == shrink_at).then(|| EditOnDrop {
            edit: Edit::Shrink(15),
            owner: weak.clone(),
            victim: shrink.clone(),
        });
        Button::new("Go")
            .disabled(!matches!(index, 10 | 20 | 30))
            .on_press(move || {
                let _ = &capture;
            })
    })
    .class("h-24")
    .with_focusable_rows([10, 20, 30]);
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    let area = rows
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    let after = button(&app, "After");
    assert!(app.update_frame());
    assert!(app.focus_node(after));
    victim.set(Some(area));
    assert!(app.apply_tab_press(true));
    assert!(victim.get().is_none());
    if shrink_at == 30 {
        assert_eq!(*probes.borrow(), [30]);
    } else {
        // Row 30 was probed and mounted once. Never restart at that row.
        assert_eq!(probes.borrow().iter().filter(|&&i| i == 30).count(), 2);
    }
    let expected = {
        let core = owner.borrow();
        let tree = core.tree();
        let row = tree
            .mounted_windowed_rows(area)
            .iter()
            .find(|&&(key, _)| key == 10)
            .unwrap()
            .1;
        tree.get(row).unwrap().children[0]
    };
    assert_eq!(app.focused_node(), Some(expected));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(expected));
}

#[test]
fn tab_enters_an_offscreen_empty_through_its_only_combobox_editor() {
    use mikui_core::components::Combobox;

    for reverse in [false, true] {
        let rows = ScrollArea::windowed(40, NonZeroU32::new(192).unwrap(), |index| {
            let row = Empty::new("Row");
            if matches!(index, 5 | 10 | 30) {
                row.content(
                    Combobox::new("Filter")
                        .item("One")
                        .disabled(index != 10)
                        .on_select(|_| {}),
                )
            } else {
                row
            }
        })
        .class("w-96 h-48")
        .with_focusable_rows([5, 10, 30]);
        let core = Mikui::new()
            .child(rows)
            .child(Button::new("After").on_press(|| {}));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        assert!(app.update_frame());
        let order = app.focus_order();
        assert_eq!(order.len(), 2);
        let area = order[0];
        assert!(app.focus_node(if reverse { order[1] } else { area }));
        assert!(app.update_frame());
        assert!(app.apply_tab_press(reverse));
        let editor = app.focused_node().unwrap();
        assert!(app.update_frame());
        assert_eq!(app.focused_node(), Some(editor));
        let core = app.core().unwrap().borrow();
        let tree = core.tree();
        assert_eq!(tree.focused_text_field(), Some(editor));
        let (combo, state) = combobox::owner(tree, editor).unwrap();
        assert!(!state.disabled);
        assert_eq!(tree.get(combo).unwrap().children, [editor]);
        assert_eq!(app.focus_order(), [area, editor, order[1]]);
    }
}

#[test]
fn failed_probe_removing_the_last_sibling_redraws_even_when_focus_wraps_to_itself() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let (area, victim) = empty_collection(&app, true, Edit::Remove);
    let sibling = button(&app, "Only sibling");
    assert!(app.update_frame());
    assert!(app.focus_node(area));
    assert!(app.update_frame());
    assert!(app.hit_test_entries().iter().any(|hit| hit.node == sibling));
    victim.set(Some(sibling));
    assert!(app.apply_tab_press(false));
    assert!(victim.get().is_none());
    assert_eq!(app.focused_node(), Some(area));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(area));
    assert!(!app.hit_test_entries().iter().any(|hit| hit.node == sibling));
    // Repeating the failed probe with no user edit is a genuine no-op.
    assert!(!app.apply_tab_press(false));
}

#[test]
fn tab_clears_focus_and_composition_when_nested_retirement_removes_every_stop() {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let area = Rc::new(Cell::new(None));
    let sibling = Rc::new(Cell::new(None));
    let remove_area = area.clone();
    let remove_sibling = sibling.clone();
    let mut rows = ScrollArea::windowed(40, NonZeroU32::new(32).unwrap(), move |index| {
        let row = Empty::new("Row");
        if !matches!(index, 0 | 30) {
            return row;
        }
        let capture = EditOnDrop {
            edit: Edit::Remove,
            owner: weak.clone(),
            victim: if index == 30 {
                remove_area.clone()
            } else {
                remove_sibling.clone()
            },
        };
        let row = row.media(Button::new("Go").disabled(true).on_press(move || {
            let _ = &capture;
        }));
        if index == 30 {
            row.content(Unsupported)
        } else {
            row.content(TextField::new("Edit"))
        }
    })
    .class("h-24")
    .with_focusable_rows([30]);
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    area.set(Some(
        rows.lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
            .unwrap(),
    ));
    sibling.set(Some(
        Button::new("Last")
            .on_press(|| {})
            .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
            .unwrap(),
    ));
    assert!(app.update_frame());
    let field = app.focus_order()[1];
    assert!(app.focus_node(field));
    app.ime_target = Some(field);
    app.apply_text_field_ime(Ime::Enabled);
    assert!(app.apply_text_field_ime(Ime::Preedit("a".into(), Some((0, 1)))));

    assert!(app.apply_tab_press(false));
    assert!(area.get().is_none() && sibling.get().is_none());
    assert_eq!(app.focused_node(), None);
    assert_eq!(owner.borrow().tree().focused_text_field(), None);
    assert_eq!(app.pending_ime_target, Some(None));
    assert!(app.preedit.is_none());
    assert!(app.update_frame());
    assert!(!app.apply_tab_press(true));
}

#[test]
fn closing_select_does_not_restore_a_field_removed_during_the_final_walk() {
    use mikui_core::components::Select;

    let core = Mikui::new()
        .child(Select::native("Fruit").option("One"))
        .child(TextField::new("Next"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let victim = Rc::new(Cell::new(None));
    let remove = victim.clone();
    let mut rows = ScrollArea::windowed(1, NonZeroU32::new(32).unwrap(), move |_| {
        let capture = EditOnDrop {
            edit: Edit::Remove,
            owner: weak.clone(),
            victim: remove.clone(),
        };
        Button::new("Row").on_press(move || {
            let _ = &capture;
        })
    })
    .class("h-24");
    let registry = owner.borrow().registry().clone();
    let root = owner.borrow().tree().root();
    let area = rows
        .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
        .unwrap();
    assert!(app.update_frame());
    assert!(app.apply_tab_press(false));
    assert!(app.apply_custom_control_key_down(KeyCode::ArrowDown.into(), false));
    assert!(app.select_is_open(app.focused_node().unwrap()));
    let field = app.focus_order()[1];
    // Closing the Select forces another walk after Tab has chosen the field.
    victim.set(Some(field));
    assert!(owner.borrow_mut().tree_mut().set_windowed_count(area, 0));
    assert!(app.apply_tab_press(false));
    assert!(owner.borrow().tree().get(field).is_none());
    assert_eq!(app.focused_node(), None);
    assert_eq!(owner.borrow().tree().focused_text_field(), None);
}
