//! Screens: where they sit, their scale and rotation from the config, and which screen is
//! next to which. Backends create and remove the [`Output`]s; this keeps the rest in step.

use kwm_config::OutputTransform;
use kwm_layout::{Direction, Rect, WindowId};
use smithay::{
    desktop::PopupManager,
    output::{Output, Scale},
    utils::Transform,
    wayland::{
        compositor::{TraversalAction, send_surface_state, with_surface_tree_downward},
        fractional_scale::with_fractional_scale,
    },
};

use crate::{BackendKind, state::State};

fn transform(t: OutputTransform) -> Transform {
    match t {
        OutputTransform::Normal => Transform::Normal,
        OutputTransform::Rotate90 => Transform::_90,
        OutputTransform::Rotate180 => Transform::_180,
        OutputTransform::Rotate270 => Transform::_270,
        OutputTransform::Flipped => Transform::Flipped,
        OutputTransform::Flipped90 => Transform::Flipped90,
        OutputTransform::Flipped180 => Transform::Flipped180,
        OutputTransform::Flipped270 => Transform::Flipped270,
    }
}

fn to_rect(g: smithay::utils::Rectangle<i32, smithay::utils::Logical>) -> Rect {
    Rect::new(
        g.loc.x as f64,
        g.loc.y as f64,
        g.size.w as f64,
        g.size.h as f64,
    )
}

impl State {
    /// Starts showing a new screen with its settings from the config.
    pub fn add_output(&mut self, output: &Output) {
        self.space.map_output(output, (0, 0));
        self.configure_output(output);
        self.arrange_outputs();
    }

    pub fn remove_output(&mut self, output: &Output) {
        self.space.unmap_output(output);
        self.arrange_outputs();
    }

    /// Scale and rotation from the config. The window in a session keeps its own rotation.
    fn configure_output(&self, output: &Output) {
        let config = self.config.output(&output.name());
        let scale = config.and_then(|c| c.scale).unwrap_or(1.0);
        let rotation = (self.backend_kind != BackendKind::Winit)
            .then(|| transform(config.map(|c| c.transform).unwrap_or_default()));
        output.change_current_state(None, rotation, Some(Scale::Fractional(scale)), None);
    }

    /// Applies the screen settings of a reloaded config.
    pub fn reconfigure_outputs(&mut self) {
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        for output in &outputs {
            self.configure_output(output);
        }
        self.arrange_outputs();
    }

    /// Places screens at the positions from the config, and the others in a row to the
    /// right of them in the order they were connected.
    pub fn arrange_outputs(&mut self) {
        let outputs: Vec<Output> = self.space.outputs().cloned().collect();
        let mut placed: Vec<(Output, (i32, i32))> = Vec::new();
        let size = |o: &Output| {
            let mode = o.current_mode().map(|m| m.size).unwrap_or_default();
            o.current_transform()
                .transform_size(mode)
                .to_f64()
                .to_logical(o.current_scale().fractional_scale())
                .to_i32_round::<i32>()
        };
        for o in &outputs {
            if let Some(pos) = self.config.output(&o.name()).and_then(|c| c.position) {
                placed.push((o.clone(), pos));
            }
        }
        for o in &outputs {
            if placed.iter().any(|(p, _)| p == o) {
                continue;
            }
            let x = placed
                .iter()
                .map(|(p, (x, _))| x + size(p).w)
                .max()
                .unwrap_or(0);
            placed.push((o.clone(), (x, 0)));
        }
        for (o, pos) in placed {
            o.change_current_state(None, None, None, Some(pos.into()));
            self.space.map_output(&o, pos);
        }
        let names: Vec<String> = self.space.outputs().map(|o| o.name()).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        self.workspaces.set_screens(&names);
        self.needs_relayout = true;
        self.arrange_layers();
        self.send_output_order();
    }

    /// Each screen's name and logical area, in the order they were connected.
    pub fn output_areas(&self) -> Vec<(String, Rect)> {
        self.space
            .outputs()
            .filter_map(|o| Some((o.name(), to_rect(self.space.output_geometry(o)?))))
            .collect()
    }

    pub fn output_named(&self, name: &str) -> Option<&Output> {
        self.space.outputs().find(|o| o.name() == name)
    }

    pub fn screen_area(&self, name: &str) -> Option<Rect> {
        let output = self.output_named(name)?;
        self.space.output_geometry(output).map(to_rect)
    }

