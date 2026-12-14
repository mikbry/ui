//! Keep the filter, column controls and keyed payment rows mounted while
//! changing the visible subset. Only Pagination's fixed targets change.
use mikui_core::components::{LowerToTree, Mikui, Text};
use mikui_core::headless::{DataTableRow, PageSelection};
use mikui_runtime::{AppTree, ClassParseError, NodeId, NodeKind};

use crate::payments::{Action, Payment, Payments, Projection, PAYMENTS};

pub struct Preview {
    payments: Payments,
    parent: NodeId,
    field: NodeId,
    page_box: NodeId,
    sort: NodeId,
    body: NodeId,
    rows: Vec<(Payment, NodeId, NodeId)>,
    empty: NodeId,
    summary: NodeId,
    pagination: NodeId,
}

impl Preview {
    pub fn mount(core: &mut Mikui, parent: NodeId) -> Result<Self, ClassParseError> {
        let payments = Payments::default();
        let registry = core.registry().clone();
        let tree = core.tree_mut();
        let field = payments.filter().lower_to_tree(tree, parent, &registry)?;
        let table = payments
            .table(PAYMENTS.iter(), Projection::Native)
            .row(Payments::empty_row())
            .lower_to_tree(tree, parent, &registry)?;
        let child = |id, index: usize| tree.get(id).unwrap().children[index];
        let header = child(child(table, 0), 0);
        let page_box = child(child(header, 0), 0);
        let sort = child(child(header, 2), 0);
        let body = child(table, 1);
        let rows = PAYMENTS
            .iter()
            .enumerate()
            .map(|(index, payment)| {
                let row = child(body, index);
                (*payment, row, child(child(row, 0), 0))
            })
            .collect();
        let empty = child(body, PAYMENTS.len());
        let summary = Text::new(payments.summary()).lower_to_tree(tree, parent, &registry)?;
        let pagination = payments
            .pagination()
            .lower_to_tree(tree, parent, &registry)?;
        let preview = Self {
            payments,
            parent,
            field,
            page_box,
            sort,
            body,
            rows,
            empty,
            summary,
            pagination,
        };
        preview.project(tree)?;
        Ok(preview)
    }

    /// Checkbox and TextField activations write their values into the tree.
    /// Read them after the WGPU event handler releases its borrow.
    pub fn sync(&mut self, core: &mut Mikui) -> Result<bool, ClassParseError> {
        let tree = core.tree();
        let model = &self.payments.model;
        let old_page = (model.page(), model.pages());
        let checked = |id| matches!(&tree.get(id).unwrap().kind, NodeKind::Custom { props, .. } if props["checked"] == true);
        let action = if checked(self.page_box) != (model.page_selection() == PageSelection::All) {
            Some(Action::SelectPage(checked(self.page_box)))
        } else {
            self.rows.iter().find_map(|&(payment, _, checkbox)| {
                let id = payment.id;
                let value = checked(checkbox);
                (value != model.is_selected(id)).then_some(Action::Select(id, value))
            })
        };
        let NodeKind::TextField(field) = &tree.get(self.field).unwrap().kind else {
            unreachable!()
        };
        let mut changed = self.payments.model.set_filter(&field.value);
        changed |= self.payments.flush();
        if let Some(action) = action {
            self.payments.dispatch(action);
            changed = true;
        }
        if changed {
            self.project(core.tree_mut())?;
            let model = &self.payments.model;
            if old_page != (model.page(), model.pages()) {
                let registry = core.registry().clone();
                let tree = core.tree_mut();
                let next =
                    self.payments
                        .pagination()
                        .lower_to_tree(tree, self.parent, &registry)?;
                tree.remove_node(self.pagination);
                self.pagination = next;
            }
        }
        Ok(changed)
    }

    fn project(&self, tree: &mut AppTree) -> Result<(), ClassParseError> {
        let model = &self.payments.model;
        let selection = model.page_selection();
        set_box(
            tree,
            self.page_box,
            selection == PageSelection::All,
            selection == PageSelection::Mixed,
            selection == PageSelection::Disabled,
        );
        tree.set_button_label(self.sort, self.payments.sort_label());
        tree.set_text(self.summary, &self.payments.summary());
        let mut order = Vec::new();
        for payment in model.visible() {
            let &(_, row, _) = self.rows.iter().find(|r| r.0.id == payment.id).unwrap();
            order.push(row);
        }
        for &(payment, row, checkbox) in &self.rows {
            let selected = model.is_selected(payment.id);
            let visible = order.contains(&row);
            if !visible {
                order.push(row);
            }
            tree.set_class(
                row,
                if !visible {
                    "hidden"
                } else if selected {
                    "bg-accent"
                } else {
                    ""
                },
            )?;
            set_box(tree, checkbox, selected, false, payment.disabled());
        }
        tree.set_class(
            self.empty,
            if model.visible().len() == 0 {
                ""
            } else {
                "hidden"
            },
        )?;
        order.push(self.empty);
        tree.reorder_children(self.body, &order);
        Ok(())
    }
}

