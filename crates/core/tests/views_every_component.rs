//! Every registered component through a view (#1332).

use std::cell::Cell;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::time::Duration;

use mikui_core::application::{Application, Cx, EventContext, RunningWindow, Window};
use mikui_core::components::overlay::{self, Bounds};
use mikui_core::components::*;
use mikui_core::headless::data_table::TableAction;
use mikui_core::headless::{CalendarDate, ChartData, ChartKind, ChartSelection, ChartSeries};
use mikui_core::platform::{PlatformEvent, TestPlatform, TimerToken};
use mikui_core::state::State;
use mikui_runtime::view_geometry::ElementAttributes;
use mikui_runtime::{ActionId, AppTree, NodeId, NodeKind};
use serde_json::Value;

mod common;

use common::{assert_trees_alike, assert_trees_alike_but, below, describe};

const VIEWPORT: Bounds = Bounds {
    x: 0.,
    y: 0.,
    width: 800.,
    height: 600.,
};

type Make = fn(View, bool) -> View;
/// What a user does, through the entry points hosts call. It returns the
/// action the host would fire.
type Act = fn(&mut AppTree, NodeId) -> Option<ActionId>;

struct Case {
    /// The registered type, then what tells its cases apart.
    name: &'static str,
    make: Make,
    act: Option<Act>,
}

fn case(name: &'static str, make: Make) -> Case {
    Case {
        name,
        make,
        act: None,
    }
}

fn used(name: &'static str, make: Make, act: Act) -> Case {
    Case {
        name,
        make,
        act: Some(act),
    }
}

// Finding nodes, the component's root included.

fn all(tree: &AppTree, root: NodeId) -> Vec<NodeId> {
    let mut found = vec![root];
    found.extend(below(tree, root));
    found
}

fn kinds(tree: &AppTree, root: NodeId, kind: &str) -> Vec<NodeId> {
    all(tree, root)
        .into_iter()
        .filter(|&id| match &tree.get(id).unwrap().kind {
            NodeKind::Custom { type_name, .. } => type_name == kind,
            NodeKind::TextField(_) => kind == "text_field",
            _ => false,
        })
        .collect()
}

fn custom(tree: &AppTree, root: NodeId, kind: &str) -> NodeId {
    *kinds(tree, root, kind)
        .first()
        .unwrap_or_else(|| panic!("no {kind}"))
}

fn button(tree: &AppTree, root: NodeId, label: &str) -> NodeId {
    all(tree, root)
        .into_iter()
        .find(|&id| {
            matches!(&tree.get(id).unwrap().kind,
                NodeKind::Button(button) if button.label == label)
        })
        .unwrap_or_else(|| panic!("no button {label}"))
}

fn activate_overlay(tree: &mut AppTree, root: NodeId, label: &str) -> Option<ActionId> {
    let trigger = all(tree, root)
        .into_iter()
        .find(|&id| overlay::is_trigger(tree, id))
        .unwrap_or_else(|| panic!("no trigger {label}"));
    overlay::activate(tree, trigger, VIEWPORT);
    None
}

/// The composed control of this component and one of its parts.
fn part(tree: &AppTree, root: NodeId, at: usize) -> (NodeId, NodeId) {
    all(tree, root)
        .into_iter()
        .find_map(|id| {
            let input = tree.binding::<view_input::ViewInput>(id)?;
            let at = at.min(input.controls.len().checked_sub(1)?);
            Some((id, input.controls[at]))
        })
        .expect("a composed control")
}

fn activate_part(tree: &mut AppTree, root: NodeId, at: usize) -> Option<ActionId> {
    let (owner, target) = part(tree, root, at);
    let event = view_input::ViewEvent::Activate(target);
    view_input::ViewInput::dispatch(tree, owner, event, 400.);
    None
}

// Acts.

fn check(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "checkbox");
    checkbox::activate(tree, id)
}

fn disclose(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "disclosure_trigger");
    disclosure::toggle_disclosure(tree, id).flatten()
}

fn type_field(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "text_field");
    tree.set_text_field_value(id, "typed", 5, None);
    None
}

/// A field whose text the view gives. Changes of that text are tested in
/// `decided_values.rs`: the caret stays, unlike in a field built fresh.
fn decided_field(alt: bool) -> TextField {
    TextField::new("")
        .value("Ada")
        .placeholder(pick(alt, "a", "b"))
}

/// What stays of a user's work in a decided field: where the caret is.
fn move_caret(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "text_field");
    let NodeKind::TextField(field) = &tree.get(id).unwrap().kind else {
        unreachable!("a text field");
    };
    let text = field.value.clone();
    tree.set_text_field_value(id, &text, 0, None);
    None
}

fn type_area(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "textarea");
    textarea::edit(tree, id, |text| text.insert_char('x'));
    None
}

fn type_code(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "input_otp");
    input_otp::apply_key(tree, id, input_otp::InputOtpKey::Insert('1')).flatten()
}

fn type_slots(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let editor = custom(tree, root, "text_field");
    tree.set_text_field_value(editor, "12", 2, None);
    ViewUpdate::refresh(tree, root);
    None
}

fn filter_combobox(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "combobox");
    combobox::interact(tree, id, combobox::Interaction::Filter("t"));
    None
}

fn choose_combobox(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "combobox");
    combobox::interact(tree, id, combobox::Interaction::Open);
    combobox::interact(tree, id, combobox::Interaction::Choose(1))?.1
}

fn filter_command(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "command_query");
    command::set_query(tree, id, "tw");
    None
}

fn open_select(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "select");
    select::open(tree, id)
}

fn choose_select(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "select");
    select::open(tree, id);
    select::select(tree, id, 1)
}

fn open_dialog(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "alert_dialog_trigger");
    alert_dialog::open_alert_dialog(tree, id);
    None
}

fn open_context(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "context_menu_trigger");
    context_menu::open_context_menu(tree, id);
    None
}

fn open_hover(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "hover_card_trigger");
    hover_card::open_hover_card(tree, id);
    None
}

fn open_preview(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_overlay(tree, root, "Who")
}

fn open_overlay(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_overlay(tree, root, "Open")
}

fn open_navigation(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_overlay(tree, root, "Docs")
}

fn open_bar(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_overlay(tree, root, "File")
}

fn show_tooltip(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "tooltip");
    let mut state = mikui_core::headless::TooltipState::new();
    state.set_focused(true);
    tooltip::update(tree, id, &state, Default::default());
    None
}

fn pick_tab(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "tabs");
    tabs::select(tree, id, 1)
}

fn press_toggle(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "toggle");
    toggle::activate(tree, id)
}

fn press_group(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = all(tree, root)
        .into_iter()
        .find(|&id| toggle_group::group(tree, id).is_some() && toggle_group::enabled(tree, id))
        .expect("an item");
    toggle_group::activate(tree, id).flatten()
}

fn pick_radio(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "radio_group");
    radio_group::select(tree, id, 1)
}

fn pick_card(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_part(tree, root, 1)
}

fn drag_slider(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "slider");
    slider::set_value(tree, id, 70.);
    None
}

fn key_slider(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let (owner, thumb) = part(tree, root, usize::MAX);
    let event = view_input::ViewEvent::Key(thumb, "Home");
    view_input::ViewInput::dispatch(tree, owner, event, 400.);
    None
}

fn pick_segment(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "segmented_select");
    segmented_select::select(tree, id, 1)
}

fn pick_day(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    calendar::set_date(tree, root, date(20));
    None
}

fn next_slide(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    activate_part(tree, root, 1)
}

fn pick_row(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "chart");
    chart::select(tree, id, ChartSelection::Row(1));
    None
}

fn pick_menu_item(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "menu_list");
    menu_list::activate(tree, id, 1).flatten()
}

fn next_page(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let binding = data_table::binding(tree, root).expect("a table");
    binding.controller.request(TableAction::Next);
    data_table::sync(tree, root);
    None
}

fn select_table_row(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "checkbox");
    checkbox::activate(tree, id)
}

fn pick_size(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let group = custom(tree, root, "toggle_group");
    let item = tree.get(group).unwrap().children[1];
    toggle_group::activate(tree, item).flatten()
}

fn press_copy(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = button(tree, root, "Go");
    element_command::dispatch(tree, id).expect("a command");
    None
}

fn show_more(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let target = button(tree, root, "Show more");
    element_command::dispatch(tree, target);
    None
}

fn answer(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let field = custom(tree, root, "text_field");
    tree.set_text_field_value(field, "typed", 5, None);
    None
}

// Inputs.

fn date(day: u8) -> CalendarDate {
    CalendarDate::new(2026, 3, day).expect("a date")
}

fn pick<'a>(alt: bool, one: &'a str, two: &'a str) -> &'a str {
    if alt {
        two
    } else {
        one
    }
}

fn press(label: &str) -> Button {
    Button::new(label).on_press(|| {})
}

fn chart_data() -> ChartData {
    let series = vec![ChartSeries::new("a", "A", [1, 2, 3], vec![1., 2.])];
    ChartData::new(["Jan", "Feb"], series).expect("data")
}

fn image() -> Image {
    Image::from_monochrome(PNG, 1.).expect("an image")
}

const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 248, 15, 4, 0, 9, 251, 3,
    253, 251, 94, 107, 43, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn icon() -> Icon {
    Icon::status(IconStatus::Ok, IconLabel::Decorative)
}

fn combo(alt: bool) -> Combobox {
    Combobox::new(pick(alt, "Fruit", "Fruits"))
        .item("one")
        .item("two")
        .on_select(|_| {})
}

fn choices(alt: bool) -> Select {
    Select::new()
        .option(pick(alt, "one", "uno"))
        .option("two")
        .on_change(|_| {})
}

fn commands(alt: bool) -> Command {
    Command::new()
        .item(pick(alt, "one", "uno"))
        .item("two")
        .on_select(|_| {})
}

fn two_tabs(alt: bool) -> Tabs {
    Tabs::new()
        .tab(pick(alt, "one", "uno"), Text::new("first"))
        .tab("two", Checkbox::new().on_change(|_| {}))
}

fn questions(alt: bool) -> Vec<mikui_core::headless::questionnaire::Item> {
    use mikui_core::headless::questionnaire::Item;
    let mut first = Item::new("name");
    first.label = pick(alt, "Name", "Who").to_owned();
    first.input = Some(String::new());
    vec![first, Item::new("other")]
}

fn table_view(alt: bool) -> DataTableView {
    let row = |name: &str| {
        TableRow::new()
            .cell(TableCell::new().child(Checkbox::new().select_table_row()))
            .cell(TableCell::text(name))
    };
    DataTableView::new(
        data_table::TableController::default(),
        TextField::new(""),
        Text::new(pick(alt, "Columns", "Cols")),
        TableRow::new()
            .cell(TableCell::header_text(""))
            .cell(TableCell::header_text("Name")),
    )
    .page_size(1)
    .row("1", "b", row("b"))
    .row("2", "a", row("a"))
}

fn scroller(alt: bool) -> MessageScroller {
    MessageScroller::new(pick(alt, "Chat", "Talk"), "Messages")
        .item("1", Text::new("one"))
        .item("2", Checkbox::new().on_change(|_| {}))
}

