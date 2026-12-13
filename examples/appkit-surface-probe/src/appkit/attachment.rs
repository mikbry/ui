//! Explicit host-owned NSView lease. The fixture owns the targets; an attachment
//! owns only its inserted receiver/context/layer. No external process is touched.
use super::chrome::{children, insert_below, new_view, remove_release, WindowState};
use super::text_input::{string, Evidence, ReceiverLease};
use super::*;
use crate::text::{Editor, NsRange, Reject, Session};
use std::cell::{Cell, RefCell};

#[derive(Debug, PartialEq)]
enum Error {
    Detached,
    WindowMismatch,
    Session(Reject),
}

// This typed fixture is the lifetime lease supplied by the host. A raw pointer
// alone is deliberately not accepted. The host must coordinate geometry and
// detach before destroying/reparenting its target. It owns every target/sibling.
struct HostView<'host, 'main> {
    host: &'host Host<'main>,
    view: Id,
    control: Id,
}
#[derive(Debug, PartialEq)]
struct ViewState {
    parent: Id,
    window: Id,
    layer: Id,
    wants_layer: Bool,
    mask: usize,
    hidden: Bool,
    children: Vec<Id>,
}
impl HostView<'_, '_> {
    fn new<'host, 'main>(host: &'host Host<'main>, x: f64) -> HostView<'host, 'main> {
        unsafe {
            let view = new_view(
                c"NSView",
                Rect {
                    origin: Point { x, y: 17. },
                    size: Size {
                        width: 231.,
                        height: 251.,
                    },
                },
            );
            let parent: Id = send0(host.window, c"contentView");
            send1::<_, ()>(parent, c"addSubview:", view);
            // Host chooses layer backing up front. AppKit otherwise lazily
            // promotes ancestors when a layered receiver is inserted. Snapshot
            // an established host layer rather than that system transition.
            send1::<_, ()>(view, c"setWantsLayer:", boolean(true));
            let control = new_view(
                c"NSButton",
                Rect {
                    origin: Point { x: 8., y: 8. },
                    size: Size {
                        width: 100.,
                        height: 28.,
                    },
                },
            );
            send1::<_, ()>(control, c"setTitle:", string("Host control"));
            send1::<_, ()>(view, c"addSubview:", control);
            HostView {
                host,
                view,
                control,
            }
        }
    }
    fn state(&self) -> ViewState {
        unsafe {
            ViewState {
                parent: send0(self.view, c"superview"),
                window: send0(self.view, c"window"),
                layer: send0(self.view, c"layer"),
                wants_layer: send0(self.view, c"wantsLayer"),
                mask: send0(self.view, c"autoresizingMask"),
                hidden: send0(self.view, c"isHidden"),
                children: children(self.view),
            }
        }
    }
    // Host action only. The attachment consumes subsequent observed bounds.
    fn resize(&self, size: Size) {
        unsafe {
            let frame = Rect {
                size,
                ..rect(self.view, c"frame")
            };
            send1::<_, ()>(self.view, c"setFrame:", frame);
        }
    }
}
impl Drop for HostView<'_, '_> {
    fn drop(&mut self) {
        unsafe {
            assert_eq!(children(self.view), vec![self.control]);
            remove_release(self.control);
            remove_release(self.view);
        }
    }
}

