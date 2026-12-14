//! Two independent connections let the input method finish its roundtrip
//! while an old Done is still waiting in the application's socket.

use std::{collections::VecDeque, error::Error, os::fd::AsFd};

use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalList, GlobalListContents},
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_registry::WlRegistry,
        wl_seat::WlSeat,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
    Connection, Dispatch, EventQueue, QueueHandle,
};
use wayland_protocols::{
    wp::text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3,
        zwp_text_input_v3::{self, ZwpTextInputV3},
    },
    xdg::shell::client::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::XdgToplevel,
        xdg_wm_base::{self, XdgWmBase},
    },
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2,
    zwp_input_method_v2::{self, ZwpInputMethodV2},
};

use crate::fence::{
    Batch, Fence,
    Field::{self, A, B},
    Outcome,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct Probe {
    surface: WlSurface,
    fence: Fence<ZwpTextInputV3>,
    queued: VecDeque<Batch>,
    method: ZwpInputMethodV2,
    active: bool,
    surrounding: String,
    method_serial: u32,
}

impl Dispatch<ZwpTextInputV3, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::Event;
        match event {
            Event::Enter { surface } => {
                let target = surface == state.surface;
                state.fence.enter(target);
                println!("enter target={target}");
            }
            Event::Leave { .. } => {
                state.fence.leave();
                println!("leave");
            }
            _ => {
                if let Some(batch) = state.fence.receive(event) {
                    state.queued.push_back(batch);
                }
            }
        }
    }
}

