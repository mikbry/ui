//! Shared compositions for the pinned Base UI Marker examples.

use mikui_core::components::{Icon, IconLabel, Marker, MarkerGroup, MarkerVariant, View};

use super::{
    viewer_icons::document,
    viewer_marker_icons::{BOOK_OPEN_CHECK, FILE_TEXT, GIT_BRANCH, ROTATE_CCW, SEARCH},
    viewer_rows::Rows,
    viewer_toast,
};

fn marker(text: &str) -> Marker {
    Marker::new(text).inline()
}

fn with_icon(text: &str, paths: &str) -> Marker {
    marker(text).icon(Icon::from_document(document(paths), IconLabel::Decorative))
}

fn thinking(text: &str) -> Marker {
    marker(text).status().shimmer()
}

fn revert() {
    viewer_toast::notify("You clicked the revert button", false);
}

fn demo() -> MarkerGroup {
    MarkerGroup::new()
        .child(with_icon("Switched to a new branch", GIT_BRANCH))
        .child(thinking("Thinking...").spinner())
        .child(marker("Conversation compacted").variant(MarkerVariant::Separator))
        .child(with_icon("Explored 4 files", SEARCH))
}

fn variants() -> MarkerGroup {
    MarkerGroup::new()
        .child(marker("A default marker for inline notes."))
        .child(marker("A separator marker").variant(MarkerVariant::Separator))
        .child(marker("A border marker for row boundaries.").variant(MarkerVariant::Border))
}

fn status() -> MarkerGroup {
    MarkerGroup::new()
        .child(marker("Compacting conversation").status().spinner())
        .child(
            marker("Running tests")
                .variant(MarkerVariant::Separator)
                .status()
                .spinner(),
        )
}

fn shimmer() -> MarkerGroup {
    MarkerGroup::new()
        .child(thinking("Thinking..."))
        .child(thinking("Reading 4 files").variant(MarkerVariant::Separator))
}

fn separator() -> MarkerGroup {
    MarkerGroup::new()
        .child(marker("Today").variant(MarkerVariant::Separator))
        .child(marker("Worked for 42s").variant(MarkerVariant::Separator))
        .child(marker("Conversation compacted").variant(MarkerVariant::Separator))
}

fn border() -> MarkerGroup {
    MarkerGroup::new()
        .compact()
        .child(
            with_icon("Switched to release-candidate", GIT_BRANCH).variant(MarkerVariant::Border),
        )
        .child(with_icon("Reviewed 8 related files", SEARCH).variant(MarkerVariant::Border))
        .child(with_icon("Opened implementation notes", FILE_TEXT).variant(MarkerVariant::Border))
}

fn icon() -> MarkerGroup {
    MarkerGroup::new()
        .spacious()
        .child(with_icon("Switched to a new branch", GIT_BRANCH))
        .child(with_icon("Explored 4 files", SEARCH).variant(MarkerVariant::Separator))
        .child(with_icon("Syncing completed", BOOK_OPEN_CHECK).stacked())
}

fn link_button() -> MarkerGroup {
    MarkerGroup::new()
        .child(with_icon("View the pull request", GIT_BRANCH).link("#links-and-buttons"))
        .child(with_icon("Revert this change", ROTATE_CCW).on_press(revert))
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-marker-rows.json"))
        .sample("demo", demo())
        .sample("variants", variants())
        .sample("status", status())
        .sample("shimmer", shimmer())
        .sample("separator", separator())
        .sample("border", border())
        .sample("icon", icon())
        .sample("link-button", link_button())
        .finish()
}

#[test]
fn shared_marker_examples_mount_every_row_and_a_retained_link() {
    use mikui_core::{components::Mikui, headless::link::Link};
    use mikui_runtime::view_geometry::ElementAttributes;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    assert_eq!(
        tree.nodes()
            .filter(|node| node
                .class
                .raw()
                .split_whitespace()
                .any(|token| token == "sample-row"))
            .count(),
        8,
    );
    assert_eq!(
        tree.nodes()
            .filter(|node| tree
                .presentation::<ElementAttributes>(node.id)
                .is_some_and(|attrs| attrs
                    .0
                    .iter()
                    .any(|(name, value)| *name == "data-slot" && value == "marker")))
            .count(),
        22,
    );
    let link = tree
        .nodes()
        .find_map(|node| tree.binding::<Link>(node.id))
        .expect("Marker link");
    assert_eq!(link.name, "View the pull request");
    assert_eq!(link.href, "#links-and-buttons");
}
