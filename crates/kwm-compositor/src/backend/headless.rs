//! Backend without any display: windows are laid out and get frame callbacks, and are only
//! drawn (in software) when a screenshot is requested. Used by tests and CI.

use std::time::Duration;

use anyhow::anyhow;
use smithay::{
    backend::renderer::pixman::PixmanRenderer,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::calloop::{
        EventLoop,
        timer::{TimeoutAction, Timer},
    },
    utils::Transform,
};

use crate::{backend::Backend, state::State};

const FRAME: Duration = Duration::from_millis(16);

pub struct HeadlessData {
    pub renderer: PixmanRenderer,
    pub output: Output,
}

pub fn init(
    event_loop: &mut EventLoop<'static, State>,
    state: &mut State,
    (w, h): (i32, i32),
) -> anyhow::Result<()> {
    let renderer = PixmanRenderer::new().map_err(|e| anyhow!("pixman: {e}"))?;
    let output = Output::new(
        "HEADLESS-1".to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "kwm".into(),
            model: "Headless".into(),
            serial_number: "0".into(),
        },
    );
    let mode = Mode {
        size: (w, h).into(),
        refresh: 60_000,
    };
    let _global = output.create_global::<State>(&state.display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Normal),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    state.backend = Backend::Headless(HeadlessData { renderer, output });
    state.needs_relayout = true;

    event_loop
        .handle()
        .insert_source(Timer::from_duration(FRAME), |_, _, state| {
            if let Backend::Headless(data) = &state.backend {
                let output = data.output.clone();
                let time = state.start_time.elapsed();
                for window in state.space.elements() {
                    window.send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                        Some(output.clone())
                    });
                }
            }
            TimeoutAction::ToDuration(FRAME)
        })
        .map_err(|e| anyhow!("frame timer: {e}"))?;
    Ok(())
}
