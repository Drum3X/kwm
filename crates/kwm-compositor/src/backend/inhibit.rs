//! Asks the host compositor to pass every key to the kwm window while it has focus, so the
//! host's own shortcuts (Plasma's launcher on Alt+F1, Meta) reach the nested session.

use smithay::reexports::winit::{
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};
use smithay_client_toolkit::reexports::protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{
    zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
    zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::{Backend, ObjectId},
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat, wl_surface::WlSurface},
};

pub struct ShortcutInhibit {
    queue: EventQueue<Events>,
    _inhibitor: ZwpKeyboardShortcutsInhibitorV1,
}

pub struct Events;

impl ShortcutInhibit {
    pub fn new(window: &dyn Window) -> anyhow::Result<Option<Self>> {
        let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) = (
            window.display_handle()?.as_raw(),
            window.window_handle()?.as_raw(),
        ) else {
            return Ok(None);
        };
        // SAFETY: both pointers belong to winit's connection, which lives as long as the
        // window, and this object is dropped together with the window.
        let conn = Connection::from_backend(unsafe {
            Backend::from_foreign_display(display.display.as_ptr().cast())
        });
        let surface_id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) }?;
        let surface = WlSurface::from_id(&conn, surface_id)?;
        let (globals, mut queue) = registry_queue_init::<Events>(&conn)?;
        let qh = queue.handle();
        let Ok(manager) =
            globals.bind::<ZwpKeyboardShortcutsInhibitManagerV1, _, _>(&qh, 1..=1, ())
        else {
            return Ok(None);
        };
        let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
        let inhibitor = manager.inhibit_shortcuts(&surface, &seat, &qh, ());
        queue.roundtrip(&mut Events)?;
        Ok(Some(Self {
            queue,
            _inhibitor: inhibitor,
        }))
    }

    pub fn dispatch(&mut self) {
        let _ = self.queue.dispatch_pending(&mut Events);
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for Events {
    fn event(
        _: &mut Self,
        _: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Active => {
                tracing::debug!("host shortcuts inhibited")
            }
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Inactive => {
                tracing::debug!("host shortcuts active again")
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(Events: ignore ZwpKeyboardShortcutsInhibitManagerV1);
wayland_client::delegate_noop!(Events: ignore WlSeat);

impl Dispatch<WlRegistry, GlobalListContents> for Events {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
