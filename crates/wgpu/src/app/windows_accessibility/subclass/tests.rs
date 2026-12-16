use super::super::{NativeAction, NativeNodeId};
use super::*;
use accesskit::{Action, Node, NodeId, Rect, Role};
use std::cell::OnceCell;
use std::ffi::c_void;
use std::ptr;
use windows::core::{Interface, HRESULT};
use windows::Win32::Foundation::{E_POINTER, S_OK};
use windows::Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement};
use windows::Win32::UI::Accessibility::*;

fn hidden_window() -> HWND {
    // SAFETY: hidden system-class window created, subclassed and
    // synchronously destroyed on this same test thread.
    unsafe {
        CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("mikui teardown"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

fn button_tree(id: u64) -> (TreeUpdate, Providers) {
    let mut tree = mapping::empty();
    let mut button = Node::new(Role::Button);
    button.add_action(Action::Click);
    button.add_action(Action::Focus);
    button.set_bounds(Rect::new(0., 0., 40., 20.));
    tree.nodes[0].1.set_bounds(Rect::new(0., 0., 80., 60.));
    tree.nodes[0].1.push_child(NodeId(id));
    tree.nodes.push((NodeId(id), button));
    let providers = Providers {
        admissions: Arc::new(
            [(
                id,
                (
                    NativeNodeId::from_raw(1),
                    vec![NativeAction::Press, NativeAction::Focus],
                ),
            )]
            .into(),
        ),
        ..Default::default()
    };
    (tree, providers)
}

#[test]
fn heading_reports_text_control_type_and_outline_level() {
    use windows::Win32::System::Variant::VT_BSTR;

    let hwnd = hidden_window();
    let subclass = Subclass::install(hwnd, Weak::new(), Arc::default()).unwrap();
    let mut tree = mapping::empty();
    let mut heading = Node::new(Role::Heading);
    heading.set_label("Title");
    heading.set_level(4);
    tree.nodes[0].1.push_child(NodeId(1));
    tree.nodes.push((NodeId(1), heading));
    let mut image = Node::new(Role::Image);
    image.set_label("CN");
    tree.nodes[0].1.push_child(NodeId(2));
    tree.nodes.push((NodeId(2), image));
    let providers = Providers::default();
    subclass.publish(Some((tree.clone(), &providers)));
    let root: IRawElementProviderFragment = subclass.0.context.root().unwrap().cast().unwrap();
    // SAFETY: the window and providers stay live throughout the queries.
    unsafe {
        let heading: IRawElementProviderSimple = root
            .Navigate(NavigateDirection_FirstChild)
            .unwrap()
            .cast()
            .unwrap();
        let property = |id| i32::try_from(&heading.GetPropertyValue(id).unwrap()).unwrap();
        assert_eq!(property(UIA_ControlTypePropertyId), UIA_TextControlTypeId.0);
        assert_eq!(property(UIA_HeadingLevelPropertyId), HeadingLevel4.0);
        let image = root.Navigate(NavigateDirection_LastChild).unwrap();
        let simple: IRawElementProviderSimple = image.cast().unwrap();
        let prop = |id| simple.GetPropertyValue(id).unwrap();
        assert_eq!(
            i32::try_from(&prop(UIA_ControlTypePropertyId)).unwrap(),
            UIA_ImageControlTypeId.0
        );
        let name = prop(UIA_NamePropertyId);
        assert_eq!(name.vt(), VT_BSTR);
        // VT_BSTR selects the string member while the variant owns it.
        assert_eq!(name.Anonymous.Anonymous.Anonymous.bstrVal.to_string(), "CN");
        assert!(!bool::try_from(&prop(UIA_IsKeyboardFocusablePropertyId)).unwrap());
        assert!(image.SetFocus().is_err());
        assert_null(|out| {
            (simple.vtable().GetPatternProvider)(simple.as_raw(), UIA_InvokePatternId, out)
        });
        tree.nodes[1].1.set_level(2);
        subclass.publish(Some((tree, &providers)));
        assert_eq!(property(UIA_HeadingLevelPropertyId), HeadingLevel2.0);
        DestroyWindow(hwnd).unwrap();
    }
}

struct Probe {
    root: IRawElementProviderFragmentRoot,
    window: IRawElementProviderFragment,
    button: IRawElementProviderFragment,
    simple: IRawElementProviderSimple,
    during: Cell<Option<[Option<HRESULT>; 8]>>,
}

impl Probe {
    fn query(&self) -> [Option<HRESULT>; 8] {
        // SAFETY: retained COM interfaces, including the root that the
        // live child returned. Collect every result even if one succeeds.
        unsafe {
            [
                self.button.FragmentRoot().err().map(|e| e.code()),
                self.window.FragmentRoot().err().map(|e| e.code()),
                self.root
                    .ElementProviderFromPoint(1., 1.)
                    .err()
                    .map(|e| e.code()),
                self.window.BoundingRectangle().err().map(|e| e.code()),
                self.button.BoundingRectangle().err().map(|e| e.code()),
                self.root.GetFocus().err().map(|e| e.code()),
                self.simple.HostRawElementProvider().err().map(|e| e.code()),
                self.simple
                    .GetPropertyValue(UIA_NativeWindowHandlePropertyId)
                    .err()
                    .map(|e| e.code()),
            ]
        }
    }
}

// Install first so the real subclass retires the tree before forwarding
// WM_NCDESTROY here. Keep assertions out of the system callback.
unsafe extern "system" fn observe(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    if message == WM_NCDESTROY {
        // SAFETY: recover the registration's one strong reference at the
        // final message on this thread. The test owns a separate reference.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(observe), id) };
        let probe = unsafe { Rc::from_raw(data as *const OnceCell<Probe>) };
        if let Some(probe) = probe.get() {
            probe.during.set(Some(probe.query()));
        }
    }
    // SAFETY: forward the same message and parameters.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[test]
fn retained_fragments_reject_queries_during_and_after_native_destruction() {
    let hwnd = hidden_window();
    let record = Rc::new(OnceCell::new());
    let data = Rc::into_raw(record.clone()) as usize;
    // SAFETY: registration owns data until the final message in observe.
    assert!(unsafe { SetWindowSubclass(hwnd, Some(observe), data, data) }.as_bool());
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let subclass = Subclass::install(hwnd, Weak::new(), inbox.clone()).unwrap();
    let (tree, providers) = button_tree(1);
    subclass.publish(Some((tree.clone(), &providers)));
    // Model an in-flight call that upgraded its Weak before destruction.
    let context = subclass.0.context.clone();
    let simple = context.root().unwrap();
    let window: IRawElementProviderFragment = simple.cast().unwrap();
    // SAFETY: exercise the exact interfaces returned to WM_GETOBJECT.
    let (button, root) = unsafe {
        let button = window.Navigate(NavigateDirection_FirstChild).unwrap();
        let root = button.FragmentRoot().unwrap();
        let rect = button.BoundingRectangle().unwrap();
        assert_eq!((rect.width, rect.height), (40., 20.));
        assert_eq!(window.BoundingRectangle().unwrap().width, 80.);
        assert_eq!(
            root.ElementProviderFromPoint(rect.left + 1., rect.top + 1.)
                .unwrap(),
            button
        );
        button.cast::<IInvokeProvider>().unwrap().Invoke().unwrap();
        (button, root)
    };
    assert!(inbox.lock().unwrap().pending.is_some());
    let probe = record.get_or_init(|| Probe {
        root,
        window,
        button,
        simple,
        during: Cell::new(None),
    });
    // SAFETY: this delivers WM_NCDESTROY synchronously through both subclasses.
    unsafe { DestroyWindow(hwnd) }.unwrap();
    let expected = [Some(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)); 8];
    assert_eq!(probe.during.get(), Some(expected));
    assert_eq!(probe.query(), expected);
    assert!(!subclass.alive());
    assert!(context.root().is_none());
    assert_eq!(Rc::strong_count(&subclass.0), 1);
    subclass.publish(Some((tree, &providers)));
    assert!(inbox.lock().unwrap().pending.is_none());
    assert!(!inbox
        .lock()
        .unwrap()
        .enqueue(&providers.admissions, 1, NativeAction::Press));
    drop(subclass);
    assert_eq!(probe.query(), expected);
    drop(context);
    assert_eq!(probe.query(), expected);
}

#[test]
fn rebinding_invalidates_the_parent_even_without_focus() {
    let hwnd = hidden_window();
    let subclass = Subclass::install(hwnd, Weak::new(), Arc::default()).unwrap();
    let context = &subclass.0.context;
    let parent = context.root().unwrap();
    let (tree, _) = button_tree(1);
    context.update(tree.clone(), None);
    assert!(context.update(tree, None).invalidated_parents().is_empty());
    let (rebound, _) = button_tree(2);
    let events = context.update(rebound, None);
    assert_eq!(events.invalidated_parents(), [&parent]);
    events.raise(|| subclass.alive());
    // SAFETY: this test owns the window on its creating thread.
    unsafe { DestroyWindow(hwnd) }.unwrap();
}

#[test]
fn replacing_an_unfocused_button_retires_only_the_old_provider() {
    let hwnd = hidden_window();
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let subclass = Subclass::install(hwnd, Weak::new(), inbox.clone()).unwrap();
    let root: IRawElementProviderFragment = subclass.0.context.root().unwrap().cast().unwrap();
    let publish = |id| {
        let (tree, providers) = button_tree(id);
        subclass.publish(Some((tree, &providers)));
        // SAFETY: the live root owns this child.
        unsafe { root.Navigate(NavigateDirection_FirstChild) }.unwrap()
    };
    let old = publish(1);
    assert_eq!(old, publish(1));
    let new = publish(2);
    assert_ne!(old, new);
    let stale = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
    // SAFETY: retain both generations across publication and owner drop.
    unsafe {
        assert_eq!(old.FragmentRoot().unwrap_err().code(), stale);
        assert_eq!(old.BoundingRectangle().unwrap_err().code(), stale);
        assert_eq!(
            old.cast::<IInvokeProvider>()
                .unwrap()
                .Invoke()
                .unwrap_err()
                .code(),
            stale
        );
        assert!(inbox.lock().unwrap().pending.is_none());
        new.cast::<IInvokeProvider>().unwrap().Invoke().unwrap();
        assert!(inbox.lock().unwrap().invalidate().is_some());
        subclass.publish(None);
        assert_ne!(new, publish(2));
        assert_eq!(new.FragmentRoot().unwrap_err().code(), stale);
        drop(subclass);
        assert_eq!(root.FragmentRoot().unwrap_err().code(), stale);
        DestroyWindow(hwnd).unwrap();
    }
}

// The projected Rust methods start with zeroed storage and cannot distinguish
// "wrote null" from "left untouched". Call the public ABI with a fresh sentinel.
fn assert_null(call: impl FnOnce(*mut *mut c_void) -> HRESULT) {
    let mut out = ptr::dangling_mut::<c_void>();
    assert_eq!(call(&mut out), S_OK);
    assert!(out.is_null());
}

#[test]
fn nullable_uia_results_overwrite_uninitialized_output_slots() {
    let hwnd = hidden_window();
    let subclass = Subclass::install(hwnd, Weak::new(), Arc::default()).unwrap();
    let (tree, providers) = button_tree(1);
    subclass.publish(Some((tree, &providers)));
    let window: IRawElementProviderFragment = subclass.0.context.root().unwrap().cast().unwrap();
    // SAFETY: use each retained interface with its own vtable. assert_null
    // provides writable pointer storage whose previous value must be ignored.
    unsafe {
        let button = window.Navigate(NavigateDirection_FirstChild).unwrap();
        let simple: IRawElementProviderSimple = button.cast().unwrap();
        let root = button.FragmentRoot().unwrap();
        assert_null(|out| {
            (button.vtable().Navigate)(button.as_raw(), NavigateDirection_NextSibling, out)
        });
        assert_null(|out| {
            (simple.vtable().GetPatternProvider)(simple.as_raw(), UIA_ValuePatternId, out)
        });
        assert_null(|out| (simple.vtable().HostRawElementProvider)(simple.as_raw(), out));
        assert_null(|out| (root.vtable().GetFocus)(root.as_raw(), out));
        let rect = window.BoundingRectangle().unwrap();
        assert_null(|out| {
            (root.vtable().ElementProviderFromPoint)(
                root.as_raw(),
                rect.left - 1.,
                rect.top - 1.,
                out,
            )
        });
        assert_eq!(
            (root.vtable().GetFocus)(root.as_raw(), ptr::null_mut()),
            E_POINTER
        );

        // A supported pattern still transfers an owned interface to the caller.
        let pattern = simple.GetPatternProvider(UIA_InvokePatternId).unwrap();
        assert_eq!(
            pattern.cast::<IInvokeProvider>().unwrap(),
            button.cast::<IInvokeProvider>().unwrap()
        );
        DestroyWindow(hwnd).unwrap();
        let mut out = ptr::dangling_mut::<c_void>();
        assert_eq!(
            (root.vtable().GetFocus)(root.as_raw(), &mut out),
            HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32)
        );
        assert!(out.is_null());
    }
}

fn runtime_id(button: &IRawElementProviderFragment) -> [i32; 5] {
    let mut parts = [0i32; 5];
    // SAFETY: GetRuntimeId transfers a VT_I4 array for this live non-root.
    unsafe {
        let array = button.GetRuntimeId().unwrap();
        assert!(!array.is_null());
        for (index, part) in parts.iter_mut().enumerate() {
            SafeArrayGetElement(array, &(index as i32), ptr::from_mut(part).cast()).unwrap();
        }
        SafeArrayDestroy(array).unwrap();
    }
    parts
}

#[test]
fn resolved_invoke_and_focus_cannot_enter_the_retried_providers_inbox() {
    let hwnd = hidden_window();
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let wakes = Cell::new(0);
    let actions = Actions {
        inbox: inbox.clone(),
        wake: || {
            wakes.set(wakes.get() + 1);
            true
        },
    };
    // Capture the real COM callbacks between resolution and admission.
    let (send, delayed) = std::sync::mpsc::channel();
    let context = Context::new(hwnd, move |generation, request| {
        send.send((generation.clone(), request)).unwrap();
    });
    let window: IRawElementProviderFragment = context.root().unwrap().cast().unwrap();
    let publish = || {
        let (tree, providers) = button_tree(1);
        context.update(tree, Some(&providers));
        inbox.lock().unwrap().publish(&providers);
        // SAFETY: the live root owns this child.
        unsafe { window.Navigate(NavigateDirection_FirstChild) }.unwrap()
    };
    let request = |button: &IRawElementProviderFragment| {
        // SAFETY: both actions are advertised by the live button.
        unsafe {
            button.cast::<IInvokeProvider>().unwrap().Invoke().unwrap();
            button.SetFocus().unwrap();
        }
    };
    let old = publish();
    let id = runtime_id(&old);
    request(&old);
    inbox.lock().unwrap().invalidate();
    context.update(mapping::empty(), None);
    let current = publish();
    assert_ne!(old, current);
    assert_eq!(runtime_id(&current), id);
    for _ in 0..2 {
        let (generation, request) = delayed.try_recv().unwrap();
        actions.do_action(&generation, request);
        assert!(inbox.lock().unwrap().pending.is_none());
        assert_eq!(wakes.get(), 0);
    }
    request(&current);
    for expected in [NativeAction::Press, NativeAction::Focus] {
        let (generation, request) = delayed.try_recv().unwrap();
        actions.do_action(&generation, request);
        assert_eq!(
            inbox.lock().unwrap().pending.take(),
            Some((NativeNodeId::from_raw(1), expected))
        );
    }
    assert_eq!(wakes.get(), 2);
    context.retire();
    // SAFETY: the hidden window belongs to this test thread.
    unsafe { DestroyWindow(hwnd) }.unwrap();
}

#[test]
fn retained_progress_exposes_only_the_current_read_only_range() {
    use super::super::{Owner, Surface, WgpuApp};
    use crate::WgpuRendererRegistry;
    use mikui_core::components::{Mikui, Progress};
    use windows::Win32::System::Variant::VT_BSTR;

    let hwnd = hidden_window();
    let subclass = Subclass::install(hwnd, Weak::new(), Arc::default()).unwrap();
    let context = &subclass.0.context;
    let root: IRawElementProviderFragment = context.root().unwrap().cast().unwrap();
    let core = Mikui::new().child(Progress::new("Upload").value(1.125).max(7.5));
    let source = core.tree().get(core.tree().root()).unwrap().children[0];
    let mut owner = Owner::new(WgpuApp::with_app_tree(
        core,
        WgpuRendererRegistry::with_defaults(),
    ))
    .unwrap();
    let surface = Surface {
        width: 400,
        height: 240,
        dpi_scale: 1.0,
    };
    let mut update = |value: Option<f32>, max: f32| {
        let tree = owner
            .turn(
                surface,
                || {},
                |app| {
                    let props =
                        serde_json::json!({"value":value, "max":max, "a11y":{"name":"Upload"}});
                    app.core()
                        .unwrap()
                        .borrow_mut()
                        .tree_mut()
                        .set_custom_props(source, &props);
                },
                |_| true,
                |snapshot, walk, _, providers| {
                    mapping::update(snapshot, walk, surface, None, providers)
                },
            )
            .unwrap();
        context.update(tree, Some(&owner.published.as_ref().unwrap().providers))
    };
    assert!(update(Some(1.125), 7.5).properties().is_empty());
    let stale = HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32);
    // SAFETY: exercise the HWND's actual COM interfaces, retaining them
    // through a range withdrawal, replacement and window destruction.
    unsafe {
        let child = || root.Navigate(NavigateDirection_FirstChild).unwrap();
        let fragment = child();
        let simple: IRawElementProviderSimple = fragment.cast().unwrap();
        let prop = |id| simple.GetPropertyValue(id).unwrap();
        assert_eq!(
            i32::try_from(&prop(UIA_ControlTypePropertyId)).unwrap(),
            UIA_ProgressBarControlTypeId.0
        );
        let name = prop(UIA_NamePropertyId);
        assert_eq!(name.vt(), VT_BSTR);
        // VT_BSTR selects this union member. Borrow it while the variant owns it.
        assert_eq!(
            name.Anonymous.Anonymous.Anonymous.bstrVal.to_string(),
            "Upload"
        );
        assert!(!bool::try_from(&prop(UIA_IsKeyboardFocusablePropertyId)).unwrap());
        assert!(fragment.SetFocus().is_err());
        let absent =
            |id| assert_null(|out| (simple.vtable().GetPatternProvider)(simple.as_raw(), id, out));
        absent(UIA_InvokePatternId);
        absent(UIA_ValuePatternId);
        let range: IRangeValueProvider = simple
            .GetPatternProvider(UIA_RangeValuePatternId)
            .unwrap()
            .cast()
            .unwrap();
        assert!(bool::try_from(&prop(UIA_IsRangeValuePatternAvailablePropertyId)).unwrap());
        assert!(bool::try_from(&prop(UIA_RangeValueIsReadOnlyPropertyId)).unwrap());
        assert_eq!(
            f64::try_from(&prop(UIA_RangeValueMinimumPropertyId)).unwrap(),
            0.
        );
        assert_eq!(
            f64::try_from(&prop(UIA_RangeValueValuePropertyId)).unwrap(),
            1.125
        );
        assert_eq!(
            f64::try_from(&prop(UIA_RangeValueMaximumPropertyId)).unwrap(),
            7.5
        );
        assert!(range.IsReadOnly().unwrap().as_bool());
        assert_eq!(range.Minimum().unwrap(), 0.);
        assert_eq!(range.Maximum().unwrap(), 7.5);
        assert_eq!(
            range.SetValue(3.).unwrap_err().code(),
            HRESULT(UIA_E_INVALIDOPERATION as i32)
        );
        assert_eq!(range.Value().unwrap(), 1.125);
        assert!(update(Some(1.125), 7.5).properties().is_empty());
        let events = update(Some(1.126), 7.5);
        assert_eq!(events.properties(), [UIA_RangeValueValuePropertyId]);
        events.raise(|| subclass.alive());
        assert_eq!(range.Value().unwrap(), f64::from(1.126_f32));
        assert_eq!(
            update(Some(1.126), 7.51).properties(),
            [UIA_RangeValueMaximumPropertyId]
        );
        assert_eq!(range.Maximum().unwrap(), f64::from(7.51_f32));
        // The new value exceeds the old maximum. Publish the new limit
        // before the value, even though the rounded status stays at 15%.
        assert_eq!(
            update(Some(15.), 100.).properties(),
            [
                UIA_RangeValueMaximumPropertyId,
                UIA_RangeValueValuePropertyId
            ]
        );
        assert_eq!(range.Maximum().unwrap(), 100.);
        assert_eq!(range.Value().unwrap(), 15.);
        assert_eq!(
            update(None, 7.51).properties(),
            [
                UIA_FullDescriptionPropertyId,
                UIA_IsRangeValuePatternAvailablePropertyId
            ]
        );
        assert_eq!(child(), fragment);
        absent(UIA_RangeValuePatternId);
        assert!(!bool::try_from(&prop(UIA_IsRangeValuePatternAvailablePropertyId)).unwrap());
        for id in [
            UIA_RangeValueValuePropertyId,
            UIA_RangeValueMinimumPropertyId,
            UIA_RangeValueMaximumPropertyId,
        ] {
            assert!(prop(id).is_empty());
        }
        assert_eq!(range.Value().unwrap_err().code(), stale);
        assert_eq!(range.SetValue(1.).unwrap_err().code(), stale);
        assert!(update(None, 100.).properties().is_empty());
        assert!(update(Some(0.), 100.)
            .properties()
            .contains(&UIA_IsRangeValuePatternAvailablePropertyId));
        assert_eq!(range.Value().unwrap(), 0.);
        subclass.publish(None);
        assert_eq!(range.Maximum().unwrap_err().code(), stale);
        update(Some(1.), 4.);
        assert_ne!(child(), fragment);
        assert_eq!(range.Value().unwrap_err().code(), stale);
        let current: IRangeValueProvider = child().cast().unwrap();
        assert_eq!(current.Value().unwrap(), 1.);
        DestroyWindow(hwnd).unwrap();
        assert_eq!(current.Value().unwrap_err().code(), stale);
    }
}
