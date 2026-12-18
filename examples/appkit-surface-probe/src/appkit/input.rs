use super::{boolean, send0, send1, Bool, Host, MainThread, Pool};
use std::time::Duration;

pub(crate) fn run() {
    let main = MainThread::acquire();
    let _pool = Pool::new(&main);
    let host = Host::new(&main, false);
    unsafe {
        send1::<_, ()>(host.window, c"setAcceptsMouseMovedEvents:", boolean(true));
    }

    let mut input = host.owner.input_session();
    input.focus_lost();
    let mut focused = false;
    println!("Move, click, scroll or type in the window. Close it to quit.");
    while !host.owner.is_closed() {
        host.pump_with_events(Duration::from_millis(20), |event| {
            let key_window =
                unsafe { send0::<Bool>(host.window, c"isKeyWindow") } != boolean(false);
            if key_window != focused {
                focused = key_window;
                if focused {
                    input.focus_gained();
                } else {
                    input.focus_lost();
                }
            }

            // This host logs synchronously, then the pump dispatches the
            // original event. Hosts that queue snapshots call accepts at
            // delivery or use mikui_graphics's AppKitInputRouter.
            if let Some(snapshot) = unsafe { input.snapshot(event) } {
                println!("{snapshot:?}");
            }
        });
    }
}
