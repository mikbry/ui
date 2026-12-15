//! IOHID on the AppKit run loop. gilrs-core 0.6.8 hides its receiver and
//! returns the same None for a failed open/removal as for an empty FIFO.
//! Own that FIFO here so focus changes can mark its tail synchronously.
use super::{Buffer, Button, Input, Queue, Sample};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;

type Object = *const c_void;
type Callback = unsafe extern "C" fn(Object, i32, Object, Object);

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOHIDManagerCreate(allocator: Object, options: u32) -> Object;
    fn IOHIDManagerSetDeviceMatchingMultiple(manager: Object, matches: Object);
    fn IOHIDManagerOpen(manager: Object, options: u32) -> i32;
    fn IOHIDManagerClose(manager: Object, options: u32) -> i32;
    fn IOHIDManagerScheduleWithRunLoop(manager: Object, run_loop: Object, mode: Object);
    fn IOHIDManagerUnscheduleFromRunLoop(manager: Object, run_loop: Object, mode: Object);
    fn IOHIDManagerRegisterDeviceMatchingCallback(manager: Object, callback: Callback, ctx: Object);
    fn IOHIDManagerRegisterDeviceRemovalCallback(manager: Object, callback: Callback, ctx: Object);
    fn IOHIDManagerRegisterInputValueCallback(manager: Object, callback: Callback, ctx: Object);
    fn IOHIDValueGetElement(value: Object) -> Object;
    fn IOHIDValueGetIntegerValue(value: Object) -> isize;
    fn IOHIDValueGetTimeStamp(value: Object) -> u64;
    fn IOHIDElementGetUsagePage(element: Object) -> u32;
    fn IOHIDElementGetUsage(element: Object) -> u32;
    fn IOHIDElementGetLogicalMin(element: Object) -> isize;
    fn IOHIDElementGetLogicalMax(element: Object) -> isize;
    fn IOHIDElementIsRelative(element: Object) -> u8;
    fn mach_absolute_time() -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: Object;
    fn CFRunLoopGetCurrent() -> Object;
    fn CFRunLoopGetMain() -> Object;
    fn CFDataCreate(allocator: Object, bytes: *const u8, len: isize) -> Object;
    fn CFPropertyListCreateWithData(
        allocator: Object,
        data: Object,
        options: usize,
        format: Object,
        error: Object,
    ) -> Object;
    fn CFRelease(object: Object);
}

// Same Generic Desktop usages as the pinned macOS backend. Never register
// an unrestricted matcher, even if the property list cannot be constructed.
const MATCHES: &[u8] = br#"<plist version="1.0"><array>
<dict><key>DeviceUsagePage</key><integer>1</integer><key>DeviceUsage</key><integer>4</integer></dict>
<dict><key>DeviceUsagePage</key><integer>1</integer><key>DeviceUsage</key><integer>5</integer></dict>
<dict><key>DeviceUsagePage</key><integer>1</integer><key>DeviceUsage</key><integer>8</integer></dict>
</array></plist>"#;

pub(super) fn now() -> u64 {
    // SAFETY: IOHIDValueGetTimeStamp uses OS AbsoluteTime (mach_time.h).
    unsafe { mach_absolute_time() }
}

pub(in crate::appkit) struct Source {
    manager: Object,
    _queue: Queue,
}

// Returns a Create-rule reference, or null on allocation/parse failure.
unsafe fn property_list(xml: &[u8]) -> Object {
    let null = ptr::null();
    let data = CFDataCreate(null, xml.as_ptr(), xml.len() as isize);
    if data.is_null() {
        return null;
    }
    let list = CFPropertyListCreateWithData(null, data, 0, null, null);
    CFRelease(data);
    list
}