fn menubar_menu(alt: bool) -> mikui_core::headless::MenubarMenu {
    mikui_core::headless::MenubarMenu::new("File").item(pick(alt, "New", "Fresh"))
}

fn navigation(alt: bool) -> NavigationMenu {
    NavigationMenu::new("Site").group(
        NavigationMenuGroup::new("Docs")
            .links([NavigationMenuLink::new(pick(alt, "Intro", "Start"), "/a")]),
    )
}

fn context(alt: bool) -> ContextMenu {
    ContextMenu::new(pick(alt, "Here", "There"))
        .item("one")
        .item("two")
        .on_select(|_| {})
}

fn cases() -> Vec<Case> {
    vec![
        case("View", |v, a| {
            v.child(View::new().class(pick(a, "gap-1", "gap-2")))
        }),
        case("Attachment", |v, a| {
            v.child(Attachment::new(pick(a, "a.txt", "b.txt")).action(press("x")))
        }),
        case("AttachmentGroup", |v, a| {
            v.child(AttachmentGroup::new().child(Attachment::new(pick(a, "a", "b"))))
        }),
        case("Bubble", |v, a| {
            v.child(Bubble::new(pick(a, "hi", "yo")).content_button(press("x")))
        }),
        case("BubbleGroup", |v, a| {
            v.child(BubbleGroup::new().child(Bubble::new(pick(a, "hi", "yo"))))
        }),
        case("Marker", |v, a| {
            v.child(Marker::new(pick(a, "one", "two")).on_press(|| {}))
        }),
        case("MarkerGroup", |v, a| {
            v.child(MarkerGroup::new().child(Marker::new(pick(a, "one", "two"))))
        }),
        case("Message", |v, a| {
            v.child(Message::new().child(Text::new(pick(a, "hi", "yo"))))
        }),
        case("MessageGroup", |v, a| {
            v.child(MessageGroup::new().child(Text::new(pick(a, "hi", "yo"))))
        }),
        case("MessageThread", |v, a| {
            v.child(MessageThread::new().child(Text::new(pick(a, "hi", "yo"))))
        }),
        used("MessageScroller", |v, a| v.child(scroller(a)), check),
        case("AspectRatio", |v, a| {
            v.child(AspectRatio::new().child(Text::new(pick(a, "a", "b"))))
        }),
        case("Empty", |v, a| {
            v.child(Empty::new(pick(a, "None", "Void")).action(press("x")))
        }),
        case("DirectionProvider", |v, a| {
            v.child(DirectionProvider::new().child(Text::new(pick(a, "a", "b"))))
        }),
        case("Text", |v, a| v.child(Text::new(pick(a, "a", "b")))),
        case("Label", |v, a| v.child(Label::new(pick(a, "a", "b")))),
        used(
            "Field",
            |v, a| {
                v.child(Field::new(
                    pick(a, "Name", "Who"),
                    Checkbox::new().on_change(|_| {}),
                ))
            },
            check,
        ),
        used(
            "FieldGroup",
            |v, a| {
                v.child(FieldGroup::new().child(Field::new(
                    pick(a, "Name", "Who"),
                    Checkbox::new().on_change(|_| {}),
                )))
            },
            check,
        ),
        used(
            "FieldSet",
            |v, a| {
                let field = Field::new("Name", Checkbox::new().on_change(|_| {}));
                v.child(FieldSet::new(
                    pick(a, "One", "Two"),
                    FieldGroup::new().child(field),
                ))
            },
            check,
        ),
        used(
            "Form",
            |v, a| {
                let field = Field::new(pick(a, "Name", "Who"), TextField::new(""));
                v.child(Form::new(field).on_submit(|| {}))
            },
            type_field,
        ),
        used(
            "Button toggled",
            |v, a| v.child(press("Go").title(pick(a, "a", "b")).toggle_pressed(false)),
            press_copy,
        ),
        case("Button", |v, a| v.child(press(pick(a, "a", "b")))),
        case("ButtonGroup", |v, a| {
            v.child(
                ButtonGroup::new()
                    .child(press(pick(a, "a", "b")))
                    .child(press("c")),
            )
        }),
        used(
            "InputButtonGroup",
            |v, a| {
                v.child(
                    ButtonGroup::new()
                        .input(TextField::new(""))
                        .child(press(pick(a, "a", "b"))),
                )
            },
            type_field,
        ),
        used(
            "Card",
            |v, a| {
                v.child(
                    Card::new()
                        .header(pick(a, "A", "B"), "d")
                        .child(Checkbox::new().on_change(|_| {})),
                )
            },
            check,
        ),
        used(
            "Card spacing picker",
            |v, a| {
                v.child(
                    Card::new()
                        .header(pick(a, "A", "B"), "d")
                        .spacing_picker([4, 8]),
                )
            },
            pick_size,
        ),
        used(
            "Calendar",
            |v, a| {
                v.child(Calendar::new(date(2)).week_numbers(a).selected(date(if a {
                    5
                } else {
                    4
                })))
            },
            pick_day,
        ),
        // A row has no state of its own: a pick is the Calendar's.
        case("CalendarPresets", |v, a| {
            let mut calendar = Calendar::new(date(2)).preset(pick(a, "a", "b"), date(9));
            let presets = calendar.preset_row();
            v.child(calendar).child(presets)
        }),
        used(
            "Carousel",
            |v, a| {
                v.child(
                    Carousel::new(press("Back"), press("On"))
                        .label(pick(a, "a", "b"))
                        .slide(Text::new("one"))
                        .slide(Text::new("two"))
                        .slide(Text::new("three")),
                )
            },
            next_slide,
        ),
        used(
            "CodeBlock",
            |v, a| {
                v.child(
                    CodeBlock::new("a\nb\nc\nd")
                        .title(pick(a, "one", "two"))
                        .show_more(2, None),
                )
            },
            show_more,
        ),
        used("DataTableView", |v, a| v.child(table_view(a)), next_page),
        used(
            "DataTableView row",
            |v, a| v.child(table_view(a)),
            select_table_row,
        ),
        used(
            "ScrollArea",
            |v, a| {
                v.child(
                    ScrollArea::new()
                        .class(pick(a, "gap-1", "gap-2"))
                        .child(Checkbox::new().on_change(|_| {})),
                )
            },
            check,
        ),
        used(
            "TextField",
            |v, a| {
                v.child(
                    TextField::new("")
                        .placeholder(pick(a, "a", "b"))
                        .on_change(|_| {}),
                )
            },
            type_field,
        ),
        used(
            "TextField decided",
            |v, a| v.child(decided_field(a)),
            move_caret,
        ),
        used(
            "InputGroup decided",
            |v, a| v.child(InputGroup::new(decided_field(a))),
            move_caret,
        ),
        used(
            "InputButtonGroup decided",
            |v, a| v.child(ButtonGroup::new().input(decided_field(a)).child(press("c"))),
            move_caret,
        ),
        used(
            "Field decided",
            // With an id of its own: the automatic one differs between builds.
            |v, a| v.child(Field::new("Name", decided_field(a).id("name"))),
            move_caret,
        ),
        used(
            "InputGroup",
            |v, a| {
                v.child(
                    InputGroup::new(TextField::new("").on_change(|_| {}))
                        .addon(InputGroupAlign::InlineStart, pick(a, "a", "b")),
                )
            },
            type_field,
        ),
        used(
            "InputGroup area",
            |v, a| {
                v.child(
                    InputGroup::textarea(Textarea::new(""))
                        .addon(InputGroupAlign::BlockEnd, pick(a, "a", "b")),
                )
            },
            type_area,
        ),
        case("Icon", |v, a| v.child(icon().size(if a { 20 } else { 16 }))),
        case("Image", |v, a| v.child(image().alt(pick(a, "a", "b")))),
        used(
            "MenuList",
            |v, a| {
                v.child(
                    MenuList::new()
                        .item(pick(a, "one", "uno"))
                        .item("two")
                        .on_select(|_| {}),
                )
            },
            pick_menu_item,
        ),
        case("Menubar", |v, a| {
            v.child(Menubar::new("Main").menu(menubar_menu(a)).on_select(|_| {}))
        }),
        used(
            "Menubar panel",
            |v, a| {
                let entry = MenuEntry::new(pick(a, "New", "Fresh")).on_select(|| {});
                v.child(Menubar::new("Main").dropdown(MenubarPanel::new("File").entries([entry])))
            },
            open_bar,
        ),
        used(
            "NavigationMenu",
            |v, a| v.child(navigation(a)),
            open_navigation,
        ),
        case("Popover", |v, a| {
            v.child(Popover::new("Open", pick(a, "a", "b")).child(Checkbox::new()))
        }),
        used(
            "PopoverContent",
            |v, a| {
                v.child(Popover::with_trigger(press("Open")).child(Text::new(pick(a, "a", "b"))))
            },
            open_overlay,
        ),
        case("Badge", |v, a| v.child(Badge::new(pick(a, "a", "b")))),
        case("Kbd", |v, a| v.child(Kbd::new(pick(a, "a", "b")))),
        case("KbdGroup", |v, a| {
            v.child(KbdGroup::new().key(pick(a, "a", "b")).key("c"))
        }),
        used(
            "Switch",
            |v, a| v.child(Switch::new().label(pick(a, "a", "b"))),
            press_toggle,
        ),
        used(
            "Toggle",
            |v, a| v.child(Toggle::new().label(pick(a, "a", "b"))),
            press_toggle,
        ),
        used(
            "ToggleGroup",
            |v, a| {
                v.child(
                    ToggleGroup::multiple(pick(a, "a", "b"))
                        .item(ToggleGroupItem::new("x"))
                        .item(ToggleGroupItem::new("y"))
                        .on_change(|_, _| {}),
                )
            },
            press_group,
        ),
        used(
            "Tooltip",
            |v, a| v.child(Tooltip::new(pick(a, "a", "b")).trigger(press("Go"))),
            show_tooltip,
        ),
        case("ShortcutTooltip", |v, a| {
            v.child(Tooltip::description(press("Go"), pick(a, "a", "b")))
        }),
        case("ToastViewport", |v, a| {
            v.child(ToastViewport::new(if a {
                ToastPlacement::TopRight
            } else {
                ToastPlacement::BottomRight
            }))
        }),
        used(
            "Chart",
            |v, a| v.child(Chart::new(pick(a, "a", "b"), ChartKind::Bar, chart_data())),
            pick_row,
        ),
        case("ChartTooltip", |v, a| {
            let item = chart::ChartTooltipItem::new("x", 1., [1, 2, 3]);
            v.child(chart::ChartTooltip::new(
                Some(pick(a, "a", "b")),
                vec![item],
            ))
        }),
        used(
            "Checkbox",
            |v, a| {
                v.child(
                    Checkbox::new()
                        .accessible_name(pick(a, "a", "b"))
                        .on_change(|_| {}),
                )
            },
            check,
        ),
        used(
            "Slider",
            |v, a| v.child(Slider::new().max(if a { 200. } else { 100. }).value(20.)),
            drag_slider,
        ),
        used(
            "RangeSlider",
            |v, a| v.child(RangeSlider::new(pick(a, "a", "b"), [20., 40.])),
            key_slider,
        ),
        used(
            "SegmentedSelect",
            |v, a| {
                v.child(
                    SegmentedSelect::new()
                        .option(pick(a, "one", "uno"))
                        .option("two"),
                )
            },
            pick_segment,
        ),
        used(
            "RadioCards",
            |v, a| {
                v.child(
                    RadioCards::new("plan")
                        .option(pick(a, "one", "uno"), "d")
                        .option("two", "d")
                        .on_change(|_| {}),
                )
            },
            pick_card,
        ),
        used(
            "RadioFields",
            |v, a| {
                v.child(
                    RadioGroup::fields("plan")
                        .item(RadioItem::new("1", pick(a, "one", "uno")))
                        .item(RadioItem::new("2", "two"))
                        .on_change(|_| {}),
                )
            },
            pick_card,
        ),
        used(
            "RadioGroup",
            |v, a| {
                v.child(
                    RadioGroup::new()
                        .option(pick(a, "one", "uno"))
                        .option("two"),
                )
            },
            pick_radio,
        ),
        case("Separator", |v, a| {
            v.child(Separator::new().class(pick(a, "my-1", "my-2")))
        }),
        case("Item", |v, a| {
            v.child(Item::new(pick(a, "a", "b")).action(press("x")))
        }),
        case("ItemGroup", |v, a| {
            v.child(ItemGroup::new().item(Item::new(pick(a, "a", "b"))))
        }),
        used(
            "Textarea",
            |v, a| v.child(Textarea::new("").placeholder(pick(a, "a", "b"))),
            type_area,
        ),
        used("Tabs", |v, a| v.child(two_tabs(a)), pick_tab),
        used("Select", |v, a| v.child(choices(a)), open_select),
        used("Select chosen", |v, a| v.child(choices(a)), choose_select),
        used(
            "Select native",
            |v, a| {
                v.child(
                    Select::native("Fruit")
                        .item(SelectOption::new("1", pick(a, "one", "uno")))
                        .item(SelectOption::new("2", "two")),
                )
            },
            choose_select,
        ),
        used("Combobox", |v, a| v.child(combo(a)), filter_combobox),
        used("Combobox chosen", |v, a| v.child(combo(a)), choose_combobox),
        used(
            "Table",
            |v, a| {
                let row = TableRow::new()
                    .cell(TableCell::new().child(Checkbox::new().select_table_row()))
                    .cell(TableCell::text(pick(a, "a", "b")));
                v.child(Table::new().row(row))
            },
            check,
        ),
        case("Alert", |v, a| {
            v.child(Alert::new(pick(a, "a", "b")).action(press("x")))
        }),
        case("Progress", |v, a| {
            v.child(Progress::new("Upload").value(if a { 40. } else { 20. }))
        }),
        used(
            "ControlledProgress",
            |v, a| {
                v.child(ControlledProgress::new(
                    Progress::new(pick(a, "a", "b")),
                    Slider::new().max(100.).value(20.),
                ))
            },
            key_slider,
        ),
        used(
            "Questionnaire",
            |v, a| v.child(Questionnaire::new(questions(a))),
            answer,
        ),
        case("Skeleton", |v, a| {
            v.child(Skeleton::new().width(if a { 40. } else { 20. }))
        }),
        case("Spinner", |v, a| {
            v.child(Spinner::new().label(pick(a, "a", "b")))
        }),
        case("Breadcrumb", |v, a| {
            v.child(Breadcrumb::new().item(pick(a, "a", "b")).item("c"))
        }),
        case("Avatar", |v, a| v.child(Avatar::new(pick(a, "ab", "cd")))),
        case("AvatarGroup", |v, a| {
            v.child(AvatarGroup::new().avatar(Avatar::new(pick(a, "ab", "cd"))))
        }),
        used(
            "Collapsible",
            |v, a| v.child(Collapsible::new(pick(a, "a", "b")).child(Text::new("in"))),
            disclose,
        ),
        case("CollapsibleTrigger", |v, a| {
            v.child(CollapsibleTrigger::new(press(pick(a, "a", "b"))))
        }),
        case("CollapsibleContent", |v, a| {
            v.child(CollapsibleContent::new().child(Text::new(pick(a, "a", "b"))))
        }),
        used(
            "Accordion",
            |v, a| {
                v.child(
                    Accordion::new()
                        .item(AccordionItem::new(pick(a, "a", "b")).child(Text::new("in"))),
                )
            },
            disclose,
        ),
        case("Pagination", |v, a| {
            v.child(Pagination::new(1, if a { 9 } else { 5 }))
        }),
        case("PaginationLinks", |v, a| {
            v.child(PaginationLinks::new().page(pick(a, "1", "2"), "/1", true))
        }),
        used(
            "InputOtp",
            |v, a| v.child(InputOtp::new(if a { 6 } else { 4 }).on_complete(|| {})),
            type_code,
        ),
        used(
            "InputOtp slots",
            |v, a| {
                v.child(
                    InputOtp::new(if a { 6 } else { 4 })
                        .display_slots()
                        .on_change(|_| {}),
                )
            },
            type_slots,
        ),
        used("Command", |v, a| v.child(commands(a)), filter_command),
        used(
            "Command grouped",
            |v, a| {
                let group =
                    |name: &str, item: &str| CommandGroup::new(name).item(CommandItem::new(item));
                v.child(
                    Command::new()
                        .group(group(pick(a, "A", "B"), "one"))
                        .group(group("C", "two"))
                        .on_select(|_| {}),
                )
            },
            filter_command,
        ),
        used("ContextMenu", |v, a| v.child(context(a)), open_context),
        case("ContextMenu surface", |v, a| {
            let surface = context(a)
                .surface(200, 100, "Hold")
                .entries([context_menu::ContextEntry::new("one")]);
            v.child(surface)
        }),
        used(
            "HoverCard",
            |v, a| v.child(HoverCard::new("Who").content(pick(a, "a", "b"))),
            open_hover,
        ),
        used(
            "HoverCard preview",
            |v, a| {
                let card = HoverCard::with_trigger(press("Who")).open_on_press(true);
                v.child(card.content(pick(a, "a", "b")))
            },
            open_preview,
        ),
        used(
            "AlertDialog",
            |v, a| {
                v.child(
                    AlertDialog::new("Open")
                        .title(pick(a, "a", "b"))
                        .on_action(|| {})
                        .on_cancel(|| {}),
                )
            },
            open_dialog,
        ),
        used(
            "Dialog",
            |v, a| v.child(Dialog::new("Open", pick(a, "a", "b")).child(Checkbox::new())),
            open_dialog,
        ),
        used(
            "Drawer",
            |v, a| v.child(Drawer::new(press("Open"), pick(a, "a", "b"))),
            open_overlay,
        ),
        used(
            "DropdownMenu",
            |v, a| {
                let entry = MenuEntry::new(pick(a, "New", "Fresh")).on_select(|| {});
                v.child(DropdownMenu::new(press("Open")).entries([entry]))
            },
            open_overlay,
        ),
    ]
}

