use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    path::PathBuf,
    sync::Arc,
    time::Instant,
};

use anyhow::Context;
use kwm_config::{Action, Config, ModKey, Mods};
use kwm_layout::{Placement, Rect, WindowId, Workspaces};
use smithay::{
    desktop::{PopupManager, Space, Window, WindowSurfaceType},
    input::{
        Seat, SeatState,
        keyboard::{Keysym, xkb},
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
            xdg::{
                SurfaceCachedState, ToplevelSurface, XdgShellState, XdgToplevelSurfaceData,
                decoration::XdgDecorationState,
            },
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
    pub _fractional_scale_state: smithay::wayland::fractional_scale::FractionalScaleManagerState,
    pub _viewporter_state: smithay::wayland::viewporter::ViewporterState,
    pub _cursor_shape_state: smithay::wayland::cursor_shape::CursorShapeManagerState,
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

    pub workspaces: Workspaces,
    /// Last place each window had on screen, kept for windows on hidden workspaces.
    pub last_rects: HashMap<WindowId, Rect>,
    /// Windows not yet placed in a workspace; see [`State::place_window`].
    pub unplaced: HashSet<WindowId>,
    /// Floating windows waiting for their first buffer to learn the size they picked.
    pub awaiting_size: HashSet<WindowId>,
    pub drag: Option<crate::input::Drag>,
    pub anims: HashMap<WindowId, crate::anim::WindowAnim>,
    pub workspace_switch: Option<crate::anim::WorkspaceSwitch>,
    pub closing: Vec<crate::anim::Closing>,
    /// The last picture of each window on screen, for the closing animation.
    pub snapshots: HashMap<WindowId, crate::snapshot::Snapshot>,
    pub notice: Option<crate::notice::Notice>,
    pub fonts: crate::notice::Fonts,
    /// Modification time and length of the config file when last read, to notice edits.
    pub config_stamp: Option<(std::time::SystemTime, u64)>,
    /// When the animation clock last restarted, and its reading then.
    pub anim_epoch: (Instant, std::time::Duration),
    pub windows: HashMap<WindowId, Window>,
    pub placements: Vec<Placement>,
    next_window_id: u64,
    pub needs_relayout: bool,
    /// The pointer image clients asked for; only drawn when kwm draws the cursor itself.
    pub cursor_status: smithay::input::pointer::CursorImageStatus,
    /// A TTY switch asked for by the key being handled.
    pub pending_vt: Option<i32>,
    pub gesture: crate::gestures::Gesture,
    pub satellite: Option<crate::xwayland::Satellite>,
    pub layer_shell_state: smithay::wayland::shell::wlr_layer::WlrLayerShellState,
    /// A layer surface (a panel, a launcher) that has the keyboard instead of the windows.
    pub layer_focus: Option<WlSurface>,
    pub kde: crate::kde::KdeState,
    pub wm: crate::window_management::WindowManagement,
    /// Plasma's global shortcut service, when kwm runs it.
    pub globalaccel: Option<crate::globalaccel::GlobalAccel>,
    pub pending_triggers: Vec<kwm_kde::globalaccel::Trigger>,
    /// Windows asked to close for a logout, while Plasma waits.
    pub logout: Option<crate::session::Logout>,
    pub logout_generation: u64,
    /// Holds org.kde.KWinWrapper when kwm runs a Plasma session.
    pub session_bus: Option<zbus::blocking::Connection>,
    pub vd: crate::virtual_desktops::VirtualDesktops,
    /// Windows plasmashell gave a role (notifications, applet popups, OSDs): not tiled, kept
    /// where it put them, above the windows on every workspace.
    pub shell_windows: HashMap<WindowId, crate::kde::PlasmaRole>,
    /// The shell window that has the keyboard, such as an open applet popup.
    pub shell_focus: Option<WindowId>,
    pub xdg_activation_state: smithay::wayland::xdg_activation::XdgActivationState,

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
        let _fractional_scale_state =
            smithay::wayland::fractional_scale::FractionalScaleManagerState::new::<Self>(&dh);
        let _viewporter_state = smithay::wayland::viewporter::ViewporterState::new::<Self>(&dh);
        let layer_shell_state =
            smithay::wayland::shell::wlr_layer::WlrLayerShellState::new::<Self>(&dh);
        let xdg_activation_state =
            smithay::wayland::xdg_activation::XdgActivationState::new::<Self>(&dh);
        crate::kde::create_globals(&dh);
        crate::window_management::create_global(&dh);
        crate::virtual_desktops::create_global(&dh);
        let _cursor_shape_state =
            smithay::wayland::cursor_shape::CursorShapeManagerState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);

        let mut seat_state = SeatState::new();
        let mut seat: Seat<Self> = seat_state.new_wl_seat(&dh, "seat0");
        let kb = &config.keyboard;
        let xkb = crate::xkb::Xkb::for_config(kb);
        seat.add_keyboard(xkb.as_config(), kb.repeat_delay, kb.repeat_rate)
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

        let workspaces = Workspaces::new(
            config.workspaces.count,
            config.default_layout,
            config.workspaces.layouts.clone(),
            config.layout.clone(),
        );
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
            _fractional_scale_state,
            _viewporter_state,
            _cursor_shape_state,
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
            workspaces,
            last_rects: HashMap::new(),
            unplaced: HashSet::new(),
            awaiting_size: HashSet::new(),
            drag: None,
            anims: HashMap::new(),
            workspace_switch: None,
            closing: Vec::new(),
            snapshots: HashMap::new(),
            notice: None,
            fonts: crate::notice::Fonts::default(),
            config_stamp: None,
            anim_epoch: (Instant::now(), std::time::Duration::ZERO),
            windows: HashMap::new(),
            placements: Vec::new(),
            next_window_id: 1,
            needs_relayout: false,
            cursor_status: smithay::input::pointer::CursorImageStatus::default_named(),
            pending_vt: None,
            gesture: crate::gestures::Gesture::None,
            satellite: None,
            layer_shell_state,
            layer_focus: None,
            kde: crate::kde::KdeState::default(),
            wm: Default::default(),
            globalaccel: None,
            pending_triggers: Vec::new(),
            logout: None,
            logout_generation: 0,
            session_bus: None,
            vd: Default::default(),
            shell_windows: HashMap::new(),
            shell_focus: None,
            xdg_activation_state,
            ipc_path,
        };
        state.binds = state.resolve_binds();
        Ok(state)
    }

    pub fn mod_key(&self) -> ModKey {
        match self.config.mod_key {
            ModKey::Auto if self.backend_kind == BackendKind::Winit => ModKey::Alt,
            ModKey::Auto => ModKey::Super,
            m => m,
        }
    }

    fn resolve_binds(&self) -> Vec<ResolvedBind> {
        let mod_key = self.mod_key();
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

    pub fn config_file_stamp(&self) -> Option<(std::time::SystemTime, u64)> {
        let meta = std::fs::metadata(self.config_path.as_ref()?).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// Reloads the config when its file changed since it was last read. Called on a timer:
    /// editors often replace the file instead of writing into it, which file watches miss.
    pub fn check_config_file(&mut self) {
        let stamp = self.config_file_stamp();
        if stamp != self.config_stamp {
            self.config_stamp = stamp;
            self.reload_config();
        }
    }

    pub fn show_notice(&mut self, kind: crate::notice::NoticeKind, text: impl Into<String>) {
        self.notice = Some(crate::notice::Notice::new(kind, text));
    }

    /// Reads the config file again and applies it. A broken file leaves the current settings
    /// in place and shows the error on screen until it is fixed.
    pub fn reload_config(&mut self) {
        use crate::notice::NoticeKind;
        let Some(path) = self.config_path.clone() else {
            return;
        };
        self.config_stamp = self.config_file_stamp();
        let config = match Config::load(&path) {
            Ok(config) => config,
            Err(e) => {
                tracing::warn!("config not reloaded: {e}");
                self.show_notice(
                    NoticeKind::Error,
                    format!("Config error, old settings kept:\n{e}"),
                );
                return;
            }
        };
        self.restart_anim_clock();
        self.workspaces.set_settings(config.layout.clone());
        self.workspaces
            .set_defaults(config.default_layout, config.workspaces.layouts.clone());
        self.workspaces.set_count(config.workspaces.count);
        if config.keyboard != self.config.keyboard {
            self.apply_keyboard(&config.keyboard);
        }
        self.config = config;
        self.apply_input_settings();
        self.reconfigure_outputs();
        self.apply_output_modes();
        self.binds = self.resolve_binds();
        self.needs_relayout = true;
        tracing::info!("config reloaded");
        self.show_notice(NoticeKind::Info, "Config reloaded");
    }

    fn apply_keyboard(&mut self, kb: &kwm_config::Keyboard) {
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        let xkb = crate::xkb::Xkb::for_config(kb);
        if let Err(e) = keyboard.set_xkb_config(self, xkb.as_config()) {
            tracing::warn!("keyboard settings not applied: {e:?}");
            self.show_notice(
                crate::notice::NoticeKind::Error,
                format!("Keyboard settings not applied: {e:?}"),
            );
        }
        keyboard.change_repeat_info(kb.repeat_rate, kb.repeat_delay);
    }

    /// The banner to draw on an output `width` physical pixels wide, if there is one.
    pub fn notice_picture(
        &mut self,
        width: i32,
        scale: i32,
    ) -> Option<(
        smithay::backend::renderer::element::memory::MemoryRenderBuffer,
        (i32, i32),
    )> {
        if self.notice.as_ref().is_some_and(|n| n.expired()) {
            self.notice = None;
        }
        let notice = self.notice.as_mut()?;
        let max = (width - 32 * scale).max(64) as u32;
        let (buffer, size) = notice.picture(&mut self.fonts, max, scale);
        Some((buffer.clone(), size))
    }

    /// Registers a new window. It is placed on its first commit, once the client has sent its
    /// app id, title and size limits, so window rules can see them.
    pub fn add_window(&mut self, window: Window) {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        window.user_data().insert_if_missing(|| id);
        self.windows.insert(id, window);
        self.unplaced.insert(id);
    }

    pub fn place_window(&mut self, id: WindowId) {
        if !self.unplaced.remove(&id) {
            return;
        }
        let Some(toplevel) = self.windows.get(&id).and_then(|w| w.toplevel()).cloned() else {
            return;
        };
        if let Some(plasma) = crate::kde::plasma_surface(toplevel.wl_surface())
            && plasma.is_shell()
        {
            tracing::debug!(role = ?plasma.role, "placing a shell window");
            self.shell_windows.insert(id, plasma.role);
            if plasma.role.takes_focus() {
                self.shell_focus = Some(id);
            }
            self.needs_relayout = true;
            return;
        }
        let (app_id, title) = toplevel_names(&toplevel);
        let (min, max) = with_states(toplevel.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let c = cached.current();
            (c.min_size, c.max_size)
        });
        let fixed = min.w > 0 && min.h > 0 && min == max;
        let dialog = toplevel.parent().is_some();
        let rule = kwm_config::settings_for(
            &self.config.rules,
            app_id.as_deref().unwrap_or(""),
            title.as_deref().unwrap_or(""),
        );
        let floating = rule.floating.unwrap_or(fixed || dialog).then(|| {
            let (w, h) = if fixed {
                (min.w as f64, min.h as f64)
            } else {
                (0.0, 0.0)
            };
            (
                rule.width.map_or(w, f64::from),
                rule.height.map_or(h, f64::from),
            )
        });
        tracing::debug!(?app_id, ?title, ?rule, ?floating, "placing window");
        self.workspaces
            .add_window_to(rule.workspace.map(|n| n - 1), id, floating);
        self.needs_relayout = true;
    }

    /// A floating window that let the client pick its size gets placed once it has one.
    pub fn floating_size_known(&mut self, id: WindowId) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let size = window.geometry().size;
        if size.w > 0
            && size.h > 0
            && self.awaiting_size.contains(&id)
            && self
                .workspaces
                .set_floating_size(id, size.w as f64, size.h as f64)
        {
            self.awaiting_size.remove(&id);
            self.needs_relayout = true;
        }
    }

    pub fn remove_window(&mut self, id: WindowId) {
        self.window_closed_for_logout(id);
        self.forget_window(id);
        if self.shell_windows.remove(&id).is_some() {
            if self.shell_focus == Some(id) {
                self.shell_focus = None;
            }
            if let Some(window) = self.windows.remove(&id) {
                self.space.unmap_elem(&window);
            }
            self.unplaced.remove(&id);
            self.snapshots.remove(&id);
            self.needs_relayout = true;
            return;
        }
        let snapshot = self
            .take_snapshot(id)
            .or_else(|| self.snapshots.remove(&id));
        self.snapshots.remove(&id);
        tracing::debug!(?id, snapshot = snapshot.is_some(), "window closed");
        self.start_close_animation(id, snapshot);
        if let Some(window) = self.windows.remove(&id) {
            self.space.unmap_elem(&window);
        }
        self.unplaced.remove(&id);
        self.awaiting_size.remove(&id);
        self.anims.remove(&id);
        self.workspaces.remove_window(id);
        self.last_rects.remove(&id);
        self.needs_relayout = true;
    }

    pub fn take_snapshot(&mut self, id: WindowId) -> Option<crate::snapshot::Snapshot> {
        let window = self.windows.get(&id)?;
        let surface = window.toplevel()?.wl_surface().clone();
        let geometry = window.geometry();
        if matches!(self.backend, Backend::Tty(_)) {
            return self.tty_snapshot(&surface, geometry);
        }
        match &mut self.backend {
            Backend::Headless(data) => crate::snapshot::take(&data.renderer, &surface, geometry),
            Backend::Winit(data) => {
                crate::snapshot::take(data.backend.renderer(), &surface, geometry)
            }
            Backend::Tty(_) => None,
            Backend::None => None,
        }
    }

    /// Keeps the picture each window on screen was just drawn with, so a window that closes,
    /// however it closes, can still be animated away.
    pub fn refresh_snapshots(&mut self) {
        let ids: Vec<WindowId> = self.space.elements().filter_map(State::window_id).collect();
        for id in ids {
            if let Some(snapshot) = self.take_snapshot(id) {
                self.snapshots.insert(id, snapshot);
            }
        }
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

    pub fn relayout(&mut self) {
        self.needs_relayout = false;
        self.arrange_layers();
        let areas = self.working_areas();
        if areas.is_empty() {
            return;
        }
        let areas: Vec<(&str, Rect)> = areas.iter().map(|(n, r)| (n.as_str(), *r)).collect();
        self.placements = self.workspaces.arrange(&areas);
        let focused = self.workspaces.focused();
        let mut targets = Vec::new();
        for p in &self.placements {
            let Some(window) = self.windows.get(&p.id) else {
                continue;
            };
            self.last_rects.insert(p.id, p.rect);
            let (x0, y0) = (p.rect.x.round() as i32, p.rect.y.round() as i32);
            let x1 = p.rect.right().round() as i32;
            let y1 = p.rect.bottom().round() as i32;
            let floating = self.workspaces.is_floating(p.id);
            let client_sized = floating && p.rect.w <= 0.0;
            if client_sized {
                self.awaiting_size.insert(p.id);
            }
            let size = (!client_sized).then(|| Size::from(((x1 - x0).max(1), (y1 - y0).max(1))));
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|s| {
                    s.size = size;
                    for edge in [
                        xdg_toplevel::State::TiledLeft,
                        xdg_toplevel::State::TiledRight,
                        xdg_toplevel::State::TiledTop,
                        xdg_toplevel::State::TiledBottom,
                    ] {
                        if floating {
                            s.states.unset(edge);
                        } else {
                            s.states.set(edge);
                        }
                    }
                });
                window.set_activated(Some(p.id) == focused);
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
            let shown = size.map(|s| (s.w, s.h)).or_else(|| {
                let g = window.geometry().size;
                (g.w > 0 && g.h > 0).then_some((g.w, g.h))
            });
            if let Some((w, h)) = shown {
                targets.push((p.id, [x0 as f64, y0 as f64, w as f64, h as f64], p.visible));
            }
            if p.visible {
                self.space.map_element(window.clone(), (x0, y0), false);
            } else {
                self.space.unmap_elem(window);
            }
        }

        for (id, target, visible) in targets {
            self.animate_to(id, target, visible);
        }

        if let Some(drag) = self.drag
            && let Some(loc) = drag.swap_location()
            && let Some(window) = self.windows.get(&drag.id)
            && self.placements.iter().any(|p| p.id == drag.id && p.visible)
        {
            self.space.map_element(window.clone(), loc, false);
        }

        let shown: HashSet<WindowId> = self
            .placements
            .iter()
            .filter(|p| p.visible)
            .map(|p| p.id)
            .collect();
        let stale: Vec<Window> = self
            .space
            .elements()
            .filter(|w| State::window_id(w).is_none_or(|id| !shown.contains(&id)))
            .cloned()
            .collect();
        for window in stale {
            self.space.unmap_elem(&window);
        }

        self.map_shell_windows();
        let window_surface = |id: WindowId| {
            self.windows
                .get(&id)
                .and_then(|w| w.toplevel())
                .map(|t| t.wl_surface().clone())
        };
        let target = self
            .layer_focus
            .clone()
            .or_else(|| self.shell_focus.and_then(window_surface))
            .or_else(|| focused.and_then(window_surface));
        let keyboard = self.seat.get_keyboard().expect("seat has a keyboard");
        if keyboard.current_focus() != target {
            keyboard.set_focus(self, target, SERIAL_COUNTER.next_serial());
        }
        self.send_scales();
        self.sync_virtual_desktops();
        if let Some(ga) = &self.globalaccel {
            let focused = self.workspaces.focused_screen().to_string();
            *ga.active_output.lock().unwrap() = focused;
        }
        self.update_task_managers();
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

    /// The surface under `pos`: panels and other top layers first, then windows, then the
    /// desktop and other bottom layers.
    pub fn surface_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        use smithay::wayland::shell::wlr_layer::Layer;
        self.layer_surface_under(pos, &[Layer::Overlay, Layer::Top])
            .or_else(|| {
                self.space
                    .element_under(pos)
                    .and_then(|(window, location)| {
                        window
                            .surface_under(pos - location.to_f64(), WindowSurfaceType::ALL)
                            .map(|(s, p)| (s, (p + location).to_f64()))
                    })
            })
            .or_else(|| self.layer_surface_under(pos, &[Layer::Bottom, Layer::Background]))
    }

    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::Spawn(argv) => self.spawn(&argv),
            Action::CloseWindow => {
                if let Some(t) = self
                    .workspaces
                    .focused()
                    .and_then(|id| self.windows.get(&id))
                    .and_then(|w| w.toplevel())
                {
                    t.send_close();
                }
            }
            Action::Quit => self.loop_signal.stop(),
            Action::ReloadConfig => self.reload_config(),
            Action::FocusOutput(dir) => {
                if let Some(name) = self.output_towards(dir)
                    && self.workspaces.focus_screen(&name)
                {
                    self.needs_relayout = true;
                }
            }
            Action::MoveToOutput(dir) => {
                if let Some(name) = self.output_towards(dir)
                    && self.workspaces.move_focused_to_screen(&name)
                {
                    self.needs_relayout = true;
                }
            }
            Action::Layout(cmd) => {
                let before = self.workspaces.active();
                if self.workspaces.apply(cmd) {
                    self.needs_relayout = true;
                    let after = self.workspaces.active();
                    if after != before {
                        self.start_workspace_switch(before, after);
                    }
                }
            }
        }
    }

    /// Windows of the active workspace in layout order, then those of the other workspaces.
    pub fn window_info(&self) -> Vec<kwm_ipc::WindowInfo> {
        let focused = self.workspaces.focused();
        let active = self.workspaces.active();
        let mut out: Vec<_> =
            self.placements
                .iter()
                .filter_map(|p| {
                    let window = self.windows.get(&p.id)?;
                    let loc = self.space.element_location(window).unwrap_or_else(|| {
                        (p.rect.x.round() as i32, p.rect.y.round() as i32).into()
                    });
                    Some(self.describe(p.id, window, loc, Some(p.id) == focused, p.visible, active))
                })
                .collect();
        for i in (0..self.workspaces.count()).filter(|i| *i != active) {
            for id in self.workspaces.windows_on(i) {
                let Some(window) = self.windows.get(&id) else {
                    continue;
                };
                let loc = self
                    .last_rects
                    .get(&id)
                    .map(|r| (r.x.round() as i32, r.y.round() as i32).into())
                    .unwrap_or_default();
                out.push(self.describe(id, window, loc, false, false, i));
            }
        }
        out
    }

    fn describe(
        &self,
        id: WindowId,
        window: &Window,
        loc: Point<i32, Logical>,
        focused: bool,
        visible: bool,
        workspace: usize,
    ) -> kwm_ipc::WindowInfo {
        let (app_id, title) = window.toplevel().map(toplevel_names).unwrap_or_default();
        let size = window.geometry().size;
        kwm_ipc::WindowInfo {
            id: id.0,
            app_id,
            title,
            x: loc.x,
            y: loc.y,
            width: size.w,
            height: size.h,
            focused,
            visible,
            workspace: workspace + 1,
            floating: self.workspaces.is_floating(id),
        }
    }

    pub fn workspace_info(&self) -> Vec<kwm_ipc::WorkspaceInfo> {
        self.workspaces
            .summary()
            .into_iter()
            .enumerate()
            .map(|(i, (kind, windows, focused))| kwm_ipc::WorkspaceInfo {
                number: i + 1,
                layout: kind.to_string(),
                windows: windows.iter().map(|w| w.0).collect(),
                focused_window: focused.map(|w| w.0),
                active: i == self.workspaces.active(),
            })
            .collect()
    }
}

pub fn toplevel_names(toplevel: &ToplevelSurface) -> (Option<String>, Option<String>) {
    with_states(toplevel.wl_surface(), |states| {
        let data = states
            .data_map
            .get::<XdgToplevelSurfaceData>()?
            .lock()
            .ok()?;
        Some((data.app_id.clone(), data.title.clone()))
    })
    .unwrap_or_default()
}
