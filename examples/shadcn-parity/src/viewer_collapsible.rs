//! The shared Mik/ui recipe for the Base UI Collapsible page.
use mikui_core::components::{
    Button, ButtonIconPosition, ButtonSize, Card, CardContent, CardHeader, CardSize, Collapsible,
    CollapsibleContent, CollapsibleTrigger, Label, Tabs, Text, TextField, View,
};
use mikui_core::headless::{ButtonVariant, TextVariant};

use super::viewer_icons::document;
use super::viewer_rows::Rows;
use super::viewer_rtl::localized;

// Lucide glyphs (ISC, see viewer-reference/LICENSE-lucide.txt).
const UP_DOWN: &str = r#"<path d="m7 10 5-5 5 5M7 14l5 5 5-5"/>"#;
const DOWN: &str = r#"<path d="m6 9 6 6 6-6"/>"#;
const UP: &str = r#"<path d="m6 15 6-6 6 6"/>"#;
const RIGHT: &str = r#"<path d="m9 18 6-6-6-6"/>"#;
const MAXIMIZE: &str = r#"<path d="M8 3H5a2 2 0 0 0-2 2v3m13-5h3a2 2 0 0 1 2 2v3m0 8v3a2 2 0 0 1-2 2h-3M8 21H5a2 2 0 0 1-2-2v-3"/>"#;
const MINIMIZE: &str = r#"<path d="M8 3v3a2 2 0 0 1-2 2H3m13-5v3a2 2 0 0 0 2 2h3m0 8h-3a2 2 0 0 0-2 2v3M3 16h3a2 2 0 0 1 2 2v3"/>"#;
const FOLDER: &str = r#"<path d="M20 20H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.7.9L11 7h9a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2Z"/>"#;
const FILE: &str =
    r#"<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8Zm0 0v6h6"/>"#;

const ORDER_EN: [&str; 6] = [
    "Order #4189",
    "Status",
    "Shipped",
    "Shipping address",
    "Items",
    "2x Studio Headphones",
];
const ORDER_AR: [&str; 6] = [
    "الطلب #4189",
    "الحالة",
    "تم الشحن",
    "عنوان الشحن",
    "العناصر",
    "2x سماعات الاستوديو",
];
const ORDER_HE: [&str; 6] = [
    "הזמנה #4189",
    "סטטוס",
    "נשלח",
    "כתובת משלוח",
    "פריטים",
    "2x אוזניות סטודיו",
];

fn glyph(name: &str, path: &str, variant: ButtonVariant) -> Button {
    Button::new("")
        .size(ButtonSize::Icon)
        .variant(variant)
        .accessible_name(name)
        .icon(ButtonIconPosition::Start, document(path))
}

fn order(labels: [&str; 6]) -> Collapsible {
    let [order, status, shipped, shipping, items, item_description] = labels;
    Collapsible::composed(
        View::new()
            .class("w-full flex flex-col gap-2")
            .child(
                View::new()
                    .class("w-full flex items-center justify-between gap-4 px-4")
                    .child(
                        Text::new(order)
                            .variant(TextVariant::Heading4)
                            .class("text-sm font-semibold"),
                    )
                    .child(CollapsibleTrigger::new(glyph(
                        "Toggle details",
                        UP_DOWN,
                        ButtonVariant::Ghost,
                    ))),
            )
            .child(
                View::new()
                    .class("w-full flex items-center justify-between rounded-md border px-4 py-2")
                    .child(Text::new(status).class("text-sm text-muted-foreground"))
                    .child(Text::new(shipped).class("text-sm font-medium")),
            )
            .child(
                CollapsibleContent::new()
                    .class("w-full flex flex-col gap-2")
                    .child(detail(shipping, "100 Market St, San Francisco"))
                    .child(detail(items, item_description)),
            ),
    )
    .class("w-full max-w-87 flex flex-col")
}

fn detail(title: &str, description: &str) -> View {
    View::new()
        .class("flex flex-col w-full rounded-md border px-4 py-2")
        .child(Text::new(title).class("text-sm font-medium"))
        .child(Text::new(description).class("text-sm text-muted-foreground"))
}

fn demo() -> Collapsible {
    order(ORDER_EN)
}

fn basic() -> Card {
    let trigger = |icon| {
        Button::new("Product details")
            .size(ButtonSize::Default)
            .class("w-full justify-between")
            .variant(ButtonVariant::Ghost)
            .icon(ButtonIconPosition::End, document(icon))
    };
    Card::new().class("w-full max-w-96").content(CardContent::new().child(
        Collapsible::composed(View::new().class("flex flex-col w-full")
            .child(CollapsibleTrigger::new(trigger(DOWN)).expanded(trigger(UP)))
            .child(CollapsibleContent::new().class("flex flex-col w-full gap-2 px-2 pb-2")
                .child(Text::new("This panel can be expanded or collapsed to reveal additional content.").class("text-sm"))
                .child(View::new().class("flex").child(Button::new("Learn More").size(ButtonSize::Xs).on_press(|| {})))))
            .class("w-full rounded-md").highlight_open(true),
    ))
}

