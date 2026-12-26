//! The seven Skeleton examples: the shared `Skeleton` with each example's
//! authored size and layout. Fill, corners and animation belong to the hosts.
use mikui_core::components::{Card, CardContent, Skeleton, View};
use mikui_core::layout::Direction;

use super::{viewer_rows::Rows, viewer_rtl::localized};

/// A placeholder with fixed authored dimensions.
fn bar(width: f32, height: f32) -> Skeleton {
    Skeleton::new().width(width).height(height)
}

/// A circle beside two lines, as in the preview, Avatar and RTL examples.
fn profile(avatar: f32, circle: &str, lines: [f32; 2], layout: &str, gap: &str) -> View {
    View::new()
        .class(layout)
        .child(bar(avatar, avatar).class(circle))
        .child(
            View::new()
                .class(format!("flex flex-col {gap}"))
                .child(bar(lines[0], 16.0))
                .child(bar(lines[1], 16.0)),
        )
}

fn demo() -> View {
    let layout = "flex items-center gap-4";
    profile(48.0, "rounded-full", [250.0, 200.0], layout, "gap-2")
}

fn avatar() -> View {
    let layout = "flex items-center gap-4";
    profile(
        40.0,
        "rounded-full shrink-0",
        [150.0, 100.0],
        layout,
        "gap-2",
    )
}

/// `CardHeader` takes a title and description only, so both header lines and
/// the media block go in the Card's content.
fn card() -> Card {
    Card::new().class("w-full max-w-xs").content(
        CardContent::new().child(
            View::new()
                .class("flex flex-col w-full gap-4")
                .child(
                    View::new()
                        .class("flex flex-col gap-1")
                        .child(Skeleton::new().height(16.0).class("w-2/3"))
                        .child(Skeleton::new().height(16.0).class("w-1/2")),
                )
                .child(Skeleton::new().class("aspect-video w-full")),
        ),
    )
}

fn text() -> View {
    View::new()
        .class("flex w-full max-w-xs flex-col gap-2")
        .child(Skeleton::new().height(16.0).class("w-full"))
        .child(Skeleton::new().height(16.0).class("w-full"))
        .child(Skeleton::new().height(16.0).class("w-3/4"))
}

fn form() -> View {
    let field = |label: f32| {
        View::new()
            .class("flex flex-col gap-3")
            .child(bar(label, 16.0))
            .child(Skeleton::new().height(32.0).class("w-full"))
    };
    View::new()
        .class("flex w-full max-w-xs flex-col gap-7")
        .child(field(80.0))
        .child(field(96.0))
        .child(bar(96.0, 32.0))
}

fn table() -> View {
    (0..5).fold(
        View::new().class("flex w-full max-w-sm flex-col gap-2"),
        |rows, _| {
            rows.child(
                View::new()
                    .class("flex gap-4")
                    .child(Skeleton::new().height(16.0).class("flex-1"))
                    .child(bar(96.0, 16.0))
                    .child(bar(80.0, 16.0)),
            )
        },
    )
}

fn rtl() -> View {
    localized(|language| {
        let direction = if language == "en" {
            Direction::Ltr
        } else {
            Direction::Rtl
        };
        let layout = "flex items-center gap-4";
        profile(48.0, "rounded-full", [250.0, 200.0], layout, "gap-2").direction(direction)
    })
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-skeleton-rows.json"))
        .sample("demo", demo())
        .sample("avatar", avatar())
        .sample("card", card())
        .sample("text", text())
        .sample("form", form())
        .sample("table", table())
        .sample("rtl", rtl())
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::Mikui;
    use mikui_runtime::NodeKind;

    #[test]
    fn every_authored_placeholder_is_a_shared_skeleton() {
        let app = Mikui::new().child(examples());
        let count = app
            .tree()
            .nodes()
            .filter(|node| {
                matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "skeleton")
            })
            .count();
        assert_eq!(count, 3 + 3 + 3 + 3 + 5 + 15 + 3);
    }
}
