//! windows 0.62.2 writes an interface out parameter only on Ok(interface).
//! Err(Error::empty()) returns S_OK without a write. UIA callers may supply
//! uninitialized storage, so clear nullable slots before the generated thunk.
//! Keep the original thunks for ownership transfer, errors and COM identity.

use std::ffi::c_void;
use std::ptr;
use windows::core::{Interface, RuntimeName, GUID, HRESULT};
use windows::Win32::{Foundation::E_POINTER, UI::Accessibility::*};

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
