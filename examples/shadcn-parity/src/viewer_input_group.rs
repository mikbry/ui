//! Compositions for the pinned Base UI Input Group examples.
use super::{
    viewer_button::button as action, viewer_icons::document, viewer_rows::Rows,
    viewer_rtl::localized,
};
use mikui_core::components::{
    dropdown_menu::MenuEntry,
    field::FieldWidth,
    text_field::TextFieldKind,
    Button,
    ButtonIconPosition::{End, Start},
    ButtonSize::{IconXs, Sm, Xs},
    DropdownMenu, Field, FieldGroup, Icon, IconLabel, InputGroup,
    InputGroupAlign::{BlockEnd, BlockStart, InlineEnd, InlineStart},
    Kbd, Popover, Spinner, Text, TextField, Textarea, View,
};
use mikui_core::headless::ButtonVariant::{Ghost, Primary, Secondary};

#[path = "viewer_input_group_icons.rs"]
mod glyph;

fn graphic(paths: &str) -> Icon {
    Icon::from_document(document(paths), IconLabel::Decorative)
}
pub(super) fn search_icon() -> Icon {
    graphic(glyph::SEARCH)
}
fn tool(label: &str, paths: &str) -> Button {
    action("", Ghost, IconXs)
        .accessible_name(label)
        .icon(Start, document(paths))
}
fn editor(placeholder: &str) -> InputGroup {
    InputGroup::new(TextField::new("").placeholder(placeholder))
}
fn column() -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Sm)
}
fn search(placeholder: &str, results: &str) -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Xs).content(
        editor(placeholder)
            .addon_icon(InlineStart, graphic(glyph::SEARCH))
            .addon(InlineEnd, results),
    )
}
fn demo() -> FieldGroup {
    search("Search...", "12 results")
}
fn inline_start() -> Field {
    Field::new(
        "Input",
        InputGroup::new(
            TextField::new("")
                .id("inline-start-input")
                .placeholder("Search..."),
        )
        .addon_icon(InlineStart, graphic(glyph::SEARCH)),
    )
    .description("Icon positioned at the start.")
    .width(FieldWidth::Sm)
}
fn inline_end() -> Field {
    Field::new(
        "Input",
        InputGroup::new(
            TextField::new("")
                .id("inline-end-input")
                .kind(TextFieldKind::Password)
                .placeholder("Enter password"),
        )
        .addon_icon(InlineEnd, graphic(glyph::EYE_OFF)),
    )
    .description("Icon positioned at the end.")
    .width(FieldWidth::Sm)
}
fn block_start() -> FieldGroup {
    column()
        .child(
            Field::new(
                "Input",
                InputGroup::new(
                    TextField::new("")
                        .id("block-start-input")
                        .placeholder("Enter your name"),
                )
                .addon(BlockStart, "Full Name"),
            )
            .description("Header positioned above the input."),
        )
        .child(
            Field::new(
                "Textarea",
                InputGroup::textarea(
                    Textarea::new("")
                        .class("font-mono text-sm")
                        .id("block-start-textarea")
                        .placeholder("console.log('Hello, world!');"),
                )
                .addon_icon(BlockStart, graphic(glyph::FILE_CODE))
                .addon(BlockStart, "script.js")
                .addon_end_action(BlockStart, tool("Copy", glyph::COPY)),
            )
            .description("Header positioned above the textarea."),
        )
}
fn comment(id: &str, placeholder: &str, count: &str, post: &str) -> InputGroup {
    InputGroup::textarea(Textarea::new("").id(id).placeholder(placeholder))
        .addon(BlockEnd, count)
        .addon_end_action(BlockEnd, action(post, Primary, Sm))
}
fn block_end() -> FieldGroup {
    column()
        .child(
            Field::new(
                "Input",
                InputGroup::new(
                    TextField::new("")
                        .id("block-end-input")
                        .placeholder("Enter amount"),
                )
                .addon(BlockEnd, "USD"),
            )
            .description("Footer positioned below the input."),
        )
        .child(
            Field::new(
                "Textarea",
                comment("block-end-textarea", "Write a comment...", "0/280", "Post"),
            )
            .description("Footer positioned below the textarea."),
        )
}
fn icon() -> FieldGroup {
    column()
        .compact()
        .content(editor("Search...").addon_icon(InlineStart, graphic(glyph::SEARCH)))
        .content(
            InputGroup::new(
                TextField::new("")
                    .kind(TextFieldKind::Email)
                    .placeholder("Enter your email"),
            )
            .addon_icon(InlineStart, graphic(glyph::MAIL)),
        )
        .content(
            editor("Card number")
                .addon_icon(InlineStart, graphic(glyph::CREDIT_CARD))
                .addon_icon(InlineEnd, graphic(glyph::CHECK)),
        )
        .content(
            editor("Card number")
                .addon_icon(InlineEnd, graphic(glyph::STAR))
                .addon_icon(InlineEnd, graphic(glyph::INFO)),
        )
}
fn text() -> FieldGroup {
    column()
        .compact()
        .content(
            editor("0.00")
                .addon(InlineStart, "$")
                .addon(InlineEnd, "USD"),
        )
        .content(
            editor("example.com")
                .addon(InlineStart, "https://")
                .addon(InlineEnd, ".com"),
        )
        .content(editor("Enter your username").addon(InlineEnd, "@company.com"))
        .content(
            InputGroup::textarea(Textarea::new("").placeholder("Enter your message"))
                .addon(BlockEnd, "120 characters left"),
        )
}
fn button() -> FieldGroup {
    let link = "https://x.com/shadcn";
    let info = Popover::new("Connection information", "Your connection is not secure.")
        .trigger_button(tool("Connection information", glyph::ICON_INFO_CIRCLE).variant(Secondary))
        .child(Text::new(
            "You should not enter any sensitive information on this site.",
        ));
    column()
        .content(
            InputGroup::new(
                TextField::new("")
                    .placeholder(link)
                    .accessible_name("URL to copy")
                    .read_only(true),
            )
            .action(
                InlineEnd,
                tool("Copy", glyph::ICON_COPY)
                    .copy_text(link)
                    .feedback_icon(Start, document(glyph::ICON_CHECK)),
            ),
        )
        .content(
            InputGroup::new(
                TextField::new("")
                    .id("input-secure-19")
                    .accessible_name("Website URL"),
            )
            .rounded(true)
            .addon_content(InlineStart, info)
            .addon(InlineStart, "https://")
            .action(
                InlineEnd,
                tool("Favorite", glyph::ICON_STAR)
                    .toggle_pressed(false)
                    .feedback_icon(Start, document(glyph::ICON_STAR_FILLED)),
            ),
        )
        .content(editor("Type to search...").action(InlineEnd, action("Search", Secondary, Xs)))
}
fn kbd() -> FieldGroup {
    column().content(
        editor("Search...")
            .addon_icon(InlineStart, graphic(glyph::SEARCH))
            .addon_kbd(InlineEnd, Kbd::new("⌘K")),
    )
}
fn dropdown() -> FieldGroup {
    column()
        .compact()
        .content(
            editor("Enter file name").addon_content(
                InlineEnd,
                DropdownMenu::new(tool("More", glyph::ELLIPSIS))
                    .align_end(true)
                    .entries(["Settings", "Copy path", "Open location"].map(MenuEntry::new)),
            ),
        )
        .content(
            editor("Enter search query").addon_content(
                InlineEnd,
                DropdownMenu::new(
                    action("Search In...", Ghost, Xs).icon(End, document(glyph::CHEVRON_DOWN)),
                )
                .align_end(true)
                .entries(["Documentation", "Blog Posts", "Changelog"].map(MenuEntry::new)),
            ),
        )
}
fn spinner() -> FieldGroup {
    column()
        .compact()
        .content(editor("Searching...").addon_content(InlineEnd, Spinner::new()))
        .content(editor("Processing...").addon_content(InlineStart, Spinner::new()))
        .content(
            editor("Saving changes...")
                .addon(InlineEnd, "Saving...")
                .addon_content(InlineEnd, Spinner::new()),
        )
        .content(
            editor("Refreshing data...")
                .addon_content(InlineStart, Spinner::new())
                .addon(InlineEnd, "Please wait..."),
        )
}
fn textarea() -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Md).content(
        InputGroup::textarea(
            Textarea::new("")
                .id("textarea-code-32")
                .accessible_name("JavaScript source")
                .rows(9)
                .placeholder("console.log('Hello, world!');"),
        )
        .addon_icon(BlockStart, graphic(glyph::ICON_BRAND_JAVASCRIPT))
        .addon(BlockStart, "script.js")
        .addon_end_action(BlockStart, tool("Reset code", glyph::ICON_REFRESH))
        .action(BlockStart, tool("Copy code", glyph::ICON_COPY))
        .addon(BlockEnd, "Line 1, Column 1")
        .addon_end_action(
            BlockEnd,
            action("Run", Primary, Sm).icon(End, document(glyph::ICON_CORNER_DOWN_LEFT)),
        ),
    )
}
fn custom() -> FieldGroup {
    column().content(
        InputGroup::textarea(
            Textarea::new("")
                .class("parity-plain-placeholder")
                .autosize(true)
                .accessible_name("Autoresize textarea")
                .placeholder("Autoresize textarea..."),
        )
        .addon_end_action(BlockEnd, action("Submit", Primary, Sm)),
    )
}
fn rtl() -> View {
    localized(|language| {
        let [placeholder, results, searching, saving, changes, label, hint, count, post, description] =
            match language {
                "en" => [
                    "Search...",
                    "12 results",
                    "Searching...",
                    "Saving...",
                    "Saving changes...",
                    "Textarea",
                    "Write a comment...",
                    "0/280",
                    "Post",
                    "Footer positioned below the textarea.",
                ],
                "he" => [
                    "חפש...",
                    "12 תוצאות",
                    "מחפש...",
                    "שומר...",
                    "שומר שינויים...",
                    "אזור טקסט",
                    "כתוב תגובה...",
                    "0/280",
                    "פרסם",
                    "כותרת תחתונה ממוקמת מתחת לאזור הטקסט.",
                ],
                _ => [
                    "بحث...",
                    "١٢ نتيجة",
                    "جاري البحث...",
                    "جاري الحفظ...",
                    "جاري حفظ التغييرات...",
                    "منطقة النص",
                    "اكتب تعليقًا...",
                    "٠/٢٨٠",
                    "نشر",
                    "تذييل موضع أسفل منطقة النص.",
                ],
            };
        View::new().child(
            column()
                .group(search(placeholder, results))
                .content(editor(searching).addon_content(InlineEnd, Spinner::new()))
                .content(
                    editor(changes)
                        .addon(InlineEnd, saving)
                        .addon_content(InlineEnd, Spinner::new()),
                )
                .child(
                    Field::new(label, comment("rtl-textarea", hint, count, post))
                        .description(description),
                ),
        )
    })
}
pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-input-group-rows.json"))
        .sample("demo", demo())
        .sample("inline-start", inline_start())
        .sample("inline-end", inline_end())
        .sample("block-start", block_start())
        .sample("block-end", block_end())
        .sample("icon", icon())
        .sample("text", text())
        .sample("button", button())
        .sample("kbd", kbd())
        .sample("dropdown", dropdown())
        .sample("spinner", spinner())
        .sample("textarea", textarea())
        .sample("custom", custom())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn mounts_all_group_editors_and_actions() {
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;
    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|n| matches!(&n.kind, NodeKind::TextField(_)))
            .count(),
        25
    );
    assert!(tree
        .nodes()
        .any(|n| matches!(&n.kind, NodeKind::Button(props) if props.label == "Run")));
}