fn set_box(tree: &mut AppTree, node: NodeId, checked: bool, mixed: bool, disabled: bool) {
    let NodeKind::Custom { props, .. } = &tree.get(node).unwrap().kind else {
        unreachable!()
    };
    let mut props = props.clone();
    props["checked"] = checked.into();
    props["indeterminate"] = mixed.into();
    props["disabled"] = disabled.into();
    tree.set_custom_props(node, &props);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::checkbox;
    use mikui_runtime::{access_semantics, AccessRole};
    use mikui_wgpu::{pointer::KeyboardActivation, WgpuApp};
    use std::rc::Rc;

    fn press(app: &mut WgpuApp, id: NodeId, key: &str) {
        let mut core = app.core().unwrap().borrow_mut();
        let tree = core.tree_mut();
        let width = app.scene().viewport.width;
        let press = KeyboardActivation::new(tree, id, width, key).unwrap();
        let action = press
            .release(tree, id, Some(id), width, key)
            .unwrap()
            .unwrap();
        tree.fire_action(action);
    }

    #[test]
    fn catalogue_routes_hits_and_drops_the_preview_on_switch() {
        use crate::catalogue::{find, Catalogue};
        use mikui_wgpu::{pointer::hit_test, Point};

        let (core, mut catalogue) = Catalogue::build(|_| {}).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        catalogue
            .select(&mut app, find("data-table").unwrap())
            .unwrap();
        assert!(app.update_frame());
        let sort = core
            .borrow()
            .tree()
            .nodes()
            .find(|node| matches!(&node.kind, NodeKind::Button(button) if button.label == "Email"))
            .unwrap()
            .id;
        let hits = app.hit_test_entries();
        let rect = hits.iter().find(|hit| hit.node == sort).unwrap().rect;
        let center = Point {
            x: rect.origin.x + rect.size.width / 2.0,
            y: rect.origin.y + rect.size.height / 2.0,
        };
        let hit = hit_test(hits, center).unwrap();
        assert_eq!(hit.node, sort);
        let action = hit.action.unwrap();
        core.borrow_mut().tree_mut().fire_action(action);
        catalogue.sync(&mut app).unwrap();
        assert!(app.update_frame());
        let name = access_semantics(core.borrow().tree().get(sort).unwrap()).name;
        assert_eq!(name.as_deref(), Some("Email ascending"));

        catalogue.select(&mut app, find("table").unwrap()).unwrap();
        catalogue.sync(&mut app).unwrap();
        let core = core.borrow();
        assert!(core.tree().get(sort).is_none());
        assert!(!core.tree().actions().contains(action));
    }

    #[test]
    fn retained_rows_and_controls_track_the_model_after_keyboard_activation() {
        let mut core = Mikui::new();
        let parent = core.tree().root();
        let mut preview = Preview::mount(&mut core, parent).unwrap();
        let mut app = crate::desktop::renderer(core).unwrap();
        let core = Rc::clone(app.core().unwrap());
        let present = |app: &mut WgpuApp, preview: &mut Preview| {
            assert!(preview.sync(&mut core.borrow_mut()).unwrap());
            assert!(app.update_frame());
            assert!(!preview.sync(&mut core.borrow_mut()).unwrap());
        };
        let hit = |app: &WgpuApp, id| app.hit_test_entries().iter().any(|entry| entry.node == id);
        let checked = |id, key: &str| matches!(&core.borrow().tree().get(id).unwrap().kind, NodeKind::Custom{props,..} if props[key] == true);
        let (_, ken_row, ken) = preview.rows[0];
        let (_, silas_row, silas) = preview.rows[3];
        let failed = preview.rows[4].2;
        assert!(app.update_frame());
        #[cfg(feature = "slug")]
        assert!(app.slug_font_id().is_some());
        for role in [
            AccessRole::Table,
            AccessRole::RowGroup,
            AccessRole::Row,
            AccessRole::ColumnHeader,
            AccessRole::Cell,
            AccessRole::TextField,
        ] {
            assert!(core
                .borrow()
                .tree()
                .nodes()
                .any(|n| access_semantics(n).role == role));
        }
        assert!(hit(&app, ken) && hit(&app, preview.sort) && !hit(&app, silas));
        checkbox::activate(core.borrow_mut().tree_mut(), ken);
        present(&mut app, &mut preview);
        assert!(checked(preview.page_box, "indeterminate"));
        let next = *core
            .borrow()
            .tree()
            .get(preview.pagination)
            .unwrap()
            .children
            .last()
            .unwrap();
        press(&mut app, next, "Enter");
        present(&mut app, &mut preview);
        assert!(!hit(&app, ken) && hit(&app, silas));
        assert!(checked(failed, "disabled"));
        checkbox::activate(core.borrow_mut().tree_mut(), failed);
        assert!(!preview.sync(&mut core.borrow_mut()).unwrap());
        checkbox::activate(core.borrow_mut().tree_mut(), preview.page_box);
        present(&mut app, &mut preview);
        assert!(checked(silas, "checked") && !checked(failed, "checked"));
        press(&mut app, preview.sort, " ");
        present(&mut app, &mut preview);
        assert_eq!(
            core.borrow().tree().get(preview.body).unwrap().children[2],
            ken_row
        );
        assert!(checked(ken, "checked"));
        let field = preview.field;
        core.borrow_mut().tree_mut().focus_text_field(field);
        for query in ["z", "Silas", ""] {
            core.borrow_mut()
                .tree_mut()
                .set_text_field_value(field, query, query.len(), None);
            present(&mut app, &mut preview);
            let core = core.borrow();
            assert_eq!(core.tree().focused_text_field(), Some(field));
            assert_eq!(checked(preview.page_box, "disabled"), query == "z");
            assert_eq!(
                core.tree().get(preview.empty).unwrap().resolved.hidden,
                query != "z"
            );
            if query == "Silas" {
                assert_eq!(
                    core.tree().get(preview.body).unwrap().children[0],
                    silas_row
                );
                assert!(checked(preview.page_box, "checked"));
            }
        }
        assert_eq!(preview.payments.summary(), "2 of 5 rows selected");
    }
}
