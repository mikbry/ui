use std::num::NonZeroU32;

use mikui_runtime::{AppTree, ClassParseError, NodeId, StyleClass, WindowedRows};

use super::{Component, LowerToTree, LoweringRegistry};

type RowBuilder = Box<dyn Fn(usize) -> Box<dyn Component>>;

/// Cross-platform `ScrollArea` container — a [`super::View`]-shaped flex
/// container whose children always lay out at their own natural height
/// regardless of this box's own height budget, so content taller than the
/// box becomes overflow for the box to show/scroll instead of something to
/// compress. Every backend renders it through its own native scroll
/// primitive (`mikui-web`: a real `overflow-y: auto`; `mikui-graphics`: the
/// existing `components::scroll_area`/`scrollbar` chrome). See ADR 0015 for
/// the promotion process this follows (`Card`/`TextField`/`Image` before
/// it).
pub struct ScrollArea {
    class: String,
    retired: mikui_runtime::tree::Retired,
    children: Vec<Box<dyn Component>>,
    windowed: Option<(WindowedRows, RowBuilder)>,
    focusable_rows: Option<Vec<usize>>,
    horizontal_scrollbar: bool,
    origin: crate::origin::Origin,
}

impl ScrollArea {
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn new() -> Self {
        Self {
            origin: crate::origin::Origin::caller(),
            class: String::new(),
            retired: Default::default(),
            children: Vec::new(),
            windowed: None,
            focusable_rows: None,
            horizontal_scrollbar: false,
        }
    }

    pub fn class(mut self, class: impl Into<String>) -> Self {
        self.class = class.into();
        self
    }

    /// Draw a second bar for the horizontal axis. The area scrolls both
    /// ways without it.
    pub fn horizontal_scrollbar(mut self) -> Self {
        self.horizontal_scrollbar = true;
        self
    }

    pub fn child(mut self, child: impl Component + 'static) -> Self {
        assert!(
            self.windowed.is_none(),
            "windowed ScrollArea owns its children"
        );
        self.children.push(Box::new(child));
        self
    }

    /// Build a vertical, fixed-height collection lazily. Use a bounded
    /// viewport (for example `h-48`) and give each row content that fits
    /// its slot. Each item occupies one terminal line in the console.
    /// The row index is its stable key while it stays mounted.
    #[cfg_attr(debug_assertions, track_caller)]
    pub fn windowed<C: Component + 'static>(
        count: usize,
        row_height: NonZeroU32,
        row: impl Fn(usize) -> C + 'static,
    ) -> Self {
        Self {
            windowed: Some((
                WindowedRows { count, row_height },
                Box::new(move |index| Box::new(row(index))),
            )),
            ..Self::new()
        }
    }

    /// Supply every row index that can contain a keyboard Tab stop.
    /// Windowed areas use this index to skip text-only rows during keyboard
    /// traversal. An empty index describes a collection with no row controls.
    pub fn with_focusable_rows(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.focusable_rows = Some(indices.into_iter().collect());
        self
    }

    pub fn class_name(&self) -> &str {
        &self.class
    }

    pub fn children_len(&self) -> usize {
        self.children.len()
    }
}

impl Default for ScrollArea {
    #[cfg_attr(debug_assertions, track_caller)]
    fn default() -> Self {
        Self::new()
    }
}

impl Component for ScrollArea {}

impl LowerToTree for ScrollArea {
    fn lower_to_tree(
        &mut self,
        tree: &mut AppTree,
        parent: NodeId,
        registry: &LoweringRegistry,
    ) -> Result<NodeId, ClassParseError> {
        let _origin = self.origin.enter();
        let class = std::mem::take(&mut self.class);
        let style = StyleClass::from_str(class);
        let _ = style.parse()?;
        let id = tree.push_scroll_area_unchecked(parent, style);
        if self.horizontal_scrollbar {
            tree.set_presentation(id, mikui_runtime::view_geometry::HorizontalScrollbar);
        }
        if let Some((spec, build)) = self.windowed.take() {
            let registry = registry.clone();
            tree.install_windowed_rows(id, spec, move |tree, row, index| {
                registry.lower_boxed(build(index), tree, row).map(|_| ())
            });
            if let Some(indices) = self.focusable_rows.take() {
                tree.set_windowed_focusable_rows(id, indices);
            }
        }
        registry.lower_children(&mut self.children, &mut self.retired.scope(tree), id)?;
        Ok(id)
    }
}
