use mikui_core::components::{
    Button, ButtonIconPosition, ButtonSize, InputGroup, InputGroupAlign, Label, Text, TextField,
    TextFieldKind, View,
};
use mikui_core::headless::{format_picker_date, ButtonVariant, CalendarDate};

use super::{viewer_icons::document, viewer_rows::Rows, viewer_rtl::localized};

const CHEVRON: &str = r#"<path d="m6 9 6 6 6-6"/>"#;
const CALENDAR: &str = r#"<path d="M8 2v4m8-4v4M3 10h18"/><path d="M5 4h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/>"#;
const DATE_INPUT: &str = "date-required";
const NATURAL_INPUT: &str = "date-optional";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Example {
    Demo,
    Basic,
    Range,
    Dob,
    Input,
    Time,
    Natural,
    Rtl,
}

#[cfg(target_arch = "wasm32")]
const EXAMPLES: [Example; 8] = [
    Example::Demo,
    Example::Basic,
    Example::Range,
    Example::Dob,
    Example::Input,
    Example::Time,
    Example::Natural,
    Example::Rtl,
];

impl Example {
    fn id(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Basic => "basic",
            Self::Range => "range",
            Self::Dob => "dob",
            Self::Input => "input",
            Self::Time => "time",
            Self::Natural => "natural-language",
            Self::Rtl => "rtl",
        }
    }

    fn input_id(self) -> Option<&'static str> {
        match self {
            Self::Input => Some(DATE_INPUT),
            Self::Natural => Some(NATURAL_INPUT),
            _ => None,
        }
    }
}

pub(super) fn examples() -> View {
    Rows::new(include_str!("../viewer-date-picker-rows.json"))
        .sample("demo", demo())
        .sample("basic", basic())
        .sample("range", range())
        .sample("dob", dob())
        .sample("input", input())
        .sample("time", time())
        .sample("natural-language", natural_language())
        .sample("rtl", rtl())
        .finish()
}

fn today() -> CalendarDate {
    #[cfg(target_arch = "wasm32")]
    {
        let now = js_sys::Date::new_0();
        CalendarDate::new(
            now.get_full_year() as u16,
            now.get_month() as u8 + 1,
            now.get_date() as u8,
        )
        .expect("valid browser date")
    }
    #[cfg(not(target_arch = "wasm32"))]
    CalendarDate::new(2026, 12, 21).expect("native preview date")
}

fn subscription_date() -> CalendarDate {
    CalendarDate::new(2025, 6, 1).expect("valid example date")
}

fn initial_range() -> (CalendarDate, CalendarDate) {
    let start = CalendarDate::new(today().year(), 1, 20).expect("valid range start");
    (start, start.checked_add_days(20).expect("valid range end"))
}

fn range_label(start: CalendarDate, end: CalendarDate) -> String {
    format!(
        "{} - {}",
        format_picker_date(start, true, true),
        format_picker_date(end, true, true)
    )
}

fn note(date: CalendarDate) -> String {
    format!(
        r#"Your post will be published on <span class="font-medium">{}</span>."#,
        format_picker_date(date, false, true)
    )
}

fn trigger(kind: Example, label: &str, class: &str) -> Button {
    let mut button = Button::new(label)
        .size(ButtonSize::Default)
        .variant(ButtonVariant::Outline)
        .class(format!(
            "date-picker-example date-picker-{} {class}",
            kind.id()
        ))
        .on_press(|| {});
    if matches!(kind, Example::Demo | Example::Time | Example::Rtl) {
        button = button.icon(ButtonIconPosition::End, document(CHEVRON));
    } else if kind == Example::Range {
        button = button.icon(ButtonIconPosition::Start, document(CALENDAR));
    }
    button
}

fn column(class: &str, label: &str, button: Button) -> View {
    View::new()
        .class(format!("flex flex-col gap-2 {class}"))
        .child(Label::new(label).class("text-sm leading-snug font-medium"))
        .child(button)
}

fn demo() -> Button {
    trigger(
        Example::Demo,
        "Pick a date",
        "w-53 justify-between font-normal",
    )
    .placeholder(true)
}

fn basic() -> View {
    column(
        "w-44",
        "Date",
        trigger(
            Example::Basic,
            "Pick a date",
            "w-full justify-start font-normal",
        ),
    )
}

fn range() -> View {
    let (start, end) = initial_range();
    column(
        "w-60",
        "Date Picker Range",
        trigger(
            Example::Range,
            &range_label(start, end),
            "w-full justify-start font-normal",
        ),
    )
}

