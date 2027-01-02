//! The individual new-york-v4 typography examples, in documentation order.
//! Use ordinary Text and Table nodes. Only the quotation and list need
//! structural wrappers that aren't part of the shared component vocabulary.
use mikui_core::components::{Table, TableCell, TableRow, Text, View};
use mikui_core::headless::TextVariant;

pub enum Block {
    Text(Text),
    Quote(Text),
    Table(Box<Table>),
    List([&'static str; 3]),
}

pub fn examples() -> [Block; 13] {
    use TextVariant::*;
    let heading = |title: &str, variant, class: &str| {
        Block::Text(Text::new(title).variant(variant).class(class))
    };
    let mut table = Table::new().class("border").header(
        TableRow::new()
            .cell(TableCell::header_text("King's Treasury").class("flex-1"))
            .cell(TableCell::header_text("People's happiness").class("flex-1")),
    );
    for (treasury, happiness) in [
        ("Empty", "Overflowing"),
        ("Modest", "Satisfied"),
        ("Full", "Ecstatic"),
    ] {
        table = table.row(
            TableRow::new()
                .cell(TableCell::text(treasury).class("flex-1"))
                .cell(TableCell::text(happiness).class("flex-1")),
        );
    }

    let paragraph = Text::from_markup(concat!(
        "The king, seeing how much happier his subjects were, realized the error ",
        "of his ways and <strong>repealed the joke tax</strong>."
    ));
    let quote = Text::from_markup(concat!(
        r#"<em>"After all," he said, "everyone enjoys a good joke, "#,
        r#"so it's only fair that they should pay for the privilege."</em>"#
    ));
    let lead = Text::new(concat!(
        "A modal dialog that interrupts the user with important content ",
        "and expects a response."
    ));

    [
        heading(
            "Taxing Laughter: The Joke Tax Chronicles",
            Heading1,
            "text-center text-4xl font-bold tracking-tight",
        ),
        heading(
            "The People of the Kingdom",
            Heading2,
            "text-3xl font-semibold tracking-tight border-b py-2",
        ),
        heading(
            "The Joke Tax",
            Heading3,
            "text-2xl font-semibold tracking-tight",
        ),
        heading(
            "People stopped telling jokes",
            Heading4,
            "text-xl font-semibold tracking-tight",
        ),
        Block::Text(paragraph),
        Block::Quote(quote),
        Block::Table(Box::new(table)),
        Block::List([
            "1st level of puns: 5 gold coins",
            "2nd level of jokes: 10 gold coins",
            "3rd level of one-liners : 20 gold coins",
        ]),
        Block::Text(
            Text::new("@radix-ui/react-alert-dialog")
                .variant(Code)
                .class("text-sm font-semibold"),
        ),
        Block::Text(lead.class("text-xl text-muted-foreground")),
        Block::Text(Text::new("Are you absolutely sure?").class("text-lg font-semibold")),
        Block::Text(
            Text::from_markup("<small>Email address</small>").class("font-medium leading-none"),
        ),
        Block::Text(
            Text::new("Enter your email address.")
                .variant(Caption)
                .class("text-sm text-muted-foreground"),
        ),
    ]
}

/// The native preview uses the same content as the document, with a
/// horizontal inset for the quotation and a visible marker for each item.
pub fn preview() -> View {
    let mut view = View::new().class("flex flex-col gap-6");
    for block in examples() {
        view = match block {
            Block::Text(text) if *text.text_variant() == TextVariant::Code => view.child(
                View::new()
                    .class("bg-accent rounded-lg px-2 py-1")
                    .child(text),
            ),
            Block::Text(text) => view.child(text),
            Block::Quote(text) => view.child(text.class("px-6")),
            Block::Table(table) => view.child(*table),
            Block::List(items) => {
                let mut list = View::new().class("flex flex-col gap-2");
                for item in items {
                    list = list.child(Text::new(format!("- {item}")));
                }
                view.child(list)
            }
        };
    }
    view
}
