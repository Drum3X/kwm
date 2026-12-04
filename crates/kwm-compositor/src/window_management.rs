//! org_kde_plasma_window_management: tells Plasma's task manager about the windows (title,
//! app id, which one is active, where they are) and lets it activate and close them.

use std::collections::HashMap;

use kwm_kde::window_management::{
    org_kde_plasma_stacking_order::OrgKdePlasmaStackingOrder,
    org_kde_plasma_window::{self, OrgKdePlasmaWindow},
    org_kde_plasma_window_management::{self, OrgKdePlasmaWindowManagement},
};
use kwm_layout::WindowId;
use smithay::{
    reexports::wayland_server::{Client, DataInit, DisplayHandle, New, Resource},
    wayland::{Dispatch2, GlobalDispatch2},
};

use crate::state::{State, toplevel_names};

const VERSION: u32 = 21;

const ACTIVE: u32 = 0x1;
const CLOSEABLE: u32 = 0x100;
const MOVABLE: u32 = 0x8000;
const RESIZABLE: u32 = 0x10000;
const VIRTUAL_DESKTOP_CHANGEABLE: u32 = 0x20000;

/// What a task manager was last told about a window.
#[derive(Default, Clone, PartialEq)]
struct Sent {
    title: Option<String>,
    app_id: Option<String>,
    state: u32,
    geometry: Option<(i32, i32, i32, i32)>,
    desktop: Option<String>,
}

#[derive(Default)]
pub struct WindowManagement {
    managers: Vec<OrgKdePlasmaWindowManagement>,
    /// Windows announced to task managers, with their uuids.
    announced: HashMap<WindowId, String>,
    handles: Vec<(WindowId, OrgKdePlasmaWindow, Sent)>,
}

pub struct ManagementGlobal;
pub struct Manager;
pub struct Handle(Option<WindowId>);
pub struct StackingOrder;

pub fn create_global(dh: &DisplayHandle) {
    dh.create_global::<State, OrgKdePlasmaWindowManagement, _>(VERSION, ManagementGlobal);
}

fn uuid(id: WindowId) -> String {
    format!("{{kwm-{:012x}}}", id.0)
}

impl State {
    /// Windows a task manager should list, in stacking order (bottom first).
    fn managed_windows(&self) -> Vec<WindowId> {
        let mut ids: Vec<WindowId> = self
            .wm
            .announced
            .keys()
            .copied()
            .filter(|id| self.windows.contains_key(id))
            .collect();
        ids.sort();
        ids
    }

    /// Tells task managers about a window once it shows its first picture.
    pub fn announce_window(&mut self, id: WindowId) {
        if self.wm.announced.contains_key(&id) || self.shell_windows.contains_key(&id) {
            return;
        }
        let uuid = uuid(id);
        self.wm.announced.insert(id, uuid.clone());
        self.wm.managers.retain(|m| m.is_alive());
        for m in &self.wm.managers {
            m.window_with_uuid(id.0 as u32, uuid.clone());
            if m.version() >= 17 {
                m.stacking_order_changed_2();
            }
        }
    }

    pub fn forget_window(&mut self, id: WindowId) {
        if self.wm.announced.remove(&id).is_none() {
            return;
        }
        for (_, handle, _) in self.wm.handles.iter().filter(|(w, _, _)| *w == id) {
            handle.unmapped();
        }
        self.wm.handles.retain(|(w, _, _)| *w != id);
        for m in &self.wm.managers {
            if m.version() >= 17 {
                m.stacking_order_changed_2();
            }
        }
    }

    /// What a task manager should know about `id` now.
    fn window_facts(&self, id: WindowId) -> Sent {
        let Some(window) = self.windows.get(&id) else {
            return Sent::default();
        };
        let (app_id, title) = window.toplevel().map(toplevel_names).unwrap_or_default();
        let active = self.workspaces.focused() == Some(id)
            && self.shell_focus.is_none()
            && self.layer_focus.is_none();
        let geometry = self
            .space
            .element_geometry(window)
            .or_else(|| {
                self.last_rects.get(&id).map(|r| {
                    smithay::utils::Rectangle::new(
                        (r.x as i32, r.y as i32).into(),
                        (r.w as i32, r.h as i32).into(),
                    )
                })
            })
            .map(|g| (g.loc.x, g.loc.y, g.size.w, g.size.h));
        Sent {
            title,
            app_id,
            state: CLOSEABLE
                | MOVABLE
                | RESIZABLE
                | VIRTUAL_DESKTOP_CHANGEABLE
                | if active { ACTIVE } else { 0 },
            geometry,
            desktop: self.desktop_of(id),
        }
    }

    /// Sends task managers whatever changed about the windows since they were last told.
    pub fn update_task_managers(&mut self) {
        if self.wm.handles.is_empty() {
            return;
        }
        self.wm.handles.retain(|(_, h, _)| h.is_alive());
        let facts: Vec<Sent> = self
            .wm
            .handles
            .iter()
            .map(|(id, _, _)| self.window_facts(*id))
            .collect();
        for ((_, handle, sent), now) in self.wm.handles.iter_mut().zip(facts) {
            send_changes(handle, sent, &now);
            *sent = now;
        }
    }

    fn activate_from_task_manager(&mut self, id: WindowId) {
        self.shell_focus = None;
        self.layer_focus = None;
        let before = self.workspaces.active();
        if self.workspaces.focus_window(id) {
            let after = self.workspaces.active();
            if after != before {
                self.start_workspace_switch(before, after);
            }
        }
        self.needs_relayout = true;
    }
}

