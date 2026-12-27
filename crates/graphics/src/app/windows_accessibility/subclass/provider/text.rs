//! The text interface of an editor: its value, and the ranges of its shown
//! text. The ranges are those of
//! [`text_ranges`](crate::app::retained_accessibility::text_ranges); a
//! password's are of its bullets.
//!
//! A request that changes something only queues a write, so no success here
//! says that the editor changed.

use super::{nullable, unavailable, unknowns, Provider, Provider_Impl, WindowTree};
use crate::app::retained_accessibility::elements::EditorText;
use crate::app::retained_accessibility::text_ranges::{before_frame, Document, End, Unit};
use crate::app::retained_accessibility::writes::{Write, WriteRefusal};
use crate::app::retained_accessibility::Admissions;
use accesskit_consumer::Node;
use mikui_core::text_access::TextUnit as Counted;
use std::ops::Range;
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard};
use windows::core::{
    implement, ComObject, Error, IUnknown, IUnknownImpl, Interface, Ref, Result, BOOL, BSTR,
    HRESULT, PCWSTR,
};
use windows::Win32::{
    Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY},
    System::{
        Com::SAFEARRAY,
        Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
        Variant::{VARIANT, VT_BOOL, VT_R8},
    },
    UI::Accessibility::*,
};

pub(super) type WriteHandler =
    dyn Fn(&Arc<Admissions>, u64, Write) -> std::result::Result<(), WriteRefusal> + Send + Sync;

impl super::Context {
    /// Where the writes of clients go. Without it every write is refused.
    pub(in super::super) fn set_writer(
        &self,
        writer: impl Fn(&Arc<Admissions>, u64, Write) -> std::result::Result<(), WriteRefusal>
            + Send
            + Sync
            + 'static,
    ) {
        // Set once, before a provider is handed out.
        let _ = self.writer.set(Box::new(writer));
    }
}

impl WindowTree {
    /// What the element holds, if it is a text editor.
    pub(super) fn editor(&self, node: &Node<'_>) -> Option<&EditorText> {
        super::is_editor(node)
            .then(|| self.editors.get(&node.locate().0 .0))
            .flatten()
    }
}

/// The properties that only an editor has.
pub(super) fn property(editor: &EditorText, property: UIA_PROPERTY_ID) -> Option<VARIANT> {
    Some(match property {
        UIA_IsPasswordPropertyId => editor.password.into(),
        UIA_ValueValuePropertyId if editor.password => VARIANT::from(""),
        UIA_ValueValuePropertyId => editor.text.as_str().into(),
        UIA_ValueIsReadOnlyPropertyId => (!editor.writable).into(),
        _ => return None,
    })
}

fn invalid() -> Error {
    E_INVALIDARG.into()
}

fn refused(refusal: WriteRefusal) -> Error {
    let code = match refusal {
        WriteRefusal::Disabled => HRESULT(UIA_E_ELEMENTNOTENABLED as i32),
        WriteRefusal::ReadOnly => HRESULT(UIA_E_INVALIDOPERATION as i32),
        WriteRefusal::Stale | WriteRefusal::Closed => return unavailable(),
        WriteRefusal::TooLong => E_INVALIDARG,
        WriteRefusal::Full | WriteRefusal::WakeFailed => E_FAIL,
    };
    code.into()
}

impl Provider {
    /// Read the editor under the tree lock.
    fn editor<T>(&self, f: impl FnOnce(&WindowTree, &Node, &EditorText) -> Result<T>) -> Result<T> {
        self.resolve(|live, node| {
            let editor = live.editor(&node).ok_or_else(unavailable)?;
            f(live, &node, editor)
        })
    }

    /// Queue the write that `make` gives for the editor.
    fn write(&self, make: impl FnOnce(&EditorText) -> Result<Write>) -> Result<()> {
        let (generation, id, write) = self.editor(|live, node, editor| {
            let generation = live.generation.clone().ok_or_else(unavailable)?;
            Ok((generation, node.locate().0 .0, make(editor)?))
        })?;
        // The tree lock is released before the inbox lock is taken.
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let writer = context.writer.get().ok_or_else(unavailable)?;
        writer(&generation, id, write).map_err(refused)
    }

