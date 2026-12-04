//! The KDE Wayland protocols plasmashell needs before it draws anything: the order of the
//! screens (kde_output_order_v1, without which it sees no screen), the primary screen, the
//! roles and positions of its surfaces (org_kde_plasma_shell) and auto-hiding panel edges.

use std::sync::Mutex;

use kwm_kde::{
    output_order::kde_output_order_v1::{self, KdeOutputOrderV1},
    plasma_shell::{
        org_kde_plasma_shell::{self, OrgKdePlasmaShell},
        org_kde_plasma_surface::{self, OrgKdePlasmaSurface},
    },
    primary_output::kde_primary_output_v1::{self, KdePrimaryOutputV1},
    screen_edge::{
        kde_auto_hide_screen_edge_v1::{self, KdeAutoHideScreenEdgeV1},
        kde_screen_edge_manager_v1::{self, KdeScreenEdgeManagerV1},
    },
};
use smithay::{
    output::Output,
    reexports::wayland_server::{
        Client, DataInit, DisplayHandle, New, Resource, protocol::wl_surface::WlSurface,
    },
    wayland::{Dispatch2, GlobalDispatch2, compositor::with_states},
};

use kwm_layout::WindowId;

use crate::state::State;

/// What plasmashell says a surface is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlasmaRole {
    #[default]
    Normal,
    Desktop,
    Panel,
    OnScreenDisplay,
    Notification,
    Tooltip,
    CriticalNotification,
    AppletPopup,
}

impl PlasmaRole {
    fn from_raw(role: u32) -> Self {
        match role {
            1 => Self::Desktop,
            2 => Self::Panel,
            3 => Self::OnScreenDisplay,
            4 => Self::Notification,
            5 => Self::Tooltip,
            6 => Self::CriticalNotification,
            7 => Self::AppletPopup,
            _ => Self::Normal,
        }
    }

    /// Surfaces with these roles are not tiled: they stay where plasmashell puts them, above
    /// the windows and on every workspace.
    pub fn is_shell(self) -> bool {
        !matches!(self, Self::Normal)
    }

    /// Whether the surface takes keyboard focus when it opens.
    pub fn takes_focus(self) -> bool {
        matches!(self, Self::AppletPopup | Self::Normal)
    }
}

/// Settings plasmashell gave a surface, kept in the surface's data.
#[derive(Debug, Clone, Default)]
pub struct PlasmaSurface {
    pub role: PlasmaRole,
    /// In global logical coordinates.
    pub position: Option<(i32, i32)>,
    pub output: Option<String>,
    pub skip_taskbar: bool,
    pub skip_switcher: bool,
    pub open_under_cursor: bool,
}

impl PlasmaSurface {
    /// Not tiled: a shell role, or a window plasmashell places itself (the panel settings
    /// and other dialogs it positions), as KWin keeps them where they were put.
    pub fn is_shell(&self) -> bool {
        self.role.is_shell() || self.position.is_some()
    }
}

/// The plasma settings of `surface`, if plasmashell gave it any.
pub fn plasma_surface(surface: &WlSurface) -> Option<PlasmaSurface> {
    with_states(surface, |states| {
        states
            .data_map
            .get::<Mutex<PlasmaSurface>>()
            .map(|s| s.lock().unwrap().clone())
    })
}

fn update_plasma_surface(surface: &WlSurface, f: impl FnOnce(&mut PlasmaSurface)) {
    with_states(surface, |states| {
        states
            .data_map
            .insert_if_missing_threadsafe(|| Mutex::new(PlasmaSurface::default()));
        f(&mut states
            .data_map
            .get::<Mutex<PlasmaSurface>>()
            .unwrap()
            .lock()
            .unwrap());
    });
}

#[derive(Default)]
pub struct KdeState {
    output_order: Vec<KdeOutputOrderV1>,
    primary_output: Vec<KdePrimaryOutputV1>,
}

pub struct OutputOrderGlobal;
pub struct PrimaryOutputGlobal;
pub struct PlasmaShellGlobal;
pub struct ScreenEdgeGlobal;
pub struct PlasmaSurfaceData(WlSurface);
pub struct Plain;

pub fn create_globals(dh: &DisplayHandle) {
    dh.create_global::<State, KdeOutputOrderV1, _>(1, OutputOrderGlobal);
    dh.create_global::<State, KdePrimaryOutputV1, _>(2, PrimaryOutputGlobal);
    dh.create_global::<State, OrgKdePlasmaShell, _>(8, PlasmaShellGlobal);
    dh.create_global::<State, KdeScreenEdgeManagerV1, _>(1, ScreenEdgeGlobal);
}

impl State {
    /// Screen names in the order plasmashell should use them, the primary one first.
    fn output_order(&self) -> Vec<String> {
        self.space.outputs().map(Output::name).collect()
    }

    /// Tells plasmashell about a change in the screens.
    pub fn send_output_order(&mut self) {
        let order = self.output_order();
        self.kde.output_order.retain(|r| r.is_alive());
        for r in &self.kde.output_order {
            send_order(r, &order);
        }
        self.kde.primary_output.retain(|r| r.is_alive());
        if let Some(primary) = order.first() {
            for r in &self.kde.primary_output {
                r.primary_output(primary.clone());
            }
        }
    }
}