fn send_changes(handle: &OrgKdePlasmaWindow, old: &Sent, new: &Sent) {
    if new.title != old.title {
        handle.title_changed(new.title.clone().unwrap_or_default());
    }
    if new.app_id != old.app_id {
        handle.app_id_changed(new.app_id.clone().unwrap_or_default());
    }
    if new.state != old.state {
        handle.state_changed(new.state);
    }
    if new.desktop != old.desktop && handle.version() >= 8 {
        if let Some(d) = &old.desktop {
            handle.virtual_desktop_left(d.clone());
        }
        if let Some(d) = &new.desktop {
            handle.virtual_desktop_entered(d.clone());
        }
    }
    if new.geometry != old.geometry
        && let Some((x, y, w, h)) = new.geometry
        && handle.version() >= 6
    {
        handle.geometry(x, y, w.max(0) as u32, h.max(0) as u32);
        if handle.version() >= 18 {
            handle.client_geometry(x, y, w.max(0) as u32, h.max(0) as u32);
        }
    }
}

impl GlobalDispatch2<OrgKdePlasmaWindowManagement, State> for ManagementGlobal {
    fn bind(
        &self,
        state: &mut State,
        _: &DisplayHandle,
        _: &Client,
        resource: New<OrgKdePlasmaWindowManagement>,
        data_init: &mut DataInit<'_, State>,
    ) {
        let m = data_init.init(resource, Manager);
        m.show_desktop_changed(0);
        for id in state.managed_windows() {
            if let Some(uuid) = state.wm.announced.get(&id) {
                m.window_with_uuid(id.0 as u32, uuid.clone());
            }
        }
        if m.version() >= 17 {
            m.stacking_order_changed_2();
        }
        state.wm.managers.push(m);
    }
}

impl Dispatch2<OrgKdePlasmaWindowManagement, State> for Manager {
    fn request(
        &self,
        state: &mut State,
        client: &Client,
        _: &OrgKdePlasmaWindowManagement,
        request: org_kde_plasma_window_management::Request,
        dh: &DisplayHandle,
        data_init: &mut DataInit<'_, State>,
    ) {
        use org_kde_plasma_window_management::Request;
        match request {
            Request::GetWindowByUuid {
                id,
                internal_window_uuid,
            } => {
                let found = state
                    .wm
                    .announced
                    .iter()
                    .find(|(_, u)| **u == internal_window_uuid)
                    .map(|(w, _)| *w);
                let handle = data_init.init(id, Handle(found));
                match found {
                    Some(window) => {
                        let facts = state.window_facts(window);
                        send_changes(&handle, &Sent::default(), &facts);
                        if let Some(pid) = state
                            .windows
                            .get(&window)
                            .and_then(|w| w.toplevel())
                            .and_then(|t| t.wl_surface().client())
                            .and_then(|c| c.get_credentials(dh).ok())
                            && handle.version() >= 8
                        {
                            handle.pid_changed(pid.pid as u32);
                        }
                        if handle.version() >= 21 {
                            handle.mapped();
                        }
                        handle.initial_state();
                        state.wm.handles.push((window, handle, facts));
                    }
                    None => {
                        handle.unmapped();
                        handle.initial_state();
                    }
                }
                let _ = client;
            }
            Request::GetWindow { id, .. } => {
                let handle = data_init.init(id, Handle(None));
                handle.unmapped();
            }
            Request::GetStackingOrder { stacking_order } => {
                let order = data_init.init(stacking_order, StackingOrder);
                for id in state.managed_windows() {
                    if let Some(uuid) = state.wm.announced.get(&id) {
                        order.window(uuid.clone());
                    }
                }
                // `done` destroys the object, which must wait until the request that created it
                // has been handled.
                state.loop_handle.insert_idle(move |_| order.done());
            }
            Request::ShowDesktop { .. } => {}
            _ => {}
        }
    }

    fn destroyed(
        &self,
        state: &mut State,
        _: smithay::reexports::wayland_server::backend::ClientId,
        resource: &OrgKdePlasmaWindowManagement,
    ) {
        state.wm.managers.retain(|m| m != resource);
    }
}

impl Dispatch2<OrgKdePlasmaWindow, State> for Handle {
    fn request(
        &self,
        state: &mut State,
        _: &Client,
        _: &OrgKdePlasmaWindow,
        request: org_kde_plasma_window::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use org_kde_plasma_window::Request;
        let Some(id) = self.0.filter(|id| state.windows.contains_key(id)) else {
            return;
        };
        match request {
            Request::SetState {
                flags,
                state: value,
            } => {
                if flags & ACTIVE != 0 && value & ACTIVE != 0 {
                    state.activate_from_task_manager(id);
                }
            }
            Request::RequestEnterVirtualDesktop { id: desktop } => {
                state.move_window_to_desktop(id, &desktop);
            }
            Request::RequestEnterNewVirtualDesktop => {
                let desktop = state.add_desktop();
                state.move_window_to_desktop(id, &desktop);
            }
            Request::Close => {
                if let Some(t) = state.windows.get(&id).and_then(|w| w.toplevel()) {
                    t.send_close();
                }
            }
            _ => {}
        }
    }

    fn destroyed(
        &self,
        state: &mut State,
        _: smithay::reexports::wayland_server::backend::ClientId,
        resource: &OrgKdePlasmaWindow,
    ) {
        state.wm.handles.retain(|(_, h, _)| h != resource);
    }
}

impl Dispatch2<OrgKdePlasmaStackingOrder, State> for StackingOrder {
    fn request(
        &self,
        _: &mut State,
        _: &Client,
        _: &OrgKdePlasmaStackingOrder,
        _: kwm_kde::window_management::org_kde_plasma_stacking_order::Request,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}
