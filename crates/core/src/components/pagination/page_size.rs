//! Combine an ordinary page-size field with the links it accompanies.
use super::PaginationLinks;
use crate::components::{Field, FieldOrientation, Select, View};

impl PaginationLinks {
    /// The caller supplies options, selection and any change handler. Resizing
    /// the page does not itself follow a link or change the current page.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn with_page_size(self, label: impl Into<String>, select: Select) -> View {
        let style = mikui_style::pagination::page_size();
        let field = Field::new(label, select.with_default_width(style.select))
            .orientation(FieldOrientation::Horizontal)
            .class(style.field);
        View::new()
            .class(style.row)
            .child(field)
            .child(self.inline())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{label, Mikui, SelectOption};

    #[test]
    fn size_field_preserves_width_id_and_label_association() {
        let kinds: [fn() -> Select; 2] = [|| Select::native("Rows"), Select::new];
        for (kind, classes, width) in kinds.into_iter().flat_map(|kind| {
            [
                (
                    kind,
                    "shrink-0",
                    mikui_style::pagination::page_size().select,
                ),
                (kind, "shrink-0 w-24", "w-24"),
            ]
        }) {
            let field = kind()
                .id("row-count")
                .class(classes)
                .item(SelectOption::new("10", "10"))
                .selected(0);
            let app = Mikui::new().child(
                PaginationLinks::new()
                    .page("1", "#one", true)
                    .with_page_size("Rows", field),
            );
            let tree = app.tree();
            let id = tree
                .nodes()
                .find_map(|node| label::associated_control(tree, node.id))
                .expect("label resolves to the select");
            let control = tree.get(id).unwrap();
            let tokens = control.class.raw().split_whitespace().collect::<Vec<_>>();
            assert!(tokens.contains(&"shrink-0"));
            assert_eq!(
                tokens
                    .into_iter()
                    .filter(|t| t.starts_with("w-"))
                    .collect::<Vec<_>>(),
                [width]
            );
        }
    }
}
