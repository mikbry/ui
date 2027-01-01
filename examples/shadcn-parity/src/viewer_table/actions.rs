use mikui::{
    parse_svg, Button, ButtonIconPosition, ButtonSize, ButtonVariant, DropdownMenu, MenuEntry,
    Table, TableCell, TableRow,
};

pub fn actions() -> Table {
    let header = TableRow::new()
        .cell(TableCell::header_text("Product"))
        .cell(TableCell::header_text("Price"))
        .cell(TableCell::header_text("Actions").class("text-right"));
    Table::new()
        .header(header)
        .row(product("Wireless Mouse", "$29.99"))
        .row(product("Mechanical Keyboard", "$129.99"))
        .row(product("USB-C Hub", "$49.99"))
}

fn product(name: &str, price: &str) -> TableRow {
    TableRow::new()
        .cell(TableCell::text(name).class("font-medium"))
        .cell(TableCell::text(price))
        .cell(TableCell::new().class("text-right").child(menu()))
}

fn menu() -> DropdownMenu {
    // Icon "ellipsis": Lucide, ISC.
    const ELLIPSIS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></svg>"#;
    let trigger = Button::new("")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Icon)
        .class("size-8")
        .accessible_name("Open menu")
        .icon(
            ButtonIconPosition::Start,
            parse_svg(ELLIPSIS).expect("a valid icon"),
        );
    DropdownMenu::new(trigger).align_end(true).entries([
        MenuEntry::new("Edit"),
        MenuEntry::new("Duplicate"),
        MenuEntry::separator(),
        MenuEntry::new("Delete").destructive(),
    ])
}
