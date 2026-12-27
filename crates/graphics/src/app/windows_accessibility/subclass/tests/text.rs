//! Text editors through their Value and Text patterns.

use super::*;
use crate::platform::{KeyCode, PhysicalKey};
use mikui_core::components::input_otp::InputOtp;
use mikui_core::components::{Combobox, TextField, TextFieldKind, Textarea, View};
use std::cell::RefCell;
use windows::core::{implement, Ref, BOOL, BSTR, PCWSTR};
use windows::Win32::Foundation::{E_ACCESSDENIED, E_FAIL, E_INVALIDARG};
use windows::Win32::System::Ole::SafeArrayGetVartype;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_R8};

type Seen = Rc<RefCell<Vec<String>>>;

const AREA: &str = "one two\nsecond line\n\nlast";

fn log(seen: &Seen) -> impl Fn(String) + 'static {
    let seen = seen.clone();
    move |text| seen.borrow_mut().push(text)
}

fn editors(seen: &Seen) -> Hosted {
    let code = log(seen);
    Hosted::new(
        View::new()
            .child(
                TextField::new("one")
                    .accessible_name("Field")
                    .on_change(log(seen)),
            )
            .child(
                Textarea::new(AREA)
                    .accessible_name("Area")
                    .on_change(log(seen)),
            )
            .child(Combobox::new("Fruit").item("Apple").item("Banana"))
            .child(
                InputOtp::new(4)
                    .display_slots()
                    .accessible_name("Code")
                    .on_change(move |text| code(text.to_owned())),
            )
            .child(
                TextField::new("hush")
                    .kind(TextFieldKind::Password)
                    .accessible_name("Secret")
                    .on_change(log(seen)),
            )
            .child(
                TextField::new("kept")
                    .read_only(true)
                    .accessible_name("Kept")
                    .on_change(log(seen)),
            )
            .child(
                TextField::new("off")
                    .disabled(true)
                    .accessible_name("Off")
                    .on_change(log(seen)),
            )
            .child(Select::native("Choice").option("One").option("Two")),
    )
}

impl Hosted {
    fn editor(&self, name: &str) -> IRawElementProviderSimple {
        let control = match name {
            "Fruit" => UIA_ComboBoxControlTypeId,
            _ => UIA_EditControlTypeId,
        };
        self.get(control, name)
    }

    fn value(&self, name: &str) -> IValueProvider {
        pattern(&self.editor(name), UIA_ValuePatternId)
    }

    fn text(&self, name: &str) -> ITextProvider2 {
        pattern(&self.editor(name), UIA_TextPattern2Id)
    }

    fn document(&self, name: &str) -> ITextRangeProvider {
        // SAFETY: the pattern of a retained element.
        unsafe { self.text(name).DocumentRange() }.unwrap()
    }

    /// One presented frame, with the events that it raises.
    fn step(&mut self) -> Events {
        let inbox = self.owner.inbox.clone();
        let (tree, providers) = frame(&mut self.owner, |_| {});
        inbox.lock().unwrap().invalidate();
        let events = self.subclass.0.context.update(tree, Some(providers));
        inbox.lock().unwrap().publish(providers);
        events
    }
}

fn set(value: &IValueProvider, text: &str) -> windows::core::Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: nul-terminated, and alive for the call.
    unsafe { value.SetValue(PCWSTR(wide.as_ptr())) }
}

fn held(value: &IValueProvider) -> String {
    // SAFETY: a retained pattern; the string is owned by the caller.
    unsafe { value.Value() }.unwrap().to_string()
}

fn read(range: &ITextRangeProvider) -> String {
    // SAFETY: a retained range; the string is owned by the caller.
    unsafe { range.GetText(-1) }.unwrap().to_string()
}

/// The ranges of an array, which is destroyed.
fn ranges(array: windows::core::Result<*mut SAFEARRAY>) -> Vec<ITextRangeProvider> {
    let array = array.unwrap();
    // SAFETY: a one-dimensional VT_UNKNOWN array that the caller owns.
    unsafe {
        let high = SafeArrayGetUBound(array, 1).unwrap();
        let found = (0..=high)
            .map(|index| {
                let mut item: Option<IUnknown> = None;
                SafeArrayGetElement(array, &index, ptr::from_mut(&mut item).cast()).unwrap();
                item.expect("a range").cast().unwrap()
            })
            .collect();
        SafeArrayDestroy(array).unwrap();
        found
    }
}

