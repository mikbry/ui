//! Bar chart examples from the pinned shadcn documentation.

use mikui_core::components::{
    chart::{ChartBlue, ChartDisplay, ChartIndicator, ChartTooltip, ChartTooltipItem},
    Chart, Icon, IconLabel, Text, View,
};
use mikui_core::headless::{ChartData, ChartKind, ChartSeries};

use super::{viewer_rows::Rows, viewer_rtl::localized};

const MONTHS: [&str; 6] = ["January", "February", "March", "April", "May", "June"];
const DESKTOP: [f64; 6] = [186.0, 305.0, 237.0, 73.0, 209.0, 214.0];
const MOBILE: [f64; 6] = [80.0, 200.0, 120.0, 190.0, 130.0, 140.0];
const APRIL: [(f64, f64); 30] = [
    (222.0, 150.0),
    (97.0, 180.0),
    (167.0, 120.0),
    (242.0, 260.0),
    (373.0, 290.0),
    (301.0, 340.0),
    (245.0, 180.0),
    (409.0, 320.0),
    (59.0, 110.0),
    (261.0, 190.0),
    (327.0, 350.0),
    (292.0, 210.0),
    (342.0, 380.0),
    (137.0, 220.0),
    (120.0, 170.0),
    (138.0, 190.0),
    (446.0, 360.0),
    (364.0, 410.0),
    (243.0, 180.0),
    (89.0, 150.0),
    (137.0, 200.0),
    (224.0, 170.0),
    (138.0, 230.0),
    (387.0, 290.0),
    (215.0, 250.0),
    (75.0, 130.0),
    (383.0, 420.0),
    (122.0, 180.0),
    (315.0, 240.0),
    (454.0, 380.0),
];

fn monthly(categories: [&str; 6], labels: [&str; 2], colors: [[u8; 3]; 2]) -> ChartData {
    ChartData::new(
        categories,
        vec![
            ChartSeries::new("desktop", labels[0], colors[0], DESKTOP),
            ChartSeries::new("mobile", labels[1], colors[1], MOBILE),
        ],
    )
    .expect("six monthly samples")
}

fn monthly_example(display: ChartDisplay) -> Chart {
    Chart::new(
        "Visitors by month",
        ChartKind::Bar,
        monthly(
            MONTHS,
            ["Desktop", "Mobile"],
            [[37, 99, 235], [96, 165, 250]],
        ),
    )
    .display(ChartDisplay {
        rounded_bars: true,
        ..display
    })
    .class("w-full h-50")
}

fn demo() -> Chart {
    let data = ChartData::new(
        (1..=30).map(|day| format!("Apr {day}, 2024")),
        vec![
            ChartSeries::new(
                "desktop",
                "Desktop",
                ChartBlue::Medium.rgb(),
                APRIL
                    .iter()
                    .map(|(desktop, _)| *desktop)
                    .collect::<Vec<_>>(),
            ),
            ChartSeries::new(
                "mobile",
                "Mobile",
                ChartBlue::Light.rgb(),
                APRIL.iter().map(|(_, mobile)| *mobile).collect::<Vec<_>>(),
            ),
        ],
    )
    .expect("thirty April samples");
    Chart::new("Bar Chart - Interactive", ChartKind::Bar, data)
        .display(ChartDisplay {
            grid: true,
            axis: true,
            tooltip: true,
            ticks: (1..=30).map(|day| format!("Apr {day}")).collect(),
            summary: Some("Showing total visitors for the last 3 months".into()),
            tooltip_name: Some("Page Views".into()),
            ..ChartDisplay::default()
        })
        .class("w-full h-101")
}

fn basic() -> Chart {
    monthly_example(ChartDisplay::default())
}

fn grid() -> Chart {
    monthly_example(ChartDisplay {
        grid: true,
        ..ChartDisplay::default()
    })
}

fn axis() -> Chart {
    monthly_example(ChartDisplay {
        grid: true,
        axis: true,
        ..ChartDisplay::default()
    })
}

fn tooltip() -> Chart {
    monthly_example(ChartDisplay {
        grid: true,
        axis: true,
        tooltip: true,
        ..ChartDisplay::default()
    })
}

fn legend() -> Chart {
    monthly_example(ChartDisplay {
        grid: true,
        axis: true,
        tooltip: true,
        legend: true,
        ..ChartDisplay::default()
    })
}

