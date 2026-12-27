//! windows 0.62.2 writes an interface out parameter only on Ok(interface).
//! Err(Error::empty()) returns S_OK without a write. UIA callers may supply
//! uninitialized storage, so clear nullable slots before the generated thunk.
//! Keep the original thunks for ownership transfer, errors and COM identity.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr;
use windows::core::{Interface, RuntimeName, BOOL, GUID, HRESULT};
use windows::Win32::{
    Foundation::{E_POINTER, S_OK},
    System::Variant::VARIANT,
    UI::Accessibility::*,
};

#[repr(transparent)]
pub(super) struct Vtable<V>(V);

macro_rules! nullable_interface {
    ($name:ident, $interface:ident, $vtbl:ident, $implementation:ident,
        $($method:ident($($arg:ident: $ty:ty),*)),+ $(,)?) => {
        #[derive(Clone)]
        #[repr(transparent)]
        pub(super) struct $name(pub(super) $interface);

        // SAFETY: both wrappers are transparent. The IID, layout and slot
        // signatures are those of the original generated interface.
        unsafe impl Interface for $name {
            type Vtable = Vtable<$vtbl>;
            const IID: GUID = $interface::IID;
        }

        impl RuntimeName for $name {}

        impl Vtable<$vtbl> {
            pub(super) fn matches(iid: &GUID) -> bool {
                $vtbl::matches(iid)
            }

            pub(super) const fn new<T: $implementation, const OFFSET: isize>() -> Self {
                $(
                    unsafe extern "system" fn $method<T: $implementation, const OFFSET: isize>(
                        this: *mut c_void, $($arg: $ty,)* out: *mut *mut c_void,
                    ) -> HRESULT {
                        if out.is_null() {
                            return E_POINTER;
                        }
                        // SAFETY: COM supplies writable storage, not necessarily
                        // an initialized pointer. Forward the same interface,
                        // offset and arguments to the unwrapped entry point.
                        unsafe {
                            out.write(ptr::null_mut());
                            ($vtbl::new::<T, OFFSET>().$method)(this, $($arg,)* out)
                        }
                    }
                )+
                Self($vtbl {
                    $($method: $method::<T, OFFSET>,)+
                    ..$vtbl::new::<T, OFFSET>()
                })
            }
        }
    };
}

nullable_interface!(
    Simple,
    IRawElementProviderSimple,
    IRawElementProviderSimple_Vtbl,
    IRawElementProviderSimple_Impl,
    GetPatternProvider(pattern: UIA_PATTERN_ID),
    HostRawElementProvider(),
);
nullable_interface!(
    Fragment,
    IRawElementProviderFragment,
    IRawElementProviderFragment_Vtbl,
    IRawElementProviderFragment_Impl,
    Navigate(direction: NavigateDirection),
);
nullable_interface!(
    FragmentRoot,
    IRawElementProviderFragmentRoot,
    IRawElementProviderFragmentRoot_Vtbl,
    IRawElementProviderFragmentRoot_Impl,
    ElementProviderFromPoint(x: f64, y: f64),
    GetFocus(),
);
nullable_interface!(
    SelectionItem,
    ISelectionItemProvider,
    ISelectionItemProvider_Vtbl,
    ISelectionItemProvider_Impl,
    SelectionContainer(),
);

/// The text provider of an editor. Two of its nullable slots belong to the
/// base interface, which the macro does not reach.
#[derive(Clone)]
#[repr(transparent)]
pub(super) struct Text(pub(super) ITextProvider2);

// SAFETY: as for the interfaces above.
unsafe impl Interface for Text {
    type Vtable = Vtable<ITextProvider2_Vtbl>;
    const IID: GUID = ITextProvider2::IID;
}

impl RuntimeName for Text {}

impl Vtable<ITextProvider2_Vtbl> {
    pub(super) fn matches(iid: &GUID) -> bool {
        ITextProvider2_Vtbl::matches(iid)
    }