/// What does not work yet through a view: the case, the check, a part of the
/// failure and why it is not fixed by declared facts. The test fails when an
/// entry starts to work.
const UNFIXED: &[(&str, &str, &str, &str)] = &[
    (
        "MessageScroller",
        "fresh",
        "scroll_projection::ScrollProjection",
        "Every run replaces its scroll model, which holds node ids and is compared by identity.",
    ),
    (
        "MessageScroller",
        "quiet",
        "the revision moved",
        "Every run replaces its scroll model, which holds node ids and is compared by identity.",
    ),
    (
        "MessageScroller",
        "state",
        "revision moved without a change",
        "Every run replaces its scroll model, which holds node ids and is compared by identity.",
    ),
    (
        "Field",
        "fresh",
        "mikui-field-",
        "The id that ties a label to its control is made from node ids of the view output, and can repeat between runs.",
    ),
    (
        "FieldGroup",
        "fresh",
        "mikui-field-",
        "The id that ties a label to its control is made from node ids of the view output, and can repeat between runs.",
    ),
    (
        "FieldSet",
        "fresh",
        "mikui-field-",
        "The id that ties a label to its control is made from node ids of the view output, and can repeat between runs.",
    ),
    (
        "Form",
        "fresh",
        "mikui-field-",
        "The id that ties a label to its control is made from node ids of the view output, and can repeat between runs.",
    ),
    (
        "Card spacing picker",
        "state",
        "state lost by a run without change",
        "The picked spacing goes back to the one of the view, while the picker still shows the picked item.",
    ),
    (
        "Calendar",
        "state",
        "state lost by a run without change",
        "The picked day is lost, because the days are written again from the view.",
    ),
    (
        "Carousel",
        "quiet",
        "the revision moved",
        "The shown slide goes back to the first one. Its model is mounted with the label of the view.",
    ),
    (
        "Carousel",
        "state",
        "state lost by a run without change",
        "The shown slide goes back to the first one. Its model is mounted with the label of the view.",
    ),
    (
        "CodeBlock",
        "state",
        "state lost by a run without change",
        "An expanded block closes. Whether it is open is mounted with the content of the view.",
    ),
    (
        "DataTableView",
        "fresh",
        "data_table::TableBinding",
        "Paging and sorting do nothing: the table model holds node ids in its rows, which are not translated.",
    ),
    (
        "DataTableView",
        "state",
        "the act changed nothing",
        "Paging and sorting do nothing: the table model holds node ids in its rows, which are not translated.",
    ),
    (
        "DataTableView row",
        "fresh",
        "data_table::TableBinding",
        "The table model holds node ids in its rows, which are not translated.",
    ),
    (
        "RangeSlider",
        "quiet",
        "the revision moved",
        "Both thumbs go back to the values of the view. Their model is mounted with its labels.",
    ),
    (
        "RangeSlider",
        "state",
        "state lost by a run without change",
        "Both thumbs go back to the values of the view. Their model is mounted with its labels.",
    ),
    (
        "RadioCards",
        "fresh",
        "radio_cards::Change",
        "The chosen card is lost: the choice is mounted with the options and the change handler.",
    ),
    (
        "RadioCards",
        "quiet",
        "the revision moved",
        "The chosen card is lost: the choice is mounted with the options and the change handler.",
    ),
    (
        "RadioCards",
        "state",
        "state lost by a run without change",
        "The chosen card is lost: the choice is mounted with the options and the change handler.",
    ),
    (
        "RadioFields",
        "fresh",
        "fields::Binding",
        "Every run replaces its group, a shared model with node ids inside, compared by identity.",
    ),
    (
        "RadioFields",
        "quiet",
        "the revision moved",
        "Every run replaces its group, a shared model with node ids inside, compared by identity.",
    ),
    (
        "RadioFields",
        "state",
        "revision moved without a change",
        "Every run replaces its group, a shared model with node ids inside, compared by identity.",
    ),
    (
        "ControlledProgress",
        "fresh",
        "controlled::Parts",
        "The value goes back to the one of the view. Its shared model is compared by identity.",
    ),
    (
        "ControlledProgress",
        "quiet",
        "the revision moved",
        "The value goes back to the one of the view. Its shared model is compared by identity.",
    ),
    (
        "ControlledProgress",
        "state",
        "state lost by a run without change",
        "The value goes back to the one of the view. Its shared model is compared by identity.",
    ),
    (
        "Questionnaire",
        "fresh",
        "questionnaire::Binding",
        "Every run replaces its form, a shared model with node ids inside, compared by identity.",
    ),
    (
        "Questionnaire",
        "quiet",
        "the revision moved",
        "Every run replaces its form, a shared model with node ids inside, compared by identity.",
    ),
    (
        "Questionnaire",
        "state",
        "revision moved without a change",
        "Every run replaces its form, a shared model with node ids inside, compared by identity.",
    ),
    (
        "InputOtp slots",
        "fresh",
        "slots::Mounted",
        "Every run replaces its mounted parts, which hold node ids and handlers behind a shared pointer.",
    ),
    (
        "InputOtp slots",
        "quiet",
        "the revision moved",
        "Every run replaces its mounted parts, which hold node ids and handlers behind a shared pointer.",
    ),
    (
        "InputOtp slots",
        "state",
        "revision moved without a change",
        "Every run replaces its mounted parts, which hold node ids and handlers behind a shared pointer.",
    ),
];

