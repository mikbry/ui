use super::super::{NativeAction, NativeNodeId};
use super::*;
use accesskit::{Action, Node, NodeId, Rect, Role};
use std::cell::OnceCell;
use windows::core::{Interface, HRESULT};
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
    button.set_bounds(Rect::new(0., 0., 40., 20.));
    tree.nodes[0].1.set_bounds(Rect::new(0., 0., 80., 60.));
    tree.nodes[0].1.push_child(NodeId(id));
    tree.nodes.push((NodeId(id), button));
    let providers = Providers {
        admissions: Arc::new([(id, (NativeNodeId::from_raw(1), vec![NativeAction::Press]))].into()),
        ..Default::default()
    };
    (tree, providers)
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
    assert!(!inbox.lock().unwrap().enqueue(1, NativeAction::Press));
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
    context.update(tree.clone());
    assert!(context.update(tree).invalidated_parents().is_empty());
    let (rebound, _) = button_tree(2);
    let events = context.update(rebound);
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
