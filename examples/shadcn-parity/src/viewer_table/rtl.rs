use mikui::{
    page_query, replace_page_query, Direction, Select, SelectOption, Table, TableCell, TableRow,
    View,
};

const LANGUAGES: [(&str, &str); 3] = [
    ("en", "English"),
    ("ar", "Arabic (العربية)"),
    ("he", "Hebrew (עברית)"),
];
/// Arabic, when the address names no language.
const DEFAULT_LANGUAGE: usize = 1;

pub fn rtl() -> View {
    let index = language_index(&page_query());
    let language = LANGUAGES[index].0;
    let direction = match language {
        "en" => Direction::Ltr,
        _ => Direction::Rtl,
    };
    let picker = Select::new()
        .aria_label("Language")
        .id("language-selector")
        // One group without a heading, as the reference has it.
        .group(
            "",
            LANGUAGES
                .iter()
                .map(|&(code, name)| SelectOption::new(code, name)),
        )
        .class("w-36")
        .small(true)
        .selected(index)
        .on_change(select_language);
    View::new()
        .class("w-full flex flex-col items-center gap-2")
        .child(picker)
        .child(
            View::new()
                .class("w-full flex flex-col items-center")
                .direction(direction)
                .child(invoices(language)),
        )
}

fn invoices(language: &str) -> Table {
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

fn language_index(query: &str) -> usize {
    query
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| pair.strip_prefix("lang="))
        .and_then(|code| LANGUAGES.iter().position(|language| language.0 == code))
        .unwrap_or(DEFAULT_LANGUAGE)
}

/// Puts the language into the address, which loads the page again in it.
fn select_language(index: usize) {
    let query = page_query();
    if index == language_index(&query) {
        return;
    }
    let mut params: Vec<_> = query
        .trim_start_matches('?')
        .split('&')
        .filter(|pair| !pair.is_empty() && *pair != "lang" && !pair.starts_with("lang="))
        .collect();
    let selection = format!("lang={}", LANGUAGES[index].0);
    params.push(&selection);
    replace_page_query(&format!("?{}", params.join("&")));
}