// The application under test.

type Count = Rc<Cell<usize>>;
type Step = Box<dyn FnMut(&mut RunningWindow)>;

#[derive(Clone, Copy)]
struct Inputs {
    shown: State<bool>,
    alt: State<bool>,
    other: State<u32>,
    tick: State<u32>,
}

/// Handlers to free, so that what comes after takes their slots and a kept
/// id of the view does not pass for a live one by chance.
fn filler(_: Cx) -> View {
    (0..8).fold(View::new(), |view, _| view.child(press("filler")))
}

/// Run `steps` on one window that shows `make`. Each step gets the window after
/// the views that were due have run without an error.
fn drive(make: Make, steps: impl FnOnce(Inputs) -> Vec<Step>) {
    let app = Application::new();
    let inputs = Inputs {
        shown: app.state(false),
        alt: app.state(false),
        other: app.state(0),
        tick: app.state(0),
    };
    let runs = Count::default();
    let seen = Rc::clone(&runs);
    let app = app.window(Window::new().view(move |cx| {
        seen.set(seen.get() + 1);
        let _ = inputs.tick.get();
        let view = View::new().child(Text::new(inputs.other.get().to_string()));
        if inputs.shown.get() {
            make(view, inputs.alt.get())
        } else {
            view.child(cx.component("filler", filler))
        }
    }));
    let mut steps = steps(inputs).into_iter();
    let total = steps.len();
    let done = Count::default();
    let taken = Rc::clone(&done);
    let mut next = steps.next();
    let mut before = 0;
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                let errors = window.take_errors();
                assert!(errors.is_empty(), "{errors:?}");
                if taken.get() > 0 {
                    assert!(runs.get() > before, "the view did not run");
                }
                before = runs.get();
                (next.take().expect("a step"))(window);
                taken.set(taken.get() + 1);
                next = steps.next();
            }
            _ => return,
        }
        if next.is_some() {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    assert_eq!(done.get(), total, "not every step ran");
}

fn step(step: impl FnMut(&mut RunningWindow) + 'static) -> Step {
    Box::new(step)
}

/// The node of the component under test.
fn component(tree: &AppTree) -> NodeId {
    let view = tree.get(tree.root()).unwrap().children[0];
    tree.get(view).unwrap().children[1]
}

fn fresh(make: Make, alt: bool) -> AppTree {
    let view = View::new().child(Text::new("0"));
    // Slots that were used before, so that no id of this tree equals one of a
    // view's output by chance: an id that a later run keeps undeclared shows.
    let mut used = AppTree::new();
    let root = used.root();
    let slots: Vec<_> = (0..400)
        .map(|_| used.push_view(root, "").expect("a view"))
        .collect();
    slots.into_iter().for_each(|id| {
        used.remove_node(id);
    });
    Mikui::with_tree(used).child(make(view, alt)).into_parts().0
}

/// Every id in a custom node's properties names something that is alive.
fn assert_ids_live(tree: &AppTree) {
    fn walk(tree: &AppTree, value: &Value) {
        match value {
            Value::Object(map) if map.len() == 2 && map.contains_key("generation") => {
                let action = serde_json::from_value::<ActionId>(value.clone());
                let node = serde_json::from_value::<NodeId>(value.clone());
                assert!(
                    action.is_ok_and(|id| tree.actions().get(id).is_some())
                        || node.is_ok_and(|id| tree.get(id).is_some()),
                    "a dead id in the properties"
                );
            }
            Value::Object(map) => map.values().for_each(|value| walk(tree, value)),
            Value::Array(items) => items.iter().for_each(|value| walk(tree, value)),
            _ => {}
        }
    }
    for id in below(tree, tree.root()) {
        if let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind {
            walk(tree, props);
        }
    }
}

/// A new input gives what a fresh build gives.
fn changes_like_fresh(make: Make) {
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                assert_trees_alike(&window.tree, &fresh(make, false), &[]);
                assert_ids_live(&window.tree);
                inputs.alt.set(true);
            }),
            step(move |window| {
                assert_trees_alike(&window.tree, &fresh(make, true), &[]);
                assert_ids_live(&window.tree);
            }),
        ]
    });
}

/// Everything below the component, and the revision of its node.
fn snapshot(tree: &AppTree) -> (Vec<String>, Option<u64>) {
    let root = component(tree);
    let nodes = all(tree, root).into_iter();
    let attributes = |id| {
        let found = tree.presentation::<ElementAttributes>(id);
        found.map(|found| format!(" {:?}", found.0))
    };
    (
        nodes
            .map(|id| describe(tree, id, &[]) + &attributes(id).unwrap_or_default())
            .collect(),
        tree.subtree_revision(root),
    )
}

/// What a user did survives a run for an unrelated change.
fn keeps_its_state(make: Make, act: Act) {
    let mut direct = fresh(make, false);
    let root = component(&direct);
    let before = snapshot(&direct);
    act(&mut direct, root);
    assert!(before != snapshot(&direct), "the act is wrong");

    let kept: Rc<std::cell::RefCell<(Vec<String>, Option<u64>)>> = Rc::default();
    let (mounted, after, again) = (Rc::clone(&kept), Rc::clone(&kept), Rc::clone(&kept));
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                *mounted.borrow_mut() = snapshot(&window.tree);
                let root = component(&window.tree);
                if let Some(action) = act(&mut window.tree, root) {
                    window.fire_action(root, action);
                }
                let used = snapshot(&window.tree);
                assert!(used != *mounted.borrow(), "the act changed nothing");
                *mounted.borrow_mut() = used;
                inputs.tick.set(1);
            }),
            step(move |window| {
                let now = snapshot(&window.tree);
                assert_eq!(
                    now.0,
                    after.borrow().0,
                    "state lost by a run without change"
                );
                assert_eq!(now.1, after.borrow().1, "revision moved without a change");
                inputs.other.set(1);
            }),
            step(move |window| {
                let now = snapshot(&window.tree);
                assert_eq!(now.0, again.borrow().0, "state lost by an unrelated change");
                assert_eq!(
                    now.1,
                    again.borrow().1,
                    "revision moved by an unrelated change"
                );
                assert_ids_live(&window.tree);
                // The handlers of the last run work.
                let root = component(&window.tree);
                if let Some(action) = act(&mut window.tree, root) {
                    window.fire_action(root, action);
                }
                inputs.tick.set(2);
            }),
            step(|_| {}),
        ]
    });
}

/// A run without a change writes nothing.
fn writes_nothing(make: Make) {
    let kept: Rc<Cell<(Option<u64>, u64)>> = Rc::default();
    let after = Rc::clone(&kept);
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                // A host reports its width once the screen is mounted.
                let root = window.tree.root();
                for id in all(&window.tree, root) {
                    if window.tree.binding::<view_input::ViewInput>(id).is_some() {
                        let resize = view_input::ViewEvent::Resize;
                        view_input::ViewInput::dispatch(&mut window.tree, id, resize, 400.);
                    }
                }
                window.tree.clear_dirty();
                let root = window.tree.root();
                kept.set((window.tree.subtree_revision(root), window.tree.epoch()));
                inputs.tick.set(1);
            }),
            step(move |window| {
                let root = window.tree.root();
                let now = (window.tree.subtree_revision(root), window.tree.epoch());
                assert_eq!(now, after.get(), "the revision moved");
                assert!(!window.tree.is_dirty(), "the tree is dirty");
            }),
        ]
    });
}

fn failure_of(check: impl FnOnce()) -> Option<String> {
    let panic = catch_unwind(AssertUnwindSafe(check)).err()?;
    let text = panic.downcast_ref::<String>().cloned();
    let text = text.or_else(|| panic.downcast_ref::<&str>().map(|text| (*text).to_owned()));
    Some(text.unwrap_or_default())
}

/// The registered type that a case is for.
fn type_of(name: &str) -> &str {
    name.split(' ').next().unwrap()
}

/// A popover is opened by its host, which keeps it over a run of the view.
#[test]
fn an_open_popover_stays_open_over_a_run_of_the_view() {
    let make: Make = |v, _| v.child(Popover::new("Open", "Title").child(Text::new("in it")));
    let kept: Rc<std::cell::RefCell<(popover::Popovers, Option<popover::Parts>)>> = Rc::default();
    let again = Rc::clone(&kept);
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                let root = window.tree.root();
                let parts = all(&window.tree, root)
                    .into_iter()
                    .find_map(|id| popover::Parts::for_trigger(&window.tree, id))
                    .expect("a popover");
                let (popovers, opened) = &mut *kept.borrow_mut();
                popovers.open(&window.tree, parts);
                *opened = Some(parts);
                inputs.other.set(1);
            }),
            step(move |window| {
                let (popovers, opened) = &mut *again.borrow_mut();
                popovers.reconcile(&window.tree);
                assert_eq!(popovers.panels().next(), *opened);
            }),
        ]
    });
}

