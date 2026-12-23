//! Stacked, labeled single-selection rows.
use crate::element::{Paint, Surface};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChoiceRecipe {
    pub group: &'static str,
    pub row: &'static str,
    pub labels: &'static str,
    pub heading: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub indicator: &'static str,
    pub card: Surface,
    pub mark: Surface,
}

pub fn choice(checked: bool) -> ChoiceRecipe {
    ChoiceRecipe {
        group: "flex flex-col gap-2",
        row: "flex items-start p-4 gap-2 shrink-0",
        labels: "flex flex-col flex-1 gap-1",
        heading: "flex items-center gap-2",
        title: "text-sm font-medium",
        description: "text-sm leading-normal text-muted-foreground",
        indicator: "w-4 h-4 shrink-0",
        card: Surface {
            radius: 18.,
            fill: Paint::ForegroundTint(if checked { 0.035 } else { 0. }),
            stroke: Some((Paint::ForegroundTint(0.12), 1.)),
        },
        mark: Surface {
            radius: 8.,
            fill: if checked {
                Paint::Background
            } else {
                Paint::ForegroundTint(0.1)
            },
            stroke: if checked {
                Some((Paint::Primary, 4.))
            } else {
                None
            },
        },
    }
}
