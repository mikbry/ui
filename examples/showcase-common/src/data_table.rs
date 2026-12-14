//! Payments from the pinned new-york-v4 data-table-demo.tsx. Three rows per
//! page and a disabled failed payment exercise the page checkbox boundaries.
use std::{cell::Cell, rc::Rc};

pub use mikui_core::components::Mikui as CoreMikui;
use mikui_core::components::{
    Button, Checkbox, Pagination, Table, TableCell, TableRow, Text, TextField, View,
};
use mikui_core::headless::{ButtonVariant, DataTable, DataTableRow, PageSelection, TableSort};

#[derive(Clone, Copy)]
pub struct Payment {
    pub id: &'static str,
    pub email: &'static str,
    status: &'static str,
    amount: u32,
}

impl DataTableRow for Payment {
    fn id(&self) -> &str {
        self.id
    }
    fn key(&self) -> &str {
        self.email
    }
    fn disabled(&self) -> bool {
        self.status == "Failed"
    }
}

pub const PAYMENTS: [Payment; 5] = [
    Payment {
        id: "m5gr84i9",
        email: "ken99@example.com",
        status: "Success",
        amount: 316,
    },
    Payment {
        id: "3u1reuv4",
        email: "abe45@example.com",
        status: "Success",
        amount: 242,
    },
    Payment {
        id: "derv1ws0",
        email: "monserrat44@example.com",
        status: "Processing",
        amount: 837,
    },
    Payment {
        id: "5kma53ae",
        email: "silas22@example.com",
        status: "Success",
        amount: 874,
    },
    Payment {
        id: "bhqecj4p",
        email: "carmella@example.com",
        status: "Failed",
        amount: 721,
    },
];

#[derive(Clone, Copy)]
pub enum Action {
    Sort,
    Page(usize),
    SelectPage(bool),
    Select(&'static str, bool),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    Dom,
    Native,
    Console,
}

pub struct Payments {
    pub model: DataTable<Payment>,
    // Actions run while the host still borrows its tree. Apply after dispatch.
    pending: Rc<Cell<Option<Action>>>,
}

impl Default for Payments {
    fn default() -> Self {
        Self {
            model: DataTable::new(PAYMENTS.to_vec(), 3).unwrap(),
            pending: Rc::default(),
        }
    }
}

impl Payments {
    pub fn dispatch(&mut self, action: Action) {
        match action {
            Action::Sort => self.model.toggle_sort(),
            Action::Page(page) => {
                self.model.set_page(page);
            }
            Action::SelectPage(checked) => self.model.select_page(checked),
            Action::Select(id, checked) => {
                self.model.set_selected(id, checked);
            }
        }
    }

    pub fn flush(&mut self) -> bool {
        if let Some(action) = self.pending.take() {
            self.dispatch(action);
            true
        } else {
            false
        }
    }

    pub fn summary(&self) -> String {
        let (selected, total) = self.model.filtered_counts();
        format!("{selected} of {total} rows selected")
    }

    pub fn sort_label(&self) -> &'static str {
        match self.model.sort() {
            TableSort::Unsorted => "Email",
            TableSort::Ascending => "Email ascending",
            TableSort::Descending => "Email descending",
        }
    }

    pub fn filter(&self) -> TextField {
        TextField::new(self.model.filter())
            .id("payment-filter")
            .placeholder("Filter emails...")
            .class("w-80")
    }

    pub fn pagination(&self) -> Pagination {
        let pending = self.pending.clone();
        Pagination::new(self.model.page(), self.model.pages())
            .on_select(move |page| pending.set(Some(Action::Page(page))))
    }

    fn selection_cell(&self, payment: Option<&Payment>, projection: Projection) -> TableCell {
        let (cell, id, selection) = if let Some(row) = payment {
            let state = if row.disabled() {
                PageSelection::Disabled
            } else if self.model.is_selected(row.id) {
                PageSelection::All
            } else {
                PageSelection::None
            };
            (TableCell::new(), row.id, state)
        } else {
            (TableCell::header(), "page", self.model.page_selection())
        };
        let mut checkbox = Checkbox::new()
            .id(format!("payment-{id}"))
            .checked(selection == PageSelection::All)
            .indeterminate(selection == PageSelection::Mixed)
            .disabled(selection == PageSelection::Disabled);
        // The native host reads the retained tree directly. DOM actions
        // live only for their rendered results and carry stable payment IDs.
        if projection == Projection::Dom {
            let pending = self.pending.clone();
            let target = payment.map(|p| p.id);
            checkbox = checkbox.on_change(move |value| {
                pending.set(Some(match target {
                    Some(id) => Action::Select(id, value),
                    None => Action::SelectPage(value),
                }));
            });
        }
        let cell = cell.class("w-12").child(checkbox);
        // Console cells flatten to text, with no keyboard stops of their own.
        if projection == Projection::Console {
            cell.child(Text::new(match selection {
                PageSelection::Disabled => "[-]",
                PageSelection::Mixed => "[~]",
                PageSelection::All => "[x]",
                PageSelection::None => "[ ]",
            }))
        } else {
            cell
        }
    }

    pub fn table<'a>(
        &self,
        rows: impl Iterator<Item = &'a Payment>,
        projection: Projection,
    ) -> Table {
        let pending = self.pending.clone();
        let sort = Button::new(self.sort_label())
            .variant(ButtonVariant::Ghost)
            .on_press(move || pending.set(Some(Action::Sort)));
        let mut table = Table::new().class("border rounded-lg").header(
            TableRow::new()
                .cell(self.selection_cell(None, projection))
                .cell(TableCell::header_text("Status").class("w-28"))
                .cell(TableCell::header().class("flex-1").child(sort))
                .cell(TableCell::header_text("Amount").class("w-24")),
        );
        for row in rows {
            let checked = self.model.is_selected(row.id);
            table = table.row(
                TableRow::new()
                    .class(if checked { "bg-accent" } else { "" })
                    .cell(self.selection_cell(Some(row), projection))
                    .cell(TableCell::text(row.status).class("w-28"))
                    .cell(TableCell::text(row.email).class("flex-1"))
                    .cell(TableCell::text(format!("${}.00", row.amount)).class("w-24")),
            );
        }
        if table.row_count() == 0 {
            table = table.row(Self::empty_row());
        }
        table
    }

    pub fn empty_row() -> TableRow {
        TableRow::new()
            .cell(TableCell::text("").class("w-12"))
            .cell(TableCell::text("").class("w-28"))
            .cell(TableCell::text("No results.").class("flex-1"))
            .cell(TableCell::text("").class("w-24"))
    }

    pub fn results(&self, projection: Projection) -> View {
        View::new()
            .class("flex flex-col gap-3")
            .child(self.table(self.model.visible(), projection))
            .child(Text::new(self.summary()).class("text-sm"))
            .child(self.pagination())
    }
}
