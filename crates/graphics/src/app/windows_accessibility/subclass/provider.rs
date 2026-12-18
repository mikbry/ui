//! UIA for the roles emitted by mapping. Every COM entry resolves its own
//! provider under the same lock that retires the window, including requests
//! for the fragment root itself. A successful Weak upgrade alone proves nothing.
#![allow(non_snake_case, non_upper_case_globals)]

use super::{mapping, Admissions, Providers};
use accesskit::{Action, ActionRequest, Live, Point, Role, TreeUpdate};
use accesskit_consumer::{FilterResult, Node, NodeId, Tree};
use std::collections::HashMap;
use std::ptr;
use std::sync::{Arc, RwLock, Weak};
use windows::core::{
    implement, ComObject, Error, IUnknown, IUnknownImpl, Interface, Result, HRESULT,
};
use windows::Win32::{
    Foundation::{E_OUTOFMEMORY, HWND, POINT},
    Graphics::Gdi::ClientToScreen,
    System::{
        Com::SAFEARRAY,
        Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement},
        Variant::{VARIANT, VT_I4},
    },
    UI::Accessibility::*,
};

mod events;
mod nullable;
use events::Changes;
pub(super) use events::Events;

type ActionHandler = dyn Fn(&Arc<Admissions>, ActionRequest) + Send + Sync;

pub(super) struct Context {
    live: RwLock<Option<WindowTree>>,
    actions: Box<ActionHandler>,
}

struct WindowTree {
    handle: isize,
    tree: Tree,
    generation: Option<Arc<Admissions>>,
    providers: HashMap<NodeId, ComObject<Provider>>,
}

impl Context {
    pub(super) fn new(
        hwnd: HWND,
        actions: impl Fn(&Arc<Admissions>, ActionRequest) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new_cyclic(|context| {
            let tree = Tree::new(mapping::empty(), false);
            let root = tree.state().root_id();
            Self {
                live: RwLock::new(Some(WindowTree {
                    handle: hwnd.0 as isize,
                    tree,
                    generation: None,
                    providers: HashMap::from([(root, Provider::new(context.clone(), root))]),
                })),
                actions: Box::new(actions),
            }
        })
    }

    pub(super) fn retire(&self) {
        // Drain any ongoing HWND accesses before forwarding WM_NCDESTROY.
        // A provider already holding an Arc but still waiting to read sees None.
        self.live.write().unwrap_or_else(|e| e.into_inner()).take();
    }

    pub(super) fn root(&self) -> Option<IRawElementProviderSimple> {
        let guard = self.live.read().ok()?;
        let live = guard.as_ref()?;
        Some(
            live.providers
                .get(&live.tree.state().root_id())?
                .to_interface::<nullable::Simple>()
                .0,
        )
    }

    pub(super) fn update(
        self: &Arc<Self>,
        update: TreeUpdate,
        providers: Option<&Providers>,
    ) -> Events {
        self.change(|tree, changes, generation| {
            *generation = providers.map(|p| p.admissions.clone());
            tree.update_and_process_changes(update, changes);
        })
    }

    pub(super) fn focus(self: &Arc<Self>, focused: bool) -> Events {
        self.change(|tree, changes, _| {
            tree.update_host_focus_state_and_process_changes(focused, changes)
        })
    }

    fn change(
        self: &Arc<Self>,
        apply: impl FnOnce(&mut Tree, &mut Changes, &mut Option<Arc<Admissions>>),
    ) -> Events {
        let mut guard = self.live.write().unwrap_or_else(|e| e.into_inner());
        let Some(live) = guard.as_mut() else {
            return Events::default();
        };
        let mut changes = Changes::new(Arc::downgrade(self), &mut live.providers);
        apply(&mut live.tree, &mut changes, &mut live.generation);
        changes.finish()
    }
}

impl WindowTree {
    fn hwnd(&self) -> HWND {
        HWND(self.handle as _)
    }

    fn origin(&self) -> Result<Point> {
        let mut point = POINT::default();
        // SAFETY: the provider holds the live read guard through conversion.
        // A failed conversion is never treated as screen origin (0, 0).
        if !unsafe { ClientToScreen(self.hwnd(), &mut point) }.as_bool() {
            return Err(unavailable());
        }
        Ok(Point::new(point.x.into(), point.y.into()))
    }

    fn fragment(&self, node: Option<Node>) -> Result<IRawElementProviderFragment> {
        let node = node.ok_or_else(Error::empty)?;
        Ok(self
            .providers
            .get(&node.id())
            .ok_or_else(unavailable)?
            .to_interface::<nullable::Fragment>()
            .0)
    }
}

fn unavailable() -> Error {
    HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()
}