    pub(super) fn set_value(&self, value: &PCWSTR) -> Result<()> {
        self.write(|_| {
            if value.is_null() {
                return Err(invalid());
            }
            // SAFETY: a nul-terminated string of the caller, as UIA passes it.
            let text = unsafe { value.to_string() }.map_err(|_| invalid())?;
            Ok(Write::SetValue(text))
        })
    }
}

/// A new range over `ends` of the editor `element`.
fn range(element: ComObject<Provider>, ends: Range<usize>) -> ITextRangeProvider {
    let range = TextRange {
        element,
        ends: Mutex::new(ends),
    };
    ComObject::new(range)
        .into_interface::<nullable::TextRange>()
        .0
}

fn array(ranges: Vec<ITextRangeProvider>) -> Result<*mut SAFEARRAY> {
    let items: Vec<IUnknown> = ranges.into_iter().map(Into::into).collect();
    unknowns(&items)
}

fn doubles(values: &[f64]) -> Result<*mut SAFEARRAY> {
    // SAFETY: one VT_R8 slot per value, written in bounds.
    unsafe {
        let array = SafeArrayCreateVector(VT_R8, 0, values.len() as u32);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for (i, value) in values.iter().enumerate() {
            if let Err(error) = SafeArrayPutElement(array, &(i as i32), ptr::from_ref(value).cast())
            {
                let _ = SafeArrayDestroy(array);
                return Err(error);
            }
        }
        Ok(array)
    }
}

/// The frame of the element on the screen, as `[left, top, right, bottom]`.
/// `None` when it is not painted.
fn frame(live: &WindowTree, node: &Node) -> Result<Option<[f64; 4]>> {
    let Some(rect) = node
        .bounding_box()
        .filter(|rect| rect.width() > 0. && rect.height() > 0.)
    else {
        return Ok(None);
    };
    let origin = live.origin()?;
    Ok(Some([
        rect.x0 + origin.x,
        rect.y0 + origin.y,
        rect.x1 + origin.x,
        rect.y1 + origin.y,
    ]))
}

impl ITextProvider_Impl for Provider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let selection = self.editor(|_, _, editor| Ok(editor.selection.clone()))?;
        array(vec![range(self.to_object(), selection)])
    }

    /// Wrapped lines and scrolling are not known here: all of the text.
    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        let all = self.editor(|_, _, editor| Ok(0..editor.text.len()))?;
        array(vec![range(self.to_object(), all)])
    }

    /// An editor has no element inside it.
    fn RangeFromChild(&self, _: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        self.editor(|_, _, _| Err(Error::empty()))
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        let at = self.editor(|live, node, editor| {
            let before =
                frame(live, node)?.is_some_and(|frame| before_frame(point.x, point.y, frame));
            Ok(if before { 0 } else { editor.text.len() })
        })?;
        Ok(range(self.to_object(), at..at))
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        let all = self.editor(|_, _, editor| Ok(0..editor.text.len()))?;
        Ok(range(self.to_object(), all))
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        self.editor(|_, _, _| Ok(SupportedTextSelection_Single))
    }
}

impl ITextProvider2_Impl for Provider_Impl {
    fn RangeFromAnnotation(&self, _: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        self.editor(|_, _, _| Err(Error::empty()))
    }

    fn GetCaretRange(&self, active: *mut BOOL) -> Result<ITextRangeProvider> {
        if !active.is_null() {
            // SAFETY: the out parameter of the caller.
            unsafe { active.write(false.into()) };
        }
        let (caret, focused) = self.editor(|live, node, editor| {
            // A highlighted option takes the focus of UIA from a Combobox
            // editor, which still has the caret.
            let focused = live.tree.state().focus().is_some() && node.is_focused_in_tree();
            Ok((editor.caret, focused))
        })?;
        if !active.is_null() {
            // SAFETY: as above.
            unsafe { active.write(focused.into()) };
        }
        Ok(range(self.to_object(), caret..caret))
    }
}