struct Attachment<'view, 'host, 'main> {
    target: &'view HostView<'host, 'main>,
    receiver: Option<ReceiverLease<'view, 'main>>,
    editor: Rc<RefCell<Editor>>,
    session: Session,
    original: ViewState,
    host_state: HostState,
    window_state: WindowState,
    responder: Id, // explicitly retained until detach; host grants focus separately
    #[cfg(feature = "surface")]
    layer: Id,
}
impl<'view, 'host, 'main> Attachment<'view, 'host, 'main> {
    fn attach(
        target: &'view HostView<'host, 'main>,
        editor: &Rc<RefCell<Editor>>,
        evidence: &Rc<Evidence>,
        owner: u64,
    ) -> Result<Self, Error> {
        let original = target.state();
        if original.window.is_null()
            || original.window != target.host.window
            || original.parent.is_null()
        {
            return Err(Error::WindowMismatch);
        }
        let host_state = target.host.state();
        let window_state = unsafe { WindowState::read(target.host.window) };
        let session = editor
            .borrow_mut()
            .begin(owner, "host😀", NsRange::new(6, 0))
            .map_err(Error::Session)?;
        // SAFETY: target owns this parent and is borrowed by Attachment. The
        // receiver is destroyed before that borrow ends, on the main thread.
        let receiver =
            unsafe { ReceiverLease::new_in(target.host, target.view, editor, evidence, session) };
        unsafe {
            // Preserve all host siblings and their hit priority. Installation
            // never substitutes contentView, delegate, menus or target.layer.
            if let Some(first) = original.children.first() {
                insert_below(target.view, receiver.view, *first);
            }
            #[cfg(feature = "surface")]
            let layer = metal_layer(receiver.view, target.host.window);
            let responder: Id = send0(target.host.window, c"firstResponder");
            if !responder.is_null() {
                send0::<Id>(responder, c"retain");
            }
            Ok(Self {
                target,
                receiver: Some(receiver),
                editor: editor.clone(),
                session,
                original,
                host_state,
                window_state,
                responder,
                #[cfg(feature = "surface")]
                layer,
            })
        }
    }
    fn check(&self, session: Session) -> Result<(), Error> {
        if self.receiver.is_none() {
            return Err(Error::Detached);
        }
        // Reject queued work with its original provenance before reading native
        // pointers or interpreting input. Never relabel a token on replacement.
        self.editor
            .borrow()
            .check(session)
            .map_err(Error::Session)?;
        if session != self.session {
            return Err(Error::Session(Reject::StaleSession));
        }
        let state = self.target.state();
        if state.window != self.target.host.window || state.parent != self.original.parent {
            return Err(Error::WindowMismatch);
        }
        let view = self.receiver.as_ref().unwrap().view;
        unsafe {
            if send0::<Id>(view, c"window") != self.target.host.window
                || send0::<Id>(view, c"superview") != self.target.view
            {
                return Err(Error::WindowMismatch);
            }
        }
        Ok(())
    }
    fn focus(&self, session: Session) -> Result<(), Error> {
        self.check(session)?;
        self.receiver.as_ref().unwrap().focus();
        Ok(())
    }
    fn assert_ownership(&self) {
        self.check(self.session).unwrap();
        let receiver = self.receiver.as_ref().unwrap();
        assert_eq!(self.target.host.state(), self.host_state);
        assert_eq!(
            unsafe { WindowState::read(self.target.host.window) },
            self.window_state
        );
        let mut expected = ViewState {
            children: self.original.children.clone(),
            ..self.original
        };
        expected.children.insert(0, receiver.view);
        assert_eq!(self.target.state(), expected);
        unsafe {
            #[cfg(feature = "surface")]
            assert_eq!(send0::<Id>(receiver.view, c"layer"), self.layer);
            assert_eq!(send0::<Id>(receiver.view, c"superview"), self.target.view);
            assert_eq!(
                send0::<Id>(receiver.view, c"window"),
                self.target.host.window
            );
            assert_eq!(
                rect(receiver.view, c"frame"),
                rect(self.target.view, c"bounds")
            );
            // Native hits are explicit host ingress observations. The host
            // control keeps priority; outside the target is never routed here.
            let origin = rect(self.target.view, c"frame").origin;
            let hit: Id = send1(
                self.target.view,
                c"hitTest:",
                Point {
                    x: origin.x + 150.,
                    y: origin.y + 100.,
                },
            );
            assert_eq!(hit, receiver.view);
            let hit: Id = send1(
                self.target.view,
                c"hitTest:",
                Point {
                    x: origin.x + 30.,
                    y: origin.y + 20.,
                },
            );
            assert_eq!(hit, self.target.control);
            let hit: Id = send1(
                self.target.view,
                c"hitTest:",
                Point {
                    x: origin.x - 1.,
                    y: origin.y - 1.,
                },
            );
            assert!(hit.is_null());
        }
    }
    #[cfg(feature = "surface")]
    fn surface_target(&self, session: Session) -> Result<SurfaceTarget<'_>, Error> {
        self.check(session)?;
        Ok(SurfaceTarget {
            view: NonNull::new(self.receiver.as_ref().unwrap().view).unwrap(),
            window: self.target.host.window,
            parent: self.target.view,
            layer: self.layer,
            session: Some((&self.editor, self.session)),
            _lease: PhantomData,
        })
    }
    fn dispose(&mut self) {
        // Taking the receiver closes frame/input admission before synchronous
        // native discard/deactivate/resign callbacks can reenter. SurfaceLease
        // borrows self, so a live GPU lease prevents this mutable operation.
        let Some(receiver) = self.receiver.take() else {
            return;
        };
        let restore =
            unsafe { send0::<Id>(self.target.host.window, c"firstResponder") == receiver.view };
        if self.editor.borrow().check(self.session).is_ok() {
            receiver.finish(false);
        }
        drop(receiver); // context, tombstone ivar, remove/release view, Rust receiver
        unsafe {
            // Restore only focus we still owned. A host focus change wins.
            if restore {
                assert_ne!(
                    send1::<_, Bool>(
                        self.target.host.window,
                        c"makeFirstResponder:",
                        self.responder
                    ),
                    boolean(false)
                );
            }
            if !self.responder.is_null() {
                send0::<()>(self.responder, c"release");
            }
            self.responder = ptr::null_mut();
        }
        assert_eq!(self.target.state(), self.original);
        assert_eq!(self.target.host.state(), self.host_state);
        assert_eq!(
            unsafe { WindowState::read(self.target.host.window) },
            self.window_state
        );
    }
}
impl Drop for Attachment<'_, '_, '_> {
    fn drop(&mut self) {
        self.dispose();
    }
}