#[implement(
    nullable::Simple,
    nullable::Fragment,
    nullable::FragmentRoot,
    IInvokeProvider,
    IRangeValueProvider
)]
struct Provider {
    context: Weak<Context>,
    id: NodeId,
}

impl Provider {
    fn new(context: Weak<Context>, id: NodeId) -> ComObject<Self> {
        ComObject::new(Self { context, id })
    }

    fn resolve<T>(&self, f: impl FnOnce(&WindowTree, Node) -> Result<T>) -> Result<T> {
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        let guard = context.live.read().map_err(|_| unavailable())?;
        let live = guard.as_ref().ok_or_else(unavailable)?;
        // An empty frame can be followed by a retry with the same ID.
        let current = live.providers.get(&self.id).ok_or_else(unavailable)?;
        if !ptr::eq(self, current.get()) {
            return Err(unavailable());
        }
        let node = live
            .tree
            .state()
            .node_by_id(self.id)
            .ok_or_else(unavailable)?;
        f(live, node)
    }

    fn resolve_action(&self, action: Action) -> Result<(Arc<Admissions>, ActionRequest)> {
        self.resolve(|live, node| {
            if node.is_disabled() || !node.data().supports_action(action) {
                return Err(HRESULT(UIA_E_ELEMENTNOTENABLED as i32).into());
            }
            let (target_node, target_tree) = live
                .tree
                .state()
                .locate_node(self.id)
                .ok_or_else(unavailable)?;
            let generation = live.generation.clone().ok_or_else(unavailable)?;
            Ok((
                generation,
                ActionRequest {
                    action,
                    target_node,
                    target_tree,
                    data: None,
                },
            ))
        })
    }

    fn action(&self, action: Action) -> Result<()> {
        let (generation, request) = self.resolve_action(action)?;
        // Release the tree read lock before taking the inbox lock. Admission
        // and the asynchronous wake are serialized with invalidation and close.
        let context = self.context.upgrade().ok_or_else(unavailable)?;
        (context.actions)(&generation, request);
        Ok(())
    }
}

struct ProgressRange {
    value: f64,
    min: f64,
    max: f64,
}

fn progress_range(node: &Node) -> Option<ProgressRange> {
    let data = node.data();
    if node.role() != Role::ProgressIndicator {
        return None;
    }
    Some(ProgressRange {
        value: data.numeric_value()?,
        min: data.min_numeric_value()?,
        max: data.max_numeric_value()?,
    })
}

fn name<'a>(node: &Node<'a>) -> Option<&'a str> {
    if node.role() == Role::Label {
        node.data().value()
    } else {
        node.data().label()
    }
}

fn string(value: Option<&str>) -> VARIANT {
    value.map(VARIANT::from).unwrap_or_default()
}

fn heading_level(node: &Node<'_>) -> UIA_HEADINGLEVEL_ID {
    match node.level() {
        Some(1) => HeadingLevel1,
        Some(2) => HeadingLevel2,
        Some(3) => HeadingLevel3,
        Some(4) => HeadingLevel4,
        _ => HeadingLevel_None,
    }
}

impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        self.resolve(|_, _| Ok(ProviderOptions_ServerSideProvider))
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.resolve(|_, node| {
            if pattern == UIA_InvokePatternId && node.data().supports_action(Action::Click) {
                self.to_interface::<IInvokeProvider>().cast()
            } else if pattern == UIA_RangeValuePatternId && progress_range(&node).is_some() {
                self.to_interface::<IRangeValueProvider>().cast()
            } else {
                Err(Error::empty())
            }
        })
    }

    fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.resolve(|live, node| {
            Ok(match property {
                UIA_ControlTypePropertyId => match node.role() {
                    Role::Window => UIA_WindowControlTypeId,
                    Role::Button => UIA_ButtonControlTypeId,
                    Role::Image => UIA_ImageControlTypeId,
                    Role::ProgressIndicator => UIA_ProgressBarControlTypeId,
                    Role::Label | Role::Heading => UIA_TextControlTypeId,
                    _ => UIA_GroupControlTypeId,
                }
                .0
                .into(),
                UIA_HeadingLevelPropertyId if node.role() == Role::Heading => {
                    heading_level(&node).0.into()
                }
                // Leave the window name to the HWND host provider.
                UIA_NamePropertyId => string(name(&node)),
                UIA_IsRangeValuePatternAvailablePropertyId => {
                    progress_range(&node).is_some().into()
                }
                UIA_RangeValueValuePropertyId => progress_range(&node)
                    .map(|r| r.value.into())
                    .unwrap_or_default(),
                UIA_RangeValueMinimumPropertyId => progress_range(&node)
                    .map(|r| r.min.into())
                    .unwrap_or_default(),
                UIA_RangeValueMaximumPropertyId => progress_range(&node)
                    .map(|r| r.max.into())
                    .unwrap_or_default(),
                UIA_RangeValueIsReadOnlyPropertyId if progress_range(&node).is_some() => {
                    true.into()
                }
                UIA_FullDescriptionPropertyId => string(node.data().description()),
                UIA_IsContentElementPropertyId | UIA_IsControlElementPropertyId => true.into(),
                UIA_IsEnabledPropertyId => (!node.is_disabled()).into(),
                UIA_IsKeyboardFocusablePropertyId => {
                    node.data().supports_action(Action::Focus).into()
                }
                UIA_HasKeyboardFocusPropertyId => node.is_focused().into(),
                UIA_LiveSettingPropertyId => match node.live() {
                    Live::Off => Off,
                    Live::Polite => Polite,
                    Live::Assertive => Assertive,
                }
                .0
                .into(),
                UIA_NativeWindowHandlePropertyId if node.is_root() => (live.handle as i32).into(),
                _ => VARIANT::default(),
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(Error::empty());
            }
            // SAFETY: retirement cannot pass the read guard until this returns.
            unsafe { UiaHostProviderFromHwnd(live.hwnd()) }
        })
    }
}

