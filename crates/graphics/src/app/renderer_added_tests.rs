//! A node that this renderer adds under a view's component must be declared,
//! or the next run of the view removes it.

use std::collections::{BTreeSet, HashSet};

use mikui_core::components::*;
use mikui_core::headless::{CalendarDate, ChartData, ChartKind, ChartSeries};
use mikui_runtime::NodeId;

use super::WgpuApp;
use crate::WgpuRendererRegistry;

/// One pixel.
const PIXEL: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 248, 15, 4, 0, 9, 251, 3,
    253, 251, 94, 107, 43, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

type Make = fn(View) -> View;

/// Every registered component, by its type name.
fn components() -> Vec<(&'static str, Make)> {
    fn date() -> CalendarDate {
        CalendarDate::new(2026, 3, 4).expect("a date")
    }
    fn field() -> TextField {
        TextField::new("")
    }
    fn table() -> DataTableView {
        let cells = || TableRow::new().cell(TableCell::text("a"));
        DataTableView::new(Default::default(), field(), Text::new("Columns"), cells()).row(
            "1",
            "a",
            cells(),
        )
    }
    macro_rules! list {
        ($($name:ident: $component:expr,)*) => {
            vec![$((stringify!($name), (|view: View| view.child($component)) as Make),)*]
        };
    }
    list! {
        Accordion: Accordion::new().item(AccordionItem::new("a")),
        Alert: Alert::new("a"),
        AlertDialog: AlertDialog::new("Open"),
        AspectRatio: AspectRatio::new(),
        Attachment: Attachment::new("a"),
        AttachmentGroup: AttachmentGroup::new().child(Attachment::new("a")),
        Avatar: Avatar::new("ab"),
        AvatarGroup: AvatarGroup::new().avatar(Avatar::new("ab")),
        Badge: Badge::new("a"),
        Breadcrumb: Breadcrumb::new().item("a"),
        Bubble: Bubble::new("a"),
        BubbleGroup: BubbleGroup::new().child(Bubble::new("a")),
        Button: Button::new("a"),
        ButtonGroup: ButtonGroup::new().input(field()).child(Button::new("a")),
        Calendar: Calendar::new(date()),
        CalendarPresets: Calendar::new(date()).preset_row(),
        Card: Card::new().header("a", "b").spacing_picker([4, 8]),
        Carousel: Carousel::new(Button::new("a"), Button::new("b")).slide(Text::new("c")),
        Chart: Chart::new(
            "a",
            ChartKind::Bar,
            ChartData::new(["a"], vec![ChartSeries::new("a", "A", [1, 2, 3], vec![1.])])
                .expect("data")
        ),
        ChartTooltip: chart::ChartTooltip::new(Some("a"), Vec::new()),
        Checkbox: Checkbox::new(),
        CodeBlock: CodeBlock::new("a\nb").show_more(1, None),
        Collapsible: Collapsible::new("a"),
        CollapsibleContent: CollapsibleContent::new(),
        CollapsibleTrigger: CollapsibleTrigger::new(Button::new("a")),
        Combobox: Combobox::new("a").item("b"),
        Command: Command::new().group(CommandGroup::new("a").item(CommandItem::new("b"))),
        ContextMenu: ContextMenu::new("a").item("b"),
        ControlledProgress: ControlledProgress::new(Progress::new("a"), Slider::new()),
        DataTableView: table(),
        Dialog: Dialog::new("Open", "a"),
        DirectionProvider: DirectionProvider::new(),
        Drawer: Drawer::new(Button::new("Open"), "a"),
        DropdownMenu: DropdownMenu::new(Button::new("Open")).entries([MenuEntry::new("a")]),
        Empty: Empty::new("a"),
        Field: Field::new("a", field()),
        FieldGroup: FieldGroup::new().child(Field::new("a", field())),
        FieldSet: FieldSet::new("a", FieldGroup::new()),
        Form: Form::new(Field::new("a", field())),
        HoverCard: HoverCard::new("a").content("b"),
        Icon: Icon::status(IconStatus::Ok, IconLabel::Decorative),
        Image: Image::from_monochrome(PIXEL, 1.).expect("an image"),
        InputButtonGroup: ButtonGroup::new().input(field()),
        InputGroup: InputGroup::new(field()),
        InputOtp: InputOtp::new(4),
        Item: Item::new("a"),
        ItemGroup: ItemGroup::new().item(Item::new("a")),
        Kbd: Kbd::new("a"),
        KbdGroup: KbdGroup::new().key("a"),
        Label: Label::new("a"),
        Marker: Marker::new("a"),
        MarkerGroup: MarkerGroup::new().child(Marker::new("a")),
        MenuList: MenuList::new().item("a"),
        Menubar: Menubar::new("a").dropdown(MenubarPanel::new("b")),
        Message: Message::new(),
        MessageGroup: MessageGroup::new(),
        MessageScroller: MessageScroller::new("a", "b").item("1", Text::new("c")),
        MessageThread: MessageThread::new(),
        NavigationMenu: NavigationMenu::new("a").group(
            NavigationMenuGroup::new("b").links([NavigationMenuLink::new("c", "/c")])
        ),
        Pagination: Pagination::new(1, 3),
        PaginationLinks: PaginationLinks::new().page("1", "/1", true),
        Popover: Popover::new("Open", "a"),
        PopoverContent: Popover::with_trigger(Button::new("Open")),
        Progress: Progress::new("a"),
        Questionnaire: Questionnaire::new(vec![
            mikui_core::headless::questionnaire::Item::new("a")
        ]),
        RadioCards: RadioCards::new("a").option("b", "c"),
        RadioFields: RadioGroup::fields("a").item(RadioItem::new("1", "b")),
        RadioGroup: RadioGroup::new().option("a"),
        RangeSlider: RangeSlider::new("a", [20., 40.]),
        ScrollArea: ScrollArea::new(),
        SegmentedSelect: SegmentedSelect::new().option("a"),
        Select: Select::new().option("a"),
        Separator: Separator::new(),
        ShortcutTooltip: Tooltip::description(Button::new("a"), "b"),
        Skeleton: Skeleton::new(),
        Slider: Slider::new(),
        Spinner: Spinner::new(),
        Switch: Switch::new(),
        Table: Table::new().row(TableRow::new().cell(TableCell::text("a"))),
        Tabs: Tabs::new().tab("a", Text::new("b")),
        Text: Text::new("a"),
        TextField: field(),
        Textarea: Textarea::new(""),
        ToastViewport: ToastViewport::default(),
        Toggle: Toggle::new(),
        ToggleGroup: ToggleGroup::multiple("a").item(ToggleGroupItem::new("b")),
        Tooltip: Tooltip::new("a").trigger(Button::new("b")),
        View: View::new(),
    }
}

