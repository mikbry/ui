//! The shared Mik/ui recipe for the Base UI Calendar page.
use mikui_core::components::{
    Calendar, Card, CardContent, CardFooter, CardSize, Icon, IconColor, IconLabel, InputGroup,
    InputGroupAlign, Label, TextField, TextFieldKind, View,
};
use mikui_core::headless::{CalendarDate, CalendarLocale, CalendarRange};

use super::viewer_rows::Rows;
use super::viewer_rtl::localized;

fn date(year: u16, month: u8, day: u8) -> CalendarDate {
    CalendarDate::new(year, month, day).expect("valid demo date")
}

fn today() -> CalendarDate {
    #[cfg(target_arch = "wasm32")]
    {
        let local = js_sys::Date::new_0();
        date(
            local.get_full_year() as u16,
            local.get_month() as u8 + 1,
            local.get_date() as u8,
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    date(2026, 12, 21)
}

fn range(from: CalendarDate, to: CalendarDate) -> CalendarRange {
    CalendarRange::new(from, to).expect("ordered dates")
}

fn visible_years() -> CalendarRange {
    let year = today().year();
    range(
        date(year.saturating_sub(100).max(1), 1, 1),
        date(year, 12, 31),
    )
}

fn demo() -> Calendar {
    let today = today();
    Calendar::new(today)
        .selected(today)
        .caption_dropdown(visible_years())
        .bordered(true)
}

fn hijri() -> Calendar {
    let initial = date(2025, 6, 12);
    Calendar::new(today())
        .month(initial)
        .selected(initial)
        .locale(CalendarLocale::Persian)
        .cell_size(32)
        .padding(12)
        .bordered(true)
}

fn basic() -> Calendar {
    Calendar::new(today()).bordered(true)
}

fn date_range() -> Calendar {
    let from = date(today().year(), 1, 12);
    Calendar::new(today())
        .month(from)
        .months(2)
        .range_mode(Some(range(from, from.checked_add_days(30).unwrap())))
        .bordered(true)
}

fn caption() -> Calendar {
    basic().caption_dropdown(visible_years())
}

fn presets() -> Card {
    let now = today();
    let mut calendar = Calendar::new(now)
        .selected(date(now.year(), 2, 12))
        .fixed_weeks(true)
        .cell_size(38)
        .padding(0);
    for (label, days) in [
        ("Today", 0),
        ("Tomorrow", 1),
        ("In 3 days", 3),
        ("In a week", 7),
        ("In 2 weeks", 14),
    ] {
        calendar = calendar.preset(label, now.checked_add_days(days).unwrap());
    }
    // The reference's card is 300 px wide: its footer's presets fill it.
    Card::new()
        .size(CardSize::Sm)
        .class("w-75 text-sm")
        .content(CardContent::new().child(calendar))
}

fn date_and_time() -> Card {
    let now = today();
    let calendar = Calendar::new(now)
        .selected(date(now.year(), now.month(), 12))
        .padding(0);
    let times = View::new()
        .class("w-full flex flex-col gap-3")
        .child(time_field("Start Time", "time-from", "10:30:00"))
        .child(time_field("End Time", "time-to", "12:30:00"));
    Card::new()
        .size(CardSize::Sm)
        .class("text-sm")
        .content(CardContent::new().child(calendar))
        .footer(CardFooter::new().class("border-t").child(times))
}

fn time_field(label: &str, id: &str, value: &str) -> View {
    let clock =
        super::viewer_icons::document(r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4-2"/>"#);
    let clock = Icon::from_document(clock, IconLabel::Decorative)
        .color(IconColor::Role(mikui_runtime::ColorRole::MutedForeground));
    View::new()
        .class("flex flex-col gap-2 w-full")
        .child(Label::new(label).for_id(id).class("leading-snug"))
        .child(
            InputGroup::new(TextField::new(value).id(id).kind(TextFieldKind::Time))
                .addon_icon(InputGroupAlign::InlineEnd, clock),
        )
}

fn card(calendar: Calendar) -> Card {
    Card::new()
        .class("p-0 text-sm")
        .content(CardContent::new().class("p-0").child(calendar))
}

fn booked_dates() -> Card {
    let year = today().year();
    let selected = date(year, 1, 6);
    card(
        Calendar::new(today())
            .month(selected)
            .selected(selected)
            .unavailable((12..27).map(|day| date(year, 1, day))),
    )
}

fn custom_days() -> Card {
    let from = date(today().year(), 12, 8);
    card(
        Calendar::new(today())
            .month(from)
            .range_mode(Some(range(from, from.checked_add_days(10).unwrap())))
            .caption_dropdown(visible_years())
            .long_month_names(true)
            .cell_size(40)
            .wide_cell_size(48)
            .weekday_annotations(["$100", "$100", "$100", "$100", "$100", "$120", "$120"]),
    )
}

fn week_numbers() -> Card {
    let selected = date(today().year(), 1, 12);
    card(
        Calendar::new(today())
            .month(selected)
            .selected(selected)
            .week_numbers(true),
    )
}

fn rtl() -> View {
    localized(|language| {
        View::new().class("flex items-center").child(
            demo()
                .locale(CalendarLocale::from_code(language))
                .cell_size(36),
        )
    })
}

pub(crate) fn examples() -> View {
    Rows::new(include_str!("../viewer-calendar-rows.json"))
        .sample("demo", demo())
        .sample("hijri", hijri())
        .sample("basic", basic())
        .sample("range", date_range())
        .sample("caption", caption())
        .sample("presets", presets())
        .sample("time", date_and_time())
        .sample("booked-dates", booked_dates())
        .sample("custom-days", custom_days())
        .sample("week-numbers", week_numbers())
        .sample("rtl", rtl())
        .finish()
}