impl Source {
    pub(super) fn new(queue: Queue) -> Option<Self> {
        // SAFETY: Called on process main. The Rc allocation stays stable
        // through unscheduling and close. All callbacks run on this loop.
        unsafe {
            assert_eq!(CFRunLoopGetCurrent(), CFRunLoopGetMain());
            let matches = property_list(MATCHES);
            if matches.is_null() {
                return None;
            }
            let manager = IOHIDManagerCreate(ptr::null(), 0);
            if !manager.is_null() {
                IOHIDManagerSetDeviceMatchingMultiple(manager, matches);
            }
            CFRelease(matches);
            if manager.is_null() {
                return None;
            }
            if IOHIDManagerOpen(manager, 0) != 0 {
                CFRelease(manager);
                return None;
            }
            let ctx = Rc::as_ptr(&queue).cast();
            IOHIDManagerRegisterDeviceMatchingCallback(manager, connected, ctx);
            IOHIDManagerRegisterDeviceRemovalCallback(manager, disconnected, ctx);
            IOHIDManagerRegisterInputValueCallback(manager, value, ctx);
            IOHIDManagerScheduleWithRunLoop(manager, CFRunLoopGetMain(), kCFRunLoopCommonModes);
            Some(Self {
                manager,
                _queue: queue,
            })
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: Source is !Send and owns the manager's create reference.
        unsafe {
            IOHIDManagerUnscheduleFromRunLoop(
                self.manager,
                CFRunLoopGetMain(),
                kCFRunLoopCommonModes,
            );
            IOHIDManagerClose(self.manager, 0);
            CFRelease(self.manager);
        }
    }
}

// SAFETY: Source owns the callback context. No queue borrow spans an
// AppKit call. Only numeric identities and copied values leave a callback.
unsafe fn push(ctx: Object, sample: Option<Sample>) {
    let queue = &*ctx.cast::<RefCell<Buffer>>();
    queue.borrow_mut().push(sample);
}

unsafe extern "C" fn connected(ctx: Object, result: i32, _: Object, device: Object) {
    push(
        ctx,
        (result == 0 && !device.is_null()).then_some(Sample {
            id: device as usize,
            input: Input::Connected,
            ticks: 0,
        }),
    );
}

unsafe extern "C" fn disconnected(ctx: Object, _: i32, _: Object, device: Object) {
    push(
        ctx,
        Some(Sample {
            id: device as usize,
            input: Input::Disconnected,
            ticks: 0,
        }),
    );
}

unsafe extern "C" fn value(ctx: Object, result: i32, device: Object, value: Object) {
    if result != 0 || device.is_null() || value.is_null() {
        push(ctx, None);
        return;
    }
    let element = IOHIDValueGetElement(value);
    if element.is_null() {
        push(ctx, None);
        return;
    }
    if IOHIDElementIsRelative(element) != 0 {
        return;
    }
    if let Some(input) = decode(
        IOHIDElementGetUsagePage(element),
        IOHIDElementGetUsage(element),
        IOHIDValueGetIntegerValue(value),
        IOHIDElementGetLogicalMin(element),
        IOHIDElementGetLogicalMax(element),
    ) {
        push(
            ctx,
            Some(Sample {
                // As in gilrs-core, the callback sender is the IOHIDDevice.
                id: device as usize,
                input,
                ticks: IOHIDValueGetTimeStamp(value),
            }),
        );
    }
}

fn decode(page: u32, usage: u32, value: isize, min: isize, max: isize) -> Option<Input> {
    use Button::*;
    let button = match (page, usage) {
        // gilrs-core packs macOS native codes as usage page and usage.
        (9, _) => [Start, East, South, DPadUp, DPadDown]
            .into_iter()
            .find(|b| {
                b.to_nec()
                    .is_some_and(|code| code.into_u32() == (page << 16 | usage))
            })?,
        (1, 0x3d) => Start,
        (1, 0x90) => DPadUp,
        (1, 0x91) => DPadDown,
        // Generic Desktop Y increases downwards.
        (1, 0x31) if max > min && (min..=max).contains(&value) => {
            let fraction = (value as f64 - min as f64) / (max as f64 - min as f64);
            return Some(Input::Stick((1.0 - 2.0 * fraction) as f32));
        }
        // Hats start at up and advance clockwise. Out of range is neutral.
        (1, 0x39) => {
            let direction = match max.checked_sub(min)? {
                3 => value.checked_sub(min)?.checked_mul(2)?,
                7 => value.checked_sub(min)?,
                _ => return None,
            };
            return Some(Input::Hat(match direction {
                0 | 1 | 7 => 1.0,
                3..=5 => -1.0,
                _ => 0.0,
            }));
        }
        _ => return None,
    };
    Some(if value == 0 {
        Input::Release(button)
    } else {
        Input::Press(button)
    })
}

#[cfg(test)]
mod tests {
    use super::super::CAPACITY;
    use super::*;
    use Input::*;