/// A range keeps its element and its ends, in bytes of the shown text. After
/// the text changed they are clamped to its characters; after the element is
/// gone every call says so.
///
/// Any thread may call, as with [`Provider`]: the ends have their own lock,
/// the element is read under that of the tree, and references are counted
/// atomically.
#[implement(nullable::TextRange)]
struct TextRange {
    element: ComObject<Provider>,
    ends: Mutex<Range<usize>>,
}

fn unit(unit: TextUnit) -> Result<Unit> {
    Ok(match unit {
        TextUnit_Character => Unit::Character,
        // A plain text has no formats: the next larger unit.
        TextUnit_Format | TextUnit_Word => Unit::Word,
        TextUnit_Line => Unit::Line,
        TextUnit_Paragraph => Unit::Paragraph,
        TextUnit_Page => Unit::Page,
        TextUnit_Document => Unit::Document,
        _ => return Err(invalid()),
    })
}

fn end(endpoint: TextPatternRangeEndpoint) -> Result<End> {
    match endpoint {
        TextPatternRangeEndpoint_Start => Ok(End::Start),
        TextPatternRangeEndpoint_End => Ok(End::End),
        _ => Err(invalid()),
    }
}

fn at(range: &Range<usize>, end: End) -> usize {
    match end {
        End::Start => range.start,
        End::End => range.end,
    }
}

impl TextRange {
    fn lock(&self) -> MutexGuard<'_, Range<usize>> {
        self.ends.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The live editor and the ends of this range in its text.
    fn with<T>(
        &self,
        f: impl FnOnce(&WindowTree, &Node, &EditorText, &mut Range<usize>) -> Result<T>,
    ) -> Result<T> {
        self.element.editor(|live, node, editor| {
            let mut ends = self.lock();
            *ends = Document(&editor.text).clamp(ends.clone());
            f(live, node, editor, &mut ends)
        })
    }

    fn ends(&self) -> Result<Range<usize>> {
        self.with(|_, _, _, ends| Ok(ends.clone()))
    }

    /// The ends of `other`, which has to be a range of this element. Read
    /// before this range is locked, as it may be this one.
    fn other(&self, other: Ref<ITextRangeProvider>) -> Result<Range<usize>> {
        let other = other.ok().map_err(|_| invalid())?;
        // Only our own type answers: no foreign range is cast.
        let other = other
            .cast_object_ref::<TextRange>()
            .map_err(|_| invalid())?;
        let same = other.element.id == self.element.id
            && other.element.context.ptr_eq(&self.element.context);
        if !same {
            return Err(invalid());
        }
        other.ends()
    }
}