impl Dispatch<ZwpInputMethodV2, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_input_method_v2::Event;
        match event {
            Event::Activate => {
                state.active = true;
                state.surrounding.clear();
            }
            Event::Deactivate => state.active = false,
            Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => {
                // Every scripted edit leaves a collapsed caret at the end.
                assert_eq!(cursor as usize, text.len());
                assert_eq!(anchor, cursor);
                state.surrounding = text;
            }
            Event::Done => {
                state.method_serial = state.method_serial.wrapping_add(1);
                println!(
                    "method done {} active={}",
                    state.method_serial, state.active
                );
            }
            Event::Unavailable => panic!("input method unavailable, use a private compositor"),
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Probe {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Probe: ignore WlSeat);
delegate_noop!(Probe: WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore WlShm);
delegate_noop!(Probe: WlShmPool);
delegate_noop!(Probe: ignore WlBuffer);
delegate_noop!(Probe: ignore XdgToplevel);
delegate_noop!(Probe: ZwpTextInputManagerV3);
delegate_noop!(Probe: ZwpInputMethodManagerV2);

impl Dispatch<XdgWmBase, ()> for Probe {
    fn event(
        _: &mut Self,
        wm: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, (WlSurface, WlBuffer)> for Probe {
    fn event(
        _: &mut Self,
        xdg: &XdgSurface,
        event: xdg_surface::Event,
        (surface, buffer): &(WlSurface, WlBuffer),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            surface.attach(Some(buffer), 0, 0);
            surface.commit();
        }
    }
}

struct Window {
    surface: WlSurface,
    xdg: XdgSurface,
    top: XdgToplevel,
}

impl Window {
    fn open(globals: &GlobalList, qh: &QueueHandle<Probe>) -> Result<Self> {
        let compositor: WlCompositor = globals.bind(qh, 1..=1, ())?;
        let wm: XdgWmBase = globals.bind(qh, 1..=1, ())?;
        let shm: WlShm = globals.bind(qh, 1..=1, ())?;
        let file = tempfile::tempfile()?;
        file.set_len(128 * 64 * 4)?;
        let pool = shm.create_pool(file.as_fd(), 128 * 64 * 4, qh, ());
        let buffer = pool.create_buffer(0, 128, 64, 128 * 4, Format::Xrgb8888, qh, ());
        pool.destroy();
        let surface = compositor.create_surface(qh, ());
        let xdg = wm.get_xdg_surface(&surface, qh, (surface.clone(), buffer));
        let top = xdg.get_toplevel(qh, ());
        top.set_title("Mikui IME probe".into());
        surface.commit();
        Ok(Self { surface, xdg, top })
    }

    fn close(self) {
        self.top.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

struct Fixture {
    ui: EventQueue<Probe>,
    ime: EventQueue<Probe>,
    probe: Probe,
}

impl Fixture {
    fn sync(&mut self) -> Result<()> {
        self.ui.roundtrip(&mut self.probe)?;
        self.ime.roundtrip(&mut self.probe)?;
        Ok(())
    }

    fn wait_for_surface(&mut self, target: bool) -> Result<()> {
        // Allow the initial configure, buffer commit and focus notifications.
        for _ in 0..8 {
            self.sync()?;
            if self.probe.fence.entered() == target {
                return Ok(());
            }
        }
        Err("compositor did not transfer text-input focus".into())
    }

    fn focus(&mut self, field: Option<Field>) -> Result<()> {
        assert!(self.probe.fence.entered());
        assert!(self.probe.fence.focus(field));
        self.sync()?;
        assert_eq!(self.probe.active, field.is_some());
        Ok(())
    }

    fn submit(&mut self, text: &str) -> Result<()> {
        assert!(self.probe.active);
        self.probe.method.commit_string(text.into());
        self.commit_method()
    }

    fn commit_method(&mut self) -> Result<()> {
        self.probe.method.commit(self.probe.method_serial);
        self.ime.roundtrip(&mut self.probe)?;
        Ok(())
    }

    fn deliver(&mut self, expected: Outcome) {
        let batch = self
            .probe
            .queued
            .pop_front()
            .expect("missing compositor Done");
        let actual = self.probe.fence.apply(batch);
        println!("UI {actual:?}");
        assert_eq!(actual, expected);
    }

    fn transfer(&mut self, via_none: bool) -> Result<()> {
        println!("transfer via_none={via_none}");
        self.focus(Some(A))?;
        let before = self.probe.fence.field(B).clone();
        if via_none {
            // This A commit is indistinguishable from the next fresh B commit.
            self.submit("新")?;
            // Complete the batch before retirement, apply it after re-enable.
            self.sync()?;
            self.focus(None)?;
        } else {
            self.probe.method.set_preedit_string("旧".into(), 0, 3);
            self.probe.method.delete_surrounding_text(1, 0);
            self.submit("old")?;
        }
        // In the direct case even the Done callback runs after the transfer.
        self.focus(Some(B))?;
        let stale = self.probe.queued.front().expect("missing stale input");
        let control = stale.unfenced(before.clone());
        println!("without provenance B={:?}", control.text());
        assert_eq!(control.text(), if via_none { "B新新" } else { "old旧" });
        assert_eq!(control.is_composing(), !via_none);
        self.deliver(Outcome::Retired);
        assert_eq!(self.probe.fence.field(A).text(), "A");
        assert_eq!(self.probe.fence.field(B), &before);
        self.submit("新")?;
        self.sync()?;
        self.deliver(Outcome::Applied);
        assert_eq!(
            self.probe.fence.field(B).text(),
            format!("{}新", before.text())
        );
        self.sync()?;
        assert!(self.probe.queued.is_empty());
        Ok(())
    }

    fn rejected_delete(&mut self, delayed: bool) -> Result<()> {
        println!("rejected matching delete delayed={delayed}");
        self.submit("🙂")?;
        if delayed {
            // Advance the serial while the emoji Done is still unread.
            self.probe.fence.move_cursor(60);
        }
        self.sync()?;
        let before = self.probe.method_serial;
        assert_eq!(self.probe.surrounding, "A");
        self.probe.method.delete_surrounding_text(1, 0);
        self.commit_method()?;
        self.sync()?;
        self.deliver(Outcome::Applied);
        assert_eq!(self.probe.fence.field(A).text(), "A🙂");
        self.probe.fence.move_cursor(72);
        self.sync()?;
        assert_eq!(self.probe.method_serial, before);
        assert_eq!(self.probe.surrounding, "A");

        self.deliver(Outcome::Invalid);
        assert_eq!(self.probe.fence.field(A).text(), "A🙂");
        self.sync()?;
        assert_eq!(self.probe.method_serial, before + 1);
        assert_eq!(self.probe.surrounding, "A🙂");
        self.probe.fence.move_cursor(84);
        self.sync()?;
        assert_eq!(self.probe.method_serial, before + 2);

        // Restore A using the full emoji now advertised to the method.
        self.probe.method.delete_surrounding_text(4, 0);
        self.commit_method()?;
        self.sync()?;
        self.deliver(Outcome::Applied);
        self.sync()?;
        assert_eq!(self.probe.surrounding, "A");
        Ok(())
    }
}

pub fn run() -> Result<()> {
    if std::env::args().nth(1).as_deref() != Some("--headless") {
        return Err(
            "run with --headless on a private compositor with no other input method".into(),
        );
    }
    let (registry, _) = registry_queue_init::<Probe>(&Connection::connect_to_env()?)?;
    let mut count = 0;
    for global in registry.contents().clone_list() {
        if global.interface == "wl_seat" {
            println!("seat global {}", global.name);
            run_seat(global.name)?;
            count += 1;
        }
    }
    if count == 0 {
        return Err("no Wayland seat".into());
    }
    println!("Wayland IME probe passed on {count} seat(s)");
    Ok(())
}

fn run_seat(name: u32) -> Result<()> {
    let (globals, ui) = registry_queue_init(&Connection::connect_to_env()?)?;
    let (im_globals, ime) = registry_queue_init(&Connection::connect_to_env()?)?;
    let qh = ui.handle();
    let im_qh = ime.handle();
    let manager: ZwpInputMethodManagerV2 = im_globals.bind(&im_qh, 1..=1, ())?;
    let im_seat = im_globals.registry().bind(name, 1, &im_qh, ());
    let method = manager.get_input_method(&im_seat, &im_qh, ());
    let manager: ZwpTextInputManagerV3 = globals.bind(&qh, 1..=1, ())?;
    let seat = globals.registry().bind(name, 1, &qh, ());
    let input = manager.get_text_input(&seat, &qh, ());
    let window = Window::open(&globals, &qh)?;
    let probe = Probe {
        surface: window.surface.clone(),
        fence: Fence::new(input.clone()),
        queued: VecDeque::new(),
        method,
        active: false,
        surrounding: String::new(),
        method_serial: 0,
    };
    let mut fixture = Fixture { ui, ime, probe };
    fixture.ime.roundtrip(&mut fixture.probe)?;
    fixture.wait_for_surface(true)?;
    fixture.transfer(false)?;
    fixture.transfer(true)?;

    println!("same-session delayed Done");
    // Both batches have the same serial. Applying the first changes the
    // surrounding text, then the cursor rectangle also moves before delivery.
    fixture.submit("+")?;
    fixture.sync()?;
    fixture.submit("!")?;
    fixture.deliver(Outcome::Applied);
    fixture.probe.fence.move_cursor(24);
    fixture.sync()?;
    // Done is queued, but the UI has not applied it. No intermediate
    // rectangle or surrounding text may reach the input method.
    let before = fixture.probe.method_serial;
    fixture.probe.fence.move_cursor(36);
    fixture.sync()?;
    assert_eq!(fixture.probe.method_serial, before);
    fixture.deliver(Outcome::Applied);
    assert_eq!(fixture.probe.fence.field(B).text(), "B新新+!");
    fixture.sync()?;
    assert_eq!(fixture.probe.surrounding, "B新新+");
    fixture.submit("?")?;
    fixture.submit(".")?;
    fixture.sync()?;
    fixture.deliver(Outcome::Applied);
    fixture.probe.fence.move_cursor(48);
    fixture.sync()?;
    assert_eq!(fixture.probe.method_serial, before);
    assert_eq!(fixture.probe.surrounding, "B新新+");
    fixture.deliver(Outcome::Applied);
    fixture.sync()?;
    assert_eq!(fixture.probe.method_serial, before + 1);
    assert_eq!(fixture.probe.surrounding, "B新新+!?.");

    println!("leave and reenter");
    fixture.submit("late")?;
    fixture.sync()?;
    let other = Window::open(&globals, &qh)?;
    fixture.wait_for_surface(false)?;
    other.close();
    fixture.wait_for_surface(true)?;
    fixture.focus(Some(B))?;
    fixture.deliver(Outcome::Retired);
    fixture.submit("🙂")?;
    fixture.sync()?;
    fixture.deliver(Outcome::Applied);
    assert_eq!(fixture.probe.fence.field(B).text(), "B新新+!?.🙂");
    fixture.sync()?;

    println!("atomic delete, commit and preedit");
    fixture.probe.method.set_preedit_string("文".into(), 0, 3);
    fixture.probe.method.delete_surrounding_text(4, 0);
    fixture.submit("中")?;
    fixture.sync()?;
    fixture.deliver(Outcome::Applied);
    fixture.sync()?;
    assert_eq!(fixture.probe.fence.field(B).text(), "B新新+!?.中文");
    assert_eq!(fixture.probe.surrounding, "B新新+!?.中");
    fixture.focus(None)?;
    assert_eq!(fixture.probe.fence.field(B).text(), "B新新+!?.中");

    fixture.focus(Some(A))?;
    fixture.rejected_delete(true)?;
    fixture.rejected_delete(false)?;

    println!("bounded surrounding text on update and re-enable");
    let chunk = "🙂".repeat(500);
    for _ in 0..2 {
        fixture.submit(&chunk)?;
        fixture.sync()?;
        fixture.deliver(Outcome::Applied);
        fixture.sync()?;
    }
    let full = format!("A{chunk}{chunk}");
    assert_eq!(fixture.probe.fence.field(A).text(), full);
    assert_eq!(fixture.probe.surrounding, &full[1..]);
    fixture.focus(None)?;
    fixture.focus(Some(A))?;
    assert_eq!(fixture.probe.surrounding, &full[1..]);
    fixture.focus(None)?;
    assert!(fixture.probe.queued.is_empty());
    input.destroy();
    fixture.probe.method.destroy();
    window.close();
    fixture.sync()?;
    Ok(())
}
