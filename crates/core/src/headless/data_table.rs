//! Single-column Data Table model. The model owns the source order and
//! selection, independent of the lifetime or position of rendered rows.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAction {
    Sort,
    Previous,
    Next,
    Column(usize, bool),
}

/// Supply an immutable, unique ID and the text column to filter and sort.
pub trait DataTableRow {
    fn id(&self) -> &str;
    fn key(&self) -> &str;
    fn disabled(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableSort {
    #[default]
    Unsorted,
    Ascending,
    Descending,
}

/// Selection of enabled rows on the visible page only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSelection {
    Disabled,
    None,
    Mixed,
    All,
}

/// Filter by case-insensitive substring, then stably sort and page matches.
/// Changing the filter or sort returns to page one without clearing selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataTable<R> {
    rows: Vec<R>,
    keys: Vec<String>,
    filtered: Vec<usize>,
    filter: String,
    sort: TableSort,
    page: usize,
    page_size: usize,
    selected: BTreeSet<String>,
    hidden_columns: BTreeSet<usize>,
}

impl<R: DataTableRow> DataTable<R> {
    /// Reject ambiguous identities and zero-sized pages.
    pub fn new(rows: Vec<R>, page_size: usize) -> Option<Self> {
        let mut ids = BTreeSet::new();
        if page_size == 0
            || rows
                .iter()
                .any(|r| r.id().is_empty() || !ids.insert(r.id()))
        {
            return None;
        }
        Some(Self {
            keys: rows.iter().map(|r| r.key().to_lowercase()).collect(),
            filtered: (0..rows.len()).collect(),
            rows,
            filter: String::new(),
            sort: TableSort::Unsorted,
            page: 1,
            page_size,
            selected: BTreeSet::new(),
            hidden_columns: BTreeSet::new(),
        })
    }

    /// Stable source order, independent of filters or pagination.
    pub fn rows(&self) -> &[R] {
        &self.rows
    }

    pub fn hidden_columns(&self) -> &BTreeSet<usize> {
        &self.hidden_columns
    }