struct Retired(Id);
impl Retired {
    fn hold(view: Id) -> Self {
        Self(unsafe { send0(view, c"retain") })
    }
    fn stale_commit(&self) {
        unsafe {
            let call: unsafe extern "C" fn(Id, Sel, Id, NsRange) =
                std::mem::transmute(objc_msgSend as *const ());
            call(
                self.0,
                sel_registerName(c"insertText:replacementRange:".as_ptr()),
                string("STALE"),
                NsRange::NONE,
            );
            assert_eq!(send0::<Bool>(self.0, c"hasMarkedText"), boolean(false));
            assert!(send0::<Id>(self.0, c"superview").is_null());
            assert!(send0::<Id>(self.0, c"window").is_null());
        }
    }
}
impl Drop for Retired {
    fn drop(&mut self) {
        unsafe {
            send0::<()>(self.0, c"release");
        }
    }
}

pub(crate) fn run(surface: bool) -> bool {
    #[cfg(not(feature = "surface"))]
    assert!(!surface, "--host-surface requires the surface feature");
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let host = Host::new(&main, false); // standalone fixture alone owns launch/window
    host.pump(Duration::from_millis(80));
    let original = host.state();
    let window = unsafe { WindowState::read(host.window) };
    let presented = Cell::new(0);
    let blocked = Cell::new(0);
    #[cfg(feature = "surface")]
    let instance = surface.then(|| {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
    });
    for round in 0..3 {
        let _turn = Pool::new(&main);
        let a = HostView::new(&host, 11.);
        let b = HostView::new(&host, 261.);
        host.pump(Duration::from_millis(30));
        let a_state = a.state();
        let b_state = b.state();
        let editor = Rc::new(RefCell::new(Editor::new().unwrap()));
        let weak = Rc::downgrade(&editor);
        let evidence = Rc::new(Evidence::default());
        // An unmounted target is rejected before session creation/native setup.
        unsafe {
            send0::<()>(a.view, c"removeFromSuperview");
        }
        assert!(matches!(
            Attachment::attach(&a, &editor, &evidence, 1),
            Err(Error::WindowMismatch)
        ));
        unsafe {
            insert_below(original.content, a.view, b.view);
        }
        assert_eq!(a.state(), a_state);
        let mut old = None;
        let mut retired: Option<Retired> = None;
        for (replacement, target) in [&a, &b, &a].into_iter().enumerate() {
            let mut attached =
                Attachment::attach(target, &editor, &evidence, replacement as u64 + 1).unwrap();
            let token = attached.session;
            let view = attached.receiver.as_ref().unwrap().view;
            attached.assert_ownership();
            if let Some(old) = old {
                assert_eq!(
                    attached.check(old),
                    Err(Error::Session(Reject::StaleSession))
                );
                assert_eq!(
                    attached.focus(old),
                    Err(Error::Session(Reject::StaleSession))
                );
                #[cfg(feature = "surface")]
                assert!(matches!(
                    attached.surface_target(old),
                    Err(Error::Session(Reject::StaleSession))
                ));
                let before = editor.borrow().snapshot.clone();
                retired.as_ref().unwrap().stale_commit();
                assert_eq!(editor.borrow().snapshot, before);
                assert!(token.generation > old.generation);
            }
            let responder = unsafe { send0::<Id>(host.window, c"firstResponder") };
            attached.focus(token).unwrap(); // explicit host grant, no global monitor
            unsafe {
                attached.receiver.as_ref().unwrap().mark(
                    string("拼音😀"),
                    NsRange::new(2, 2),
                    NsRange::NONE,
                );
                assert_ne!(send0::<Bool>(view, c"hasMarkedText"), boolean(false));
                attached
                    .receiver
                    .as_ref()
                    .unwrap()
                    .insert(string("漢😀"), NsRange::NONE);
            }
            assert_eq!(editor.borrow().snapshot.text, "host😀漢😀");
            unsafe {
                attached.receiver.as_ref().unwrap().mark(
                    string("cancel"),
                    NsRange::new(6, 0),
                    NsRange::NONE,
                );
            }
            #[cfg(feature = "surface")]
            if let Some(instance) = &instance {
                let mut gpu = crate::gpu::SurfaceLease::attach(
                    instance,
                    attached.surface_target(token).unwrap(),
                );
                let mut unavailable = false;
                for (stage, size) in [
                    (
                        "host-initial",
                        Size {
                            width: 231.,
                            height: 251.,
                        },
                    ),
                    (
                        "host-resize",
                        Size {
                            width: 217.,
                            height: 219.,
                        },
                    ),
                ] {
                    target.resize(size);
                    host.pump(Duration::from_millis(40));
                    attached.assert_ownership();
                    use crate::gpu::FrameOutcome;
                    let error = match gpu.try_frame(stage, round, false) {
                        Ok(FrameOutcome::Presented(metrics)) => {
                            assert_eq!(metrics.logical, size);
                            presented.set(presented.get() + 1);
                            continue;
                        }
                        Ok(FrameOutcome::ZeroExtent) => panic!("nonzero fixture skipped"),
                        Ok(FrameOutcome::Occluded) => "surface occluded".into(),
                        Err(error) => error,
                    };
                    let occlusion: usize = unsafe { send0(host.window, c"occlusionState") };
                    println!("host attachment round={round} replacement={replacement} stage={stage} window_occlusion={occlusion:#x}: {error}; presentation BLOCKED");
                    blocked.set(blocked.get() + 1);
                    unavailable = true;
                    break; // no retry masking occlusion or surface failure
                }
                // Zero backing is a real NSView size, independent of drawable
                // availability. It must not configure, acquire or present.
                let counters = (gpu.frames, gpu.configurations);
                target.resize(Size {
                    width: 0.,
                    height: 0.,
                });
                assert_eq!(
                    gpu.try_frame("host-zero", round, false),
                    Ok(crate::gpu::FrameOutcome::ZeroExtent)
                );
                assert_eq!((gpu.frames, gpu.configurations), counters);
                target.resize(Size {
                    width: 217.,
                    height: 219.,
                });
                attached.assert_ownership();
                // Revoke while an existing surface lease is still alive. No
                // old frame may configure/acquire, even with no replacement yet.
                attached.receiver.as_ref().unwrap().finish(false);
                assert_eq!(
                    gpu.try_frame("host-revoked", round, false),
                    Err("stale surface session: StaleSession".into())
                );
                assert_eq!((gpu.frames, gpu.configurations), counters);
                println!("host attachment: zero-size skip and revoked live-surface rejection passed; frame/configuration counters unchanged");
                drop(gpu); // surface/queue/device before native receiver detach
                println!(
                    "host attachment GPU lease ended before receiver; unavailable={unavailable}"
                );
            }
            // Host geometry is independent of renderer requests and survives
            // detach. One live native resize also runs in standard-library mode.
            target.resize(Size {
                width: 217.,
                height: 219.,
            });
            if editor.borrow().check(token).is_ok() {
                attached.assert_ownership();
            }
            retired = Some(Retired::hold(view));
            // A host focus handoff must not be overwritten on alternate turns.
            let restore_owned = replacement % 2 == 0;
            if !restore_owned {
                unsafe {
                    assert_ne!(
                        send1::<_, Bool>(host.window, c"makeFirstResponder:", responder),
                        boolean(false)
                    );
                }
            }
            attached.dispose();
            attached.dispose();
            assert_eq!(attached.check(token), Err(Error::Detached));
            assert_eq!(attached.focus(token), Err(Error::Detached));
            #[cfg(feature = "surface")]
            assert!(matches!(
                attached.surface_target(token),
                Err(Error::Detached)
            ));
            assert_eq!(
                unsafe { send0::<Id>(host.window, c"firstResponder") },
                responder
            );
            assert_eq!(
                editor.borrow().snapshot.text,
                "host😀漢😀",
                "detach did not cancel composition"
            );
            retired.as_ref().unwrap().stale_commit();
            assert_eq!(editor.borrow().snapshot.text, "host😀漢😀");
            assert_eq!(
                unsafe { rect(target.view, c"frame").size },
                Size {
                    width: 217.,
                    height: 219.
                }
            );
            host.pump(Duration::from_millis(20));
            assert_eq!(a.state(), a_state);
            assert_eq!(b.state(), b_state);
            assert!(!evidence.failed.get());
            old = Some(token);
            println!("host attachment round={round} replacement={replacement} session={token:?}: host child/chrome/menu identities, native hit/input, cancellation, stale render/input and idempotent detach passed");
        }
        drop(retired);
        drop(editor);
        assert!(
            weak.upgrade().is_none(),
            "native receiver retained Rust editor"
        );
        drop(b);
        drop(a);
        assert_eq!(host.state(), original);
        assert_eq!(unsafe { WindowState::read(host.window) }, window);
        println!("host attachment round={round}: host views removed by host only; editor released");
    }
    // A real second window checks the non-nil wrong-window branch. This runs
    // after every presentation attempt, so it cannot occlude those attempts.
    // Reparenting is a host fixture operation performed with no live lease.
    {
        let foreign = host.additional_window();
        let target = HostView::new(&host, 11.);
        let editor = Rc::new(RefCell::new(Editor::new().unwrap()));
        let evidence = Rc::new(Evidence::default());
        unsafe {
            let parent: Id = send0(foreign.window, c"contentView");
            send1::<_, ()>(parent, c"addSubview:", target.view);
            assert_eq!(send0::<Id>(target.view, c"window"), foreign.window);
        }
        assert!(matches!(
            Attachment::attach(&target, &editor, &evidence, 1),
            Err(Error::WindowMismatch)
        ));
        unsafe {
            send1::<_, ()>(original.content, c"addSubview:", target.view);
        }
        drop(target);
        drop(foreign);
        assert_eq!(host.state(), original);
        println!("host attachment: real foreign-window target rejected before native attachment");
    }
    #[cfg(feature = "surface")]
    drop(instance);
    drop(host);
    let (presented, blocked) = (presented.get(), blocked.get());
    if !surface {
        // also keeps the counters meaningful in native-only builds
        assert_eq!((presented, blocked), (0, 0));
    }
    println!("host attachment: 3 host-view lifetimes / 9 attachments passed; presented={presented} blocked={blocked}; bounded host pump, no physical-input/Retina/production-loop claim");
    !surface || (presented == 18 && blocked == 0)
}