fn radius(id: &str, label: &str) -> View {
    View::new()
        .class("flex flex-col flex-1")
        .child(Label::new(label).for_id(id).class("sr-only"))
        .child(TextField::new("0").placeholder("0").id(id).class("w-full"))
}

fn settings() -> Card {
    let trigger = |icon| {
        glyph(
            "Toggle corner radius settings",
            icon,
            ButtonVariant::Outline,
        )
    };
    let fields = View::new()
        .class("flex flex-col flex-1 gap-2")
        .child(
            View::new()
                .class("flex gap-2 w-full")
                .child(radius("radius-top-left", "Top left radius"))
                .child(radius("radius-top-right", "Top right radius")),
        )
        .child(
            CollapsibleContent::new()
                .class("flex gap-2 w-full")
                .child(radius("radius-bottom-left", "Bottom left radius"))
                .child(radius("radius-bottom-right", "Bottom right radius")),
        );
    Card::new()
        .size(CardSize::Sm)
        .class("w-full max-w-80")
        .heading(CardHeader::new(
            "Radius",
            "Set the corner radius of the element.",
        ))
        .content(
            CardContent::new().child(Collapsible::composed(
                View::new()
                    .class("w-full flex gap-2")
                    .child(fields)
                    .child(CollapsibleTrigger::new(trigger(MAXIMIZE)).expanded(trigger(MINIMIZE))),
            )),
        )
}

enum Entry {
    File(&'static str),
    Directory(&'static str, &'static [Entry]),
}
use Entry::{Directory, File};

const ENTRIES: &[Entry] = &[
    Directory(
        "components",
        &[
            Directory(
                "ui",
                &[
                    File("button.tsx"),
                    File("card.tsx"),
                    File("dialog.tsx"),
                    File("input.tsx"),
                    File("select.tsx"),
                    File("table.tsx"),
                ],
            ),
            File("login-form.tsx"),
            File("register-form.tsx"),
        ],
    ),
    Directory("lib", &[File("utils.ts"), File("cn.ts"), File("api.ts")]),
    Directory(
        "hooks",
        &[
            File("use-media-query.ts"),
            File("use-debounce.ts"),
            File("use-local-storage.ts"),
        ],
    ),
    Directory("types", &[File("index.d.ts"), File("api.d.ts")]),
    Directory(
        "public",
        &[File("favicon.ico"), File("logo.svg"), File("images")],
    ),
    File("app.tsx"),
    File("layout.tsx"),
    File("globals.css"),
    File("package.json"),
    File("tsconfig.json"),
    File("README.md"),
    File(".gitignore"),
];

fn file_tree() -> Card {
    Card::new()
        .size(CardSize::Sm)
        .class("w-full max-w-64")
        .content(
            CardContent::new().child(
                Tabs::new()
                    .class("w-full")
                    .tab("Explorer", View::new().class("hidden"))
                    .tab("Outline", View::new().class("hidden")),
            ),
        )
        .content(CardContent::new().child(entries(ENTRIES)))
}

fn entries(entries: &[Entry]) -> View {
    entries.iter().fold(
        View::new().class("flex flex-col w-full gap-1"),
        |list, entry| match entry {
            File(name) => list.child(
                Button::new(*name)
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Link)
                    .class("w-full justify-start text-foreground")
                    .icon(ButtonIconPosition::Start, document(FILE))
                    .on_press(|| {}),
            ),
            Directory(name, children) => {
                let trigger = Button::new(*name)
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .class("w-full justify-start")
                    .icon(ButtonIconPosition::Start, document(FOLDER));
                list.child(Collapsible::composed(
                    View::new()
                        .class("flex flex-col w-full gap-1")
                        .child(
                            CollapsibleTrigger::new(trigger)
                                .indicator(document(RIGHT), document(DOWN)),
                        )
                        .child(
                            CollapsibleContent::new()
                                .class("w-full flex flex-col pl-5")
                                .child(self::entries(children)),
                        ),
                ))
            }
        },
    )
}

fn rtl() -> View {
    localized(|language| {
        let labels = match language {
            "ar" => ORDER_AR,
            "he" => ORDER_HE,
            _ => ORDER_EN,
        };
        View::new()
            .class("w-full flex flex-col items-center")
            .child(order(labels))
    })
}

pub(crate) fn examples() -> View {
    Rows::new(include_str!("../viewer-collapsible-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("settings", settings())
        .sample("file-tree", file_tree())
        .sample("rtl", rtl())
        .finish()
}