fn selection(text: &ITextProvider2) -> String {
    // SAFETY: the pattern of a retained element.
    let found = ranges(unsafe { text.GetSelection() });
    assert_eq!(found.len(), 1);
    read(&found[0])
}

fn rectangles(range: &ITextRangeProvider) -> Vec<f64> {
    // SAFETY: a one-dimensional VT_R8 array that the caller owns.
    unsafe {
        let array = range.GetBoundingRectangles().unwrap();
        assert_eq!(SafeArrayGetVartype(array).unwrap(), VT_R8);
        let high = SafeArrayGetUBound(array, 1).unwrap();
        let found = (0..=high)
            .map(|index| {
                let mut value = 0f64;
                SafeArrayGetElement(array, &index, ptr::from_mut(&mut value).cast()).unwrap();
                value
            })
            .collect();
        SafeArrayDestroy(array).unwrap();
        found
    }
}

fn count(events: &Events, event: UIA_EVENT_ID) -> usize {
    let raised = events.automation();
    raised.into_iter().filter(|&(_, id)| id == event).count()
}

fn value_changes(events: &Events) -> usize {
    let changed = events.properties();
    changed
        .into_iter()
        .filter(|&id| id == UIA_ValueValuePropertyId)
        .count()
}

#[test]
fn each_editor_has_its_type_patterns_and_value() {
    let seen = Seen::default();
    let app = editors(&seen);
    for (name, read_only, password, value) in [
        ("Field", false, false, "one"),
        ("Area", false, false, AREA),
        ("Fruit", false, false, ""),
        ("Code", false, false, ""),
        ("Secret", false, true, ""),
        ("Kept", true, false, "kept"),
        ("Off", true, false, "off"),
    ] {
        let element = app.editor(name);
        for property in [
            UIA_IsValuePatternAvailablePropertyId,
            UIA_IsTextPatternAvailablePropertyId,
            UIA_IsTextPattern2AvailablePropertyId,
        ] {
            assert!(flag(&element, property), "{name}");
        }
        assert_eq!(flag(&element, UIA_IsPasswordPropertyId), password, "{name}");
        assert_eq!(
            flag(&element, UIA_ValueIsReadOnlyPropertyId),
            read_only,
            "{name}"
        );
        let held = app.value(name);
        // SAFETY: retained patterns of the live window, on its thread.
        unsafe {
            assert_eq!(held.IsReadOnly().unwrap().as_bool(), read_only, "{name}");
            let property = element.GetPropertyValue(UIA_ValueValuePropertyId).unwrap();
            assert_eq!(property.vt(), VT_BSTR, "{name}");
            assert_eq!(
                property.Anonymous.Anonymous.Anonymous.bstrVal.to_string(),
                value,
                "{name}"
            );
            if password {
                assert_eq!(held.Value().unwrap_err().code(), E_ACCESSDENIED);
            } else {
                assert_eq!(held.Value().unwrap().to_string(), value, "{name}");
            }
            let text: ITextProvider = pattern(&element, UIA_TextPatternId);
            assert_eq!(
                text.SupportedTextSelection().unwrap(),
                SupportedTextSelection_Single
            );
            assert_eq!(ranges(text.GetVisibleRanges()).len(), 1);
        }
    }
    // A Select is a combo box too, and no editor.
    let select = app.get(UIA_ComboBoxControlTypeId, "Choice");
    assert!(!flag(&select, UIA_IsTextPatternAvailablePropertyId));
    assert!(flag(&select, UIA_ValueIsReadOnlyPropertyId));
    for id in [UIA_TextPatternId, UIA_TextPattern2Id] {
        // SAFETY: a query of a retained element.
        assert_null(|out| unsafe {
            (select.vtable().GetPatternProvider)(select.as_raw(), id, out)
        });
    }
    let choice: IValueProvider = pattern(&select, UIA_ValuePatternId);
    assert_eq!(code(set(&choice, "Two")), UIA_E_INVALIDOPERATION);
    app.close();
}

