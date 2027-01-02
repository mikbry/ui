//! The five Separator examples: the public `Separator` between plain text
//! blocks. Both hosts share this scene.
use mikui_core::components::{Separator, Text, View};

use super::{viewer_rows::Rows, viewer_rtl::localized};

mod demo;
mod list;
mod menu;
mod vertical;

use demo::demo;
use list::list;
use menu::menu;
use vertical::vertical;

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
