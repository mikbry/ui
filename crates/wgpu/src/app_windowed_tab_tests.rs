use super::*;
use mikui_core::components::{Button, Component, Empty, LowerToTree, Mikui, ScrollArea, TextField};
use mikui_runtime::tree::Retired;
use std::{num::NonZeroU32, rc::Weak};

struct Unsupported;
impl Component for Unsupported {}

struct RemoveOnDrop {
    owner: Weak<RefCell<Mikui>>,
    victim: Rc<Cell<Option<NodeId>>>,
}

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let Some(id) = self.victim.take() else { return };
        let owner = self.owner.upgrade().unwrap();
        Retired::with_borrow(&owner, |core, retired| {
            retired.scope(core.tree_mut()).remove_node(id).unwrap();
        });
    }
}

fn tab_past_empty(fail_probe: bool, reverse: bool) {
    let mut app = WgpuApp::with_app_tree(Mikui::new(), WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let victim = Rc::new(Cell::new(None));
    let remove = victim.clone();
    let mut rows = ScrollArea::windowed(40, NonZeroU32::new(32).unwrap(), move |index| {
        // Row 0 retires only after the new window is accepted. A failed
        // row 30 instead retires during the temporary probe itself.
        let capture = (index == if fail_probe { 30 } else { 0 }).then(|| RemoveOnDrop {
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
    let [first, second] = ["First", "Second"].map(|label| {
        Button::new(label)
            .on_press(|| {})
            .lower_to_tree(owner.borrow_mut().tree_mut(), root, &registry)
            .unwrap()
    });
    assert!(app.update_frame());
    assert!(app.focus_node(if reverse { first } else { area }));
    let removed = if fail_probe { first } else { area };
    victim.set(Some(removed));
    assert!(app.apply_tab_press(reverse));
    assert!(victim.get().is_none());
    assert!(owner.borrow().tree().get(removed).is_none());
    let expected = if fail_probe || reverse { second } else { first };
    assert_eq!(app.focused_node(), Some(expected));
    assert!(app.update_frame());
    assert_eq!(app.focused_node(), Some(expected));
}

#[test]
fn tab_survives_eviction_removing_the_resolved_collection() {
    tab_past_empty(false, false);
    tab_past_empty(false, true);
}

#[test]
fn tab_skips_a_sibling_removed_by_failed_empty_lowering() {
    tab_past_empty(true, false);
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
        let capture = RemoveOnDrop {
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
        .child(Select::new().option("One"))
        .child(TextField::new("Next"));
    let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
    let owner = app.core().unwrap().clone();
    let weak = Rc::downgrade(&owner);
    let victim = Rc::new(Cell::new(None));
    let remove = victim.clone();
    let mut rows = ScrollArea::windowed(1, NonZeroU32::new(32).unwrap(), move |_| {
        let capture = RemoveOnDrop {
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