#[test]
fn a_set_value_is_shown_reported_and_told_once() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    for (name, text, reports) in [
        ("Field", "a😀b", 1),
        ("Area", "x\ny", 1),
        ("Fruit", "an", 0),
    ] {
        seen.borrow_mut().clear();
        let value = app.value(name);
        set(&value, text).unwrap();
        assert!(seen.borrow().is_empty(), "queued");
        let events = app.step();
        assert_eq!(value_changes(&events), 1, "{name}");
        assert_eq!(count(&events, UIA_Text_TextChangedEventId), 1, "{name}");
        events.raise(|| app.subclass.alive());
        // The same element still answers.
        assert_eq!(held(&value), text, "{name}");
        assert_eq!(read(&app.document(name)), text, "{name}");
        assert_eq!(seen.borrow().len(), reports, "{name}");
        let events = app.step();
        assert_eq!(value_changes(&events), 0, "{name}");
        assert_eq!(count(&events, UIA_Text_TextChangedEventId), 0, "{name}");
        assert_eq!(
            count(&events, UIA_Text_TextSelectionChangedEventId),
            0,
            "{name}"
        );
    }
    app.close();
}

#[test]
fn a_refused_set_value_says_why_and_queues_nothing() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    let off = app.value("Off");
    assert_eq!(code(set(&off, "x")), UIA_E_ELEMENTNOTENABLED);
    let kept = app.value("Kept");
    assert_eq!(code(set(&kept, "x")), UIA_E_INVALIDOPERATION);
    let field = app.value("Field");
    let lone = [0xD800u16, 0];
    // SAFETY: a null pointer is refused; the other string is nul-terminated.
    unsafe {
        let invalid = E_INVALIDARG.0 as u32;
        assert_eq!(code(field.SetValue(PCWSTR::null())), invalid);
        assert_eq!(code(field.SetValue(PCWSTR(lone.as_ptr()))), invalid);
        let long = "a".repeat(64 * 1024 + 1);
        assert_eq!(code(set(&field, &long)), invalid);
    }
    app.redraw();
    assert!(seen.borrow().is_empty());
    assert_eq!(held(&field), "one");
    for at in 0..64 {
        set(&field, &at.to_string()).unwrap();
    }
    assert_eq!(code(set(&field, "over")), E_FAIL.0 as u32);
    app.redraw();
    assert_eq!(seen.borrow().len(), 64);
    assert_eq!(held(&field), "63");
    app.close();
    assert_eq!(code(set(&field, "late")), UIA_E_ELEMENTNOTAVAILABLE);
    assert_eq!(seen.borrow().len(), 64);
}

#[test]
fn a_password_is_written_and_never_read_back() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    let secret = app.value("Secret");
    // The second is of equal length, so its bullets are too.
    for (text, bullets) in [("q😀é1", "••••"), ("w😀é2", "••••")] {
        set(&secret, text).unwrap();
        let events = app.step();
        assert_eq!(value_changes(&events), 0);
        assert_eq!(count(&events, UIA_Text_TextChangedEventId), 1, "{text}");
        for told in events.told() {
            assert!(!told.contains(text) && !told.contains("hush"), "{told}");
        }
        events.raise(|| app.subclass.alive());
        // SAFETY: a retained pattern.
        assert_eq!(
            unsafe { secret.Value() }.unwrap_err().code(),
            E_ACCESSDENIED
        );
        assert_eq!(read(&app.document("Secret")), bullets);
        assert_eq!(seen.borrow().last().unwrap(), text);
    }
    app.close();
}

#[test]
fn a_range_selects_and_a_typed_key_replaces_it() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    let element: IRawElementProviderFragment = app.editor("Field").cast().unwrap();
    let text = app.text("Field");
    let document = app.document("Field");
    assert_eq!(read(&document), "one");
    // SAFETY: retained interfaces of the live window, on its thread.
    unsafe {
        element.SetFocus().unwrap();
        app.redraw();
        let part = document.Clone().unwrap();
        part.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, 1)
            .unwrap();
        assert_eq!(read(&part), "ne");
        part.Select().unwrap();
        let events = app.step();
        assert_eq!(count(&events, UIA_Text_TextSelectionChangedEventId), 1);
        assert_eq!(count(&events, UIA_Text_TextChangedEventId), 0);
        events.raise(|| app.subclass.alive());
        assert_eq!(selection(&text), "ne");
        app.owner.change(|host| {
            host.apply_focused_text_field_key(PhysicalKey::Code(KeyCode::KeyX), Some("x"));
        });
        // Between a key and the next frame a write is still taken.
        part.Select().unwrap();
        app.redraw();
        assert_eq!(held(&app.value("Field")), "ox");
        assert_eq!(seen.borrow().last().unwrap(), "ox");
        assert_eq!(code(part.AddToSelection()), UIA_E_INVALIDOPERATION);
        assert_eq!(code(part.RemoveFromSelection()), UIA_E_INVALIDOPERATION);
        part.ScrollIntoView(true).unwrap();

        let password = app.document("Secret");
        password
            .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, 2)
            .unwrap();
        password.Select().unwrap();
        app.redraw();
        assert_eq!(selection(&app.text("Secret")), "••");
    }
    app.close();
}