    pub(super) const fn new<T: ITextProvider2_Impl, const OFFSET: isize>() -> Self {
        unsafe extern "system" fn range_from_child<T: ITextProvider2_Impl, const OFFSET: isize>(
            this: *mut c_void,
            child: *mut c_void,
            out: *mut *mut c_void,
        ) -> HRESULT {
            if out.is_null() {
                return E_POINTER;
            }
            // SAFETY: as in the macro above.
            unsafe {
                out.write(ptr::null_mut());
                (ITextProvider2_Vtbl::new::<T, OFFSET>()
                    .base__
                    .RangeFromChild)(this, child, out)
            }
        }
        unsafe extern "system" fn range_from_annotation<
            T: ITextProvider2_Impl,
            const OFFSET: isize,
        >(
            this: *mut c_void,
            annotation: *mut c_void,
            out: *mut *mut c_void,
        ) -> HRESULT {
            if out.is_null() {
                return E_POINTER;
            }
            // SAFETY: as in the macro above.
            unsafe {
                out.write(ptr::null_mut());
                (ITextProvider2_Vtbl::new::<T, OFFSET>().RangeFromAnnotation)(this, annotation, out)
            }
        }
        let mut vtable = ITextProvider2_Vtbl::new::<T, OFFSET>();
        vtable.base__.RangeFromChild = range_from_child::<T, OFFSET>;
        vtable.RangeFromAnnotation = range_from_annotation::<T, OFFSET>;
        Self(vtable)
    }
}

#[derive(Clone)]
#[repr(transparent)]
pub(super) struct TextRange(pub(super) ITextRangeProvider);

// SAFETY: as for the interfaces above.
unsafe impl Interface for TextRange {
    type Vtable = Vtable<ITextRangeProvider_Vtbl>;
    const IID: GUID = ITextRangeProvider::IID;
}

impl RuntimeName for TextRange {}

type FindAttribute = unsafe extern "system" fn(
    *mut c_void,
    UIA_TEXTATTRIBUTE_ID,
    VARIANT,
    BOOL,
    *mut *mut c_void,
) -> HRESULT;

impl Vtable<ITextRangeProvider_Vtbl> {
    pub(super) fn matches(iid: &GUID) -> bool {
        ITextRangeProvider_Vtbl::matches(iid)
    }

    pub(super) const fn new<T: ITextRangeProvider_Impl, const OFFSET: isize>() -> Self {
        // The value stays the caller's. The generated thunk would clear it,
        // and so free its string twice.
        unsafe extern "system" fn find_attribute<
            T: ITextRangeProvider_Impl,
            const OFFSET: isize,
        >(
            this: *mut c_void,
            attribute: UIA_TEXTATTRIBUTE_ID,
            value: ManuallyDrop<VARIANT>,
            backward: BOOL,
            out: *mut *mut c_void,
        ) -> HRESULT {
            if out.is_null() {
                return E_POINTER;
            }
            // SAFETY: `this` is the interface at OFFSET of a `T`, as in the
            // generated thunks, and `out` is writable.
            unsafe {
                out.write(ptr::null_mut());
                let this: &T = &*((this as *const *const ()).offset(OFFSET) as *const T);
                match this.FindAttribute(attribute, &value, backward) {
                    Ok(found) => {
                        out.write(found.into_raw());
                        S_OK
                    }
                    Err(error) => error.into(),
                }
            }
        }
        unsafe extern "system" fn find_text<T: ITextRangeProvider_Impl, const OFFSET: isize>(
            this: *mut c_void,
            text: *mut c_void,
            backward: BOOL,
            ignore_case: BOOL,
            out: *mut *mut c_void,
        ) -> HRESULT {
            if out.is_null() {
                return E_POINTER;
            }
            // SAFETY: as in the macro above.
            unsafe {
                out.write(ptr::null_mut());
                (ITextRangeProvider_Vtbl::new::<T, OFFSET>().FindText)(
                    this,
                    text,
                    backward,
                    ignore_case,
                    out,
                )
            }
        }
        unsafe extern "system" fn enclosing<T: ITextRangeProvider_Impl, const OFFSET: isize>(
            this: *mut c_void,
            out: *mut *mut c_void,
        ) -> HRESULT {
            if out.is_null() {
                return E_POINTER;
            }
            // SAFETY: as in the macro above.
            unsafe {
                out.write(ptr::null_mut());
                (ITextRangeProvider_Vtbl::new::<T, OFFSET>().GetEnclosingElement)(this, out)
            }
        }
        let mut vtable = ITextRangeProvider_Vtbl::new::<T, OFFSET>();
        // SAFETY: ManuallyDrop has the layout of what it holds.
        vtable.FindAttribute = unsafe {
            std::mem::transmute::<
                unsafe extern "system" fn(
                    *mut c_void,
                    UIA_TEXTATTRIBUTE_ID,
                    ManuallyDrop<VARIANT>,
                    BOOL,
                    *mut *mut c_void,
                ) -> HRESULT,
                FindAttribute,
            >(find_attribute::<T, OFFSET>)
        };
        vtable.FindText = find_text::<T, OFFSET>;
        vtable.GetEnclosingElement = enclosing::<T, OFFSET>;
        Self(vtable)
    }
}