fn send_order(r: &KdeOutputOrderV1, order: &[String]) {
    for name in order {
        r.output(name.clone());
    }
    r.done();
}

impl GlobalDispatch2<KdeOutputOrderV1, State> for OutputOrderGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<KdeOutputOrderV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let r = data_init.init(resource, Plain);
        send_order(&r, &state.output_order());
        state.kde.output_order.push(r);
    }
}

impl Dispatch2<KdeOutputOrderV1, State> for Plain {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &KdeOutputOrderV1,
        _: kde_output_order_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl GlobalDispatch2<KdePrimaryOutputV1, State> for PrimaryOutputGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<KdePrimaryOutputV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let r = data_init.init(resource, Plain);
        if let Some(primary) = state.output_order().first() {
            r.primary_output(primary.clone());
        }
        state.kde.primary_output.push(r);
    }
}

impl Dispatch2<KdePrimaryOutputV1, State> for Plain {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &KdePrimaryOutputV1,
        _: kde_primary_output_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl GlobalDispatch2<OrgKdePlasmaShell, State> for PlasmaShellGlobal {
    fn bind(
        &self,
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<OrgKdePlasmaShell>,
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, Plain);
    }
}

impl Dispatch2<OrgKdePlasmaShell, State> for Plain {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &OrgKdePlasmaShell,
        request: org_kde_plasma_shell::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        if let org_kde_plasma_shell::Request::GetSurface { id, surface } = request {
            update_plasma_surface(&surface, |_| {});
            data_init.init(id, PlasmaSurfaceData(surface));
        }
    }
}

impl Dispatch2<OrgKdePlasmaSurface, State> for PlasmaSurfaceData {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &OrgKdePlasmaSurface,
        request: org_kde_plasma_surface::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use org_kde_plasma_surface::Request;
        let surface = &self.0;
        if !surface.is_alive() {
            return;
        }
        match request {
            Request::SetRole { role } => {
                let role = PlasmaRole::from_raw(role);
                tracing::debug!(?role, "plasma surface role");
                update_plasma_surface(surface, |s| s.role = role);
            }
            Request::SetPosition { x, y } => {
                update_plasma_surface(surface, |s| s.position = Some((x, y)));
                state.needs_relayout = true;
            }
            Request::SetOutput { output } => {
                let name = Output::from_resource(&output).map(|o| o.name());
                update_plasma_surface(surface, |s| s.output = name);
            }
            Request::SetSkipTaskbar { skip } => {
                update_plasma_surface(surface, |s| s.skip_taskbar = skip != 0);
            }
            Request::SetSkipSwitcher { skip } => {
                update_plasma_surface(surface, |s| s.skip_switcher = skip != 0);
            }
            Request::OpenUnderCursor => {
                update_plasma_surface(surface, |s| s.open_under_cursor = true);
            }
            // Panels are layer-shell surfaces now; their behaviour and auto-hiding come later.
            _ => {}
        }
    }
}

impl GlobalDispatch2<KdeScreenEdgeManagerV1, State> for ScreenEdgeGlobal {
    fn bind(
        &self,
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<KdeScreenEdgeManagerV1>,
        data_init: &mut DataInit<'_, State>,
    ) {
        data_init.init(resource, Plain);
    }
}

impl Dispatch2<KdeScreenEdgeManagerV1, State> for Plain {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &KdeScreenEdgeManagerV1,
        request: kde_screen_edge_manager_v1::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        if let kde_screen_edge_manager_v1::Request::GetAutoHideScreenEdge { id, .. } = request {
            // Auto-hiding panels are not supported yet; the edge is accepted and does nothing.
            data_init.init(id, Plain);
        }
    }
}

impl Dispatch2<KdeAutoHideScreenEdgeV1, State> for Plain {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &KdeAutoHideScreenEdgeV1,
        _: kde_auto_hide_screen_edge_v1::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

impl State {
    /// Puts the shell windows where plasmashell asked, above the tiled windows; without a
    /// position, centred on the focused screen's free area.
    pub fn map_shell_windows(&mut self) {
        let area = self
            .working_areas()
            .into_iter()
            .find(|(n, _)| n == self.workspaces.focused_screen())
            .map(|(_, r)| r);
        let ids: Vec<WindowId> = self.shell_windows.keys().copied().collect();
        for id in ids {
            let Some(window) = self.windows.get(&id).cloned() else {
                continue;
            };
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let size = window.geometry().size;
            let plasma = plasma_surface(toplevel.wl_surface()).unwrap_or_default();
            let at = plasma.position.or_else(|| {
                let a = area?;
                Some((
                    (a.x + (a.w - size.w as f64) / 2.0) as i32,
                    (a.y + (a.h - size.h as f64) / 2.0) as i32,
                ))
            });
            if let Some((x, y)) = at {
                window.set_activated(self.shell_focus == Some(id));
                self.space.map_element(window, (x, y), false);
            }
        }
    }
}