#[test]
fn ranges_move_by_units_compare_and_find() {
    let seen = Seen::default();
    let app = editors(&seen);
    let document = app.document("Area");
    // SAFETY: retained ranges of the live window, on its thread.
    unsafe {
        let range = document.Clone().unwrap();
        assert!(document.Compare(&range).unwrap().as_bool());
        range.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(read(&range), "o");
        assert!(!document.Compare(&range).unwrap().as_bool());
        range.ExpandToEnclosingUnit(TextUnit_Word).unwrap();
        assert_eq!(read(&range), "one ");
        assert_eq!(range.Move(TextUnit_Word, 1).unwrap(), 1);
        assert_eq!(read(&range), "two");
        assert_eq!(range.Move(TextUnit_Paragraph, 1).unwrap(), 1);
        assert_eq!(read(&range), "second line\n");
        assert_eq!(range.Move(TextUnit_Paragraph, 9).unwrap(), 2);
        assert_eq!(read(&range), "last");
        range.ExpandToEnclosingUnit(TextUnit_Document).unwrap();
        assert_eq!(read(&range), AREA);
        let end = TextPatternRangeEndpoint_End;
        let start = TextPatternRangeEndpoint_Start;
        assert_eq!(
            range
                .MoveEndpointByUnit(end, TextUnit_Paragraph, -3)
                .unwrap(),
            -3
        );
        assert_eq!(read(&range), "one two\n");
        assert_eq!(range.CompareEndpoints(start, &document, start).unwrap(), 0);
        assert!(range.CompareEndpoints(end, &document, end).unwrap() < 0);
        assert!(range.CompareEndpoints(end, &range, start).unwrap() > 0);
        range.MoveEndpointByRange(start, &document, end).unwrap();
        assert_eq!(read(&range), "");
        assert_eq!(range.CompareEndpoints(start, &document, end).unwrap(), 0);
        assert!(rectangles(&range).is_empty());
        assert_eq!(rectangles(&document).len(), 4);

        assert_eq!(document.GetText(3).unwrap().to_string(), "one");
        assert_eq!(document.GetText(0).unwrap().to_string(), "");
        assert_eq!(code(document.GetText(-2)), E_INVALIDARG.0 as u32);

        let found = document
            .FindText(&BSTR::from("SECOND"), false, true)
            .unwrap();
        assert_eq!(read(&found), "second");
        let last = document.FindText(&BSTR::from("o"), true, false).unwrap();
        assert!(last.CompareEndpoints(start, &found, start).unwrap() > 0);
        let element = document.GetEnclosingElement().unwrap();
        assert_eq!(name_of(&element), "Area");
        assert!(ranges_are_empty(document.GetChildren()));
    }
    app.close();
}

/// Whether an array of interfaces, which is destroyed, holds none.
fn ranges_are_empty(array: windows::core::Result<*mut SAFEARRAY>) -> bool {
    let array = array.unwrap();
    let empty = interfaces(array).is_empty();
    // SAFETY: the caller owned it.
    unsafe { SafeArrayDestroy(array) }.unwrap();
    empty
}

