//! Layer-shell surfaces: plasmashell's panels and desktop, and similar shells. Each belongs to
//! one screen; panels reserve their edge (exclusive zone), so windows are laid out in what is
//! left. Background and bottom layers are drawn under the windows, top and overlay above.

use smithay::{
    desktop::{LayerSurface, PopupKind, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    utils::{Logical, Point},
    wayland::{
        compositor::with_states,
        shell::{
            wlr_layer::{
                KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData,
                WlrLayerShellHandler, WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};

use crate::state::State;

impl WlrLayerShellHandler for State {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.output_named(self.workspaces.focused_screen()).cloned())
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else {
            surface.send_close();
            return;
        };
        tracing::debug!(namespace, output = output.name(), "new layer surface");
        let mut map = layer_map_for_output(&output);
        if let Err(e) = map.map_layer(&LayerSurface::new(surface, namespace)) {
            tracing::warn!("cannot show a layer surface: {e}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        let wl = surface.wl_surface().clone();
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            let layer = map
                .layers()
                .find(|l| l.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
            }
        }
        if self.layer_focus.as_ref() == Some(&wl) {
            self.layer_focus = None;
        }
        self.needs_relayout = true;
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        self.unconstrain_layer_popup(&popup);
    }
}

impl State {
    /// Handles a commit to a layer surface; returns false when `surface` is not one.
    pub fn layer_commit(&mut self, surface: &WlSurface) -> bool {
        let Some(output) = self
            .space
            .outputs()
            .find(|o| {
                layer_map_for_output(o)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned()
        else {
            return false;
        };
        let configured = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .map(|d| d.lock().unwrap().initial_configure_sent)
                .unwrap_or(true)
        });
        let before = self.working_areas();
        let mut map = layer_map_for_output(&output);
        map.arrange();
        drop(map);
        if self.working_areas() != before {
            self.needs_relayout = true;
        }
        let map = layer_map_for_output(&output);
        let layer = map
            .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            .cloned();
        drop(map);
        if let Some(layer) = layer {
            if !configured {
                layer.layer_surface().send_configure();
            }
            // A layer that wants the keyboard (a launcher, a lock or an on-screen keyboard)
            // gets it as soon as it shows.
            let wants = layer.cached_state().keyboard_interactivity;
            if wants == KeyboardInteractivity::Exclusive
                && matches!(layer.layer(), Layer::Top | Layer::Overlay)
            {
                self.layer_focus = Some(surface.clone());
                self.needs_relayout = true;
            }
        }
        true
    }

    /// Lays out the layer surfaces of every screen again (after a screen changed size).
    pub fn arrange_layers(&mut self) {
        for output in self.space.outputs() {
            layer_map_for_output(output).arrange();
        }
    }

    /// The area of each screen left for windows once panels have taken their edges.
    pub fn working_areas(&self) -> Vec<(String, kwm_layout::Rect)> {
        self.space
            .outputs()
            .filter_map(|o| {
                let geo = self.space.output_geometry(o)?;
                let map = layer_map_for_output(o);
                let mut zone = map.non_exclusive_zone();
                if self.config.layout.avoid_panels {
                    avoid_panels(&map, &mut zone, geo.size);
                }
                Some((
                    o.name(),
                    kwm_layout::Rect::new(
                        (geo.loc.x + zone.loc.x) as f64,
                        (geo.loc.y + zone.loc.y) as f64,
                        zone.size.w as f64,
                        zone.size.h as f64,
                    ),
                ))
            })
            .collect()
    }

    /// The layer surface under `pos` on the layers given, top first, and where its surface
    /// sits.
    pub fn layer_surface_under(
        &self,
        pos: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let output = self.space.outputs().find(|o| {
            self.space
                .output_geometry(o)
                .is_some_and(|g| g.to_f64().contains(pos))
        })?;
        let origin = self.space.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        let local = pos - origin.to_f64();
        for layer in layers {
            let Some(surface) = map.layer_under(*layer, local) else {
                continue;
            };
            let at = map.layer_geometry(surface)?.loc;
            if let Some((s, p)) = surface.surface_under(local - at.to_f64(), WindowSurfaceType::ALL)
            {
                return Some((s, (p + at + origin).to_f64()));
            }
        }
        None
    }

    /// Gives keyboard focus to a layer surface that was clicked and accepts it.
    pub fn focus_layer_under(&mut self, pos: Point<f64, Logical>) -> bool {
        let layers = [Layer::Overlay, Layer::Top, Layer::Bottom, Layer::Background];
        let Some((surface, _)) = self.layer_surface_under(pos, &layers) else {
            return false;
        };
        let root = smithay::wayland::compositor::get_parent(&surface).unwrap_or(surface);
        let accepts = self.space.outputs().any(|o| {
            layer_map_for_output(o)
                .layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)
                .is_some_and(|l| {
                    l.cached_state().keyboard_interactivity != KeyboardInteractivity::None
                })
        });
        if accepts {
            self.layer_focus = Some(root);
            self.needs_relayout = true;
        }
        true
    }

    fn unconstrain_layer_popup(&self, popup: &PopupSurface) {
        let Ok(root) = smithay::desktop::find_popup_root_surface(&PopupKind::Xdg(popup.clone()))
        else {
            return;
        };
        for output in self.space.outputs() {
            let map = layer_map_for_output(output);
            let Some(layer) = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL) else {
                continue;
            };
            let (Some(layer_geo), Some(output_geo)) = (
                map.layer_geometry(layer),
                self.space.output_geometry(output),
            ) else {
                return;
            };
            let mut target = smithay::utils::Rectangle::from_size(output_geo.size);
            target.loc -= layer_geo.loc;
            target.loc -=
                smithay::desktop::get_popup_toplevel_coords(&PopupKind::Xdg(popup.clone()));
            popup.with_pending_state(|state| {
                state.geometry = state.positioner.get_unconstrained_geometry(target);
            });
            return;
        }
    }
}

/// Shrinks `zone` (relative to the screen) by the panels on a screen edge that did not reserve
/// their space, so windows are not laid out under them.
fn avoid_panels(
    map: &smithay::desktop::LayerMap,
    zone: &mut smithay::utils::Rectangle<i32, Logical>,
    screen: smithay::utils::Size<i32, Logical>,
) {
    use smithay::wayland::shell::wlr_layer::{Anchor, ExclusiveZone};
    for layer in map
        .layers_on(Layer::Top)
        .chain(map.layers_on(Layer::Bottom))
    {
        let state = layer.cached_state();
        if matches!(state.exclusive_zone, ExclusiveZone::Exclusive(_)) {
            continue;
        }
        let Some(g) = map.layer_geometry(layer) else {
            continue;
        };
        if g.size.w <= 0 || g.size.h <= 0 {
            continue;
        }
        let a = state.anchor;
        let (mut left, mut top) = (zone.loc.x, zone.loc.y);
        let (mut right, mut bottom) = (left + zone.size.w, top + zone.size.h);
        let thin_h = g.size.h < screen.h / 3;
        let thin_w = g.size.w < screen.w / 3;
        if a.contains(Anchor::BOTTOM) && !a.contains(Anchor::TOP) && thin_h {
            bottom = bottom.min(g.loc.y);
        } else if a.contains(Anchor::TOP) && !a.contains(Anchor::BOTTOM) && thin_h {
            top = top.max(g.loc.y + g.size.h);
        } else if a.contains(Anchor::LEFT) && !a.contains(Anchor::RIGHT) && thin_w {
            left = left.max(g.loc.x + g.size.w);
        } else if a.contains(Anchor::RIGHT) && !a.contains(Anchor::LEFT) && thin_w {
            right = right.min(g.loc.x);
        } else {
            continue;
        }
        if right > left && bottom > top {
            *zone = smithay::utils::Rectangle::new(
                (left, top).into(),
                (right - left, bottom - top).into(),
            );
        }
    }
}