    /// The area of the focused screen.
    pub fn output_area(&self) -> Option<Rect> {
        self.screen_area(self.workspaces.focused_screen())
            .or_else(|| self.output_areas().first().map(|(_, r)| *r))
    }

    /// The area of the screen a window belongs to.
    pub fn window_area(&self, id: WindowId) -> Option<Rect> {
        self.workspaces
            .screen_of(id)
            .and_then(|s| self.screen_area(s))
            .or_else(|| self.output_area())
    }

    /// The screen whose area holds `pos`.
    pub fn output_at(&self, x: f64, y: f64) -> Option<String> {
        self.output_areas()
            .into_iter()
            .find(|(_, r)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
            .map(|(n, _)| n)
    }

    /// The nearest screen beyond the focused one in `dir`.
    pub fn output_towards(&self, dir: Direction) -> Option<String> {
        let from = self.output_area()?;
        let (cx, cy) = (from.x + from.w / 2.0, from.y + from.h / 2.0);
        self.output_areas()
            .into_iter()
            .filter(|(_, r)| match dir {
                Direction::Left => r.right() <= from.x,
                Direction::Right => r.x >= from.right(),
                Direction::Up => r.bottom() <= from.y,
                Direction::Down => r.y >= from.bottom(),
            })
            .min_by(|(_, a), (_, b)| {
                let d = |r: &Rect| {
                    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                    (x - cx).powi(2) + (y - cy).powi(2)
                };
                d(a).total_cmp(&d(b))
            })
            .map(|(n, _)| n)
    }

    /// Keeps the pointer on a screen: a point between screens goes to the nearest edge of the
    /// screen the pointer came from.
    pub fn clamp_to_outputs(&self, from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
        if self.output_at(to.0, to.1).is_some() {
            return to;
        }
        let area = self
            .output_at(from.0, from.1)
            .and_then(|n| self.screen_area(&n))
            .or_else(|| self.output_area());
        match area {
            Some(r) => (
                to.0.clamp(r.x, r.right() - 1.0),
                to.1.clamp(r.y, r.bottom() - 1.0),
            ),
            None => to,
        }
    }

    /// Tells each window, and its popups, the scale and rotation of the screen it is on, so it
    /// draws its buffers sharp at that scale.
    pub fn send_scales(&self) {
        for (id, window) in &self.windows {
            let Some(output) = self
                .workspaces
                .screen_of(*id)
                .and_then(|s| self.output_named(s))
                .or_else(|| self.space.outputs().next())
            else {
                continue;
            };
            let Some(toplevel) = window.toplevel() else {
                continue;
            };
            let scale = output.current_scale();
            let transform = output.current_transform();
            let send =
                |surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface| {
                    with_surface_tree_downward(
                        surface,
                        (),
                        |_, _, _| TraversalAction::DoChildren(()),
                        |surface, data, _| {
                            send_surface_state(surface, data, scale.integer_scale(), transform);
                            with_fractional_scale(data, |fs| {
                                fs.set_preferred_scale(scale.fractional_scale())
                            });
                        },
                        |_, _, _| true,
                    );
                };
            send(toplevel.wl_surface());
            for (popup, _) in PopupManager::popups_for_surface(toplevel.wl_surface()) {
                send(popup.wl_surface());
            }
        }
        for output in self.space.outputs() {
            let (scale, transform) = (output.current_scale(), output.current_transform());
            for layer in smithay::desktop::layer_map_for_output(output).layers() {
                send_scale(layer.wl_surface(), scale, transform);
                for (popup, _) in PopupManager::popups_for_surface(layer.wl_surface()) {
                    send_scale(popup.wl_surface(), scale, transform);
                }
            }
        }
    }
}

fn send_scale(
    surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    scale: Scale,
    transform: Transform,
) {
    with_surface_tree_downward(
        surface,
        (),
        |_, _, _| TraversalAction::DoChildren(()),
        |surface, data, _| {
            send_surface_state(surface, data, scale.integer_scale(), transform);
            with_fractional_scale(data, |fs| fs.set_preferred_scale(scale.fractional_scale()));
        },
        |_, _, _| true,
    );
}

impl State {
    /// Frame callbacks for the layer surfaces of `output`, after drawing it.
    pub fn send_layer_frames(&self, output: &Output, throttle: Option<std::time::Duration>) {
        let time = self.start_time.elapsed();
        for layer in smithay::desktop::layer_map_for_output(output).layers() {
            layer.send_frame(output, time, throttle, |_, _| Some(output.clone()));
        }
    }
}
