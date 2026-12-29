//! Combobox examples from the pinned Base Nova documentation.

use mikui_core::components::{combobox::ComboboxAppearance, Combobox, Text, View};

use super::{
    viewer_browser_widths::FIELD, viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized,
};

const FRAMEWORKS: [&str; 5] = ["Next.js", "SvelteKit", "Nuxt.js", "Remix", "Astro"];
const COUNTRIES: [(&str, &str, &str); 19] = [
    ("ar", "Argentina", "South America"),
    ("au", "Australia", "Oceania"),
    ("br", "Brazil", "South America"),
    ("ca", "Canada", "North America"),
    ("cn", "China", "Asia"),
    ("co", "Colombia", "South America"),
    ("eg", "Egypt", "Africa"),
    ("fr", "France", "Europe"),
    ("de", "Germany", "Europe"),
    ("it", "Italy", "Europe"),
    ("jp", "Japan", "Asia"),
    ("ke", "Kenya", "Africa"),
    ("mx", "Mexico", "North America"),
    ("nz", "New Zealand", "Oceania"),
    ("ng", "Nigeria", "Africa"),
    ("za", "South Africa", "Africa"),
    ("kr", "South Korea", "Asia"),
    ("gb", "United Kingdom", "Europe"),
    ("us", "United States", "North America"),
];
const TIMEZONES: [(&str, [&str; 6]); 3] = [
    (
        "Americas",
        [
            "(GMT-5) New York",
            "(GMT-8) Los Angeles",
            "(GMT-6) Chicago",
            "(GMT-5) Toronto",
            "(GMT-8) Vancouver",
            "(GMT-3) São Paulo",
        ],
    ),
    (
        "Europe",
        [
            "(GMT+0) London",
            "(GMT+1) Paris",
            "(GMT+1) Berlin",
            "(GMT+1) Rome",
            "(GMT+1) Madrid",
            "(GMT+1) Amsterdam",
        ],
    ),
    (
        "Asia/Pacific",
        [
            "(GMT+9) Tokyo",
            "(GMT+8) Shanghai",
            "(GMT+8) Singapore",
            "(GMT+4) Dubai",
            "(GMT+11) Sydney",
            "(GMT+9) Seoul",
        ],
    ),
];

fn nova() -> ComboboxAppearance {
    ComboboxAppearance {
        nova: true,
        ..Default::default()
    }
}

fn combo(label: &str, items: &[&str]) -> Combobox {
    items.iter().fold(
        Combobox::new(label)
            .class("w-64 max-w-80")
            .empty_message("No items found.")
            .appearance(nova()),
        |control, item| control.item(*item),
    )
}

fn framework() -> Combobox {
    combo("Framework", &FRAMEWORKS).placeholder("Select a framework")
}

// The reference's field is as wide as its input, which the browser decides.
fn field(control: Combobox) -> View {
    View::new()
        .class(format!("{FIELD} w-64 flex flex-col"))
        .child(control.class("w-full"))
}

fn demo() -> View {
    field(framework())
}
fn basic() -> View {
    field(framework())
}

fn multiple() -> Combobox {
    framework()
        .class("w-full max-w-80")
        .placeholder("")
        .values([0])
        .appearance(ComboboxAppearance {
            multiple: true,
            auto_highlight: true,
            ..nova()
        })
}

fn clear() -> View {
    field(framework().value(0).appearance(ComboboxAppearance {
        clearable: true,
        ..nova()
    }))
}

fn timezone() -> Combobox {
    TIMEZONES.into_iter().fold(
        combo("Timezone", &[])
            .placeholder("Select a timezone")
            .empty_message("No timezones found."),
        |control, (group, cities)| {
            cities
                .into_iter()
                .fold(control, |control, city| control.grouped_item(group, city))
        },
    )
}

fn groups() -> View {
    field(timezone())
}

fn custom() -> View {
    field(
        COUNTRIES.into_iter().fold(
            combo("Country", &[])
                .placeholder("Search countries...")
                .empty_message("No countries found."),
            |control, (code, country, region)| {
                control.described_item(country, format!("{region} ({code})"))
            },
        ),
    )
}

fn invalid() -> View {
    field(framework().appearance(ComboboxAppearance {
        invalid: true,
        ..nova()
    }))
}

fn disabled() -> View {
    field(framework().disabled(true))
}

fn auto_highlight() -> View {
    field(framework().appearance(ComboboxAppearance {
        auto_highlight: true,
        ..nova()
    }))
}

fn popup() -> Combobox {
    let choices: Vec<&str> = COUNTRIES.iter().map(|(_, label, _)| *label).collect();
    combo("Select country", &choices)
        .placeholder("Search")
        .appearance(ComboboxAppearance {
            popup: true,
            ..nova()
        })
}

fn input_group() -> Combobox {
    const GLOBE: &str = r#"<circle cx="12" cy="12" r="10"/><path d="M2 12h20M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/>"#;
    timezone().appearance(ComboboxAppearance {
        leading_icon: Some(document(GLOBE).into()),
        ..nova()
    })
}

fn rtl() -> View {
    localized(|language| {
        let (label, placeholder, empty, categories) = match language {
            "ar" => (
                "الفئات",
                "أضف فئات",
                "لم يتم العثور على فئات.",
                [
                    "التكنولوجيا",
                    "التصميم",
                    "الأعمال",
                    "التسويق",
                    "التعليم",
                    "الصحة",
                ],
            ),
            "he" => (
                "קטגוריות",
                "הוסף קטגוריות",
                "לא נמצאו קטגוריות.",
                ["טכנולוגיה", "עיצוב", "עסקים", "שיווק", "חינוך", "בריאות"],
            ),
            _ => (
                "Categories",
                "Add categories",
                "No categories found.",
                [
                    "Technology",
                    "Design",
                    "Business",
                    "Marketing",
                    "Education",
                    "Health",
                ],
            ),
        };
        View::new()
            .class("flex flex-col w-full max-w-80 gap-2")
            .child(Text::new(label).class("text-sm leading-snug font-medium"))
            .child(
                combo(label, &categories)
                    .class("w-full max-w-80")
                    .placeholder(placeholder)
                    .empty_message(empty)
                    .values([0])
                    .appearance(ComboboxAppearance {
                        multiple: true,
                        auto_highlight: true,
                        ..nova()
                    }),
            )
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-combobox-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("multiple", multiple())
        .sample("clear", clear())
        .sample("groups", groups())
        .sample("custom", custom())
        .sample("invalid", invalid())
        .sample("disabled", disabled())
        .sample("auto-highlight", auto_highlight())
        .sample("popup", popup())
        .sample("input-group", input_group())
        .sample("rtl", rtl())
        .finish()
}