fn dob() -> View {
    column(
        "w-44",
        "Date of birth",
        trigger(
            Example::Dob,
            "Select date",
            "w-full justify-start font-normal",
        ),
    )
}

fn editor(kind: Example, label: &str, value: &str, placeholder: &str, class: &str) -> View {
    let id = kind.input_id().expect("text date picker");
    let group = InputGroup::new(TextField::new(value).id(id).placeholder(placeholder))
        .nova()
        .action(
            InputGroupAlign::InlineEnd,
            Button::new("")
                .accessible_name("Select date")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconXs)
                .icon(ButtonIconPosition::Start, document(CALENDAR))
                .class(format!("date-picker-example date-picker-{}", kind.id()))
                .on_press(|| {}),
        );
    View::new()
        .class(format!("flex flex-col gap-2 {class}"))
        .child(
            Label::new(label)
                .class("text-sm leading-snug font-medium")
                .for_id(id),
        )
        .child(group)
}

fn input() -> View {
    let default = format_picker_date(subscription_date(), false, true);
    editor(
        Example::Input,
        "Subscription Date",
        &default,
        "June 01, 2025",
        "w-48",
    )
}

// The reference's row: a full-width field and a `w-32` one, which both shrink.
fn time() -> View {
    let field = TextField::new("10:30:00")
        .kind(TextFieldKind::Time)
        .id("time-picker-optional")
        // The reference's text is larger below `md`.
        .class("w-full h-8 max-md:text-[1rem]");
    // The canvas paints no AM or PM, but its column stops shrinking where the
    // browser's field does, which has them with a 12-hour clock.
    #[cfg(any(test, feature = "webgpu-canvas"))]
    let field = View::new()
        .class("w-full flex flex-col")
        .child(field)
        .child(View::new().class(super::viewer_browser_widths::TIME));
    View::new()
        .class("w-full max-w-80 flex gap-5")
        .child(column(
            "w-full",
            "Date",
            trigger(
                Example::Time,
                "Select date",
                "w-full justify-between font-normal",
            ),
        ))
        .child(
            View::new()
                .class("w-32 flex flex-col gap-2")
                .child(
                    Label::new("Time")
                        .class("text-sm leading-snug font-medium")
                        .for_id("time-picker-optional"),
                )
                .child(field),
        )
}

fn natural_language() -> View {
    editor(
        Example::Natural,
        "Schedule Date",
        "In 2 days",
        "Tomorrow or next week",
        "w-full max-w-80",
    )
    .child(
        Text::from_markup(&note(
            today().checked_add_days(2).expect("near-future date"),
        ))
        .class("date-picker-note px-1 text-sm text-muted-foreground"),
    )
}

fn rtl() -> View {
    localized(|language| {
        let label = match language {
            "ar" => "اختر تاريخًا",
            "he" => "בחר תאריך",
            _ => "Pick a date",
        };
        // The reference's preview centres the label and the chevron.
        View::new()
            .class("w-full flex flex-col items-center")
            .child(
                trigger(Example::Rtl, label, "w-53 justify-center font-normal").placeholder(true),
            )
    })
}

#[cfg(target_arch = "wasm32")]
mod host {
    use super::*;
    use mikui_core::components::{calendar, Calendar, Mikui};
    use mikui_core::headless::{parse_picker_date, CalendarLocale, CalendarRange};
    use mikui_core::overlay::OverlayStack;
    use mikui_runtime::NodeId;
    #[cfg(feature = "webgpu-canvas")]
    use mikui_runtime::NodeKind;
    use mikui_web::{
        date_picker::{DatePickerAlign, WebDatePicker, WebDatePickerLayer},
        render, WebRendererRegistry,
    };
    use std::{cell::RefCell, rc::Rc};
    use wasm_bindgen::{closure::Closure, JsCast, JsValue};
    #[cfg(not(feature = "webgpu-canvas"))]
    use web_sys::HtmlInputElement;
    use web_sys::{Document, Element, Event, HtmlElement};