    #[test]
    fn lifecycle_callbacks_keep_device_identity_across_an_error() {
        let queue = Queue::default();
        let ctx = Rc::as_ptr(&queue).cast();
        let device = ptr::from_ref(&queue).cast();
        let null = ptr::null();
        // SAFETY: The queue owns the live context. These callbacks only
        // copy the opaque device identity and never dereference it.
        unsafe {
            connected(ctx, 0, null, device);
            connected(ctx, -1, null, null);
            value(ctx, -1, device, null);
            disconnected(ctx, 0, null, device);
        }
        let events = &mut queue.borrow_mut().pending;
        let first = events.pop_front().unwrap().unwrap();
        assert_eq!(first.input, Connected);
        assert!(events.pop_front().unwrap().is_none());
        assert!(events.pop_front().unwrap().is_none());
        let last = events.pop_front().unwrap().unwrap();
        assert_eq!(last.id, first.id);
        assert_eq!(last.input, Disconnected);
        assert!(events.is_empty());
    }

    #[test]
    fn native_menu_controls_follow_gilrs_codes_and_positive_up() {
        for button in [
            Button::Start,
            Button::East,
            Button::South,
            Button::DPadUp,
            Button::DPadDown,
        ] {
            let code = button.to_nec().unwrap().into_u32();
            let event = |value| decode(code >> 16, code & 0xffff, value, 0, 1);
            assert_eq!(event(1), Some(Press(button)));
            assert_eq!(event(0), Some(Release(button)));
        }
        assert_eq!(decode(1, 0x3d, 1, 0, 1), Some(Press(Button::Start)));
        assert_eq!(decode(1, 0x90, 1, 0, 1), Some(Press(Button::DPadUp)));
        assert_eq!(decode(1, 0x91, 0, 0, 1), Some(Release(Button::DPadDown)));
        assert_eq!(decode(1, 0x31, 0, 0, 255), Some(Stick(1.0)));
        assert_eq!(decode(1, 0x31, 255, 0, 255), Some(Stick(-1.0)));
        assert_eq!(decode(1, 0x31, 0, -127, 127), Some(Stick(0.0)));
        assert_eq!(decode(1, 0x31, 0, 0, 0), None);
        assert_eq!(decode(1, 0x30, 255, 0, 255), None);
        assert_eq!(decode(9, 5, 1, 0, 1), None);
        assert_eq!(decode(1, 0x39, 1, 1, 8), Some(Hat(1.0)));
        assert_eq!(decode(1, 0x39, 2, 0, 3), Some(Hat(-1.0)));
        assert_eq!(decode(1, 0x39, 8, 0, 7), Some(Hat(0.0)));
    }

    #[test]
    fn native_producer_bounds_sustained_overload() {
        let queue = Queue::default();
        let ctx = Rc::as_ptr(&queue).cast();
        // SAFETY: Same context and enqueue path as the real callbacks.
        unsafe {
            for _ in 0..1_000_001 {
                push(
                    ctx,
                    Some(Sample {
                        id: 1,
                        input: Press(Button::South),
                        ticks: 42,
                    }),
                );
            }
        }
        let buffer = queue.borrow();
        assert_eq!(buffer.pending.len(), CAPACITY);
        assert_eq!(buffer.pending.capacity(), CAPACITY);
        assert_eq!(buffer.remaining, CAPACITY);
    }
}
