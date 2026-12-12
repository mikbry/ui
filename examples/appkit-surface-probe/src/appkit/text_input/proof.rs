//! Explicit main-thread native acceptance fixture; never run by model tests.
use super::*;

pub(crate) fn run() {
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let host = Host::new(&main, false);
    let original = host.state();
    for round in 1..=3 {
        let _turn = Pool::new(&main);
        let editor = Rc::new(RefCell::new(Editor::new().unwrap()));
        let evidence = Rc::new(Evidence::default());
        let weak = Rc::downgrade(&editor);
        let a = editor
            .borrow_mut()
            .begin(10, "a😀中", NsRange::new(1, 2))
            .unwrap();
        let first = ReceiverLease::new(&host, &editor, &evidence, a);
        first.focus();
        unsafe {
            assert_eq!(send0::<Id>(first.context, c"client"), first.view);
            assert_eq!(send0::<Id>(first.view, c"inputContext"), first.context);
            first.mark(string("拼音😀"), NsRange::new(2, 2), NsRange::NONE);
            assert_eq!(
                send0::<NsRange>(first.view, c"markedRange"),
                NsRange::new(1, 4)
            );
            assert_eq!(
                send0::<NsRange>(first.view, c"selectedRange"),
                NsRange::new(3, 2)
            );
            assert!(send0::<Bool>(first.view, c"hasMarkedText") != boolean(false));
            let read: unsafe extern "C" fn(Id, Sel, NsRange, *mut NsRange) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let mut actual = NsRange::NONE;
            let value = read(
                first.view,
                sel_registerName(c"attributedSubstringForProposedRange:actualRange:".as_ptr()),
                NsRange::new(1, 4),
                &mut actual,
            );
            assert_eq!(actual, NsRange::new(1, 4));
            assert_eq!(read_string(value).unwrap(), "拼音😀");
            assert!(read(
                first.view,
                sel_registerName(c"attributedSubstringForProposedRange:actualRange:".as_ptr()),
                NsRange::new(4, 1),
                &mut actual
            )
            .is_null());
            assert_eq!(actual, NsRange::NONE);
            assert!(!read(
                first.view,
                sel_registerName(c"attributedSubstringForProposedRange:actualRange:".as_ptr()),
                NsRange::new(1, 0),
                ptr::null_mut()
            )
            .is_null());
            let before = editor.borrow().snapshot.clone();
            first.mark(string("x"), NsRange::new(2, 0), NsRange::NONE);
            first.insert(string("x"), NsRange::new(4, 1));
            assert_eq!(editor.borrow().snapshot, before);
            assert_eq!(
                &editor.borrow().rejected[..],
                &[Reject::InvalidRange, Reject::InvalidRange]
            );
            assert_eq!(read_string(string("x\0😀")).unwrap(), "x\0😀");
            first.insert(ptr::null_mut(), NsRange::NONE);
            assert_eq!(editor.borrow().rejected.last(), Some(&Reject::InvalidText));
            // NSString can contain isolated UTF-16 surrogates; reject rather
            // than silently substituting a replacement character.
            let make: unsafe extern "C" fn(Id, Sel, *const u16, usize) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            let malformed = make(
                class(c"NSString"),
                sel_registerName(c"stringWithCharacters:length:".as_ptr()),
                [0xD800_u16].as_ptr(),
                1,
            );
            assert!(!malformed.is_null());
            assert_eq!(send0::<usize>(malformed, c"length"), 1);
            first.insert(malformed, NsRange::NONE);
            assert_eq!(editor.borrow().rejected.last(), Some(&Reject::InvalidText));
            assert_eq!(editor.borrow().snapshot, before);
            // Native attributed input commits, replacing the whole marked span.
            let attributed: Id = send1(
                send0::<Id>(class(c"NSAttributedString"), c"alloc"),
                c"initWithString:",
                string("漢😀"),
            );
            first.mark(attributed, NsRange::new(3, 0), NsRange::NONE);
            assert_eq!(
                send0::<NsRange>(first.view, c"markedRange"),
                NsRange::new(1, 3)
            );
            first.insert(attributed, NsRange::NONE);
            send0::<()>(attributed, c"release");
            assert_eq!(editor.borrow().snapshot.text, "a漢😀中");
            assert_eq!(send0::<NsRange>(first.view, c"markedRange"), NsRange::NONE);
            assert_eq!(
                editor.borrow().events.last().unwrap().kind,
                text::Kind::Commit
            );
            let stamp = editor.borrow().stamp(a).unwrap();
            first.update(stamp, "a漢😀中", NsRange::new(4, 0)).unwrap();
            assert_eq!(
                first.update(stamp, "bad", NsRange::new(0, 0)),
                Err(Reject::StaleRevision)
            );
            // Candidate coordinates are screen POINTS. A flipped child uses
            // native conversion; backingScaleFactor is deliberately not applied.
            let range = NsRange::new(4, 0);
            let candidate = first.candidate(range, &mut actual);
            assert_eq!(actual, range);
            assert_eq!(candidate.size, first.receiver.caret.get().size);
            let in_window = screen_rect(host.window, c"convertRectFromScreen:", candidate);
            let local = convert(
                first.view,
                c"convertRect:fromView:",
                in_window,
                ptr::null_mut(),
            );
            assert_eq!(local, first.receiver.caret.get());
            let query: unsafe extern "C" fn(Id, Sel, Point) -> usize =
                std::mem::transmute(objc_msgSend as *const ());
            assert_eq!(
                query(
                    first.view,
                    sel_registerName(c"characterIndexForPoint:".as_ptr()),
                    Point {
                        x: candidate.origin.x + 1.0,
                        y: candidate.origin.y + 1.0
                    }
                ),
                4
            );
            assert_eq!(
                query(
                    first.view,
                    sel_registerName(c"characterIndexForPoint:".as_ptr()),
                    Point { x: -1e6, y: -1e6 }
                ),
                text::NOT_FOUND
            );
            let old_origin = candidate.origin;
            send1::<_, ()>(
                host.window,
                c"setFrameOrigin:",
                Point {
                    x: 170.0 + round as f64 * 20.0,
                    y: 190.0 + round as f64 * 20.0,
                },
            );
            host.resize(Size {
                width: 641.0,
                height: 389.0,
            });
            send0::<()>(first.context, c"invalidateCharacterCoordinates");
            let moved = first.candidate(range, ptr::null_mut());
            assert_ne!(old_origin, moved.origin);
            assert_eq!(
                convert(
                    first.view,
                    c"convertRect:fromView:",
                    screen_rect(host.window, c"convertRectFromScreen:", moved),
                    ptr::null_mut()
                ),
                first.receiver.caret.get()
            );
            assert_eq!(
                first.candidate(NsRange::new(3, 0), &mut actual),
                Rect::default()
            );
            assert_eq!(actual, NsRange::NONE);
            println!("text_probe round {round}: UTF-16 emoji/CJK ranges, native marked/selected/substrings and attributed commit passed; candidate={moved:?}, measured scale={}", send0::<f64>(host.window, c"backingScaleFactor"));
            first.mark(string("かな"), NsRange::new(2, 0), NsRange::NONE);
            first.mark(string(""), NsRange::new(0, 0), NsRange::NONE);
            assert!(send0::<Bool>(first.view, c"hasMarkedText") != boolean(false));
            // A -> none revokes in actual resignFirstResponder before discard.
            assert!(
                send1::<_, Bool>(
                    host.window,
                    c"makeFirstResponder:",
                    ptr::null_mut::<c_void>()
                ) != boolean(false)
            );
            assert_eq!(editor.borrow().snapshot.text, "a漢😀中");
            assert_eq!(editor.borrow().check(a), Err(Reject::StaleSession));
            assert_eq!(editor.borrow().selected(), NsRange::new(4, 0));
        }
        let b = editor
            .borrow_mut()
            .begin(20, "B", NsRange::new(1, 0))
            .unwrap();
        let second = ReceiverLease::new(&host, &editor, &evidence, b);
        second.focus();
        assert_eq!(
            first.update(
                Stamp {
                    session: a,
                    revision: 0
                },
                "stale snapshot",
                NsRange::new(0, 0)
            ),
            Err(Reject::StaleSession)
        );
        unsafe {
            first.insert(string("late-A"), NsRange::NONE);
            first.mark(string("late-A"), NsRange::new(0, 0), NsRange::NONE);
            send0::<()>(first.view, c"unmarkText");
            assert_eq!(
                send0::<NsRange>(first.view, c"selectedRange"),
                NsRange::NONE
            );
            assert_eq!(editor.borrow().snapshot.text, "B");
            assert!(editor
                .borrow()
                .rejected
                .ends_with(&[Reject::StaleSession; 3]));
            second.insert(string("😀"), NsRange::NONE); // commit-only, no preedit
            assert_eq!(editor.borrow().snapshot.text, "B😀");
            second.insert(string("中"), NsRange::new(1, 2));
            assert_eq!(editor.borrow().snapshot.text, "B中");
            second.insert(string("😀"), NsRange::new(1, 1));
            assert_eq!(editor.borrow().snapshot.text, "B😀");
            second.mark(string("日本"), NsRange::new(2, 0), NsRange::NONE);
            send0::<()>(second.view, c"unmarkText");
            let count = editor.borrow().events.len();
            send0::<()>(second.view, c"unmarkText");
            assert_eq!(editor.borrow().events.len(), count);
            assert_eq!(editor.borrow().snapshot.text, "B😀日本");
            second.mark(string("pending-B"), NsRange::new(9, 0), NsRange::NONE);
        }
        let again = editor
            .borrow_mut()
            .begin(10, "A", NsRange::new(1, 0))
            .unwrap();
        assert_ne!(again, a);
        {
            let e = editor.borrow();
            let cancelled = e.events.last().unwrap();
            assert_eq!(cancelled.kind, text::Kind::Cancel);
            assert_eq!(cancelled.stamp.session, b);
            assert_eq!(cancelled.snapshot.text, "B😀日本");
        }
        let third = ReceiverLease::new(&host, &editor, &evidence, again);
        third.focus();
        unsafe {
            second.insert(string("late-B"), NsRange::NONE);
            third.mark(string("中"), NsRange::new(1, 0), NsRange::NONE);
            // Explicit finish-commit belongs to the old owner, exactly once.
            third.finish(true);
            assert_eq!(editor.borrow().snapshot.text, "A中");
            assert_eq!(editor.borrow().events.last().unwrap().stamp.session, again);
            assert_eq!(
                editor.borrow().events.last().unwrap().kind,
                text::Kind::Commit
            );
            let count = editor.borrow().events.len();
            send0::<()>(third.view, c"unmarkText");
            assert_eq!(editor.borrow().events.len(), count);
        }
        let last = editor
            .borrow_mut()
            .begin(30, "end", NsRange::new(3, 0))
            .unwrap();
        let fourth = ReceiverLease::new(&host, &editor, &evidence, last);
        fourth.focus();
        unsafe {
            let make: unsafe extern "C" fn(
                Id,
                Sel,
                usize,
                Point,
                usize,
                f64,
                isize,
                Id,
                Id,
                Id,
                Bool,
                u16,
            ) -> Id = std::mem::transmute(objc_msgSend as *const ());
            let event = make(class(c"NSEvent"), sel_registerName(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:".as_ptr()),
                10, Point::default(), 1 << 20, 0.0, send0(host.window, c"windowNumber"), ptr::null_mut(), string("x"), string("x"), boolean(false), 7);
            assert!(!event.is_null());
            send1::<_, ()>(fourth.view, c"keyDown:", event);
            assert_eq!(
                editor.borrow().snapshot.text,
                "end",
                "Command key inserted text"
            );
            fourth.mark(string("未確定"), NsRange::new(3, 0), NsRange::NONE);
            send1::<_, ()>(
                fourth.view,
                c"doCommandBySelector:",
                sel_registerName(c"cancelOperation:".as_ptr()),
            );
            assert_eq!(editor.borrow().snapshot.text, "end");
            assert_eq!(evidence.commands.get(), 1);
        }
        let final_session = editor
            .borrow_mut()
            .begin(30, "detach", NsRange::new(6, 0))
            .unwrap();
        let fifth = ReceiverLease::new(&host, &editor, &evidence, final_session);
        fifth.focus();
        unsafe {
            fifth.mark(string("未確定"), NsRange::new(3, 0), NsRange::NONE);
            editor.borrow_mut().close(); // revoke before context release and detach
            assert_eq!(editor.borrow().snapshot.text, "detach");
            fifth.insert(string("after-close"), NsRange::NONE);
            assert_eq!(editor.borrow().rejected.last(), Some(&Reject::Closed));
            // Retain a native receiver beyond its Rust lease to prove tombstoned
            // callbacks safely return defaults after context/state teardown.
            send0::<Id>(fifth.view, c"retain");
        }
        let retired = fifth.view;
        drop(fifth);
        drop(fourth);
        drop(third);
        drop(second);
        drop(first);
        assert_eq!(evidence.drops.get(), 5);
        assert!(
            !evidence.failed.get(),
            "Rust callback panic contained by boundary"
        );
        assert_eq!(host.state(), original);
        drop(editor);
        assert!(
            weak.upgrade().is_none(),
            "native receiver retained Rust session state"
        );
        unsafe {
            assert_eq!(send0::<NsRange>(retired, c"markedRange"), NsRange::NONE);
            send0::<()>(retired, c"unmarkText");
            send0::<()>(retired, c"release");
        }
        let calls = evidence.calls.get();
        host.pump(Duration::from_millis(30));
        assert_eq!(evidence.calls.get(), calls);
        assert_eq!(host.state(), original);
        println!("text_probe round {round}: A->none->B->A; immutable receiver generations; stale session/revision rejected; Command suppression; commit/cancel exactly once; five contexts/receivers released before host; post-detach turn quiet");
    }
    drop(host);
    println!("text_probe: PASS three bounded native lifetimes, arch={}; synthetic selector/responder proof only; physical keyboard/IME, human candidate appearance, Retina and physical Intel acceptance pending", std::env::consts::ARCH);
}
