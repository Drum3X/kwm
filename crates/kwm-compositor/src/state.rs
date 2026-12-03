use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

use anyhow::Context;
use kwm_config::{Action, Config, ModKey, Mods};
use kwm_layout::{Layout, Placement, Rect, WindowId, Workspace};
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{
        Seat, SeatState,
        keyboard::{Keysym, XkbConfig, xkb},
    },
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, generic::Generic,
        },
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::{
            Display, DisplayHandle,
            backend::{ClientData, ClientId, DisconnectReason},
            protocol::wl_surface::WlSurface,
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER, Size},
    wayland::{
        compositor::{CompositorClientState, CompositorState, with_states},
        dmabuf::{DmabufGlobal, DmabufState},
        output::OutputManagerState,
        selection::{data_device::DataDeviceState, primary_selection::PrimarySelectionState},
        shell::{
            kde::decoration::KdeDecorationState,
            xdg::{XdgShellState, XdgToplevelSurfaceData, decoration::XdgDecorationState},
        },
        shm::ShmState,
        socket::ListeningSocketSource,
    },
};

use crate::{BackendKind, backend::Backend};

/// A binding with its key resolved to a keysym and "Mod" resolved to a real modifier.
pub struct ResolvedBind {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
    pub keysym: Keysym,
    pub action: Action,
}

pub struct State {
    pub start_time: Instant,
    pub socket_name: OsString,
    pub display_handle: DisplayHandle,
    pub loop_handle: LoopHandle<'static, State>,
    pub loop_signal: LoopSignal,

    pub space: Space<Window>,
    pub popups: PopupManager,

    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub _xdg_decoration_state: XdgDecorationState,
    pub kde_decoration_state: KdeDecorationState,
    pub shm_state: ShmState,
    pub dmabuf: Option<(DmabufState, DmabufGlobal)>,
    pub _output_manager_state: OutputManagerState,
    pub seat_state: SeatState<State>,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    pub seat: Seat<State>,

    pub backend_kind: BackendKind,
    pub backend: Backend,

    pub config: Config,
    pub config_path: Option<PathBuf>,
    pub binds: Vec<ResolvedBind>,
    /// Keys whose press triggered a binding; their release is not sent to clients.
    pub suppressed_keys: HashSet<u32>,
    /// US layout, to match bindings by key position when the active layout gives a
    /// non-Latin symbol (e.g. `ğ` where US has `[`).
    pub us_keymap: Option<xkb::Keymap>,
    pub chord_layout: Option<smithay::input::keyboard::Layout>,

    pub layout: Workspace,
    pub windows: HashMap<WindowId, Window>,
    pub placements: Vec<Placement>,
    next_window_id: u64,
    pub needs_relayout: bool,

    pub ipc_path: PathBuf,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

impl State {
    pub fn new(
        event_loop: &mut EventLoop<'static, State>,
        display: Display<State>,
        config: Config,
        config_path: Option<PathBuf>,
        backend_kind: BackendKind,
    ) -> anyhow::Result<Self> {
        let dh = display.handle();

        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let kde_decoration_state = KdeDecorationState::new::<Self>(
            &dh,
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode::Server,
        );
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "seat0");
        let kb = &config.keyboard;
        let xkb_config = XkbConfig {
            layout: &kb.layout,
            variant: &kb.variant,
            options: (!kb.options.is_empty()).then(|| kb.options.clone()),
            ..XkbConfig::default()
        };
        seat.add_keyboard(xkb_config, kb.repeat_delay, kb.repeat_rate)
            .map_err(|e| anyhow::anyhow!("keyboard setup failed: {e:?}"))?;
        seat.add_pointer();

