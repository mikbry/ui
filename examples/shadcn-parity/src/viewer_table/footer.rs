use mikui::{Table, TableCell, TableRow};

pub fn footer() -> Table {
    let invoices = [
        ["INV001", "Paid", "Credit Card", "$250.00"],
        ["INV002", "Pending", "PayPal", "$150.00"],
        ["INV003", "Unpaid", "Bank Transfer", "$350.00"],
    ];
    let header = TableRow::new()
        .cell(TableCell::header_text("Invoice").class("w-25"))
        .cell(TableCell::header_text("Status"))
        .cell(TableCell::header_text("Method"))
        .cell(TableCell::header_text("Amount").class("text-right"));
    invoices
        .into_iter()
        .fold(
            Table::new().header(header),
            |table, [invoice, status, method, amount]| {
                table.row(
                    TableRow::new()
                        .cell(TableCell::text(invoice).class("font-medium"))
                        .cell(TableCell::text(status))
                        .cell(TableCell::text(method))
                        .cell(TableCell::text(amount).class("text-right")),
                )
            },
        )
        .footer_row(
            TableRow::new()
                .cell(TableCell::text("Total").col_span(3))
                .cell(TableCell::text("$2,500.00").class("text-right")),
        )
        .caption("A list of your recent invoices.")
}