    pub fn apply(&mut self, action: TableAction) {
        match action {
            TableAction::Sort => self.toggle_sort(),
            TableAction::Previous => {
                self.set_page(self.page.saturating_sub(1));
            }
            TableAction::Next => {
                self.set_page(self.page.saturating_add(1));
            }
            TableAction::Column(index, true) => {
                self.hidden_columns.remove(&index);
            }
            TableAction::Column(index, false) => {
                self.hidden_columns.insert(index);
            }
        }
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn set_filter(&mut self, value: &str) -> bool {
        if self.filter == value {
            return false;
        }
        value.clone_into(&mut self.filter);
        self.refresh();
        true
    }

    pub fn sort(&self) -> TableSort {
        self.sort
    }

    pub fn toggle_sort(&mut self) {
        self.sort = match self.sort {
            TableSort::Ascending => TableSort::Descending,
            _ => TableSort::Ascending,
        };
        self.refresh();
    }

    fn refresh(&mut self) {
        self.page = 1;
        let needle = self.filter.to_lowercase();
        self.filtered.clear();
        self.filtered
            .extend((0..self.rows.len()).filter(|&i| self.keys[i].contains(&needle)));
        // Stable ties retain the original input order in both directions.
        match self.sort {
            TableSort::Unsorted => {}
            TableSort::Ascending => self.filtered.sort_by_key(|&i| &self.keys[i]),
            TableSort::Descending => self
                .filtered
                .sort_by_key(|&i| std::cmp::Reverse(&self.keys[i])),
        }
    }

    /// One-based, like Pagination. An empty result has one inert page.
    pub fn page(&self) -> usize {
        self.page
    }

    pub fn pages(&self) -> usize {
        self.filtered.len().div_ceil(self.page_size).max(1)
    }

    pub fn set_page(&mut self, page: usize) -> bool {
        if page == self.page || !(1..=self.pages()).contains(&page) {
            return false;
        }
        self.page = page;
        true
    }

    fn page_range(&self) -> std::ops::Range<usize> {
        let start = (self.page - 1) * self.page_size;
        start
            ..start
                .saturating_add(self.page_size)
                .min(self.filtered.len())
    }

    pub fn visible(&self) -> impl ExactSizeIterator<Item = &R> {
        self.filtered[self.page_range()]
            .iter()
            .map(|&i| &self.rows[i])
    }

    pub fn is_selected(&self, id: &str) -> bool {
        self.selected.contains(id)
    }

    /// (selected matches, total matches) across all pages.
    pub fn filtered_counts(&self) -> (usize, usize) {
        let count = self
            .filtered
            .iter()
            .filter(|&&i| self.is_selected(self.rows[i].id()))
            .count();
        (count, self.filtered.len())
    }

    pub fn page_selection(&self) -> PageSelection {
        let mut selected = false;
        let mut unselected = false;
        for row in self.visible().filter(|r| !r.disabled()) {
            if self.is_selected(row.id()) {
                selected = true;
            } else {
                unselected = true;
            }
        }
        match (selected, unselected) {
            (false, false) => PageSelection::Disabled,
            (false, true) => PageSelection::None,
            (true, false) => PageSelection::All,
            (true, true) => PageSelection::Mixed,
        }
    }

    /// Initialize selection across all pages before accepting user actions.
    pub(crate) fn with_initial_selection(mut self, checked: impl Fn(&R) -> bool) -> Self {
        self.selected = self
            .rows
            .iter()
            .filter(|row| checked(row))
            .map(|row| row.id().to_owned())
            .collect();
        self
    }

    /// Ignore stale, off-page and disabled targets.
    pub fn set_selected(&mut self, id: &str, checked: bool) -> bool {
        if !self.visible().any(|r| r.id() == id && !r.disabled()) {
            return false;
        }
        if checked {
            self.selected.insert(id.to_owned())
        } else {
            self.selected.remove(id)
        }
    }

    pub fn select_page(&mut self, checked: bool) {
        for &i in &self.filtered[self.page_range()] {
            let row = &self.rows[i];
            if !row.disabled() {
                if checked {
                    self.selected.insert(row.id().to_owned());
                } else {
                    self.selected.remove(row.id());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy)]
    struct Row(&'static str, &'static str, bool);
    impl DataTableRow for Row {
        fn id(&self) -> &str {
            self.0
        }
        fn key(&self) -> &str {
            self.1
        }
        fn disabled(&self) -> bool {
            self.2
        }
    }

    fn table() -> DataTable<Row> {
        DataTable::new(
            vec![
                Row("z", "Éva", false),
                Row("b", "Ada", false),
                Row("a", "ADA", false),
                Row("d", "Ben", true),
            ],
            2,
        )
        .unwrap()
    }

    fn ids(table: &DataTable<Row>) -> Vec<&str> {
        table.visible().map(|r| r.id()).collect()
    }

    #[test]
    fn stable_ties_filter_before_paging_and_page_bounds() {
        let mut t = table();
        assert_eq!(ids(&t), ["z", "b"]);
        assert!(!t.set_page(0));
        assert!(!t.set_page(usize::MAX));
        assert!(t.set_page(2));
        t.toggle_sort();
        assert_eq!(ids(&t), ["b", "a"]);
        t.toggle_sort();
        assert_eq!(ids(&t), ["z", "d"]);
        t.set_page(2);
        assert_eq!(ids(&t), ["b", "a"]);
        assert!(!t.set_filter(""));
        assert_eq!(t.page(), 2);
        assert!(t.set_filter("é"));
        assert_eq!(t.page(), 1);
        assert_eq!(ids(&t), ["z"]);
        assert_eq!(t.pages(), 1);
        t.set_filter("da");
        assert_eq!(ids(&t), ["b", "a"]);
    }

    #[test]
    fn selection_is_keyed_and_page_scoped() {
        let mut t = table();
        assert_eq!(t.page_selection(), PageSelection::None);
        assert!(t.set_selected("b", true));
        assert!(!t.set_selected("b", true));
        assert_eq!(t.page_selection(), PageSelection::Mixed);
        t.select_page(true);
        assert_eq!(t.filtered_counts(), (2, 4));
        t.set_page(2);
        assert!(!t.set_selected("z", false));
        assert!(!t.set_selected("d", true));
        assert!(!t.set_selected("missing", true));
        t.select_page(true);
        assert_eq!(t.page_selection(), PageSelection::All);
        assert_eq!(t.filtered_counts(), (3, 4));
        t.toggle_sort();
        t.set_filter("Ada");
        assert_eq!(t.filtered_counts(), (2, 2));
        t.select_page(false);
        t.set_filter("");
        assert_eq!(t.filtered_counts(), (1, 4));
        assert!(t.is_selected("z"));
        assert!(!t.is_selected("d"));
    }

    #[test]
    fn empty_and_disabled_results_are_inert() {
        let mut t = table();
        t.set_selected("b", true);
        for query in ["ben", "missing"] {
            t.set_filter(query);
            assert_eq!(t.page_selection(), PageSelection::Disabled);
            assert!(!t.set_page(2));
            t.select_page(true);
            t.select_page(false);
            assert!(t.is_selected("b"));
            assert!(!t.is_selected("d"));
        }
        let empty = DataTable::<Row>::new(vec![], usize::MAX).unwrap();
        assert_eq!(empty.visible().len(), 0);
        assert_eq!(empty.pages(), 1);
        let row = Row("a", "one", false);
        assert!(DataTable::new(vec![row, row], 2).is_none());
        assert!(DataTable::new(vec![Row("", "", false)], 1).is_none());
        assert!(DataTable::new(vec![row], 0).is_none());
    }
}