#[test]
fn a_range_outlives_a_change_of_its_text_and_not_its_element() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    let text = app.text("Area");
    let first = app.document("Area");
    let last = app.document("Area");
    // SAFETY: retained interfaces of the live window, on its thread.
    unsafe {
        first.ExpandToEnclosingUnit(TextUnit_Word).unwrap();
        last.MoveEndpointByRange(
            TextPatternRangeEndpoint_Start,
            &last,
            TextPatternRangeEndpoint_End,
        )
        .unwrap();
        set(&app.value("Area"), "a😀").unwrap();
        app.redraw();
        // Its end fell inside the new character.
        assert_eq!(read(&first), "a");
        assert_eq!(read(&last), "");
        app.subclass.publish(None);
        assert_eq!(code(first.GetText(-1)), UIA_E_ELEMENTNOTAVAILABLE);
        assert_eq!(code(first.Clone()), UIA_E_ELEMENTNOTAVAILABLE);
        assert_eq!(code(first.Select()), UIA_E_ELEMENTNOTAVAILABLE);
        assert_eq!(code(first.Compare(&last)), UIA_E_ELEMENTNOTAVAILABLE);
        assert_eq!(code(text.DocumentRange()), UIA_E_ELEMENTNOTAVAILABLE);
        app.redraw();
        assert_eq!(code(first.GetText(-1)), UIA_E_ELEMENTNOTAVAILABLE);
    }
    app.close();
}

/// A range of someone else.
#[implement(ITextRangeProvider)]
struct Foreign;

impl ITextRangeProvider_Impl for Foreign_Impl {
    fn Clone(&self) -> windows::core::Result<ITextRangeProvider> {
        Err(E_FAIL.into())
    }
    fn Compare(&self, _: Ref<ITextRangeProvider>) -> windows::core::Result<BOOL> {
        Err(E_FAIL.into())
    }
    fn CompareEndpoints(
        &self,
        _: TextPatternRangeEndpoint,
        _: Ref<ITextRangeProvider>,
        _: TextPatternRangeEndpoint,
    ) -> windows::core::Result<i32> {
        Err(E_FAIL.into())
    }
    fn ExpandToEnclosingUnit(&self, _: TextUnit) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn FindAttribute(
        &self,
        _: UIA_TEXTATTRIBUTE_ID,
        _: &VARIANT,
        _: BOOL,
    ) -> windows::core::Result<ITextRangeProvider> {
        Err(E_FAIL.into())
    }
    fn FindText(&self, _: &BSTR, _: BOOL, _: BOOL) -> windows::core::Result<ITextRangeProvider> {
        Err(E_FAIL.into())
    }
    fn GetAttributeValue(&self, _: UIA_TEXTATTRIBUTE_ID) -> windows::core::Result<VARIANT> {
        Err(E_FAIL.into())
    }
    fn GetBoundingRectangles(&self) -> windows::core::Result<*mut SAFEARRAY> {
        Err(E_FAIL.into())
    }
    fn GetEnclosingElement(&self) -> windows::core::Result<IRawElementProviderSimple> {
        Err(E_FAIL.into())
    }
    fn GetText(&self, _: i32) -> windows::core::Result<BSTR> {
        Err(E_FAIL.into())
    }
    fn Move(&self, _: TextUnit, _: i32) -> windows::core::Result<i32> {
        Err(E_FAIL.into())
    }
    fn MoveEndpointByUnit(
        &self,
        _: TextPatternRangeEndpoint,
        _: TextUnit,
        _: i32,
    ) -> windows::core::Result<i32> {
        Err(E_FAIL.into())
    }
    fn MoveEndpointByRange(
        &self,
        _: TextPatternRangeEndpoint,
        _: Ref<ITextRangeProvider>,
        _: TextPatternRangeEndpoint,
    ) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn Select(&self) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn AddToSelection(&self) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn RemoveFromSelection(&self) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn ScrollIntoView(&self, _: BOOL) -> windows::core::Result<()> {
        Err(E_FAIL.into())
    }
    fn GetChildren(&self) -> windows::core::Result<*mut SAFEARRAY> {
        Err(E_FAIL.into())
    }
}

#[test]
fn a_range_of_another_element_or_provider_is_refused() {
    let seen = Seen::default();
    let app = editors(&seen);
    let document = app.document("Field");
    let foreign: ITextRangeProvider = Foreign.into();
    let invalid = E_INVALIDARG.0 as u32;
    let start = TextPatternRangeEndpoint_Start;
    // SAFETY: retained ranges of the live window, on its thread.
    unsafe {
        for other in [Some(&app.document("Area")), Some(&foreign), None] {
            assert_eq!(code(document.Compare(other)), invalid);
            assert_eq!(
                code(document.CompareEndpoints(start, other, start)),
                invalid
            );
            assert_eq!(
                code(document.MoveEndpointByRange(start, other, start)),
                invalid
            );
        }
        assert_eq!(read(&document), "one");
    }
    app.close();
}

