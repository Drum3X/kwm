//! org_kde_plasma_virtual_desktop_management: kwm's workspaces as Plasma's virtual desktops,
//! for the Pager and the task manager. Each workspace has a stable id; Plasma can switch to a
//! desktop, add one and remove one.

use kwm_kde::virtual_desktop::{
    org_kde_plasma_virtual_desktop::{self, OrgKdePlasmaVirtualDesktop},
    org_kde_plasma_virtual_desktop_management::{self, OrgKdePlasmaVirtualDesktopManagement},
};
use smithay::{
    reexports::wayland_server::{Client, DataInit, DisplayHandle, New, Resource},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::State;

#[derive(Default)]
pub struct VirtualDesktops {
    /// The id of each workspace, in order.
    pub ids: Vec<String>,
    next_id: u64,
    managers: Vec<OrgKdePlasmaVirtualDesktopManagement>,
    desktops: Vec<(String, OrgKdePlasmaVirtualDesktop)>,
    /// What the clients were last told: the ids in order and the active one.
    sent: (Vec<String>, Option<String>),
}

pub struct ManagementGlobal;
pub struct Manager;
pub struct Desktop(String);

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, OrgKdePlasmaVirtualDesktopManagement, _>(4, ManagementGlobal);
}

impl VirtualDesktops {
    fn new_id(&mut self) -> String {
        self.next_id += 1;
        format!("kwm-desktop-{}", self.next_id)
    }

    /// Gives every workspace an id: new ones at the end, removed ones dropped.
    pub fn resize(&mut self, count: usize) {
        while self.ids.len() < count {
            let id = self.new_id();
            self.ids.push(id);
        }
        self.ids.truncate(count);
    }
}

fn desktop_name(index: usize) -> String {
    format!("Desktop {}", index + 1)
}

impl State {
    /// The id of the workspace a window is on.
    pub fn desktop_of(&self, id: kwm_layout::WindowId) -> Option<String> {
        let desk = self.workspaces.workspace_of(id)?;
        self.vd.ids.get(desk).cloned()
    }

    fn desk_index(&self, desktop_id: &str) -> Option<usize> {
        self.vd.ids.iter().position(|d| d == desktop_id)
    }

    /// Tells Plasma about desktops added, removed or switched to since it was last told.
    pub fn sync_virtual_desktops(&mut self) {
        self.vd.resize(self.workspaces.count());
        let active = self.vd.ids.get(self.workspaces.active()).cloned();
        let (old_ids, old_active) = self.vd.sent.clone();
        if old_ids == self.vd.ids && old_active == active {
            return;
        }
        self.vd.managers.retain(|m| m.is_alive());
        self.vd.desktops.retain(|(_, d)| d.is_alive());
        let outputs: Vec<String> = self.space.outputs().map(|o| o.name()).collect();
        let mut changed = false;
        for gone in old_ids.iter().filter(|d| !self.vd.ids.contains(d)) {
            for m in &self.vd.managers {
                m.desktop_removed(gone.clone());
            }
            for (_, d) in self.vd.desktops.iter().filter(|(id, _)| id == gone) {
                d.removed();
            }
            changed = true;
        }
        for (i, new) in self.vd.ids.iter().enumerate() {
            if !old_ids.contains(new) {
                for m in &self.vd.managers {
                    m.desktop_created(new.clone(), i as u32);
                }
                changed = true;
            }
        }
        // Positions of the others move when one in the middle goes away.
        for (id, d) in &self.vd.desktops {
            let pos = self.vd.ids.iter().position(|x| x == id);
            let was = old_ids.iter().position(|x| x == id);
            let mut touched = false;
            if let Some(pos) = pos {
                if pos != was.unwrap_or(usize::MAX) && d.version() >= 3 {
                    d.position(pos as u32);
                    d.name(desktop_name(pos));
                    touched = true;
                }
                if Some(id) == active.as_ref() && old_active.as_ref() != Some(id) {
                    if d.version() >= 4 {
                        for output in &outputs {
                            d.output_entered(output.clone());
                        }
                    }
                    d.activated();
                    touched = true;
                } else if old_active.as_ref() == Some(id) && active.as_ref() != Some(id) {
                    d.deactivated();
                    touched = true;
                }
            }
            if touched {
                d.done();
            }
        }
        if changed {
            for m in &self.vd.managers {
                m.done();
            }
        }
        self.vd.sent = (self.vd.ids.clone(), active);
    }