/// A chosen index that the component kept stays inside a list that the view
/// made shorter.
#[test]
fn a_kept_choice_stays_inside_a_list_that_became_shorter() {
    fn count(alt: bool) -> usize {
        if alt {
            1
        } else {
            3
        }
    }
    let cases: [(&str, Make, Act); 3] = [
        (
            "select",
            |v, alt| {
                let mut select = Select::new();
                for label in ["a", "b", "c"].into_iter().take(count(alt)) {
                    select = select.option(label);
                }
                v.child(select)
            },
            |tree, root| {
                let id = custom(tree, root, "select");
                select::open(tree, id);
                select::select(tree, id, 2)
            },
        ),
        (
            "combobox",
            |v, alt| {
                let mut combobox = Combobox::new("c");
                for label in ["a", "b", "c"].into_iter().take(count(alt)) {
                    combobox = combobox.item(label);
                }
                v.child(combobox)
            },
            |tree, root| {
                let id = custom(tree, root, "combobox");
                combobox::interact(tree, id, combobox::Interaction::Open);
                combobox::interact(tree, id, combobox::Interaction::Choose(2))?.1
            },
        ),
        (
            "tabs",
            |v, alt| {
                let mut tabs = Tabs::new();
                for label in ["a", "b", "c"].into_iter().take(count(alt)) {
                    tabs = tabs.tab(label, Text::new(label));
                }
                v.child(tabs)
            },
            |tree, root| {
                let id = custom(tree, root, "tabs");
                tabs::select(tree, id, 2)
            },
        ),
    ];
    for (kind, make, act) in cases {
        drive(make, |inputs| {
            vec![
                step(move |_| inputs.shown.set(true)),
                step(move |window| {
                    let root = component(&window.tree);
                    if let Some(action) = act(&mut window.tree, root) {
                        window.fire_action(root, action);
                    }
                    inputs.alt.set(true);
                }),
                step(move |window| {
                    let tree = &window.tree;
                    let id = custom(tree, component(tree), kind);
                    let NodeKind::Custom { props, .. } = &tree.get(id).unwrap().kind else {
                        unreachable!()
                    };
                    let chosen = &props["selected"];
                    assert!(
                        chosen.is_null() || chosen.as_u64() == Some(0),
                        "{kind} chose {chosen} of one"
                    );
                }),
            ]
        });
    }
}

#[cfg(debug_assertions)]
fn lower(mut component: impl Component + 'static) -> AppTree {
    let mut tree = AppTree::new();
    let root = tree.root();
    let made = LoweringRegistry::with_defaults().lower(&mut component, &mut tree, root);
    // Only such a component can have a place of its own.
    let made = made.expect("lowered");
    assert_eq!(tree.get(root).unwrap().children, [made], "not its one root");
    tree
}

/// The root of a component reports the line that called its constructor, for
/// every public constructor. A line of [`lower`] means that the constructor
/// keeps none.
#[cfg(debug_assertions)]
#[test]
fn every_constructor_reports_the_line_that_called_it() {
    use mikui_style::empty::empty;

    let mut made: Vec<(&str, u32, AppTree)> = Vec::new();
    macro_rules! at {
        ($name:literal, $component:expr) => {
            made.push(($name, line!(), lower($component)))
        };
    }
    let status = IconStatus::Ok;
    let slider = || Slider::new();
    let group = || FieldGroup::new();
    let keys = || KbdGroup::new();
    let tooltip_item = || chart::ChartTooltipItem::new("x", 1., [1, 2, 3]);

    at!("Accordion", Accordion::new());
    at!("Accordion", Accordion::default());
    at!("Alert", Alert::new("a"));
    at!("AlertDialog", AlertDialog::new("a"));
    at!("AspectRatio", AspectRatio::new());
    at!("AspectRatio", AspectRatio::default());
    at!("AvatarGroup", AvatarGroup::new());
    at!("AvatarGroup", AvatarGroup::default());
    at!("Avatar", Avatar::new("a"));
    at!("Badge", Badge::new("a"));
    at!("Breadcrumb", Breadcrumb::new());
    at!("Breadcrumb", Breadcrumb::default());
    at!("View", Breadcrumb::list().page("a"));
    at!("Button", Button::new("a"));
    at!("ButtonGroup", ButtonGroup::new());
    at!("ButtonGroup", ButtonGroup::default());
    at!(
        "InputButtonGroup",
        ButtonGroup::new().input(TextField::new(""))
    );
    at!("Calendar", Calendar::new(date(1)));
    at!("CalendarPresets", Calendar::new(date(1)).preset_row());
    at!("Card", Card::new());
    at!("Card", Card::default());
    at!("Carousel", Carousel::new(press("a"), press("b")));
    at!(
        "ChartTooltip",
        chart::ChartTooltip::new(None, vec![tooltip_item()])
    );
    at!("Chart", Chart::new("a", ChartKind::Bar, chart_data()));
    at!("Checkbox", Checkbox::new());
    at!("Checkbox", Checkbox::default());
    at!("CodeBlock", CodeBlock::new("a"));
    at!("CodeBlock", CodeBlock::highlighted("a", "rust"));
    at!("CodeBlock", CodeBlock::lines([]));
    at!("CodeBlock", CodeBlock::default());
    at!("Collapsible", Collapsible::new("a"));
    at!("Collapsible", Collapsible::composed(View::new()));
    at!("CollapsibleTrigger", CollapsibleTrigger::new(press("a")));
    at!("CollapsibleContent", CollapsibleContent::new());
    at!("CollapsibleContent", CollapsibleContent::default());
    at!("Combobox", Combobox::new("a"));
    at!("Command", Command::new());
    at!("Command", Command::default());
    at!("ContextMenu", ContextMenu::new("a"));
    at!("Attachment", Attachment::new("a"));
    at!("Attachment", Attachment::preview(image()));
    at!("Attachment", Attachment::file("a"));
    at!("Attachment", Attachment::default());
    at!("AttachmentGroup", AttachmentGroup::new());
    at!("AttachmentGroup", AttachmentGroup::default());
    at!("Bubble", Bubble::new("a"));
    at!("Bubble", Bubble::message("a"));
    at!("Bubble", Bubble::default());
    at!("BubbleGroup", BubbleGroup::new());
    at!("BubbleGroup", BubbleGroup::default());
    at!("MessageGroup", MessageGroup::new());
    at!("MessageGroup", MessageGroup::default());
    at!("MessageThread", MessageThread::new());
    at!("MessageThread", MessageThread::default());
    at!("Message", Message::new());
    at!("Message", Message::default());
    at!(
        "DataTableView",
        DataTableView::new(
            data_table::TableController::default(),
            TextField::new(""),
            View::new(),
            TableRow::new(),
        )
    );
    at!("Dialog", Dialog::new("a", "b"));
    at!("DirectionProvider", DirectionProvider::new());
    at!("DirectionProvider", DirectionProvider::default());
    at!("Drawer", Drawer::new(press("a"), "b"));
    at!("DropdownMenu", DropdownMenu::new(press("a")));
    at!("Empty", Empty::new("a"));
    at!("Empty", Empty::with_recipe("a", empty()));
    at!("Field", Field::new("a", TextField::new("")));
    at!("FieldGroup", FieldGroup::new());
    at!("FieldGroup", FieldGroup::default());
    at!("FieldSet", FieldSet::new("a", group()));
    at!("FieldSet", FieldSet::without_legend(group()));
    at!("Form", Form::new(View::new()));
    at!("HoverCard", HoverCard::new("a"));
    at!("HoverCard", HoverCard::with_trigger(press("a")));
    at!("Icon", Icon::status(status, IconLabel::Decorative));
    at!(
        "Icon",
        Icon::status_with_halo(status, IconLabel::Decorative)
    );
    at!("Image", Image::from_monochrome(PNG, 1.).expect("an image"));
    at!("InputGroup", InputGroup::new(TextField::new("")));
    at!("InputGroup", InputGroup::textarea(Textarea::new("")));
    at!("InputOtp", InputOtp::new(4));
    at!("Item", Item::new("a"));
    at!("ItemGroup", ItemGroup::new());
    at!("ItemGroup", ItemGroup::default());
    at!("Kbd", Kbd::new("a"));
    at!("KbdGroup", KbdGroup::new());
    at!("KbdGroup", KbdGroup::default());
    at!("View", KbdGroup::stack([keys()]));
    at!("Label", Label::new("a"));
    at!("Marker", Marker::new("a"));
    at!("Marker", Marker::default());
    at!("MarkerGroup", MarkerGroup::new());
    at!("MarkerGroup", MarkerGroup::default());
    at!("MenuList", MenuList::new());
    at!("MenuList", MenuList::default());
    at!("Menubar", Menubar::new("a"));
    at!("MessageScroller", MessageScroller::new("a", "b"));
    at!("MessageScroller", MessageScroller::default());
    at!("NavigationMenu", NavigationMenu::new("a"));
    at!("Pagination", Pagination::new(1, 2));
    at!("PaginationLinks", PaginationLinks::new());
    at!("PaginationLinks", PaginationLinks::default());
    at!(
        "View",
        PaginationLinks::new().with_page_size("a", Select::new())
    );
    at!("Popover", Popover::new("a", "b"));
    at!("PopoverContent", Popover::with_trigger(press("a")));
    at!("View", popover::layout::trigger_row());
    at!("View", popover::layout::spaced_triggers());
    at!("View", popover::layout::trigger_stack());
    at!("Progress", Progress::new("a"));
    at!(
        "ControlledProgress",
        ControlledProgress::new(Progress::new("a"), slider())
    );
    at!("Questionnaire", Questionnaire::new(questions(false)));
    at!("RadioCards", RadioCards::new("a"));
    at!("RadioCards", RadioCards::default());
    at!("RadioGroup", RadioGroup::new());
    at!("RadioGroup", RadioGroup::default());
    at!("RadioFields", RadioGroup::fields("a"));
    at!("RadioFields", RadioFields::default());
    at!("ScrollArea", ScrollArea::new());
    at!("ScrollArea", ScrollArea::default());
    at!(
        "ScrollArea",
        ScrollArea::windowed(2, std::num::NonZeroU32::MIN, |_| View::new())
    );
    at!("SegmentedSelect", SegmentedSelect::new());
    at!("SegmentedSelect", SegmentedSelect::default());
    at!("Select", Select::new());
    at!("Select", Select::default());
    at!("Select", Select::native("a"));
    at!("Separator", Separator::new());
    at!("Separator", Separator::default());
    at!("Skeleton", Skeleton::new());
    at!("Skeleton", Skeleton::default());
    at!("Slider", Slider::new());
    at!("Slider", Slider::default());
    at!("RangeSlider", RangeSlider::new("a", [0., 1.]));
    at!("Spinner", Spinner::new());
    at!("Spinner", Spinner::default());
    at!("Switch", Switch::new());
    at!("Switch", Switch::default());
    at!("Table", Table::new());
    at!("Table", Table::default());
    at!("Tabs", Tabs::new());
    at!("Tabs", Tabs::default());
    at!("Text", Text::new("a"));
    at!("Text", Text::from_markup("a"));
    at!("TextField", TextField::new("a"));
    at!("Textarea", Textarea::new("a"));
    at!("Textarea", Textarea::default());
    at!(
        "ToastViewport",
        ToastViewport::new(ToastPlacement::default())
    );
    at!("ToastViewport", ToastViewport::default());
    at!("Toggle", Toggle::new());
    at!("Toggle", Toggle::default());
    at!("ToggleGroup", ToggleGroup::single("a"));
    at!("ToggleGroup", ToggleGroup::multiple("a"));
    at!("ToggleGroup", ToggleGroup::default());
    at!(
        "ShortcutTooltip",
        Tooltip::shortcut(press("a"), "b", keys())
    );
    at!("ShortcutTooltip", Tooltip::description(press("a"), "b"));
    at!("Tooltip", Tooltip::new("a"));
    at!("View", View::new());
    at!("View", View::default());

    at!(
        "Icon",
        Icon::from_document(
            mikui_vector::Document {
                width: None,
                height: None,
                view_box: None,
                shapes: Vec::new(),
            },
            IconLabel::Decorative
        )
    );
    at!("Image", Image::from_encoded(PNG).expect("an image"));
    at!(
        "Image",
        Image::from_texture(mikui_runtime::tree::TextureHandle(1), 1, 1)
    );
    at!(
        "ChartTooltip",
        chart::ChartTooltip::from_props(
            &serde_json::json!({"items": [], "label": null, "indicator": "dot"})
        )
        .expect("a tooltip")
    );
    at!(
        "Table",
        Chart::new("a", ChartKind::Bar, chart_data()).table("Month")
    );

    // Types that only a method of another one makes.
    let elsewhere = BTreeSet::from(["Placed"]);
    let named: BTreeSet<_> = made.iter().map(|(name, _, _)| *name).collect();
    let registry = LoweringRegistry::with_defaults();
    let missing: Vec<_> = registry
        .registered()
        .map(|name| name.rsplit("::").next().unwrap())
        .filter(|name| !named.contains(name) && !elsewhere.contains(name))
        .collect();
    assert!(missing.is_empty(), "no constructor for {missing:?}");

    let mut wrong = Vec::new();
    for (at, (name, from, tree)) in made.iter().enumerate() {
        let to = made.get(at + 1).map_or(from + 8, |next| next.1);
        let root = tree.get(tree.root()).expect("a root").children[0];
        let source = tree.source(root).filter(|source| source.file() == file!());
        if !source.is_some_and(|source| (*from..to).contains(&source.line())) {
            wrong.push(format!("{name} at line {from}: {:?}", tree.source(root)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn every_registered_component_has_a_case() {
    let registry = LoweringRegistry::with_defaults();
    let registered: BTreeSet<_> = registry
        .registered()
        .map(|name| name.rsplit("::").next().unwrap())
        // `cx.component`, which the container cases cover.
        .filter(|&name| name != "Placed")
        .collect();
    let covered: BTreeSet<_> = cases().iter().map(|case| type_of(case.name)).collect();
    assert_eq!(covered, registered);
}

#[test]
fn every_component_works_through_a_view() {
    let mut failures = Vec::new();
    for case in cases() {
        let Case { name, make, act } = case;
        let checks = [
            ("fresh", failure_of(|| changes_like_fresh(make))),
            ("quiet", failure_of(|| writes_nothing(make))),
            (
                "state",
                act.and_then(|act| failure_of(|| keeps_its_state(make, act))),
            ),
        ];
        for (check, failure) in checks {
            failures.extend(failure.map(|failure| (name, check, failure)));
        }
    }
    let unexpected: Vec<_> = failures
        .iter()
        .filter(|(name, check, failure)| {
            !UNFIXED
                .iter()
                .any(|entry| entry.0 == *name && entry.1 == *check && failure.contains(entry.2))
        })
        .map(|(name, check, failure)| {
            let short: String = failure.chars().take(600).collect();
            format!("\n== {name} [{check}]: {short}")
        })
        .collect();
    assert!(unexpected.is_empty(), "{}", unexpected.concat());
    let fixed: Vec<_> = UNFIXED
        .iter()
        .filter(|entry| {
            !failures
                .iter()
                .any(|(name, check, _)| entry.0 == *name && entry.1 == *check)
        })
        .collect();
    assert!(fixed.is_empty(), "these work now: {fixed:?}");
}

// Lists and lengths: nothing in them, fewer than before, and nothing any more.

const NAMES: [&str; 3] = ["a", "b", "c"];

/// Three cases of a component that has a list or a length, which `$body`
/// builds with `$n` entries. The act uses the last of three.
macro_rules! sized {
    ($cases:ident, $name:literal, $act:expr, |$view:ident, $n:ident| $body:expr) => {
        for (size, make) in [
            (
                "empty",
                (|$view: View, alt: bool| {
                    let $n: usize = if alt { 3 } else { 0 };
                    $view.child($body)
                }) as Make,
            ),
            ("shorter", |$view, alt| {
                let $n: usize = if alt { 1 } else { 3 };
                $view.child($body)
            }),
            ("emptied", |$view, alt| {
                let $n: usize = if alt { 0 } else { 3 };
                $view.child($body)
            }),
        ] {
            // Nothing can be used in an empty list.
            let act: Option<Act> = if size == "empty" { None } else { $act };
            $cases.push(($name, size, make, act));
        }
    };
}

fn choose_last_option(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "select");
    select::open(tree, id);
    select::select(tree, id, 2)
}

fn choose_last_match(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "combobox");
    combobox::interact(tree, id, combobox::Interaction::Open);
    combobox::interact(tree, id, combobox::Interaction::Choose(2))?.1
}

fn pick_last_tab(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "tabs");
    tabs::select(tree, id, 2)
}

fn pick_last_radio(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "radio_group");
    radio_group::select(tree, id, 2)
}

fn pick_last_segment(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "segmented_select");
    segmented_select::select(tree, id, 2)
}

