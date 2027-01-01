//! The examples of the Button page. Each function is the code the page shows.

// Lucide (ISC, https://github.com/lucide-icons/lucide) supplies the arrow,
// circle-fading-arrow-up and plus glyphs. The branch and fork glyphs come
// from Tabler Icons (MIT, https://github.com/tabler/tabler-icons).

pub fn demo() -> mikui::View {
    use mikui::{Button, ButtonVariant, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let arrow = parse_svg(r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 7-7 7 7M12 19V5"/></svg>"#)
        .expect("valid icon");
    View::new()
        .class("flex items-center gap-2")
        .child(
            Button::new("Button")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {}),
        )
        .child(
            Button::new("")
                .accessible_name("Submit")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Icon)
                .on_press(|| {})
                .icon(ButtonIconPosition::Start, arrow),
        )
}

pub fn size() -> mikui::View {
    use mikui::{Button, ButtonVariant, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let arrow = parse_svg(r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7h10v10M7 17 17 7"/></svg>"#)
        .expect("valid icon");
    [
        ("Extra Small", ButtonSize::Xs, ButtonSize::IconXs),
        ("Small", ButtonSize::Sm, ButtonSize::IconSm),
        ("Default", ButtonSize::Default, ButtonSize::Icon),
        ("Large", ButtonSize::Lg, ButtonSize::IconLg),
    ]
    .into_iter()
    .fold(
        View::new().class("flex flex-col gap-8"),
        |column, (label, size, icon_size)| {
            column.child(
                View::new()
                    .class("flex items-center gap-2")
                    .child(
                        Button::new(label)
                            .variant(ButtonVariant::Outline)
                            .size(size)
                            .on_press(|| {}),
                    )
                    .child(
                        Button::new("")
                            .accessible_name("Submit")
                            .variant(ButtonVariant::Outline)
                            .size(icon_size)
                            .on_press(|| {})
                            .icon(ButtonIconPosition::Start, arrow.clone()),
                    ),
            )
        },
    )
}

pub fn default() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Button")
        .variant(ButtonVariant::Primary)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn outline() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Outline")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn secondary() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Secondary")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn ghost() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Ghost")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn destructive() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Destructive")
        .variant(ButtonVariant::Destructive)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn link() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Link")
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Default)
        .on_press(|| {})
}

pub fn icon() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let upload = parse_svg(r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a10 10 0 0 1 7.38 16.75m-3.38-6.75-4-4-4 4M12 16V8M2.5 8.875a10 10 0 0 0-.5 3M2.83 16a10 10 0 0 0 2.43 3.4M4.636 5.235a10 10 0 0 1 .891-.857M8.644 21.42a10 10 0 0 0 7.631-.38"/></svg>"#)
        .expect("valid icon");
    Button::new("")
        .accessible_name("Upload")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Icon)
        .on_press(|| {})
        .icon(ButtonIconPosition::Start, upload)
}

pub fn with_icon() -> mikui::View {
    use mikui::{Button, ButtonVariant, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let icon = |paths: &str| {
        let svg = format!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{paths}</svg>"#
        );
        parse_svg(&svg).expect("valid icon")
    };
    let branch = icon(
        r#"<path d="M5 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M5 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M15 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 8v8m2 2h6a2 2 0 0 0 2-2v-5m-3 3 3-3 3 3"/>"#,
    );
    let fork = icon(
        r#"<path d="M10 18a2 2 0 1 0 4 0a2 2 0 1 0-4 0M5 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M15 6a2 2 0 1 0 4 0a2 2 0 1 0-4 0M7 8v2a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2V8m-5 4v4"/>"#,
    );
    View::new()
        .class("flex items-center gap-2")
        .child(
            Button::new("New Branch")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .icon(ButtonIconPosition::Start, branch),
        )
        .child(
            Button::new("Fork")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .icon(ButtonIconPosition::End, fork),
        )
}