        let socket = ListeningSocketSource::new_auto().context("creating the Wayland socket")?;
        let socket_name = socket.socket_name().to_os_string();
        let loop_handle = event_loop.handle();
        loop_handle
            .insert_source(socket, |stream, _, state| {
                if let Err(e) = state
                    .display_handle
                    .insert_client(stream, Arc::new(ClientState::default()))
                {
                    tracing::warn!("cannot add client: {e}");
                }
            })
            .map_err(|e| anyhow::anyhow!("socket source: {e}"))?;
        loop_handle
            .insert_source(
                Generic::new(display, Interest::READ, Mode::Level),
                |_, display, state| {
                    // SAFETY: the display is never dropped while the event loop runs.
                    unsafe {
                        display.get_mut().dispatch_clients(state).unwrap();
                    }
                    Ok(PostAction::Continue)
                },
            )
            .map_err(|e| anyhow::anyhow!("display source: {e}"))?;

        let ipc_path = crate::ipc::init(&loop_handle, &socket_name)?;

        let layout = Workspace::new(config.default_layout, config.layout.clone());
        let mut state = Self {
            start_time: Instant::now(),
            socket_name,
            display_handle: dh,
            loop_handle,
            loop_signal: event_loop.get_signal(),
            space: Space::default(),
            popups: PopupManager::default(),
            compositor_state,
            xdg_shell_state,
            _xdg_decoration_state: xdg_decoration_state,
            kde_decoration_state,
            shm_state,
            dmabuf: None,
            _output_manager_state: output_manager_state,
            seat_state,
            data_device_state,
            primary_selection_state,
            seat,
            backend_kind,
            backend: Backend::None,
            config,
            config_path,
            binds: Vec::new(),
            suppressed_keys: HashSet::new(),
            us_keymap: crate::input::us_keymap(),
            chord_layout: None,
            layout,
            windows: HashMap::new(),
            placements: Vec::new(),
            next_window_id: 1,
            needs_relayout: false,
            ipc_path,
        };
        state.binds = state.resolve_binds();
        Ok(state)
    }

    fn resolve_binds(&self) -> Vec<ResolvedBind> {
        let mod_key = match self.config.mod_key {
            ModKey::Auto if self.backend_kind == BackendKind::Winit => ModKey::Alt,
            ModKey::Auto => ModKey::Super,
            m => m,
        };
        self.config
            .binds
            .iter()
            .filter_map(|b| {
                let keysym = xkb::keysym_from_name(&b.key, xkb::KEYSYM_CASE_INSENSITIVE);
                if keysym.raw() == xkb::keysyms::KEY_NoSymbol {
                    tracing::warn!("unknown key {:?} in binding", b.key);
                    return None;
                }
                let Mods {
                    mut ctrl,
                    mut alt,
                    shift,
                    super_,
                    mod_,
                } = b.mods;
                let mut logo = super_;
                if mod_ {
                    match mod_key {
                        ModKey::Alt => alt = true,
                        ModKey::Ctrl => ctrl = true,
                        _ => logo = true,
                    }
                }
                Some(ResolvedBind {
                    ctrl,
                    alt,
                    shift,
                    logo,
                    keysym,
                    action: b.action.clone(),
                })
            })
            .collect()
    }