impl IRawElementProviderFragment_Impl for Provider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            live.fragment(match direction {
                NavigateDirection_Parent => node.parent(),
                NavigateDirection_NextSibling => node.following_siblings().next(),
                NavigateDirection_PreviousSibling => node.preceding_siblings().next(),
                NavigateDirection_FirstChild => node.children().next(),
                NavigateDirection_LastChild => node.children().next_back(),
                _ => None,
            })
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.resolve(|_, node| {
            if node.is_root() {
                return Ok(ptr::null_mut());
            }
            let id = u128::from(node.id());
            let parts = [
                UiaAppendRuntimeId as i32,
                (id >> 96) as i32,
                (id >> 64) as i32,
                (id >> 32) as i32,
                id as i32,
            ];
            // SAFETY: allocate one VT_I4 per part, write in bounds and
            // transfer ownership to UIA only on success.
            unsafe {
                let array = SafeArrayCreateVector(VT_I4, 0, parts.len() as u32);
                if array.is_null() {
                    return Err(E_OUTOFMEMORY.into());
                }
                for (i, part) in parts.iter().enumerate() {
                    if let Err(error) =
                        SafeArrayPutElement(array, &(i as i32), ptr::from_ref(part).cast())
                    {
                        let _ = SafeArrayDestroy(array);
                        return Err(error);
                    }
                }
                Ok(array)
            }
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.resolve(|live, node| {
            let rect = node.bounding_box().ok_or_else(unavailable)?;
            let origin = live.origin()?;
            Ok(UiaRect {
                left: rect.x0 + origin.x,
                top: rect.y0 + origin.y,
                width: rect.width(),
                height: rect.height(),
            })
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.resolve(|_, _| Ok(ptr::null_mut()))
    }

    fn SetFocus(&self) -> Result<()> {
        self.action(Action::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.resolve(|live, _| {
            let root = live.tree.state().root_id();
            Ok(live
                .providers
                .get(&root)
                .ok_or_else(unavailable)?
                .to_interface::<nullable::FragmentRoot>()
                .0)
        })
    }
}

impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(unavailable());
            }
            let origin = live.origin()?;
            let point = Point::new(x - origin.x, y - origin.y);
            live.fragment(node.node_at_point(point, &|_| FilterResult::Include))
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.resolve(|live, node| {
            if !node.is_root() {
                return Err(unavailable());
            }
            live.fragment(live.tree.state().focus().filter(|n| !n.is_root()))
        })
    }
}

impl IInvokeProvider_Impl for Provider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.action(Action::Click)
    }
}

// A client can retain the pattern after a change to indeterminate or even
// query its interface directly. Resolve the current role and range on every call.
impl Provider {
    fn range(&self) -> Result<ProgressRange> {
        self.resolve(|_, node| progress_range(&node).ok_or_else(unavailable))
    }
}

impl IRangeValueProvider_Impl for Provider_Impl {
    fn SetValue(&self, _: f64) -> Result<()> {
        self.range()?;
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }

    fn Value(&self) -> Result<f64> {
        Ok(self.range()?.value)
    }

    fn Minimum(&self) -> Result<f64> {
        Ok(self.range()?.min)
    }

    fn Maximum(&self) -> Result<f64> {
        Ok(self.range()?.max)
    }

    fn IsReadOnly(&self) -> Result<windows::core::BOOL> {
        self.range()?;
        Ok(true.into())
    }

    fn LargeChange(&self) -> Result<f64> {
        self.range()?;
        Ok(f64::NAN)
    }

    fn SmallChange(&self) -> Result<f64> {
        self.range()?;
        Ok(f64::NAN)
    }
}