    type Listener = (Element, &'static str, Closure<dyn Fn(Event)>);
    type Publish = Rc<dyn Fn(Option<&str>, Option<&str>)>;

    struct MountedPicker {
        _picker: Rc<WebDatePicker>,
        listeners: Vec<Listener>,
    }

    impl MountedPicker {
        fn listen(
            &mut self,
            element: &Element,
            event: &'static str,
            callback: impl Fn(Event) + 'static,
        ) -> Result<(), JsValue> {
            let callback = Closure::wrap(Box::new(callback) as Box<dyn Fn(Event)>);
            element.add_event_listener_with_callback(event, callback.as_ref().unchecked_ref())?;
            self.listeners.push((element.clone(), event, callback));
            Ok(())
        }
    }

    impl Drop for MountedPicker {
        fn drop(&mut self) {
            for (element, kind, callback) in &self.listeners {
                let _ = element
                    .remove_event_listener_with_callback(kind, callback.as_ref().unchecked_ref());
            }
        }
    }

    thread_local! {
        static PICKERS: RefCell<Vec<MountedPicker>> = const { RefCell::new(Vec::new()) };
    }

    fn host_document() -> Result<Document, JsValue> {
        web_sys::window()
            .and_then(|window| window.document())
            .ok_or_else(|| JsValue::from_str("Date Picker document unavailable"))
    }

    fn locale(example: Example) -> CalendarLocale {
        if example == Example::Rtl {
            CalendarLocale::from_code(super::super::viewer_rtl::language_code())
        } else {
            CalendarLocale::English
        }
    }

    fn default_text(example: Example) -> &'static str {
        match (example, locale(example)) {
            (Example::Rtl, CalendarLocale::Arabic) => "اختر تاريخًا",
            (Example::Rtl, CalendarLocale::Hebrew) => "בחר תאריך",
            (Example::Dob | Example::Time, _) => "Select date",
            _ => "Pick a date",
        }
    }

    fn selected_text(example: Example, start: CalendarDate, end: Option<CalendarDate>) -> String {
        if example == Example::Range {
            return end.filter(|end| *end != start).map_or_else(
                || format_picker_date(start, true, true),
                |end| range_label(start, end),
            );
        }
        let locale = locale(example);
        if example == Example::Dob {
            return format!("{}/{}/{}", start.month(), start.day(), start.year());
        }
        if locale == CalendarLocale::English {
            return format_picker_date(start, false, example.input_id().is_some());
        }
        let (year, month, day) = locale.parts(start);
        format!(
            "{} {} {}",
            locale.number(day),
            locale.month_name(month, false),
            locale.number(year)
        )
    }

    fn build_calendar(example: Example) -> Calendar {
        let today = today();
        let mut calendar = Calendar::new(today).locale(locale(example));
        match example {
            Example::Range => {
                let (start, end) = initial_range();
                calendar
                    .month(start)
                    .range_mode(CalendarRange::new(start, end))
                    .months(2)
            }
            Example::Dob | Example::Time | Example::Natural => {
                let years = CalendarRange::new(
                    CalendarDate::new(today.year().saturating_sub(100).max(1), 1, 1).unwrap(),
                    CalendarDate::new(today.year(), 12, 31).unwrap(),
                )
                .unwrap();
                calendar = calendar.caption_dropdown(years);
                if example == Example::Natural {
                    let date = today.checked_add_days(2).unwrap();
                    calendar = calendar.month(date).selected(date);
                }
                calendar
            }
            Example::Input => {
                let date = subscription_date();
                calendar.month(date).selected(date)
            }
            _ => calendar,
        }
    }

    type UpdateCalendar = Rc<dyn Fn(Option<String>)>;