fn pick_last_item(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "menu_list");
    menu_list::activate(tree, id, 2).flatten()
}

fn press_last_toggle(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let group = custom(tree, root, "toggle_group");
    let item = tree.get(group).unwrap().children[2];
    toggle_group::activate(tree, item).flatten()
}

fn disclose_last(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = *kinds(tree, root, "disclosure_trigger").last().unwrap();
    disclosure::toggle_disclosure(tree, id).flatten()
}

fn fill_code(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "input_otp");
    input_otp::replace_value(tree, id, "123").flatten()
}

fn fill_slots(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let editor = custom(tree, root, "text_field");
    tree.set_text_field_value(editor, "123", 3, None);
    ViewUpdate::refresh(tree, root);
    None
}

fn sizes() -> Vec<(&'static str, &'static str, Make, Option<Act>)> {
    let mut cases = Vec::new();
    sized!(cases, "Tabs", Some(pick_last_tab), |v, n| NAMES[..n]
        .iter()
        .fold(Tabs::new().default_selected(1), |tabs, name| tabs
            .tab(*name, Text::new(*name))));
    sized!(cases, "Tabs decided", None, |v, n| NAMES[..n]
        .iter()
        .fold(Tabs::new().selected(2), |tabs, name| tabs
            .tab(*name, Text::new(*name))));
    sized!(cases, "SegmentedSelect", Some(pick_last_segment), |v, n| {
        NAMES[..n]
            .iter()
            .fold(SegmentedSelect::new().selected(1), |all, name| {
                all.option(*name)
            })
    });
    sized!(cases, "RadioGroup", Some(pick_last_radio), |v, n| NAMES
        [..n]
        .iter()
        .fold(RadioGroup::new().selected(1), |all, name| all
            .option(*name)));
    sized!(cases, "RadioCards", Some(pick_card), |v, n| NAMES[..n]
        .iter()
        .fold(RadioCards::new("plan"), |all, name| all
            .option(*name, "d")));
    sized!(cases, "RadioFields", Some(pick_card), |v, n| NAMES[..n]
        .iter()
        .fold(RadioGroup::fields("plan"), |all, name| {
            all.item(RadioItem::new(*name, *name))
        }));
    sized!(cases, "Select", Some(choose_last_option), |v, n| NAMES[..n]
        .iter()
        .fold(Select::new().selected(1), |all, name| all.option(*name)));
    sized!(cases, "Select native", Some(choose_last_option), |v, n| {
        NAMES[..n].iter().fold(Select::native("s"), |all, name| {
            all.item(SelectOption::new(*name, *name))
        })
    });
    sized!(cases, "Combobox", Some(choose_last_match), |v, n| NAMES
        [..n]
        .iter()
        .fold(Combobox::new("c").value(1), |all, name| all.item(*name)));
    sized!(cases, "MenuList", Some(pick_last_item), |v, n| NAMES[..n]
        .iter()
        .fold(MenuList::new().selected_index(1), |all, name| all
            .item(*name)));
    sized!(cases, "Command", Some(filter_command_last), |v, n| NAMES
        [..n]
        .iter()
        .fold(Command::new(), |all, name| all.item(*name)));
    sized!(cases, "ContextMenu", Some(open_context), |v, n| NAMES[..n]
        .iter()
        .fold(ContextMenu::new("Here"), |all, name| all.item(*name)));
    sized!(cases, "ToggleGroup", Some(press_last_toggle), |v, n| NAMES
        [..n]
        .iter()
        .fold(ToggleGroup::single("t"), |all, name| {
            all.item(ToggleGroupItem::new(*name))
        }));
    sized!(cases, "Accordion", Some(disclose_last), |v, n| NAMES[..n]
        .iter()
        .fold(Accordion::new(), |all, name| {
            all.item(AccordionItem::new(*name).child(Text::new("in")))
        }));
    sized!(cases, "InputOtp", Some(fill_code), |v, n| InputOtp::new(n));
    sized!(cases, "InputOtp slots", Some(fill_slots), |v, n| {
        InputOtp::new(n).display_slots()
    });
    sized!(cases, "Carousel", None, |v, n| NAMES[..n].iter().fold(
        Carousel::new(press("Back"), press("On")),
        |all, name| all.slide(Text::new(*name))
    ));
    sized!(cases, "MessageScroller", None, |v, n| NAMES[..n]
        .iter()
        .fold(MessageScroller::new("t", "d"), |all, name| {
            all.item(*name, Text::new(*name))
        }));
    sized!(cases, "Questionnaire", None, |v, n| Questionnaire::new(
        NAMES[..n]
            .iter()
            .map(|name| mikui_core::headless::questionnaire::Item::new(*name))
            .collect()
    ));
    sized!(cases, "DataTableView", None, |v, n| NAMES[..n].iter().fold(
        DataTableView::new(
            data_table::TableController::default(),
            TextField::new(""),
            Text::new("Columns"),
            TableRow::new().cell(TableCell::header_text("Name")),
        ),
        |all, name| all.row(name, name, TableRow::new().cell(TableCell::text(*name)))
    ));
    sized!(cases, "Table", None, |v, n| NAMES[..n]
        .iter()
        .fold(Table::new(), |all, name| {
            all.row(TableRow::new().cell(TableCell::text(*name)))
        }));
    sized!(cases, "DropdownMenu", Some(open_overlay), |v, n| {
        let entries = NAMES[..n].iter().map(|name| MenuEntry::new(*name));
        DropdownMenu::new(press("Open")).entries(entries)
    });
    sized!(cases, "Menubar", None, |v, n| {
        let menu = NAMES[..n].iter().fold(
            mikui_core::headless::MenubarMenu::new("File"),
            |all, name| all.item(*name),
        );
        Menubar::new("Main").menu(menu)
    });
    sized!(cases, "NavigationMenu", None, |v, n| NAMES[..n]
        .iter()
        .fold(NavigationMenu::new("Site"), |all, name| {
            let link = NavigationMenuLink::new(*name, "/");
            all.group(NavigationMenuGroup::new(*name).links([link]))
        }));
    sized!(cases, "Pagination", None, |v, n| Pagination::new(3, n));
    sized!(cases, "PaginationLinks", None, |v, n| NAMES[..n]
        .iter()
        .fold(PaginationLinks::new(), |all, name| all
            .page(*name, "/", false)));
    sized!(cases, "Breadcrumb", None, |v, n| NAMES[..n]
        .iter()
        .fold(Breadcrumb::new(), |all, name| all.item(*name)));
    sized!(cases, "CodeBlock", None, |v, n| CodeBlock::new(
        &NAMES[..n].join("\n")
    )
    .show_more(2, None));
    sized!(cases, "KbdGroup", None, |v, n| NAMES[..n]
        .iter()
        .fold(KbdGroup::new(), |all, name| all.key(*name)));
    sized!(cases, "ButtonGroup", None, |v, n| NAMES[..n]
        .iter()
        .fold(ButtonGroup::new(), |all, name| all.child(press(name))));
    sized!(cases, "AvatarGroup", None, |v, n| NAMES[..n]
        .iter()
        .fold(AvatarGroup::new(), |all, name| all
            .avatar(Avatar::new(*name))));
    sized!(cases, "ItemGroup", None, |v, n| NAMES[..n]
        .iter()
        .fold(ItemGroup::new(), |all, name| all.item(Item::new(*name))));
    sized!(cases, "View", None, |v, n| NAMES[..n]
        .iter()
        .fold(View::new(), |all, name| all.child(Text::new(*name))));
    // A chart has at least one category and one series.
    cases.push((
        "Chart",
        "shorter",
        |v, alt| v.child(picker_chart(if alt { 1 } else { 3 })),
        Some(pick_last_row),
    ));
    cases
}