#[test]
fn nullable_text_results_overwrite_uninitialized_output_slots() {
    let seen = Seen::default();
    let app = editors(&seen);
    let second = app.text("Field");
    let base: ITextProvider = second.cast().unwrap();
    let range = app.document("Field");
    let missing = BSTR::from("zzz");
    // A field that can be written has no read-only text.
    let read_only = VARIANT::from(true);
    assert_eq!(read_only.vt(), VT_BOOL);
    // SAFETY: each interface is used with its own vtable. The variants and
    // the string stay owned here.
    unsafe {
        assert_null(|out| (base.vtable().RangeFromChild)(base.as_raw(), ptr::null_mut(), out));
        assert_null(|out| {
            (second.vtable().base__.RangeFromChild)(second.as_raw(), ptr::null_mut(), out)
        });
        assert_null(|out| {
            (second.vtable().RangeFromAnnotation)(second.as_raw(), ptr::null_mut(), out)
        });
        assert_null(|out| {
            (range.vtable().FindText)(
                range.as_raw(),
                std::mem::transmute_copy(&missing),
                false.into(),
                false.into(),
                out,
            )
        });
        assert_null(|out| {
            (range.vtable().FindAttribute)(
                range.as_raw(),
                UIA_IsReadOnlyAttributeId,
                std::mem::transmute_copy(&read_only),
                false.into(),
                out,
            )
        });
        let kept = app.document("Kept");
        let found = kept
            .FindAttribute(UIA_IsReadOnlyAttributeId, &read_only, false)
            .unwrap();
        assert_eq!(read(&found), "kept");
        let value = kept.GetAttributeValue(UIA_IsReadOnlyAttributeId).unwrap();
        assert!(bool::try_from(&value).unwrap());
        let other = kept.GetAttributeValue(UIA_FontNameAttributeId).unwrap();
        assert_eq!(other.vt(), VT_UNKNOWN);
        // A string value stays the caller's.
        let font = VARIANT::from("Arial");
        assert!(kept
            .FindAttribute(UIA_FontNameAttributeId, &font, false)
            .is_err());
        assert_eq!(
            font.Anonymous.Anonymous.Anonymous.bstrVal.to_string(),
            "Arial"
        );
        app.close();
        let mut out = ptr::dangling_mut::<c_void>();
        assert_eq!(
            (range.vtable().GetEnclosingElement)(range.as_raw(), &mut out),
            HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)
        );
        assert!(out.is_null());
    }
}

#[test]
fn the_caret_range_is_active_only_with_the_focus() {
    let seen = Seen::default();
    let mut app = editors(&seen);
    let caret = |app: &Hosted| {
        let mut active = BOOL::from(true);
        // SAFETY: the pattern of a retained element and a live out slot.
        let range = unsafe { app.text("Field").GetCaretRange(&mut active) }.unwrap();
        assert_eq!(read(&range), "");
        (range, active.as_bool())
    };
    assert!(!caret(&app).1);
    let element: IRawElementProviderFragment = app.editor("Field").cast().unwrap();
    // SAFETY: a retained element of the live window.
    unsafe { element.SetFocus() }.unwrap();
    app.redraw();
    let _ = app.subclass.0.context.focus(true);
    let (range, active) = caret(&app);
    assert!(active);
    let document = app.document("Field");
    // A point before the field is its start, any other its end.
    // SAFETY: retained interfaces of the live window.
    unsafe {
        let text = app.text("Field");
        let rect = element.BoundingRectangle().unwrap();
        for (x, y, endpoint) in [
            (rect.left, rect.top - 1., TextPatternRangeEndpoint_Start),
            (rect.left + 1., rect.top + 1., TextPatternRangeEndpoint_End),
        ] {
            let at = text.RangeFromPoint(UiaPoint { x, y }).unwrap();
            assert_eq!(read(&at), "");
            let start = TextPatternRangeEndpoint_Start;
            assert_eq!(at.CompareEndpoints(start, &document, endpoint).unwrap(), 0);
        }
        assert_eq!(
            range
                .CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    &document,
                    TextPatternRangeEndpoint_End
                )
                .unwrap(),
            0
        );
    }
    app.close();
}