    fn mount(
        document: &Document,
        layer: &WebDatePickerLayer,
        example: Example,
        trigger: Option<HtmlElement>,
        publish: Publish,
    ) -> Result<(MountedPicker, UpdateCalendar), JsValue> {
        let model = mikui_core::headless::Calendar::new(
            today(),
            CalendarRange::new(CalendarDate::MIN, CalendarDate::MAX).unwrap(),
        );
        let picker = Rc::new(WebDatePicker::new(
            layer,
            NodeId::from_raw(example as u32 + 1, 0),
            default_text(example),
            model,
        )?);
        if let Some(trigger) = trigger {
            let parent = trigger
                .parent_node()
                .ok_or_else(|| JsValue::from_str("Date trigger is detached"))?;
            parent.insert_before(&picker.element(), Some(&trigger))?;
            picker.adopt_trigger(trigger)?;
        } else {
            let anchor = picker.trigger_element();
            anchor.set_attribute("tabindex", "-1")?;
            anchor.set_attribute("aria-hidden", "true")?;
            anchor.style().set_property("opacity", "0")?;
            anchor.style().set_property("pointer-events", "none")?;
            document
                .body()
                .ok_or_else(|| JsValue::from_str("Date Picker document body unavailable"))?
                .append_child(&picker.element())?;
        }
        let (align, gap) = match example {
            Example::Input => (DatePickerAlign::End, 10.0),
            Example::Natural => (DatePickerAlign::End, 8.0),
            _ => (DatePickerAlign::Start, 4.0),
        };
        picker.set_placement(align, gap)?;
        if example == Example::Input {
            picker.set_align_offset(-8.0)?;
        }
        if matches!(
            locale(example),
            CalendarLocale::Arabic | CalendarLocale::Hebrew
        ) {
            picker.popup_element().set_dir("rtl");
        }
        let (tree, _) = Mikui::new().child(build_calendar(example)).into_parts();
        let owner = Rc::new(RefCell::new(tree));
        let root = owner.borrow().get(owner.borrow().root()).unwrap().children[0];
        let wrapper = render::render_tree(
            &owner.borrow(),
            document,
            &WebRendererRegistry::with_defaults(),
            "",
            &owner,
        )?;
        let content = wrapper
            .query_selector("[data-slot=calendar]")?
            .ok_or_else(|| JsValue::from_str("Calendar projection unavailable"))?;
        picker.set_calendar_content(wrapper.dyn_into()?)?;
        let popup = Rc::clone(&picker);
        let mut mount = MountedPicker {
            _picker: Rc::clone(&picker),
            listeners: Vec::new(),
        };
        let click_owner = Rc::clone(&owner);
        let publish_choice = Rc::clone(&publish);
        mount.listen(&content, "click", move |event| {
            let date_button = event
                .target()
                .and_then(|target| target.dyn_into::<Element>().ok())
                .and_then(|target| target.closest("[data-day]").ok().flatten());
            if date_button.is_none() {
                return;
            }
            let selected = calendar::selection(&click_owner.borrow(), root);
            let label = selected.map_or_else(
                || default_text(example).into(),
                |(start, end)| selected_text(example, start, end),
            );
            let message = if example == Example::Natural {
                selected.map(|(date, _)| note(date))
            } else {
                None
            };
            publish_choice(Some(&label), message.as_deref());
            if matches!(
                example,
                Example::Dob | Example::Input | Example::Time | Example::Natural
            ) {
                let _ = popup.close();
            }
        })?;
        let update = Rc::new(move |value: Option<String>| {
            let Some(date) = value
                .as_deref()
                .and_then(|value| parse_picker_date(value, today()))
            else {
                return;
            };
            let mut tree = owner.borrow_mut();
            if calendar::set_date(&mut tree, root, date) {
                let _ = render::refresh_retained_calendar(&content, &tree);
            }
            drop(tree);
            if example == Example::Natural {
                publish(None, Some(&note(date)));
            }
        });
        Ok((mount, update))
    }

    #[cfg(not(feature = "webgpu-canvas"))]
    pub(super) fn mount_pickers() -> Result<(), JsValue> {
        let document = host_document()?;
        let layer =
            WebDatePickerLayer::new(&document, Rc::new(RefCell::new(OverlayStack::default())))?;
        let mut mounted = Vec::new();
        for example in EXAMPLES {
            let selector = format!(".date-picker-example.date-picker-{}", example.id());
            let Some(trigger) = document.query_selector(&selector)? else {
                continue;
            };
            let trigger: HtmlElement = trigger.dyn_into()?;
            let input = example
                .input_id()
                .and_then(|id| document.get_element_by_id(id))
                .and_then(|el| el.dyn_into::<HtmlInputElement>().ok());
            let summary = if example == Example::Natural {
                document.query_selector(".date-picker-note")?
            } else {
                None
            };
            let label_target = trigger.clone();
            // The placeholder, where the trigger writes it in the muted colour.
            let placeholder = trigger
                .has_attribute("data-mikui-tone")
                .then(|| trigger.text_content())
                .flatten();
            let input_target = input.clone();
            let publish = Rc::new(move |value: Option<&str>, note: Option<&str>| {
                if let Some(value) = value {
                    if let Some(input) = &input_target {
                        input.set_value(value);
                    } else {
                        // Replace the visible label without altering the real button's icon.
                        let nodes = label_target.child_nodes();
                        let text = (0..nodes.length()).find_map(|index| {
                            nodes.item(index).filter(|child| child.node_type() == 3)
                        });
                        if let Some(text) = text {
                            text.set_node_value(Some(value));
                        } else {
                            label_target.set_text_content(Some(value));
                        }
                        // The muted colour is the placeholder's alone.
                        if let Some(placeholder) = &placeholder {
                            let _ = if placeholder == value {
                                label_target.set_attribute("data-mikui-tone", "")
                            } else {
                                label_target.remove_attribute("data-mikui-tone")
                            };
                        }
                        if label_target.has_attribute("aria-label") {
                            let _ = label_target.set_attribute("aria-label", value);
                        }
                    }
                }
                if let Some((note, summary)) = note.zip(summary.as_ref()) {
                    summary.set_inner_html(note);
                }
            });
            let (mut owner, update) = mount(&document, &layer, example, Some(trigger), publish)?;
            if let Some(input) = input {
                owner.listen(&input, "input", move |event| {
                    let input = event
                        .target()
                        .and_then(|target| target.dyn_into::<HtmlInputElement>().ok());
                    update(input.map(|input| input.value()));
                })?;
                let picker = Rc::clone(&owner._picker);
                owner.listen(&input, "keydown", move |event| {
                    if event
                        .dyn_ref::<web_sys::KeyboardEvent>()
                        .is_some_and(|event| {
                            event.key() == "ArrowDown"
                                && !event.alt_key()
                                && !event.ctrl_key()
                                && !event.meta_key()
                                && !event.shift_key()
                                && !event.is_composing()
                        })
                    {
                        event.prevent_default();
                        let _ = picker.open();
                    }
                })?;
            }
            mounted.push(owner);
        }
        PICKERS.with_borrow_mut(|pickers| *pickers = mounted);
        Ok(())
    }