    pub fn reload_config(&mut self) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        match Config::load(&path) {
            Ok(config) => {
                self.layout.set_settings(config.layout.clone());
                self.config = config;
                self.binds = self.resolve_binds();
                self.needs_relayout = true;
                tracing::info!("config reloaded");
            }
            Err(e) => tracing::warn!("config not reloaded: {e}"),
        }
    }

    pub fn add_window(&mut self, window: Window) {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        window.user_data().insert_if_missing(|| id);
        self.windows.insert(id, window);
        self.layout.add_window(id);
        self.needs_relayout = true;
    }

    pub fn remove_window(&mut self, id: WindowId) {
        if let Some(window) = self.windows.remove(&id) {
            self.space.unmap_elem(&window);
        }
        self.layout.remove_window(id);
        self.needs_relayout = true;
    }

    pub fn window_id(window: &Window) -> Option<WindowId> {
        window.user_data().get::<WindowId>().copied()
    }

    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<(WindowId, &Window)> {
        self.windows
            .iter()
            .find(|(_, w)| w.toplevel().is_some_and(|t| t.wl_surface() == surface))
            .map(|(id, w)| (*id, w))
    }

    pub fn output_area(&self) -> Option<Rect> {
        let output = self.space.outputs().next()?;
        let geo = self.space.output_geometry(output)?;
        Some(Rect::new(
            geo.loc.x as f64,
            geo.loc.y as f64,
            geo.size.w as f64,
            geo.size.h as f64,
        ))
    }

    pub fn relayout(&mut self) {
        self.needs_relayout = false;
        let Some(area) = self.output_area() else {
            return;
        };
        self.placements = self.layout.arrange(area);
        let focused = self.layout.focused();
        for p in &self.placements {
            let Some(window) = self.windows.get(&p.id) else {
                continue;
            };
            let (x0, y0) = (p.rect.x.round() as i32, p.rect.y.round() as i32);
            let x1 = p.rect.right().round() as i32;
            let y1 = p.rect.bottom().round() as i32;
            let size = Size::from(((x1 - x0).max(1), (y1 - y0).max(1)));
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|s| {
                    s.size = Some(size);
                    s.states.set(xdg_toplevel::State::TiledLeft);
                    s.states.set(xdg_toplevel::State::TiledRight);
                    s.states.set(xdg_toplevel::State::TiledTop);
                    s.states.set(xdg_toplevel::State::TiledBottom);
                });
                window.set_activated(Some(p.id) == focused);
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
            if p.visible {
                self.space.map_element(window.clone(), (x0, y0), false);
            } else {
                self.space.unmap_elem(window);
            }
        }

        let target = focused
            .and_then(|id| self.windows.get(&id))
            .and_then(|w| w.toplevel())
            .map(|t| t.wl_surface().clone());
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
    }

    pub fn after_dispatch(&mut self) {
        if self.needs_relayout {
            self.relayout();
        }
        self.space.refresh();
        self.popups.cleanup();
        if let Err(e) = self.display_handle.flush_clients() {
            tracing::warn!("flushing clients failed: {e}");
        }
    }

    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        self.space
            .element_under(pos)
            .and_then(|(window, location)| {
                window
                    .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                    .map(|(s, p)| (s, (p + location).to_f64()))
            })
    }

    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::Spawn(argv) => self.spawn(&argv),
            Action::CloseWindow => {
                if let Some(t) = self
                    .layout
                    .focused()
                    .and_then(|id| self.windows.get(&id))
                    .and_then(|w| w.toplevel())
                {
                    t.send_close();
                }
            }
            Action::Quit => self.loop_signal.stop(),
            Action::ReloadConfig => self.reload_config(),
            Action::Layout(cmd) => {
                if self.layout.apply(cmd) {
                    self.needs_relayout = true;
                }
            }
        }
    }

    pub fn window_info(&self) -> Vec<kwm_ipc::WindowInfo> {
        let focused = self.layout.focused();
        self.placements
            .iter()
            .filter_map(|p| {
                let window = self.windows.get(&p.id)?;
                let (app_id, title) = window
                    .toplevel()
                    .map(|t| {
                        with_states(t.wl_surface(), |states| {
                            let data = states
                                .data_map
                                .get::<XdgToplevelSurfaceData>()?
                                .lock()
                                .ok()?;
                            Some((data.app_id.clone(), data.title.clone()))
                        })
                        .unwrap_or_default()
                    })
                    .unwrap_or_default();
                let loc = self
                    .space
                    .element_location(window)
                    .unwrap_or_else(|| (p.rect.x.round() as i32, p.rect.y.round() as i32).into());
                let size = window.geometry().size;
                Some(kwm_ipc::WindowInfo {
                    id: p.id.0,
                    app_id,
                    title,
                    x: loc.x,
                    y: loc.y,
                    width: size.w,
                    height: size.h,
                    focused: Some(p.id) == focused,
                    visible: p.visible,
                })
            })
            .collect()
    }
}
