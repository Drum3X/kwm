use std::time::Duration;

use anyhow::anyhow;
use smithay::{
    backend::{
        egl::EGLDevice,
        renderer::{ImportDma, damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::EventLoop,
    utils::Transform,
    wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState},
};

use crate::{
    backend::{Backend, inhibit::ShortcutInhibit},
    state::State,
};

pub const CLEAR_COLOR: [f32; 4] = [0.12, 0.12, 0.14, 1.0];

pub struct WinitData {
    /// Dropped before the window it belongs to.
    inhibit: Option<ShortcutInhibit>,
    pub backend: WinitGraphicsBackend<GlesRenderer>,
    pub damage_tracker: OutputDamageTracker,
    pub output: Output,
}

pub fn init(event_loop: &mut EventLoop<'static, State>, state: &mut State) -> anyhow::Result<()> {
    let (mut backend, winit) =
        winit::init::<GlesRenderer>().map_err(|e| anyhow!("cannot open a window: {e}"))?;

    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    let output = Output::new(
        "winit".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "kwm".into(),
            model: "Winit".into(),
            serial_number: "0".into(),
        },
    );
    let _global = output.create_global::<State>(&state.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.add_output(&output);

    let formats = backend.renderer().dmabuf_formats();
    let node = EGLDevice::device_for_display(backend.renderer().egl_context().display())
        .ok()
        .and_then(|d| d.try_get_render_node().ok().flatten());
    let mut dmabuf_state = DmabufState::new();
    let global = match node.and_then(|n| {
        DmabufFeedbackBuilder::new(n.dev_id(), formats.clone())
            .build()
            .ok()
    }) {
        Some(feedback) => dmabuf_state
            .create_global_with_default_feedback::<State>(&state.display_handle, &feedback),
        None => dmabuf_state.create_global::<State>(&state.display_handle, formats),
    };
    state.dmabuf = Some((dmabuf_state, global));

    let inhibit = ShortcutInhibit::new(backend.window()).unwrap_or_else(|e| {
        tracing::warn!("cannot keep the host's shortcuts out: {e}");
        None
    });
    let damage_tracker = OutputDamageTracker::from_output(&output);
    state.backend = Backend::Winit(Box::new(WinitData {
        inhibit,
        backend,
        damage_tracker,
        output,
    }));
    state.needs_relayout = true;

    event_loop
        .handle()
        .insert_source(winit, |event, _, state| {
            if let Backend::Winit(data) = &mut state.backend
                && let Some(inhibit) = &mut data.inhibit
            {
                inhibit.dispatch();
            }
            match event {
                WinitEvent::Resized { size, .. } => {
                    if let Backend::Winit(data) = &state.backend {
                        data.output.change_current_state(
                            Some(Mode {
                                size,
                                refresh: 60_000,
                            }),
                            None,
                            None,
                            None,
                        );
                    }
                    state.needs_relayout = true;
                }
                WinitEvent::Input(event) => state.process_input_event(event),
                WinitEvent::Focus(focused) => {
                    tracing::debug!(focused, "window focus changed");
                    if !focused {
                        state.release_all_keys();
                    }
                }
                WinitEvent::Redraw => state.render_winit(),
                WinitEvent::CloseRequested => state.loop_signal.stop(),
            }
        })
        .map_err(|e| anyhow!("winit source: {e}"))?;
    Ok(())
}

impl State {
    fn render_winit(&mut self) {
        if self.needs_relayout {
            self.relayout();
        }
        let items = self.render_items();
        let banner = match &self.backend {
            Backend::Winit(data) => {
                let output = data.output.clone();
                self.banner(&output)
            }
            _ => None,
        };
        let output_loc = self
            .space
            .outputs()
            .next()
            .and_then(|o| self.space.output_geometry(o))
            .map(|g| g.loc)
            .unwrap_or_default();
        let Backend::Winit(data) = &mut self.backend else {
            return;
        };
        let elements = crate::render::output_elements(
            data.backend.renderer(),
            &items,
            output_loc,
            data.output.current_scale().fractional_scale(),
            banner.as_ref(),
            data.output.current_mode().map_or(0, |m| m.size.w),
            Some(&data.output),
        );
        let rendered = {
            let (renderer, mut framebuffer) = match data.backend.bind() {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("cannot bind the window: {e}");
                    return;
                }
            };
            data.damage_tracker
                .render_output(renderer, &mut framebuffer, 0, &elements, CLEAR_COLOR)
        };
        match rendered {
            Ok(result) => {
                let damage = result.damage.cloned();
                if let Err(e) = data.backend.submit(damage.as_deref()) {
                    tracing::warn!("submit failed: {e}");
                }
            }
            Err(e) => tracing::warn!("render failed: {e:?}"),
        }

        self.refresh_snapshots();
        let Backend::Winit(data) = &mut self.backend else {
            return;
        };
        let output = data.output.clone();
        let time = self.start_time.elapsed();
        for window in self.space.elements() {
            window.send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
        self.send_layer_frames(&output, Some(Duration::ZERO));
        if let Backend::Winit(data) = &self.backend {
            data.backend.window().request_redraw();
        }
    }
}