    #[cfg(feature = "webgpu-canvas")]
    pub(crate) struct Target {
        example: Example,
        button: NodeId,
        input: Option<NodeId>,
        note: Option<NodeId>,
    }

    #[cfg(feature = "webgpu-canvas")]
    pub(super) fn canvas_picker_targets(app: &Mikui) -> Vec<Target> {
        let tree = app.tree();
        EXAMPLES
            .into_iter()
            .filter_map(|example| {
                let class = format!("date-picker-{}", example.id());
                let button = tree
                    .nodes()
                    .find(|node| {
                        node.class
                            .raw()
                            .split_whitespace()
                            .any(|token| token == class)
                            && matches!(node.kind, NodeKind::Button(_))
                    })?
                    .id;
                let input = example
                    .input_id()
                    .and_then(|id| {
                        tree.nodes().find(|node| {
                matches!(&node.kind, NodeKind::TextField(field) if field.id.as_deref() == Some(id))
            })
                    })
                    .map(|node| node.id);
                let note = if example == Example::Natural {
                    tree.nodes()
                        .find(|node| {
                            node.class
                                .raw()
                                .split_whitespace()
                                .any(|token| token == "date-picker-note")
                        })
                        .map(|node| node.id)
                } else {
                    None
                };
                Some(Target {
                    example,
                    button,
                    input,
                    note,
                })
            })
            .collect()
    }

    #[cfg(feature = "webgpu-canvas")]
    pub(super) fn mount_canvas_pickers(
        canvas: &mikui_web::canvas::CanvasHandle,
        targets: Vec<Target>,
    ) -> Result<(), JsValue> {
        let document = host_document()?;
        if document
            .get_element_by_id("mikui-date-picker-host-styles")
            .is_none()
        {
            let style = document.create_element("style")?;
            style.set_id("mikui-date-picker-host-styles");
            style.set_text_content(Some(mikui_web::DEFAULT_COMPONENT_CSS));
            if let Some(head) = document.head() {
                head.append_child(&style)?;
            }
        }
        let layer =
            WebDatePickerLayer::new(&document, Rc::new(RefCell::new(OverlayStack::default())))?;
        let mut mounted = Vec::new();
        for target in targets {
            let publish =
                Rc::new(canvas.date_picker_binding(target.button, target.input, target.note));
            let (picker, update) = mount(&document, &layer, target.example, None, publish)?;
            canvas
                .attach_browser_date_picker(
                    target.button,
                    target.input,
                    Rc::clone(&picker._picker),
                    move |value| update(value),
                )
                .map_err(|error| JsValue::from_str(&error.to_string()))?;
            mounted.push(picker);
        }
        PICKERS.with_borrow_mut(|pickers| *pickers = mounted);
        Ok(())
    }
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu-canvas")))]
pub(super) fn mount_pickers() -> Result<(), wasm_bindgen::JsValue> {
    host::mount_pickers()
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn canvas_picker_targets(app: &mikui_core::components::Mikui) -> Vec<host::Target> {
    host::canvas_picker_targets(app)
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu-canvas"))]
pub(super) fn mount_canvas_pickers(
    canvas: &mikui_web::canvas::CanvasHandle,
    targets: Vec<host::Target>,
) -> Result<(), wasm_bindgen::JsValue> {
    host::mount_canvas_pickers(canvas, targets)
}