    fn switch_to_desk(&mut self, desk: usize) {
        let before = self.workspaces.active();
        if self
            .workspaces
            .switch_to(kwm_layout::WorkspaceTarget::Index(desk))
        {
            self.start_workspace_switch(before, desk);
            self.needs_relayout = true;
        }
    }

    /// Moves a window to the desktop with `desktop_id`, from the task manager.
    pub fn move_window_to_desktop(&mut self, id: kwm_layout::WindowId, desktop_id: &str) {
        if let Some(desk) = self.desk_index(desktop_id)
            && self.workspaces.move_window_to_desk(id, desk)
        {
            self.needs_relayout = true;
        }
    }

    /// Adds a desktop at the end and returns its id.
    pub fn add_desktop(&mut self) -> String {
        self.workspaces.set_count(self.workspaces.count() + 1);
        self.vd.resize(self.workspaces.count());
        self.needs_relayout = true;
        self.vd.ids.last().cloned().unwrap_or_default()
    }
}

impl GlobalDispatch2<OrgKdePlasmaVirtualDesktopManagement, State> for ManagementGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<OrgKdePlasmaVirtualDesktopManagement>,
        data_init: &mut DataInit<'_, State>,
    ) {
        state.sync_virtual_desktops();
        let m = data_init.init(resource, Manager);
        for (i, id) in state.vd.ids.iter().enumerate() {
            m.desktop_created(id.clone(), i as u32);
        }
        if m.version() >= 2 {
            m.rows(1);
        }
        m.done();
        state.vd.managers.push(m);
    }
}

impl Dispatch2<OrgKdePlasmaVirtualDesktopManagement, State> for Manager {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &OrgKdePlasmaVirtualDesktopManagement,
        request: org_kde_plasma_virtual_desktop_management::Request,
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        use org_kde_plasma_virtual_desktop_management::Request;
        match request {
            Request::GetVirtualDesktop { id, desktop_id } => {
                let d = data_init.init(id, Desktop(desktop_id.clone()));
                let Some(pos) = state.desk_index(&desktop_id) else {
                    d.removed();
                    return;
                };
                d.desktop_id(desktop_id.clone());
                d.name(desktop_name(pos));
                if d.version() >= 3 {
                    d.position(pos as u32);
                }
                if pos == state.workspaces.active() {
                    // output_entered means "now shown on this screen"; workspaces are shared,
                    // so the active one is shown on every screen.
                    if d.version() >= 4 {
                        for output in state.space.outputs() {
                            d.output_entered(output.name());
                        }
                    }
                    d.activated();
                }
                d.done();
                state.vd.desktops.push((desktop_id, d));
            }
            Request::RequestCreateVirtualDesktop { .. } => {
                state.add_desktop();
            }
            Request::RequestRemoveVirtualDesktop { desktop_id } => {
                if let Some(desk) = state.desk_index(&desktop_id)
                    && state.workspaces.remove_desk(desk)
                {
                    state.vd.ids.remove(desk);
                    state.needs_relayout = true;
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        &self,
        state: &mut State,
        _: smithay::reexports::wayland_server::backend::ClientId,
        resource: &OrgKdePlasmaVirtualDesktopManagement,
    ) {
        state.vd.managers.retain(|m| m != resource);
    }
}

impl Dispatch2<OrgKdePlasmaVirtualDesktop, State> for Desktop {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &OrgKdePlasmaVirtualDesktop,
        request: org_kde_plasma_virtual_desktop::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use org_kde_plasma_virtual_desktop::Request;
        // Showing a desktop on one screen shows it on all of them.
        if matches!(
            request,
            Request::RequestActivate | Request::RequestEnterOutput { .. }
        ) && let Some(desk) = state.desk_index(&self.0)
        {
            state.switch_to_desk(desk);
        }
    }

    fn destroyed(
        &self,
        state: &mut State,
        _: smithay::reexports::wayland_server::backend::ClientId,
        resource: &OrgKdePlasmaVirtualDesktop,
    ) {
        state.vd.desktops.retain(|(_, d)| d != resource);
    }
}