fn filter_command_last(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "command_query");
    command::set_query(tree, id, "c");
    None
}

/// A chart whose summary has one control for each series.
fn picker_chart(size: usize) -> Chart {
    let series = NAMES[..size].iter().map(|name| {
        let values: Vec<f64> = (1..=size).map(|value| value as f64).collect();
        ChartSeries::new(*name, *name, [1, 2, 3], values)
    });
    let categories = NAMES[..size].iter().copied();
    let data = ChartData::new(categories, series.collect()).expect("data");
    Chart::new("c", ChartKind::Bar, data).display(chart::ChartDisplay {
        summary: Some("Visitors".into()),
        ..Default::default()
    })
}

fn pick_last_row(tree: &mut AppTree, root: NodeId) -> Option<ActionId> {
    let id = custom(tree, root, "chart");
    chart::select(tree, id, ChartSelection::Row(2));
    None
}

/// No index points past the list next to it, and no code is too long.
fn assert_in_range(tree: &AppTree) {
    for id in below(tree, tree.root()) {
        let (type_name, props) = match &tree.get(id).unwrap().kind {
            NodeKind::Custom { type_name, props } => (type_name, props),
            NodeKind::TextField(field) => {
                let found = tree.presentation::<ElementAttributes>(id);
                let mut found = found.iter().flat_map(|found| &found.0);
                if let Some((_, length)) = found.find(|(name, _)| *name == "maxlength") {
                    let length: usize = length.parse().unwrap();
                    assert!(field.value.len() <= length, "a field over {length}");
                }
                continue;
            }
            _ => continue,
        };
        let count = |names: &[&str]| {
            let list = names.iter().find_map(|name| props[*name].as_array());
            list.map(Vec::len)
        };
        let lists: [(&[&str], &[&str]); 2] = [
            (
                &["options", "labels", "items", "categories"],
                &["selected", "highlighted", "selected_index", "value"],
            ),
            (&["series"], &["active_series"]),
        ];
        for (list, names) in lists {
            let Some(count) = count(list) else { continue };
            for name in names {
                let Some(at) = props[*name].as_u64() else {
                    continue;
                };
                // Some components name the first one of an empty list too.
                let last = count.saturating_sub(1) as u64;
                assert!(at <= last, "{type_name}: {name} is {at} of {count}");
            }
        }
        if let (Some(value), Some(length)) = (props["value"].as_str(), props["length"].as_u64()) {
            assert!(value.len() as u64 <= length, "{value} in {length} places");
        }
    }
}

/// What a user did in a list that then becomes shorter is brought into the new
/// one at once, and a run without a change leaves it alone.
fn settles_at_once(make: Make, act: Act) {
    let kept: Rc<std::cell::RefCell<(Vec<String>, Option<u64>)>> = Rc::default();
    let after = Rc::clone(&kept);
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                let root = component(&window.tree);
                let before = snapshot(&window.tree);
                if let Some(action) = act(&mut window.tree, root) {
                    window.fire_action(root, action);
                }
                assert!(before != snapshot(&window.tree), "the act changed nothing");
                inputs.alt.set(true);
            }),
            step(move |window| {
                assert_in_range(&window.tree);
                assert_ids_live(&window.tree);
                *kept.borrow_mut() = snapshot(&window.tree);
                inputs.tick.set(1);
            }),
            step(move |window| {
                let now = snapshot(&window.tree);
                assert_eq!(
                    now.0,
                    after.borrow().0,
                    "state lost by a run without change"
                );
                assert_eq!(now.1, after.borrow().1, "revision moved without a change");
            }),
        ]
    });
}

/// The failures that remain are those of `UNFIXED`, for the same reasons.
#[test]
fn every_list_works_empty_and_shortened() {
    let mut unexpected = String::new();
    for (name, size, make, act) in sizes() {
        let used = act.and_then(|act| failure_of(|| settles_at_once(make, act)));
        let checks = [
            ("fresh", failure_of(|| changes_like_fresh(make))),
            ("quiet", failure_of(|| writes_nothing(make))),
            ("state", used),
        ];
        for (check, failure) in checks {
            let Some(failure) = failure else { continue };
            let known = |entry: &&(&str, &str, &str, &str)| {
                entry.0 == name && entry.1 == check && failure.contains(entry.2)
            };
            if UNFIXED.iter().find(known).is_none() {
                let short: String = failure.chars().take(600).collect();
                unexpected += &format!("\n== {name} {size} [{check}]: {short}");
            }
        }
    }
    assert!(unexpected.is_empty(), "{unexpected}");
}

/// What is left of a user's choice in a component of this kind, after `act` and
/// a run that shortens it.
fn kept_after(make: Make, act: Act, kind: &'static str, name: &'static str, expected: Value) {
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                let root = component(&window.tree);
                act(&mut window.tree, root);
                inputs.alt.set(true);
            }),
            step(move |window| {
                let id = custom(&window.tree, component(&window.tree), kind);
                let NodeKind::Custom { props, .. } = &window.tree.get(id).unwrap().kind else {
                    unreachable!()
                };
                assert_eq!(props[name], expected);
            }),
        ]
    });
}

#[test]
fn a_shorter_code_keeps_the_first_digits() {
    let make: Make = |v, alt| v.child(InputOtp::new(if alt { 4 } else { 6 }));
    let act: Act = |tree, root| {
        let id = custom(tree, root, "input_otp");
        input_otp::replace_value(tree, id, "123456").flatten()
    };
    kept_after(make, act, "input_otp", "value", "1234".into());
}

#[test]
fn a_shorter_code_with_slots_keeps_the_first_digits() {
    let make: Make = |v, alt| v.child(InputOtp::new(if alt { 4 } else { 6 }).display_slots());
    drive(make, |inputs| {
        vec![
            step(move |_| inputs.shown.set(true)),
            step(move |window| {
                let root = component(&window.tree);
                let editor = custom(&window.tree, root, "text_field");
                window.tree.set_text_field_value(editor, "123456", 6, None);
                ViewUpdate::refresh(&mut window.tree, root);
                inputs.alt.set(true);
            }),
            step(move |window| {
                let editor = custom(&window.tree, component(&window.tree), "text_field");
                let NodeKind::TextField(field) = &window.tree.get(editor).unwrap().kind else {
                    unreachable!()
                };
                assert_eq!((field.value.as_str(), field.caret), ("1234", 4));
            }),
        ]
    });
}

/// The last item that is left takes the place of a choice that is gone, unless
/// nobody could have chosen it.
#[test]
fn a_choice_that_is_gone_does_not_move_to_a_disabled_item() {
    let select: Make = |v, alt| {
        let select = Select::native("s")
            .item(SelectOption::new("a", "a"))
            .item(SelectOption::new("b", "b").disabled(true));
        v.child(if alt {
            select
        } else {
            select.item(SelectOption::new("c", "c"))
        })
    };
    kept_after(select, choose_last_option, "select", "selected", 0.into());
    let menu: Make = |v, alt| {
        let menu = MenuList::new().item("a").item_disabled("b");
        v.child(if alt { menu } else { menu.item("c") })
    };
    kept_after(
        menu,
        pick_last_item,
        "menu_list",
        "selected_index",
        0.into(),
    );
}

// A component with a place of its own, in every container that takes one.

/// A view that puts something of its own run into a container: the live view,
/// with that part placed by `Cx::component`, and the same screen without it.
struct Holder {
    name: &'static str,
    live: fn(View, Cx, State<u32>, Count) -> View,
    fresh: fn(View, u32) -> View,
}

macro_rules! holder {
    ($name:literal, $inner:ident => $container:expr) => {
        Holder {
            name: $name,
            live: |view, cx, value, runs| {
                let $inner = cx.component("inner", move |_| {
                    runs.set(runs.get() + 1);
                    Text::new(format!("v{}", value.get()))
                });
                view.child($container)
            },
            fresh: |view, value| {
                let $inner = Text::new(format!("v{value}"));
                view.child($container)
            },
        }
    };
}

