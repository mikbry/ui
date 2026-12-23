//! Shared comparison geometry. The same row descriptor drives all three panes.
use mikui_core::components::{Component, Separator, View};

pub(super) struct Rows {
    remaining: std::vec::IntoIter<serde_json::Value>,
    column: View,
    first: bool,
    /// Mount only these examples: a component taller than a WebGPU texture is
    /// compared in parts (#1303).
    only: Option<Vec<String>>,
}

/// The space above an example. Every row but the first starts with a line,
/// drawn here so that an open overlay covers it. The canvas gives a separator
/// only a numeric width, so it is wider than any pane and clipped.
pub(super) fn row_top(first: bool) -> View {
    let top = View::new().class("overflow-hidden w-full shrink-0 h-6");
    if first {
        top
    } else {
        top.child(Separator::new().class("w-360"))
    }
}

impl Rows {
    pub(super) fn new(descriptor: &str) -> Self {
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(descriptor).expect("row descriptor");
        Self {
            remaining: rows.into_iter(),
            column: View::new().class("flex flex-col w-full"),
            first: true,
            #[cfg(target_arch = "wasm32")]
            only: super::viewer::rows(),
            #[cfg(not(target_arch = "wasm32"))]
            only: None,
        }
    }

    pub(super) fn sample(mut self, id: &str, body: impl Component + 'static) -> Self {
        let row = self.remaining.next().expect("missing row");
        assert_eq!(row["id"], id);
        let height = row["height"].as_u64().expect("row height");
        assert!(height >= 24 && height.is_multiple_of(4));
        if self
            .only
            .as_ref()
            .is_some_and(|only| !only.iter().any(|kept| kept == id))
        {
            return self;
        }
        let frame = row["frame"].as_str();
        let body = View::new()
            .class("w-full flex flex-col items-center")
            .child(body);
        let body = match frame {
            Some("fill") => body.class(format!(
                "w-full flex flex-col items-center h-{}",
                (height - 24) / 4
            )),
            Some("center" | "inset") => {
                let inset = if frame == Some("inset") { " p-6" } else { "" };
                View::new()
                    .class(format!(
                        "w-full flex flex-col justify-center h-{}{inset}",
                        (height - 24) / 4
                    ))
                    .child(body)
            }
            _ => body,
        };
        let container = View::new()
            .class(format!(
                "sample-row sample-id-{id} flex flex-col w-full shrink-0 h-{}",
                height / 4
            ))
            .child(row_top(self.first))
            .child(View::new().class("flex flex-col w-full px-2").child(body));
        self.first = false;
        self.column = self.column.child(container);
        self
    }

    pub(super) fn finish(self) -> View {
        assert_eq!(self.remaining.len(), 0, "missing example");
        self.column
    }
}

#[cfg(test)]
mod tests {
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn only_the_selected_examples_mount() {
        let descriptor =
            r#"[{"id":"a","height":40},{"id":"b","height":48},{"id":"c","height":56}]"#;
        let mut rows = super::Rows::new(descriptor);
        rows.only = Some(vec!["b".into(), "c".into()]);
        let rows = ["a", "b", "c"].into_iter().fold(rows, |rows, id| {
            rows.sample(id, mikui_core::components::Text::new(id))
        });
        let app = Mikui::new().child(rows.finish());
        let ids: Vec<_> = app
            .tree()
            .nodes()
            .filter_map(|node| {
                let mut classes = node.class.raw().split_whitespace();
                classes.find_map(|class| class.strip_prefix("sample-id-"))
            })
            .collect();
        assert_eq!(ids, ["b", "c"]);
    }

    #[test]
    fn attachment_examples_mount_real_controls() {
        let app = Mikui::new().child(crate::viewer_attachment::examples());
        assert_eq!(
            app.tree()
                .nodes()
                .filter(|node| matches!(node.kind, NodeKind::Image(_)))
                .count(),
            7
        );
    }

    #[test]
    fn badge_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_badge::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-badge-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn breadcrumb_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_breadcrumb::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-breadcrumb-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn avatar_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_avatar::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-avatar-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn bubble_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_bubble::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-bubble-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn card_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_card::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-card-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn calendar_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_calendar::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-calendar-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn carousel_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_carousel::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-carousel-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn chart_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_chart::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-chart-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn checkbox_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_checkbox::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-checkbox-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn code_block_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_code_block::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-code-block-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn collapsible_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_collapsible::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-collapsible-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn combobox_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_combobox::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-combobox-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn command_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_command::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-command-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn data_table_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_data_table::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-data-table-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn direction_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_direction::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-direction-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn context_menu_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_context_menu::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-context-menu-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn dialog_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_dialog::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-dialog-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn date_picker_examples_match_rows() {
        let app = Mikui::new().child(crate::viewer_date_picker::examples());
        let count = app
            .tree()
            .nodes()
            .filter(|n| {
                n.class
                    .raw()
                    .split_whitespace()
                    .any(|token| token == "sample-row")
            })
            .count();
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../viewer-date-picker-rows.json")).unwrap();
        assert_eq!(count, rows.len());
    }

    #[test]
    fn alert_examples_mount_real_controls() {
        for (root, kind, expected) in [
            (crate::viewer_alert::examples(), "alert", 8),
            (
                crate::viewer_alert_dialog::examples(),
                "alert_dialog_trigger",
                8,
            ),
        ] {
            let app = Mikui::new().child(root);
            let tree = app.tree();
            let count = tree
                .nodes()
                .filter(|node| {
                    matches!(
                        &node.kind,
                        NodeKind::Custom { type_name, .. } if type_name == kind
                    )
                })
                .count();
            assert_eq!(count, expected, "{kind}");
        }
    }
}
