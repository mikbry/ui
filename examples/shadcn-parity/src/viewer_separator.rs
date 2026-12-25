//! The five Separator examples: the public `Separator` between plain text
//! blocks. Both hosts share this scene.
use mikui_core::components::{Separator, SeparatorOrientation, Text, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

fn muted(text: &str) -> Text {
    Text::new(text).class("text-muted-foreground")
}

fn introduction(title: &str, subtitle: &str, description: &str) -> View {
    View::new()
        .class("flex flex-col max-w-96 gap-4 text-sm")
        .child(
            View::new()
                .class("flex flex-col gap-1.5")
                .child(Text::new(title).class("leading-none font-medium"))
                .child(muted(subtitle)),
        )
        .child(Separator::new())
        .child(Text::new(description))
}

fn demo() -> View {
    introduction(
        "shadcn/ui",
        "The Foundation for your Design System",
        "A set of beautifully designed components that you can customize, extend, and build on.",
    )
}

fn upright() -> Separator {
    Separator::new().orientation(SeparatorOrientation::Vertical)
}

fn vertical() -> View {
    View::new()
        .class("flex h-5 items-center gap-4 text-sm")
        .child(Text::new("Blog"))
        .child(upright())
        .child(Text::new("Docs"))
        .child(upright())
        .child(Text::new("Source"))
}

fn entry(class: &str, title: &str, hint: &str) -> View {
    View::new()
        .class(class)
        .child(Text::new(title).class("font-medium"))
        .child(muted(hint).class("text-xs text-muted-foreground"))
}

fn menu() -> View {
    View::new()
        .class("flex items-center gap-2 text-sm md:gap-4")
        .child(entry(
            "flex flex-col gap-1",
            "Settings",
            "Manage preferences",
        ))
        .child(upright())
        .child(entry(
            "flex flex-col gap-1",
            "Account",
            "Profile & security",
        ))
        .child(upright().class("hidden md:block"))
        .child(entry(
            "hidden flex-col gap-1 md:flex",
            "Help",
            "Support & docs",
        ))
}

fn pair(term: &str, value: &str) -> View {
    View::new()
        .class("flex items-center justify-between")
        .child(Text::new(term))
        .child(muted(value))
}

fn list() -> View {
    View::new()
        .class("flex w-full max-w-96 flex-col gap-2 text-sm")
        .child(pair("Item 1", "Value 1"))
        .child(Separator::new())
        .child(pair("Item 2", "Value 2"))
        .child(Separator::new())
        .child(pair("Item 3", "Value 3"))
}

fn rtl() -> View {
    localized(|language| {
        let [subtitle, description] = match language {
            "en" => [
                "The Foundation for your Design System",
                "A set of beautifully designed components that you can customize, extend, and build on.",
            ],
            "he" => [
                "הבסיס למערכת העיצוב שלך",
                "סט של רכיבים מעוצבים בצורה יפה שאתה יכול להתאים אישית, להרחיב ולבנות עליהם.",
            ],
            _ => [
                "الأساس لنظام التصميم الخاص بك",
                "مجموعة من المكونات المصممة بشكل جميل يمكنك تخصيصها وتوسيعها والبناء عليها.",
            ],
        };
        introduction("shadcn/ui", subtitle, description)
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-separator-rows.json"))
        .sample("demo", demo())
        .sample("vertical", vertical())
        .sample("menu", menu())
        .sample("list", list())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn rows_hold_the_documented_separators() {
        let app = Mikui::new().child(examples());
        let mut counts = (0, 0);
        for node in app.tree().nodes() {
            if let NodeKind::Custom { type_name, props } = &node.kind {
                if type_name == "separator" {
                    if props["orientation"] == "vertical" {
                        counts.1 += 1;
                    } else {
                        counts.0 += 1;
                    }
                }
            }
        }
        // Every row but the first also starts with the viewer's own line.
        assert_eq!(counts, (4 + 4, 4));
    }
}