#[test]
fn every_node_that_a_frame_adds_is_declared() {
    let registry = LoweringRegistry::with_defaults();
    let registered: BTreeSet<_> = registry
        .registered()
        .map(|name| name.rsplit("::").next().unwrap())
        // `cx.component`, which lowers one of the others.
        .filter(|&name| name != "Placed")
        .collect();
    let listed: BTreeSet<_> = components().iter().map(|&(name, _)| name).collect();
    assert_eq!(listed, registered);

    let mut adding = Vec::new();
    for (name, make) in components() {
        let core = Mikui::new().child(make(View::new()));
        let mut app = WgpuApp::with_app_tree(core, WgpuRendererRegistry::with_defaults());
        let ids = |app: &WgpuApp| -> HashSet<NodeId> {
            let core = app.core().expect("core").borrow();
            let found = core.tree().nodes().map(|node| node.id).collect();
            found
        };
        let before = ids(&app);
        app.set_surface_size(800, 600, 1.);
        app.rebuild_scene_from_tree();
        app.rebuild_scene_from_tree();
        let core = app.core().expect("core").borrow();
        let added: Vec<_> = core
            .tree()
            .nodes()
            .filter(|node| !before.contains(&node.id))
            .map(|node| core.tree().is_added_by_renderer(node.id))
            .collect();
        if !added.is_empty() {
            assert!(added.iter().all(|&declared| declared), "{name}");
            adding.push(name);
        }
    }
    // So that the check above is known to have something to check.
    assert_eq!(adding, ["Combobox"]);
}
