use mikui::{Table, TableCell, TableRow};

pub fn rtl(language: &str) -> Table {
    let [caption, invoice, status, method, amount, paid, pending, unpaid, credit_card, paypal, bank_transfer, total] =
        match language {
            "en" => [
                "A list of your recent invoices.",
                "Invoice",
                "Status",
                "Method",
                "Amount",
                "Paid",
                "Pending",
                "Unpaid",
                "Credit Card",
                "PayPal",
                "Bank Transfer",
                "Total",
            ],
            "he" => [
                "רשימת החשבוניות האחרונות שלך.",
                "חשבונית",
                "סטטוס",
                "שיטה",
                "סכום",
                "שולם",
                "ממתין",
                "לא שולם",
                "כרטיס אשראי",
                "PayPal",
                "העברה בנקאית",
                r#"סה"כ"#,
            ],
            _ => [
                "قائمة بفواتيرك الأخيرة.",
                "الفاتورة",
                "الحالة",
                "الطريقة",
                "المبلغ",
                "مدفوع",
                "قيد الانتظار",
                "غير مدفوع",
                "بطاقة ائتمانية",
                "PayPal",
                "تحويل بنكي",
                "المجموع",
            ],
        };
    let invoices = [
        ["INV001", paid, credit_card, "$250.00"],
        ["INV002", pending, paypal, "$150.00"],
        ["INV003", unpaid, bank_transfer, "$350.00"],
        ["INV004", paid, credit_card, "$450.00"],
        ["INV005", paid, paypal, "$550.00"],
        ["INV006", pending, bank_transfer, "$200.00"],
        ["INV007", unpaid, credit_card, "$300.00"],
    ];
    let header = TableRow::new()
        .cell(TableCell::header_text(invoice).class("w-25"))
        .cell(TableCell::header_text(status))
        .cell(TableCell::header_text(method))
        .cell(TableCell::header_text(amount).class("text-right"));
    invoices
        .into_iter()
        .fold(
            Table::new().header(header),
            |table, [number, state, paid_by, sum]| {
                table.row(
                    TableRow::new()
                        .cell(TableCell::text(number).class("font-medium"))
                        .cell(TableCell::text(state))
                        .cell(TableCell::text(paid_by))
                        .cell(TableCell::text(sum).class("text-right")),
                )
            },
        )
        .footer_row(
            TableRow::new()
                .cell(TableCell::text(total).col_span(3))
                .cell(TableCell::text("$2,500.00").class("text-right")),
        )
        .caption(caption)
}
