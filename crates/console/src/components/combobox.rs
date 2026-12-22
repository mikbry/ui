//! One retained field per Combobox. Result rows never enter the page or tab order.

use mikui_core::components::combobox::Snapshot;
use mikui_runtime::NodeId;

const MAX_RESULTS: usize = 5;

#[derive(Clone, Debug)]
pub struct ConsoleCombobox {
    pub node: NodeId,
    pub label: String,
    pub placeholder: String,
    pub value: Option<String>,
    pub query: String,
    pub open: bool,
    pub disabled: bool,
    pub dimmed: bool,
    pub scroll_area: Option<NodeId>,
    pub(crate) empty_message: String,
    results: Vec<ResultRow>,
}

#[derive(Clone, Debug)]
pub(crate) struct ResultRow {
    pub index: usize,
    pub label: String,
    pub disabled: bool,
    pub highlighted: bool,
    pub committed: bool,
}

impl ConsoleCombobox {
    pub(super) fn read(
        node: NodeId,
        props: &serde_json::Value,
        dimmed: bool,
        scroll_area: Option<NodeId>,
    ) -> Option<Self> {
        let Snapshot {
            model,
            label,
            placeholder,
            empty_message,
            disabled,
            ..
        } = Snapshot::from_props(props)?;
        let open = model.is_open() && !disabled;
        let mut results = Vec::new();
        if open {
            let visible: Vec<_> = (0..model.len())
                .filter(|&i| model.is_item_visible(i))
                .collect();
            let active = visible.iter().position(|&i| model.is_selected(i));
            for &index in window(&visible, active, MAX_RESULTS) {
                results.push(ResultRow {
                    index,
                    label: model.items()[index].label().to_owned(),
                    disabled: model.is_item_disabled(index),
                    highlighted: model.is_selected(index),
                    committed: model.is_value(index),
                });
            }
        }
        Some(Self {
            node,
            label,
            placeholder,
            empty_message,
            disabled,
            open,
            dimmed,
            scroll_area,
            query: model.query().to_owned(),
            value: model.value().map(|i| model.items()[i].label().to_owned()),
            results,
        })
    }

    pub(crate) fn results(&self, capacity: usize) -> &[ResultRow] {
        let active = self.results.iter().position(|row| row.highlighted);
        window(&self.results, active, capacity)
    }
}

fn window<T>(rows: &[T], active: Option<usize>, capacity: usize) -> &[T] {
    let count = rows.len().min(capacity);
    let start = active
        .unwrap_or_default()
        .saturating_sub(count / 2)
        .min(rows.len() - count);
    &rows[start..start + count]
}