const LABEL_ARROW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 193 40"><path d="M173.928 21.13C115.811 44.938 58.751 45.773 0 26.141c4.227-4.386 7.82-2.715 10.567-1.88 21.133 5.64 42.9 6.266 64.457 7.101 31.066 1.253 60.441-5.848 89.183-17.335 1.268-.418 2.325-1.253 4.861-2.924-14.582-2.924-29.165 2.089-41.845-3.76.212-.835.212-1.879.423-2.714 9.51-.627 19.231-1.253 28.742-2.089 9.51-.835 18.808-1.88 28.318-2.506 6.974-.418 9.933 2.924 7.397 9.19-3.17 8.145-7.608 15.664-11.623 23.391-.423.836-1.057 1.88-1.902 2.298-2.325.835-4.65 1.044-7.186 1.67-.422-2.088-1.479-4.386-1.268-6.265.423-2.506 1.902-4.595 3.804-9.19Z"/></svg>"#;
const NAME_ARROW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 122 148"><path d="M0 2.65c6.15-4.024 12.299-2.753 17.812-.847a115.56 115.56 0 0 1 21.84 10.59C70.4 32.727 88.849 61.744 96.483 97.54c1.908 9.108 2.544 18.639 3.817 29.017 8.481-4.871 12.934-14.402 21.416-19.909 1.061 4.236-1.06 6.989-2.756 9.319-6.998 9.531-14.207 19.062-21.63 28.382-3.604 4.448-6.36 4.871-10.177 1.059-8.058-7.837-12.935-17.368-14.42-28.382 0-.424.636-1.059 1.485-2.118 9.118 2.33 6.997 13.979 14.843 18.215 3.393-14.614.848-28.593-2.969-42.149-4.029-14.19-9.33-27.746-17.812-39.82-8.27-11.86-18.66-21.392-30.11-30.287C26.93 11.758 14.207 6.039 0 2.65Z"/></svg>"#;
const INDICATOR_ARROW: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 75 175"><path d="M20.187 175c-4.439-2.109-7.186-2.531-8.032-4.008-3.17-5.484-6.763-10.968-8.454-17.084-5.073-16.242-4.439-32.694-1.057-49.146 5.707-28.053 18.388-52.942 34.24-76.565 1.692-2.531 3.171-5.063 4.862-7.805 0-.21-.211-.632-.634-1.265-4.65 1.265-9.511 2.53-14.161 3.585-2.537.422-5.496.422-8.032-.421-1.48-.422-3.593-2.742-3.593-4.219 0-1.898 1.48-4.218 2.747-5.906 1.057-1.054 2.96-1.265 4.65-1.687C35.406 7.315 48.088 3.729 60.98.776c10.99-2.53 14.584 1.055 13.95 11.812-.634 11.18-.846 22.358-1.268 33.326-.212 3.375-.846 6.96-1.268 10.757-8.878-4.007-8.878-4.007-12.048-38.177C47.03 33.259 38.153 49.289 29.91 65.741 21.667 82.193 16.17 99.49 13.212 117.84c-2.959 18.984.634 36.912 6.975 57.161Z"/></svg>"#;

fn tooltip_anatomy() -> View {
    use ChartBlue::{Dark, Deep, Light, Medium};
    let sample = |annotation, arrow: Option<&str>, tooltip: ChartTooltip| {
        let mut sample = View::new().class("flex flex-col items-center gap-2 p-4");
        if let Some(arrow) = arrow {
            let vector = mikui_svg::parse_svg(arrow).expect("chart annotation arrow");
            sample = sample.child(
                View::new()
                    .class("flex items-center gap-1")
                    .child(Text::new(annotation).class("text-sm font-medium"))
                    .child(Icon::from_document(vector, IconLabel::Decorative).size(28)),
            );
        }
        sample.child(tooltip)
    };
    View::new()
        .class("w-full flex flex-row flex-wrap justify-center max-w-112")
        .child(sample(
            "Label",
            Some(LABEL_ARROW),
            ChartTooltip::new(
                Some("Page Views"),
                vec![
                    ChartTooltipItem::new("Desktop", 186.0, Light.rgb()),
                    ChartTooltipItem::new("Mobile", 80.0, Medium.rgb()),
                ],
            ),
        ))
        .child(sample(
            "Name",
            Some(NAME_ARROW),
            ChartTooltip::new(
                None,
                vec![
                    ChartTooltipItem::new("Chrome", 1286.0, Deep.rgb()),
                    ChartTooltipItem::new("Firefox", 1000.0, Dark.rgb()),
                ],
            )
            .indicator(ChartIndicator::Dashed),
        ))
        .child(sample(
            "",
            None,
            ChartTooltip::new(
                Some("Page Views"),
                vec![ChartTooltipItem::new("Desktop", 12486.0, Deep.rgb())],
            )
            .indicator(ChartIndicator::Line),
        ))
        .child(sample(
            "Indicator",
            Some(INDICATOR_ARROW),
            ChartTooltip::new(
                None,
                vec![ChartTooltipItem::new("Chrome", 1286.0, Light.rgb())],
            ),
        ))
}

fn rtl() -> View {
    localized(|language| {
        let (months, labels) = match language {
            "ar" => (
                ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو"],
                ["سطح المكتب", "الجوال"],
            ),
            "he" => (
                ["ינואר", "פברואר", "מרץ", "אפריל", "מאי", "יוני"],
                ["מחשב", "נייד"],
            ),
            _ => (MONTHS, ["Desktop", "Mobile"]),
        };
        View::new().class("w-full").child(
            Chart::new(
                "Visitors by month",
                ChartKind::Bar,
                monthly(
                    months,
                    labels,
                    [ChartBlue::Medium.rgb(), ChartBlue::Light.rgb()],
                ),
            )
            .display(ChartDisplay {
                grid: true,
                axis: true,
                tooltip: true,
                legend: true,
                rounded_bars: true,
                ..ChartDisplay::default()
            })
            .class("w-full h-50"),
        )
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-chart-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("grid", grid())
        .sample("axis", axis())
        .sample("tooltip", tooltip())
        .sample("legend", legend())
        .sample("tooltip-anatomy", tooltip_anatomy())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn documented_rows_mount_seven_charts_and_four_tooltip_specs() {
        let app = Mikui::new().child(super::examples());
        let nodes = || app.tree().nodes();
        for (kind, expected) in [("chart", 7), ("chart_tooltip", 4)] {
            assert_eq!(nodes().filter(|node| matches!(&node.kind, NodeKind::Custom {type_name, ..} if type_name == kind)).count(), expected);
        }
    }
}