pub fn rounded() -> mikui::View {
    use mikui::{Button, ButtonVariant, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let arrow = parse_svg(r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 12 7-7 7 7M12 19V5"/></svg>"#)
        .expect("valid icon");
    View::new()
        .class("flex items-center gap-2")
        .child(
            Button::new("Get Started")
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .rounded(true),
        )
        .child(
            Button::new("")
                .accessible_name("Submit")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Icon)
                .on_press(|| {})
                .icon(ButtonIconPosition::Start, arrow)
                .rounded(true),
        )
}

pub fn spinner() -> mikui::View {
    use mikui::{Button, ButtonVariant, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};

    View::new()
        .class("flex items-center gap-2")
        .child(
            Button::new("Generating")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .loading(ButtonIconPosition::Start),
        )
        .child(
            Button::new("Downloading")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .loading(ButtonIconPosition::End),
        )
}

pub fn button_group() -> mikui::ButtonGroup {
    use mikui::{Button, ButtonGroup, ButtonVariant};
    use mikui_core::components::{
        ButtonIconPosition, ButtonSize, DropdownMenu, MenuEntry, MenuWidth,
    };
    use mikui_svg::parse_svg;

    let icon = |paths: &str| {
        let svg = format!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{paths}</svg>"#
        );
        parse_svg(&svg).expect("valid icon")
    };
    let back = icon(r#"<path d="m12 19-7-7 7-7M19 12H5"/>"#);
    let more = icon(
        r#"<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>"#,
    );
    let read = icon(
        r#"<path d="M22 13V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v12c0 1.1.9 2 2 2h8"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/><path d="m16 19 2 2 4-4"/>"#,
    );
    let archive = icon(
        r#"<path d="M3 3h18a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#,
    );
    let snooze = icon(r#"<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>"#);
    let calendar = icon(
        r#"<path d="M8 2v4"/><path d="M16 2v4"/><path d="M21 13V6a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h8"/><path d="M3 10h18"/><path d="M16 19h6"/><path d="M19 16v6"/>"#,
    );
    let list = icon(r#"<path d="M3 6h18"/><path d="M7 12h10"/><path d="M10 18h4"/>"#);
    let tag = icon(
        r#"<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>"#,
    );
    let trash = icon(
        r#"<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/>"#,
    );
    let choice = |label: &str, checked| MenuEntry::new(label).radio("label", checked);

    let menu = DropdownMenu::new(
        Button::new("")
            .accessible_name("More Options")
            .variant(ButtonVariant::Outline)
            .size(ButtonSize::Icon)
            .on_press(|| {})
            .icon(ButtonIconPosition::Start, more),
    )
    .entries([
        MenuEntry::new("Mark as Read").icon(read),
        MenuEntry::new("Archive").icon(archive),
        MenuEntry::separator(),
        MenuEntry::new("Snooze").icon(snooze),
        MenuEntry::new("Add to Calendar").icon(calendar),
        MenuEntry::new("Add to List").icon(list),
        MenuEntry::new("Label As...").icon(tag).submenu([
            choice("Personal", true),
            choice("Work", false),
            choice("Other", false),
        ]),
        MenuEntry::separator(),
        MenuEntry::new("Trash").icon(trash).destructive(),
    ])
    .width(MenuWidth::Medium)
    .align_end(true);

    ButtonGroup::new()
        .child(
            ButtonGroup::new().child(
                Button::new("")
                    .accessible_name("Go Back")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Icon)
                    .on_press(|| {})
                    .icon(ButtonIconPosition::Start, back),
            ),
        )
        .child(
            ButtonGroup::new()
                .label("Archive and report")
                .child(
                    Button::new("Archive")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Default)
                        .on_press(|| {}),
                )
                .child(
                    Button::new("Report")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Default)
                        .on_press(|| {}),
                ),
        )
        .child(
            ButtonGroup::new()
                .label("Snooze and more options")
                .child(
                    Button::new("Snooze")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Default)
                        .on_press(|| {}),
                )
                .child(menu),
        )
}

pub fn as_link() -> mikui::Button {
    use mikui::{Button, ButtonVariant};
    use mikui_core::components::ButtonSize;

    Button::new("Login")
        .variant(ButtonVariant::Secondary)
        .size(ButtonSize::Sm)
        .link("#")
}

pub fn rtl(language: &str) -> mikui::View {
    use mikui::{Button, ButtonVariant, Direction, View};
    use mikui_core::components::{ButtonIconPosition, ButtonSize};
    use mikui_svg::parse_svg;

    let (direction, arrow, [button, delete, submit, loading]) = match language {
        "ar" => (
            Direction::Rtl,
            r#"<path d="m12 19-7-7 7-7M19 12H5"/>"#,
            ["زر", "حذف", "إرسال", "جاري التحميل"],
        ),
        "he" => (
            Direction::Rtl,
            r#"<path d="m12 19-7-7 7-7M19 12H5"/>"#,
            ["כפתור", "מחק", "שלח", "טוען"],
        ),
        _ => (
            Direction::Ltr,
            r#"<path d="M5 12h14m-7-7 7 7-7 7"/>"#,
            ["Button", "Delete", "Submit", "Loading"],
        ),
    };
    let icon = |paths: &str| {
        let svg = format!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{paths}</svg>"#
        );
        parse_svg(&svg).expect("valid icon")
    };
    let arrow = icon(arrow);
    let plus = icon(r#"<path d="M5 12h14M12 5v14"/>"#);
    View::new()
        .direction(direction)
        .class("flex flex-wrap items-center justify-center gap-2")
        .child(
            Button::new(button)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {}),
        )
        .child(
            Button::new(delete)
                .variant(ButtonVariant::Destructive)
                .size(ButtonSize::Default)
                .on_press(|| {}),
        )
        .child(
            Button::new(submit)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .icon(ButtonIconPosition::End, arrow),
        )
        .child(
            Button::new("")
                .accessible_name("Add")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Icon)
                .on_press(|| {})
                .icon(ButtonIconPosition::Start, plus),
        )
        .child(
            Button::new(loading)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Default)
                .on_press(|| {})
                .loading(ButtonIconPosition::Start),
        )
}
