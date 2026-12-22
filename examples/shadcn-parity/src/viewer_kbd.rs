//! Shared compositions for the pinned Base UI keyboard hints.
use super::{
    viewer_button::button, viewer_input_group::search_icon, viewer_rows::Rows,
    viewer_rtl::localized,
};
use mikui_core::components::{
    field::FieldWidth,
    Button, ButtonGroup, ButtonSize, FieldGroup, InputGroup,
    InputGroupAlign::{InlineEnd, InlineStart},
    Kbd, KbdGroup, TextField, Tooltip, View,
};
use mikui_core::headless::ButtonVariant::Outline;

fn chords() -> View {
    KbdGroup::stack([
        KbdGroup::new().key("⌘").key("⇧").key("⌥").key("⌃"),
        KbdGroup::new().key("Ctrl").key("B").separator("+"),
    ])
}

fn demo() -> View {
    chords()
}

fn group() -> KbdGroup {
    KbdGroup::new()
        .key("Ctrl + B")
        .key("Ctrl + K")
        .surrounding("Use", "to open the command palette")
}

fn accept() -> Button {
    button("Accept", Outline, ButtonSize::Default).shortcut(Kbd::new("⏎").accessible_name("Return"))
}

fn tooltip() -> ButtonGroup {
    ButtonGroup::new()
        .label("Document actions")
        .tooltip(Tooltip::shortcut(
            button("Save", Outline, ButtonSize::Default),
            "Save Changes",
            KbdGroup::new().key("S"),
        ))
        .tooltip(Tooltip::shortcut(
            button("Print", Outline, ButtonSize::Default),
            "Print Document",
            KbdGroup::new().key("Ctrl").key("P"),
        ))
}

fn input_group() -> FieldGroup {
    FieldGroup::new().width(FieldWidth::Xs).content(
        InputGroup::new(TextField::new("").placeholder("Search..."))
            .addon_icon(InlineStart, search_icon())
            .addon_kbd(InlineEnd, Kbd::new("⌘").inline())
            .addon_kbd(InlineEnd, Kbd::new("K").inline()),
    )
}

fn rtl() -> View {
    localized(|_| chords())
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-kbd-rows.json"))
        .sample("demo", demo())
        .sample("group", group())
        .sample("button", accept())
        .sample("tooltip", tooltip())
        .sample("input-group", input_group())
        .sample("rtl", rtl())
        .finish()
}

#[test]
fn shortcuts_attach_to_real_controls_and_popups_fit_their_contents() {
    use mikui_core::components::{overlay, Mikui};
    use mikui_runtime::NodeKind;

    let app = Mikui::new().child(examples());
    let tree = app.tree();
    let triggers = overlay::hover_triggers(tree);
    assert_eq!(triggers.len(), 2);
    for trigger in triggers {
        let button = tree.get(trigger).unwrap();
        assert!(
            matches!(&button.kind, NodeKind::Button(props) if matches!(props.label.as_str(), "Save" | "Print"))
        );
        let (_, panel) = overlay::parts(tree, button.parent.unwrap()).unwrap();
        assert!(overlay::anchor_auto_width(tree, panel));
        assert!(overlay::anchor_auto_height(tree, panel));
        assert!(tree.get(panel).unwrap().resolved.hidden);
    }
}