fn holders() -> Vec<Holder> {
    vec![
        holder!("View", c => View::new().child(c)),
        holder!("ScrollArea", c => ScrollArea::new().child(c)),
        holder!("Accordion", c => Accordion::new().item(AccordionItem::new("t").child(c))),
        holder!("Alert action", c => Alert::new("t").action(c)),
        holder!("AspectRatio", c => AspectRatio::new().child(c)),
        holder!("AttachmentGroup", c => AttachmentGroup::new().child(c)),
        holder!("Attachment media", c => Attachment::new("t").media(c)),
        holder!("BubbleGroup", c => BubbleGroup::new().child(c)),
        holder!("Bubble content", c => Bubble::new("t").content(c)),
        holder!("Message", c => Message::new().child(c)),
        holder!("MessageGroup", c => MessageGroup::new().child(c)),
        holder!("MessageThread", c => MessageThread::new().child(c)),
        holder!("MessageScroller", c => MessageScroller::new("t", "d").item("1", c)),
        holder!("Card", c => Card::new().child(c)),
        holder!("CardContent", c => Card::new().content(CardContent::new().child(c))),
        holder!("Carousel", c => Carousel::new(press("a"), press("b")).slide(c)),
        holder!("Collapsible", c => Collapsible::new("t").child(c)),
        holder!("Collapsible composed", c => Collapsible::composed(c)),
        holder!("CollapsibleContent", c => CollapsibleContent::new().child(c)),
        holder!("Dialog", c => Dialog::new("t", "u").child(c)),
        holder!("DirectionProvider", c => DirectionProvider::new().child(c)),
        holder!("Drawer", c => Drawer::new(press("t"), "u").child(c)),
        holder!("Drawer footer", c => Drawer::new(press("t"), "u").footer(c)),
        holder!("Empty content", c => Empty::new("t").content(c)),
        holder!("FieldGroup content", c => FieldGroup::new().content(c)),
        holder!("Form", c => Form::new(c)),
        holder!("HoverCard", c => HoverCard::with_trigger(press("t")).child(c)),
        holder!("Item action", c => Item::new("t").action_content(c)),
        holder!("Popover", c => Popover::new("t", "u").child(c)),
        holder!("Table cell", c => Table::new().row(TableRow::new().cell(TableCell::new().child(c)))),
        holder!("Tabs", c => Tabs::new().tab("t", c)),
        holder!("CardHeader action", c => Card::new()
            .heading(CardHeader::new("t", "d").action(c))),
        holder!("CardFooter", c => Card::new().footer(CardFooter::new().child(c))),
        holder!("Card cover", c => Card::new().cover(c)),
        holder!("Empty media", c => Empty::new("t").media(c)),
        holder!("Empty footer", c => Empty::new("t").footer(c)),
        holder!("Item media", c => Item::new("t").media_component(c)),
        holder!("Item header", c => Item::new("t").header_content(c)),
        holder!("PopoverContent", c => Popover::with_trigger(press("t")).child(c)),
        holder!("DropdownMenu item content", c => DropdownMenu::new(press("t"))
            .entries([MenuEntry::new("i").content(c)])),
        holder!("Message", c => Message::new().header("h").child(c)),
        holder!("DataTableView columns", c => DataTableView::new(
            data_table::TableController::default(),
            TextField::new(""),
            c,
            TableRow::new(),
        )),
    ]
}

/// Whether the part ran without the view, after a change that only it reads.
fn holds(holder: &Holder) -> bool {
    let app = Application::new();
    let value = app.state(0);
    let views: Count = Rc::default();
    let parts: Count = Rc::default();
    let (ran, part_ran) = (Rc::clone(&views), Rc::clone(&parts));
    let live = holder.live;
    let app = app.window(Window::new().view(move |cx| {
        ran.set(ran.get() + 1);
        live(View::new(), cx, value, Rc::clone(&part_ran))
    }));
    let fresh = Mikui::new()
        .child((holder.fresh)(View::new(), 1))
        .into_parts()
        .0;
    let alone: Rc<Cell<bool>> = Rc::default();
    let seen = Rc::clone(&alone);
    let name = holder.name;
    let mut at = 0;
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                let errors = window.take_errors();
                assert!(errors.is_empty(), "{name}: {errors:?}");
                if at == 0 {
                    value.set(1);
                } else {
                    assert_eq!(parts.get(), 2, "{name}: the part did not run again");
                    seen.set(views.get() == 1);
                    // A tab bar remembers the key of a part, which the build
                    // from nothing does not have.
                    let unlike: &[&str] = match name {
                        "Tabs" => &["mikui_core::components::Identities"],
                        _ => &[],
                    };
                    assert_trees_alike_but(&window.tree, &fresh, &[], unlike);
                }
                at += 1;
            }
            _ => return,
        }
        if at < 2 {
            cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
        }
    })
    .expect("run");
    alone.get()
}

/// The parts that run alone are those inside the parents that the view layer
/// declares safe. Every other one is run by the view, and both give the tree
/// that a build from nothing gives.
#[test]
fn a_part_with_its_own_place_works_in_every_container() {
    let mut alone = Vec::new();
    let mut failures = Vec::new();
    for holder in holders() {
        let mut ran_alone = false;
        match failure_of(|| ran_alone = holds(&holder)) {
            // Listed for the component itself in `UNFIXED`.
            Some(failure)
                if holder.name == "MessageScroller" && failure.contains("ScrollProjection") => {}
            Some(failure) => failures.push(format!(
                "\n== {}: {}",
                holder.name,
                failure.chars().take(400).collect::<String>()
            )),
            None if holder.name == "MessageScroller" => {
                failures.push("\nMessageScroller works now".into())
            }
            None if ran_alone => alone.push(holder.name),
            None => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.concat());
    assert_eq!(alone, ["View", "ScrollArea", "DirectionProvider"]);
}

/// A row's key and what builds it.
type Row = (&'static str, Box<dyn Fn(Cx) -> Text>);

/// Two rows with places of their own change places inside a container.
struct Rows {
    name: &'static str,
    view: fn(View, [Row; 2]) -> View,
}

macro_rules! rows {
    ($name:literal, $first:ident, $second:ident => $container:expr) => {
        Rows {
            name: $name,
            view: |view, [(a, first), (b, second)]| {
                let cx = CURRENT.with(Cell::get).expect("a run");
                let $first = cx.component(a, first);
                let $second = cx.component(b, second);
                view.child($container)
            },
        }
    };
}

thread_local! {
    static CURRENT: Cell<Option<Cx>> = const { Cell::new(None) };
}

fn row_containers() -> Vec<Rows> {
    vec![
        rows!("View", a, b => View::new().child(a).child(b)),
        rows!("ScrollArea", a, b => ScrollArea::new().child(a).child(b)),
        rows!("Accordion", a, b => Accordion::new()
            .item(AccordionItem::new("t").child(a).child(b))),
        rows!("Accordion items", a, b => Accordion::new()
            .item(AccordionItem::new("t").child(a))
            .item(AccordionItem::new("u").child(b))),
        rows!("Table rows", a, b => Table::new()
            .row(TableRow::new().cell(TableCell::new().child(a)))
            .row(TableRow::new().cell(TableCell::new().child(b)))),
        Rows {
            name: "Table rows with keys",
            view: |view, rows| {
                let cx = CURRENT.with(Cell::get).expect("a run");
                let mut table = Table::new();
                for (key, row) in rows {
                    let cell = TableCell::new().child(cx.component(key, row));
                    table = table.row(TableRow::new().key(key).cell(cell));
                }
                view.child(table)
            },
        },
        rows!("AttachmentGroup", a, b => AttachmentGroup::new().child(a).child(b)),
        rows!("BubbleGroup", a, b => BubbleGroup::new().child(a).child(b)),
        rows!("Message", a, b => Message::new().child(a).child(b)),
        rows!("MessageScroller", a, b => MessageScroller::new("t", "d").item("1", a).item("2", b)),
        rows!("MessageGroup", a, b => MessageGroup::new().child(a).child(b)),
        rows!("MessageThread", a, b => MessageThread::new().child(a).child(b)),
        rows!("Card", a, b => Card::new().child(a).child(b)),
        rows!("CardContent", a, b => Card::new().content(CardContent::new().child(a).child(b))),
        rows!("Carousel", a, b => Carousel::new(press("a"), press("b")).slide(a).slide(b)),
        rows!("Collapsible", a, b => Collapsible::new("t").child(a).child(b)),
        rows!("CollapsibleContent", a, b => CollapsibleContent::new().child(a).child(b)),
        rows!("Dialog", a, b => Dialog::new("t", "u").child(a).child(b)),
        rows!("DirectionProvider", a, b => DirectionProvider::new().child(a).child(b)),
        rows!("Drawer", a, b => Drawer::new(press("t"), "u").child(a).child(b)),
        rows!("FieldGroup content", a, b => FieldGroup::new().content(a).content(b)),
        rows!("HoverCard", a, b => HoverCard::with_trigger(press("t")).child(a).child(b)),
        rows!("Popover", a, b => Popover::new("t", "u").child(a).child(b)),
        rows!("Table cell", a, b => Table::new()
            .row(TableRow::new().cell(TableCell::new().child(a).child(b)))),
        rows!("Tabs", a, b => Tabs::new().tab("a", a).tab("b", b)),
    ]
}

/// Whether each row still has its node, which holds its focus and what a user
/// did to it, and the state of its view after the two changed places.
fn rows_keep_their_state(rows: &Rows) -> bool {
    let app = Application::new();
    let swapped = app.state(false);
    let serial: Count = Rc::default();
    let view = rows.view;
    let app = app.window(Window::new().view(move |cx| {
        CURRENT.with(|current| current.set(Some(cx)));
        let row = |name: &'static str| {
            let serial = Rc::clone(&serial);
            let make: Box<dyn Fn(Cx) -> Text> = Box::new(move |cx| {
                let made = cx.state(|| {
                    serial.set(serial.get() + 1);
                    serial.get()
                });
                Text::new(format!("row {name}:{}", made.get()))
            });
            (name, make)
        };
        let order = if swapped.get() {
            [row("b"), row("a")]
        } else {
            [row("a"), row("b")]
        };
        view(View::new(), order)
    }));
    let shown = |tree: &AppTree| -> Vec<(String, NodeId)> {
        let mut found: Vec<_> = below(tree, tree.root())
            .into_iter()
            .filter_map(|id| match &tree.get(id)?.kind {
                NodeKind::Text(text) if text.content.starts_with("row ") => {
                    Some((text.content.clone(), id))
                }
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    };
    let kept: Rc<Cell<bool>> = Rc::default();
    let seen = Rc::clone(&kept);
    let name = rows.name;
    let mut before = Vec::new();
    app.run_on(&mut TestPlatform::new(), move |mut cx: EventContext<'_>| {
        match cx.event {
            PlatformEvent::Started => {}
            PlatformEvent::Timer(_) => {
                let id = cx.shared.window_ids()[0];
                let window = cx.windows.get_mut(id).expect("open");
                let errors = window.take_errors();
                assert!(errors.is_empty(), "{name}: {errors:?}");
                if before.is_empty() {
                    before = shown(&window.tree);
                    assert_eq!(before.len(), 2, "{name}");
                    swapped.set(true);
                } else {
                    seen.set(shown(&window.tree) == before);
                    return;
                }
            }
            _ => return,
        }
        cx.platform.set_timer(Duration::ZERO, TimerToken::new(1));
    })
    .expect("run");
    kept.get()
}

/// A container that gives each child a node of its own keys that node by the
/// child's key. Those listed here do not, so a row that moves is another node.
#[test]
fn rows_by_key_keep_their_state_when_they_move_or_are_listed() {
    let lost: Vec<_> = row_containers()
        .iter()
        .filter(|rows| !rows_keep_their_state(rows))
        .map(|rows| rows.name)
        .collect();
    // An accordion item and a table row get no key from what is inside. A
    // table row that the application keys keeps its node.
    assert_eq!(lost, ["Accordion items", "Table rows"]);
}

/// Rows made on demand are not compared, so a view that has them is refused,
/// already on its first run.
#[test]
fn a_view_with_windowed_rows_is_refused() {
    let app = Application::new().window(Window::new().view(|_| {
        let rows = ScrollArea::windowed(100, std::num::NonZeroU32::MIN, |_| Text::new("row"));
        View::new().child(rows)
    }));
    let refused = app.run_on(&mut TestPlatform::new(), |_: EventContext<'_>| {});
    let refused = format!("{refused:?}");
    assert!(refused.contains("windowed rows"), "{refused}");
}