impl ITextRangeProvider_Impl for TextRange_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        let ends = self.ends()?;
        Ok(range(self.element.clone(), ends))
    }

    fn Compare(&self, other: Ref<ITextRangeProvider>) -> Result<BOOL> {
        let other = self.other(other)?;
        Ok((self.ends()? == other).into())
    }

    fn CompareEndpoints(
        &self,
        endpoint: TextPatternRangeEndpoint,
        target: Ref<ITextRangeProvider>,
        target_endpoint: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        let (mine, theirs) = (end(endpoint)?, end(target_endpoint)?);
        let target = self.other(target)?;
        let ends = self.ends()?;
        Ok(at(&ends, mine).cmp(&at(&target, theirs)) as i32)
    }

    fn ExpandToEnclosingUnit(&self, by: TextUnit) -> Result<()> {
        let by = unit(by)?;
        self.with(|_, _, editor, ends| {
            *ends = Document(&editor.text).expand(ends.clone(), by);
            Ok(())
        })
    }

    /// The only attribute is uniform, so the range has it or has it nowhere.
    fn FindAttribute(
        &self,
        attribute: UIA_TEXTATTRIBUTE_ID,
        value: &VARIANT,
        _: BOOL,
    ) -> Result<ITextRangeProvider> {
        let wanted = (value.vt() == VT_BOOL)
            .then(|| bool::try_from(value).ok())
            .flatten();
        let found = self.with(|_, _, editor, ends| {
            let has = attribute == UIA_IsReadOnlyAttributeId && wanted == Some(!editor.writable);
            has.then(|| ends.clone()).ok_or_else(Error::empty)
        })?;
        Ok(range(self.element.clone(), found))
    }

    fn FindText(
        &self,
        text: &BSTR,
        backward: BOOL,
        ignore_case: BOOL,
    ) -> Result<ITextRangeProvider> {
        let needle = String::from_utf16(text).map_err(|_| invalid())?;
        let found = self.with(|_, _, editor, ends| {
            Document(&editor.text)
                .find(
                    ends.clone(),
                    &needle,
                    backward.as_bool(),
                    ignore_case.as_bool(),
                )
                .ok_or_else(Error::empty)
        })?;
        Ok(range(self.element.clone(), found))
    }

    fn GetAttributeValue(&self, attribute: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        let writable = self.with(|_, _, editor, _| Ok(editor.writable))?;
        if attribute == UIA_IsReadOnlyAttributeId {
            return Ok((!writable).into());
        }
        // SAFETY: a constant object of UIA; the variant owns its reference.
        Ok(unsafe { UiaGetReservedNotSupportedValue() }?.into())
    }

    /// The place of a character is not known here: the frame of the editor.
    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        let rect = self.with(|live, node, _, ends| {
            Ok(if ends.start == ends.end {
                None
            } else {
                frame(live, node)?
            })
        })?;
        match rect {
            Some([x0, y0, x1, y1]) => doubles(&[x0, y0, x1 - x0, y1 - y0]),
            None => doubles(&[]),
        }
    }

    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        self.with(|_, _, _, _| Ok(()))?;
        Ok(self.element.to_interface::<nullable::Simple>().0)
    }

    fn GetText(&self, max: i32) -> Result<BSTR> {
        let max = match max {
            -1 => None,
            _ => Some(usize::try_from(max).map_err(|_| invalid())?),
        };
        self.with(|_, _, editor, ends| {
            Ok(BSTR::from(Document(&editor.text).slice(ends.clone(), max)))
        })
    }

    fn Move(&self, by: TextUnit, count: i32) -> Result<i32> {
        let by = unit(by)?;
        self.with(|_, _, editor, ends| {
            let (range, moved) = Document(&editor.text).move_range(ends.clone(), by, count);
            *ends = range;
            Ok(moved)
        })
    }

    fn MoveEndpointByUnit(
        &self,
        endpoint: TextPatternRangeEndpoint,
        by: TextUnit,
        count: i32,
    ) -> Result<i32> {
        let (which, by) = (end(endpoint)?, unit(by)?);
        self.with(|_, _, editor, ends| {
            let (range, moved) = Document(&editor.text).move_end(ends.clone(), which, by, count);
            *ends = range;
            Ok(moved)
        })
    }

    fn MoveEndpointByRange(
        &self,
        endpoint: TextPatternRangeEndpoint,
        target: Ref<ITextRangeProvider>,
        target_endpoint: TextPatternRangeEndpoint,
    ) -> Result<()> {
        let (mine, theirs) = (end(endpoint)?, end(target_endpoint)?);
        let target = self.other(target)?;
        self.with(|_, _, _, ends| {
            *ends = Document::with_end(ends.clone(), mine, at(&target, theirs));
            Ok(())
        })
    }

    /// Queued, as `SetValue` is: a range that no longer fits changes nothing.
    fn Select(&self) -> Result<()> {
        let ends = self.ends()?;
        self.element.write(|editor| {
            let document = Document(&editor.text);
            let ends = document.clamp(ends);
            let location = document.utf16_of(ends.start);
            Ok(Write::Select {
                location,
                length: document.utf16_of(ends.end) - location,
                // A bullet of a password is one unit, as a char of it is.
                unit: Counted::Utf16,
            })
        })
    }

    /// One selection only.
    fn AddToSelection(&self) -> Result<()> {
        self.ends()?;
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.AddToSelection()
    }

    /// The editor scrolls to its caret by itself.
    fn ScrollIntoView(&self, _: BOOL) -> Result<()> {
        self.ends().map(|_| ())
    }

    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        self.ends()?;
        unknowns(&[])
    }
}
