//! A Wayland window filled with one colour, redrawn at whatever size the compositor asks for.
//! Usage: kwm-test-client [--app-id ID] [--title TITLE] [--color RRGGBB] [--popup RRGGBB]
//!   [--fixed WxH] [--ignore-close]
//! `--fixed WxH` asks for exactly that size (equal minimum and maximum), like a fixed-size dialog.
//! `--popup` opens a 200x100 popup of that colour just past the right edge of the window.
//! `--ignore-close` keeps the window open when the compositor asks it to close.

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::client::{
        Connection, QueueHandle,
        globals::registry_queue_init,
        protocol::wl_surface::WlSurface,
        protocol::{wl_output, wl_shm, wl_surface},
    },
    reexports::protocols::xdg::shell::client::xdg_positioner,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        xdg::{
            XdgPositioner, XdgShell, XdgSurface,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};

struct App {
    ignore_close: bool,
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    window: Window,
    color: u32,
    compositor: CompositorState,
    xdg: XdgShell,
    popup_color: Option<u32>,
    popup: Option<Popup>,
    fixed: Option<(u32, u32)>,
    exit: bool,
}

fn main() {
    let mut app_id = "kwm-test-client".to_string();
    let mut title = "kwm test client".to_string();
    let mut color = 0xff_80_80_80u32;
    let mut popup_color = None;
    let mut fixed: Option<(u32, u32)> = None;
    let mut ignore_close = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--ignore-close" {
            ignore_close = true;
            continue;
        }
        let value = args.next().unwrap_or_default();
        match arg.as_str() {
            "--app-id" => app_id = value,
            "--title" => title = value,
            "--color" => color = parse_color(&value),
            "--popup" => popup_color = Some(parse_color(&value)),
            "--fixed" => {
                let (w, h) = value.split_once('x').expect("--fixed takes WxH");
                fixed = Some((w.parse().expect("width"), h.parse().expect("height")));
            }
            _ => panic!("unknown argument {arg}"),
        }
    }

    let conn = Connection::connect_to_env().expect("no Wayland compositor");
    let (globals, mut queue) = registry_queue_init(&conn).expect("registry");
    let qh = queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let xdg = XdgShell::bind(&globals, &qh).expect("xdg_wm_base");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");

    let window = xdg.create_window(
        compositor.create_surface(&qh),
        WindowDecorations::RequestServer,
        &qh,
    );
    window.set_title(title);
    window.set_app_id(app_id);
    if let Some(size) = fixed {
        window.set_min_size(Some(size));
        window.set_max_size(Some(size));
    }
    window.commit();

    let pool = SlotPool::new(64 * 64 * 4, &shm).expect("shm pool");
    let mut app = App {
        ignore_close,
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        shm,
        pool,
        window,
        color,
        compositor,
        xdg,
        popup_color,
        popup: None,
        fixed,
        exit: false,
    };
    while !app.exit {
        if queue.blocking_dispatch(&mut app).is_err() {
            break;
        }
    }
}

fn parse_color(s: &str) -> u32 {
    0xff00_0000 | u32::from_str_radix(s.trim_start_matches('#'), 16).expect("colours are RRGGBB")
}

impl App {
    fn draw(&mut self, width: u32, height: u32) {
        let surface = self.window.wl_surface().clone();
        self.fill(&surface, width, height, self.color);
        self.window.commit();
    }

    fn fill(&mut self, surface: &WlSurface, width: u32, height: u32, color: u32) {
        let stride = width as i32 * 4;
        let (buffer, canvas) = self
            .pool
            .create_buffer(
                width as i32,
                height as i32,
                stride,
                wl_shm::Format::Argb8888,
            )
            .expect("buffer");
        let px = color.to_le_bytes();
        for chunk in canvas.chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
        surface.damage_buffer(0, 0, width as i32, height as i32);
        buffer.attach_to(surface).expect("attach");
    }

    fn open_popup(&mut self, qh: &QueueHandle<Self>, width: i32, height: i32) {
        let positioner = XdgPositioner::new(&self.xdg).expect("positioner");
        positioner.set_size(200, 100);
        positioner.set_anchor_rect(0, 0, width, height);
        positioner.set_anchor(xdg_positioner::Anchor::Right);
        positioner.set_gravity(xdg_positioner::Gravity::BottomRight);
        let popup = Popup::new(
            self.window.xdg_surface(),
            &positioner,
            qh,
            &self.compositor,
            &self.xdg,
        )
        .expect("popup");
        popup.wl_surface().commit();
        self.popup = Some(popup);
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.exit = !self.ignore_close;
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        let (w, h) = self.fixed.unwrap_or((
            configure.new_size.0.map_or(300, |v| v.get()),
            configure.new_size.1.map_or(200, |v| v.get()),
        ));
        self.draw(w, h);
        let sized = configure.new_size.0.is_some() && configure.new_size.1.is_some();
        if sized && self.popup_color.is_some() && self.popup.is_none() {
            self.open_popup(qh, w as i32, h as i32);
        }
    }
}

impl PopupHandler for App {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let color = self.popup_color.unwrap_or(self.color);
        let surface = popup.wl_surface().clone();
        self.fill(&surface, config.width as u32, config.height as u32, color);
        surface.commit();
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {
        self.popup = None;
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}
