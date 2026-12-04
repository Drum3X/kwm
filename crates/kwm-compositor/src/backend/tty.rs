//! Running on the real hardware from a TTY: the screen through DRM/KMS, input through
//! libinput, and access to both through the login session (libseat), which also switches
//! between TTYs. For now only screens on the primary GPU are driven.

use std::{collections::HashMap, path::Path, time::Duration};

use anyhow::{Context, anyhow};
use smithay::{
    backend::{
        SwapBuffersError,
        allocator::{
            Fourcc,
            format::FormatSet,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmError, DrmEvent, DrmNode, NodeType,
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLDevice, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::{
            ImportDma, ImportMemWl,
            gles::GlesRenderer,
            multigpu::{GpuManager, MultiRenderer, gbm::GbmGlesBackend},
        },
        session::{Event as SessionEvent, Session, libseat::LibSeatSession},
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    output::{Mode, Output, PhysicalProperties},
    reexports::{
        calloop::{
            EventLoop, RegistrationToken,
            timer::{TimeoutAction, Timer},
        },
        drm::{
            Device as _,
            control::{Mode as DrmMode, ModeTypeFlags, connector, crtc},
        },
        input::{DeviceCapability, Libinput},
        rustix::fs::OFlags,
        wayland_server::backend::GlobalId,
    },
    utils::{DeviceFd, Scale},
    wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState},
};
use smithay_drm_extras::drm_scanner::{DrmScanEvent, DrmScanner};

use crate::{
    backend::{Backend, winit::CLEAR_COLOR},
    render::OutputElement,
    state::State,
};

/// 10-bit formats are left out: on some Intel + NVIDIA laptops they leave the screen black.
const COLOR_FORMATS: &[Fourcc] = &[Fourcc::Argb8888, Fourcc::Xrgb8888];

type Gpus = GpuManager<GbmGlesBackend<GlesRenderer, DrmDeviceFd>>;
pub type TtyRenderer<'a> = MultiRenderer<
    'a,
    'a,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
    GbmGlesBackend<GlesRenderer, DrmDeviceFd>,
>;
type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;

pub struct TtyData {
    pub session: LibSeatSession,
    /// Render node of the GPU that draws everything.
    pub primary: DrmNode,
    pub gpus: Gpus,
    device: Option<Device>,
    libinput: Libinput,
    /// Touchpads, mice and keyboards, to apply settings when the config changes.
    pub devices: Vec<smithay::reexports::input::Device>,
    pub cursors: crate::cursor::Cursors,
}

struct Device {
    node: DrmNode,
    drm: DrmOutputManager<Allocator, Exporter, (), DrmDeviceFd>,
    scanner: DrmScanner,
    surfaces: HashMap<crtc::Handle, Surface>,
    /// Connected screens turned off in the config.
    disabled: HashMap<crtc::Handle, connector::Info>,
    token: RegistrationToken,
}

struct Surface {
    output: Output,
    connector: connector::Info,
    mode: DrmMode,
    global: GlobalId,
    drm_output: DrmOutput<Allocator, Exporter, (), DrmDeviceFd>,
    /// A frame was queued and its vblank has not come yet.
    waiting_vblank: bool,
    /// A timer to try drawing again is set.
    timer: Option<RegistrationToken>,
}

pub fn init(event_loop: &mut EventLoop<'static, State>, state: &mut State) -> anyhow::Result<()> {
    let (session, notifier) = LibSeatSession::new()
        .map_err(|e| anyhow!("cannot open the login session (start kwm from a TTY login): {e}"))?;
    let seat = session.seat();

    let primary = match std::env::var("KWM_DRM_DEVICE") {
        Ok(path) => DrmNode::from_path(path).context("KWM_DRM_DEVICE")?,
        Err(_) => primary_gpu(&seat)
            .ok()
            .flatten()
            .and_then(|p| DrmNode::from_path(p).ok())
            .or_else(|| {
                all_gpus(&seat)
                    .ok()?
                    .into_iter()
                    .find_map(|p| DrmNode::from_path(p).ok())
            })
            .ok_or_else(|| anyhow!("no GPU found"))?,
    };
    let primary = primary
        .node_with_type(NodeType::Render)
        .and_then(|n| n.ok())
        .unwrap_or(primary);
    tracing::info!(%primary, "drawing on this GPU");

    let gpus =
        GpuManager::new(GbmGlesBackend::default()).map_err(|e| anyhow!("GPU manager: {e}"))?;

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| anyhow!("libinput cannot use seat {seat}"))?;

    state.backend = Backend::Tty(Box::new(TtyData {
        session,
        primary,
        gpus,
        device: None,
        libinput: libinput.clone(),
        devices: Vec::new(),
        cursors: crate::cursor::Cursors::default(),
    }));

    let udev = UdevBackend::new(&seat).map_err(|e| anyhow!("udev: {e}"))?;
    for (id, path) in udev.device_list() {
        if let Ok(node) = DrmNode::from_dev_id(id) {
            state.device_added(node, path);
        }
    }
    let Backend::Tty(tty) = &mut state.backend else {
        unreachable!()
    };
    if tty.device.is_none() {
        anyhow::bail!(
            "the primary GPU {primary} could not be opened; kwm needs a TTY of its own with no \
             other graphical session on it"
        );
    }
    if state.space.outputs().next().is_none() {
        anyhow::bail!("no screen could be started; the log says why");
    }
    let Backend::Tty(tty) = &mut state.backend else {
        unreachable!()
    };

    let renderer = tty
        .gpus
        .single_renderer(&primary)
        .map_err(|e| anyhow!("renderer: {e}"))?;
    state.shm_state.update_formats(renderer.shm_formats());
    let formats = renderer.dmabuf_formats();
    drop(renderer);
    let mut dmabuf_state = DmabufState::new();
    let global = match DmabufFeedbackBuilder::new(primary.dev_id(), formats.clone()).build() {
        Ok(feedback) => dmabuf_state
            .create_global_with_default_feedback::<State>(&state.display_handle, &feedback),
        Err(_) => dmabuf_state.create_global::<State>(&state.display_handle, formats),
    };
    state.dmabuf = Some((dmabuf_state, global));

    let handle = event_loop.handle();
    handle
        .insert_source(udev, |event, _, state| match event {
            UdevEvent::Added { device_id, path } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_added(node, &path);
                }
            }
            UdevEvent::Changed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_changed(node);
                }
            }
            UdevEvent::Removed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    state.device_removed(node);
                }
            }
        })
        .map_err(|e| anyhow!("udev source: {e}"))?;

    handle
        .insert_source(
            LibinputInputBackend::new(libinput),
            |mut event, _, state| {
                match &mut event {
                    InputEvent::DeviceAdded { device } => state.input_device_added(device),
                    InputEvent::DeviceRemoved { device } => {
                        if let Backend::Tty(tty) = &mut state.backend {
                            tty.devices.retain(|d| d != device);
                        }
                    }
                    _ => {}
                }
                state.process_input_event(event);
            },
        )
        .map_err(|e| anyhow!("libinput source: {e}"))?;

    handle
        .insert_source(notifier, |event, _, state| match event {
            SessionEvent::PauseSession => state.pause_session(),
            SessionEvent::ActivateSession => state.activate_session(),
        })
        .map_err(|e| anyhow!("session source: {e}"))?;

    state.needs_relayout = true;
    Ok(())
}

impl State {
    fn device_added(&mut self, node: DrmNode, path: &Path) {
        if let Err(e) = self.try_device_added(node, path) {
            tracing::warn!(%node, "GPU not used: {e:#}");
        }
    }

    fn try_device_added(&mut self, node: DrmNode, path: &Path) -> anyhow::Result<()> {
        let Some(tty) = tty_of(&mut self.backend) else {
            return Ok(());
        };
        let render_node = node
            .node_with_type(NodeType::Render)
            .and_then(|n| n.ok())
            .unwrap_or(node);
        if render_node != tty.primary || tty.device.is_some() {
            tracing::info!(%node, "skipping a GPU that is not the primary one");
            return Ok(());
        }
        let fd = tty
            .session
            .open(
                path,
                OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
            )
            .map_err(|e| anyhow!("opening {}: {e}", path.display()))?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (drm, notifier) = DrmDevice::new(fd.clone(), true).context("DRM device")?;
        let gbm = GbmDevice::new(fd).context("GBM device")?;

        // SAFETY: the display only lives as long as the GBM device it was made from.
        let display = unsafe { EGLDisplay::new(gbm.clone()) }.context("EGL display")?;
        let egl_device = EGLDevice::device_for_display(&display).context("EGL device")?;
        if egl_device.is_software() {
            anyhow::bail!("only software rendering is available");
        }
        tty.gpus
            .as_mut()
            .add_node(render_node, gbm.clone())
            .context("adding the GPU")?;

        let allocator = GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        );
        let exporter = GbmFramebufferExporter::new(gbm.clone(), Some(render_node).into());
        let render_formats = {
            let mut renderer = tty
                .gpus
                .single_renderer(&render_node)
                .map_err(|e| anyhow!("renderer: {e}"))?;
            renderer
                .as_mut()
                .egl_context()
                .dmabuf_render_formats()
                .iter()
                .copied()
                .collect::<FormatSet>()
        };
        let drm = DrmOutputManager::new(
            drm,
            allocator,
            exporter,
            Some(gbm),
            COLOR_FORMATS.iter().copied(),
            render_formats,
        );

        let token = self
            .loop_handle
            .insert_source(notifier, move |event, _, state| match event {
                DrmEvent::VBlank(crtc) => state.on_vblank(crtc),
                DrmEvent::Error(e) => tracing::error!("DRM error: {e}"),
            })
            .map_err(|e| anyhow!("DRM source: {e}"))?;

        let Some(tty) = tty_of(&mut self.backend) else {
            return Ok(());
        };
        tty.device = Some(Device {
            node,
            drm,
            scanner: DrmScanner::new(),
            surfaces: HashMap::new(),
            disabled: HashMap::new(),
            token,
        });
        self.device_changed(node);
        Ok(())
    }

    fn device_changed(&mut self, node: DrmNode) {
        let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_mut()) else {
            return;
        };
        if device.node != node {
            return;
        }
        let events = match device.scanner.scan_connectors(device.drm.device()) {
            Ok(result) => result.into_iter().collect::<Vec<_>>(),
            Err(e) => {
                tracing::warn!("cannot scan the screens: {e}");
                return;
            }
        };
        for event in events {
            match event {
                DrmScanEvent::Connected {
                    connector,
                    crtc: Some(crtc),
                } => self.connector_connected(connector, crtc),
                DrmScanEvent::Disconnected {
                    crtc: Some(crtc), ..
                } => self.connector_disconnected(crtc),
                _ => {}
            }
        }
        self.needs_relayout = true;
    }

    fn device_removed(&mut self, node: DrmNode) {
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if tty.device.as_ref().is_none_or(|d| d.node != node) {
            return;
        }
        let crtcs: Vec<_> = tty
            .device
            .as_ref()
            .map(|d| d.surfaces.keys().copied().collect())
            .unwrap_or_default();
        for crtc in crtcs {
            self.connector_disconnected(crtc);
        }
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if let Some(device) = tty.device.take() {
            let primary = tty.primary;
            tty.gpus.as_mut().remove_node(&primary);
            self.loop_handle.remove(device.token);
        }
    }

    fn connector_connected(&mut self, connector: connector::Info, crtc: crtc::Handle) {
        let name = format!(
            "{}-{}",
            connector.interface().as_str(),
            connector.interface_id()
        );
        let config = self.config.output(&name).cloned();
        if config.as_ref().is_some_and(|c| c.off) {
            tracing::info!(name, "screen turned off in the config");
            if let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_mut()) {
                device.disabled.insert(crtc, connector);
            }
            return;
        }
        let Some(mode) = self.pick_mode(&name, &connector, config.and_then(|c| c.mode)) else {
            tracing::warn!(name, "screen has no modes");
            return;
        };
        let (w, h) = connector.size().unwrap_or((0, 0));
        let output = Output::new(
            name.clone(),
            PhysicalProperties {
                size: (w as i32, h as i32).into(),
                subpixel: connector.subpixel().into(),
                make: "Unknown".into(),
                model: "Unknown".into(),
                serial_number: "Unknown".into(),
            },
        );
        let wl_mode = Mode::from(mode);
        output.set_preferred(wl_mode);
        output.change_current_state(Some(wl_mode), None, None, None);
        let global = output.create_global::<State>(&self.display_handle);

        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let primary = tty.primary;
        let Some(device) = tty.device.as_mut() else {
            return;
        };
        let mut planes = device.drm.device().planes(&crtc).ok();
        let is_nvidia = device
            .drm
            .device()
            .get_driver()
            .map(|d| d.name().to_string_lossy().to_lowercase().contains("nvidia"))
            .unwrap_or(false);
        if is_nvidia && let Some(p) = planes.as_mut() {
            p.overlay.clear();
        }
        let Ok(mut renderer) = tty.gpus.single_renderer(&primary) else {
            return;
        };
        let drm_output = match device
            .drm
            .lock()
            .initialize_output::<_, OutputElement<TtyRenderer<'_>>>(
                crtc,
                mode,
                &[connector.handle()],
                &output,
                planes,
                &mut renderer,
                &DrmOutputRenderElements::default(),
            ) {
            Ok(o) => o,
            Err(e) => {
                tracing::warn!(name, "cannot start the screen: {e}");
                self.display_handle.remove_global::<State>(global);
                return;
            }
        };
        tracing::info!(
            name,
            size = ?wl_mode.size,
            refresh = wl_mode.refresh,
            "screen connected"
        );
        device.surfaces.insert(
            crtc,
            Surface {
                output: output.clone(),
                connector,
                mode,
                global,
                drm_output,
                waiting_vblank: false,
                timer: None,
            },
        );
        self.add_output(&output);
        if self.space.outputs().count() == 1 {
            self.center_pointer();
        }
        self.loop_handle
            .insert_idle(move |state| state.render_tty(crtc));
    }

    fn connector_disconnected(&mut self, crtc: crtc::Handle) {
        let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_mut()) else {
            return;
        };
        device.disabled.remove(&crtc);
        let Some(surface) = device.surfaces.remove(&crtc) else {
            return;
        };
        if let Some(t) = surface.timer {
            self.loop_handle.remove(t);
        }
        tracing::info!(name = surface.output.name(), "screen disconnected");
        self.remove_output(&surface.output);
        self.display_handle.remove_global::<State>(surface.global);
    }

    /// The mode the config asks for, or the screen's preferred one. Without a refresh rate
    /// the highest one for the size is taken.
    fn pick_mode(
        &mut self,
        name: &str,
        connector: &connector::Info,
        want: Option<kwm_config::OutputMode>,
    ) -> Option<DrmMode> {
        let modes = connector.modes();
        let infos: Vec<ModeInfo> = modes
            .iter()
            .map(|m| ModeInfo {
                width: m.size().0 as i32,
                height: m.size().1 as i32,
                hz: Mode::from(*m).refresh as f64 / 1000.0,
                preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
            })
            .collect();
        match choose_mode(&infos, want) {
            Ok(i) => i.map(|i| modes[i]),
            Err(fallback) => {
                let want = want.expect("only a wanted mode can be missing");
                let mut sizes: Vec<String> = modes
                    .iter()
                    .map(|m| format!("{}x{}", m.size().0, m.size().1))
                    .collect();
                sizes.dedup();
                tracing::warn!(name, ?sizes, "the screen has no such mode");
                self.show_notice(
                    crate::notice::NoticeKind::Info,
                    format!(
                        "{name} has no mode {}x{}; it can do {}",
                        want.width,
                        want.height,
                        sizes.join(", ")
                    ),
                );
                fallback.map(|i| modes[i])
            }
        }
    }

    /// Applies the screen modes and on/off settings of a reloaded config.
    pub fn apply_output_modes(&mut self) {
        let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_ref()) else {
            return;
        };
        let surfaces: Vec<(crtc::Handle, connector::Info, DrmMode, String)> = device
            .surfaces
            .iter()
            .map(|(c, s)| (*c, s.connector.clone(), s.mode, s.output.name()))
            .collect();
        let disabled: Vec<(crtc::Handle, connector::Info)> = device
            .disabled
            .iter()
            .map(|(c, i)| (*c, i.clone()))
            .collect();
        for (crtc, connector, current, name) in surfaces {
            let config = self.config.output(&name).cloned();
            if config.as_ref().is_some_and(|c| c.off) {
                self.connector_disconnected(crtc);
                if let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_mut()) {
                    device.disabled.insert(crtc, connector);
                }
                continue;
            }
            let Some(mode) = self.pick_mode(&name, &connector, config.and_then(|c| c.mode)) else {
                continue;
            };
            if mode == current {
                continue;
            }
            let Some(tty) = tty_of(&mut self.backend) else {
                return;
            };
            let primary = tty.primary;
            let Some(surface) = tty.device.as_mut().and_then(|d| d.surfaces.get_mut(&crtc)) else {
                continue;
            };
            let Ok(mut renderer) = tty.gpus.single_renderer(&primary) else {
                continue;
            };
            match surface
                .drm_output
                .use_mode::<_, OutputElement<TtyRenderer<'_>>>(
                    mode,
                    &mut renderer,
                    &DrmOutputRenderElements::default(),
                ) {
                Ok(()) => {
                    surface.mode = mode;
                    let wl_mode = Mode::from(mode);
                    surface
                        .output
                        .change_current_state(Some(wl_mode), None, None, None);
                    tracing::info!(name, size = ?wl_mode.size, refresh = wl_mode.refresh, "mode changed");
                }
                Err(e) => tracing::warn!(name, "cannot change the mode: {e}"),
            }
        }
        for (crtc, connector) in disabled {
            let name = format!(
                "{}-{}",
                connector.interface().as_str(),
                connector.interface_id()
            );
            if !self.config.output(&name).is_some_and(|c| c.off) {
                if let Some(device) = tty_of(&mut self.backend).and_then(|t| t.device.as_mut()) {
                    device.disabled.remove(&crtc);
                }
                self.connector_connected(connector, crtc);
            }
        }
        self.arrange_outputs();
    }

    fn center_pointer(&mut self) {
        let Some(area) = self.output_area() else {
            return;
        };
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let center = (area.x + area.w / 2.0, area.y + area.h / 2.0).into();
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        let time = smithay::backend::input::InputTime::now();
        let under = self.surface_under(center);
        pointer.motion(
            self,
            under,
            &smithay::input::pointer::MotionEvent {
                location: center,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }

    fn input_device_added(&mut self, device: &mut smithay::reexports::input::Device) {
        let (touchpad, mouse) = (self.config.touchpad, self.config.mouse);
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if device.has_capability(DeviceCapability::Pointer)
            || device.has_capability(DeviceCapability::Keyboard)
        {
            apply_pointer_settings(device, touchpad, mouse);
            tty.devices.push(device.clone());
        }
    }

    /// Applies the touchpad and mouse settings of the config to the connected devices.
    pub fn apply_input_settings(&mut self) {
        let (touchpad, mouse) = (self.config.touchpad, self.config.mouse);
        if let Some(tty) = tty_of(&mut self.backend) {
            for device in &mut tty.devices {
                apply_pointer_settings(device, touchpad, mouse);
            }
        }
    }

    fn pause_session(&mut self) {
        tracing::info!("session paused (switched to another TTY)");
        self.release_all_keys();
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        tty.libinput.suspend();
        if let Some(device) = tty.device.as_mut() {
            device.drm.pause();
        }
    }

    fn activate_session(&mut self) {
        tracing::info!("session active again");
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if tty.libinput.resume().is_err() {
            tracing::error!("cannot resume input");
        }
        let Some(device) = tty.device.as_mut() else {
            return;
        };
        if let Err(e) = device.drm.lock().activate(false) {
            tracing::error!("cannot take the screens back: {e}");
        }
        let node = device.node;
        let crtcs: Vec<_> = device.surfaces.keys().copied().collect();
        for s in device.surfaces.values_mut() {
            s.waiting_vblank = false;
        }
        // Screens may have been plugged in or out while away.
        self.device_changed(node);
        for crtc in crtcs {
            self.loop_handle
                .insert_idle(move |state| state.render_tty(crtc));
        }
    }

    /// Switches to TTY `vt` (Ctrl+Alt+F1…F12).
    pub fn change_vt(&mut self, vt: i32) {
        if let Some(tty) = tty_of(&mut self.backend)
            && let Err(e) = tty.session.change_vt(vt)
        {
            tracing::warn!(vt, "cannot switch TTY: {e}");
        }
    }

    fn on_vblank(&mut self, crtc: crtc::Handle) {
        let Some(surface) = tty_of(&mut self.backend)
            .and_then(|t| t.device.as_mut())
            .and_then(|d| d.surfaces.get_mut(&crtc))
        else {
            return;
        };
        surface.waiting_vblank = false;
        if let Err(e) = surface.drm_output.frame_submitted() {
            tracing::warn!("frame not shown: {e:?}");
        }
        self.render_tty(crtc);
    }

    /// Draws a frame on one screen. Without changes on it nothing is sent to the screen and
    /// drawing is tried again after one refresh.
    pub fn render_tty(&mut self, crtc: crtc::Handle) {
        if self.needs_relayout {
            self.relayout();
        }
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        if !tty.session.is_active() {
            return;
        }
        let Some(surface) = tty.device.as_mut().and_then(|d| d.surfaces.get_mut(&crtc)) else {
            return;
        };
        if surface.waiting_vblank {
            return;
        }
        if let Some(t) = surface.timer.take() {
            self.loop_handle.remove(t);
        }
        let output = surface.output.clone();
        let Some(geometry) = self.space.output_geometry(&output) else {
            return;
        };
        let items = self.render_items();
        let banner = self.banner(&output);
        let pointer = self.seat.get_pointer().expect("seat has a pointer");
        let pointer_pos = pointer.current_location();
        let cursor_status = self.cursor_status.clone();
        let time = self.start_time.elapsed();
        let Some(tty) = tty_of(&mut self.backend) else {
            return;
        };
        let primary = tty.primary;
        let Some(surface) = tty.device.as_mut().and_then(|d| d.surfaces.get_mut(&crtc)) else {
            return;
        };
        let Ok(mut renderer) = tty.gpus.single_renderer(&primary) else {
            return;
        };
        let scale = output.current_scale().fractional_scale();
        let mut elements = Vec::new();
        if geometry.to_f64().contains(pointer_pos) {
            let pos = (pointer_pos - geometry.loc.to_f64()).to_physical(scale);
            let cursors = &mut tty.cursors;
            let name = match &cursor_status {
                smithay::input::pointer::CursorImageStatus::Named(icon) => icon.name(),
                _ => "default",
            };
            elements.extend(crate::render::cursor_elements(
                &mut renderer,
                &cursor_status,
                || cursors.frame(name, scale.ceil() as u32, time),
                pos,
                Scale::from(scale),
            ));
        }
        elements.extend(crate::render::output_elements(
            &mut renderer,
            &items,
            geometry.loc,
            scale,
            banner.as_ref(),
            output.current_mode().map_or(0, |m| m.size.w),
            Some(&output.name()),
        ));
        let result = surface.drm_output.render_frame(
            &mut renderer,
            &elements,
            CLEAR_COLOR,
            FrameFlags::DEFAULT,
        );
        drop(renderer);
        let mut retry = true;
        match result {
            Ok(frame) if !frame.is_empty => match surface.drm_output.queue_frame(()) {
                Ok(()) => {
                    surface.waiting_vblank = true;
                    retry = false;
                }
                Err(e) => tracing::warn!("cannot show the frame: {e}"),
            },
            Ok(_) => {}
            Err(e) => {
                let e = match e {
                    smithay::backend::drm::compositor::RenderFrameError::PrepareFrame(e) => {
                        SwapBuffersError::from(e)
                    }
                    e => SwapBuffersError::TemporaryFailure(format!("{e:?}").into()),
                };
                if let SwapBuffersError::ContextLost(cause) = &e
                    && matches!(
                        cause.downcast_ref::<DrmError>(),
                        Some(DrmError::TestFailed(_))
                    )
                    && let Some(device) = tty.device.as_mut()
                {
                    tracing::warn!("screen state lost, resetting it");
                    let _ = device.drm.device_mut().reset_state();
                } else {
                    tracing::warn!("drawing failed: {e:?}");
                }
            }
        }

        let refresh = output
            .current_mode()
            .map_or(60_000, |m| m.refresh.max(1000));
        let frame = Duration::from_micros(1_000_000_000 / refresh as u64);
        if retry {
            let token = self
                .loop_handle
                .insert_source(Timer::from_duration(frame), move |_, _, state| {
                    if let Some(s) = tty_of(&mut state.backend)
                        .and_then(|t| t.device.as_mut())
                        .and_then(|d| d.surfaces.get_mut(&crtc))
                    {
                        s.timer = None;
                    }
                    state.render_tty(crtc);
                    TimeoutAction::Drop
                })
                .ok();
            if let Some(s) = tty_of(&mut self.backend)
                .and_then(|t| t.device.as_mut())
                .and_then(|d| d.surfaces.get_mut(&crtc))
            {
                s.timer = token;
            }
        }

        self.refresh_snapshots();
        let time = self.start_time.elapsed();
        for window in self.space.elements() {
            window.send_frame(&output, time, Some(frame), |_, _| Some(output.clone()));
        }
    }

    /// Takes a picture of a window with the renderer of the primary GPU.
    pub fn tty_snapshot(
        &mut self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        geometry: smithay::utils::Rectangle<i32, smithay::utils::Logical>,
    ) -> Option<crate::snapshot::Snapshot> {
        let tty = tty_of(&mut self.backend)?;
        let primary = tty.primary;
        let renderer = tty.gpus.single_renderer(&primary).ok()?;
        crate::snapshot::take(&renderer, surface, geometry)
    }

    pub fn tty_import_dmabuf(
        &mut self,
        dmabuf: &smithay::backend::allocator::dmabuf::Dmabuf,
    ) -> bool {
        let Some(tty) = tty_of(&mut self.backend) else {
            return false;
        };
        let primary = tty.primary;
        tty.gpus
            .single_renderer(&primary)
            .and_then(|mut r| r.import_dmabuf(dmabuf, None))
            .is_ok()
    }

    /// Lets clients start using a new buffer on the GPU before it is drawn.
    pub fn tty_early_import(
        &mut self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) {
        if let Some(tty) = tty_of(&mut self.backend) {
            let primary = tty.primary;
            if let Err(e) = tty.gpus.early_import(primary, surface) {
                tracing::trace!("early import failed: {e}");
            }
        }
    }
}

struct ModeInfo {
    width: i32,
    height: i32,
    hz: f64,
    preferred: bool,
}

/// Index of the mode to use: the one the config asks for, or the preferred one (the first
/// when none is marked). Without a refresh rate the highest one for the size is taken. A size
/// the screen does not have gives `Err` with the preferred mode.
fn choose_mode(
    modes: &[ModeInfo],
    want: Option<kwm_config::OutputMode>,
) -> Result<Option<usize>, Option<usize>> {
    let preferred = modes
        .iter()
        .position(|m| m.preferred)
        .or((!modes.is_empty()).then_some(0));
    let Some(want) = want else {
        return Ok(preferred);
    };
    let same = modes
        .iter()
        .enumerate()
        .filter(|(_, m)| (m.width, m.height) == (want.width, want.height));
    let picked = match want.refresh {
        Some(r) => same.min_by(|(_, a), (_, b)| (a.hz - r).abs().total_cmp(&(b.hz - r).abs())),
        None => same.max_by(|(_, a), (_, b)| a.hz.total_cmp(&b.hz)),
    };
    picked.map(|(i, _)| Some(i)).ok_or(preferred)
}

fn tty_of(backend: &mut Backend) -> Option<&mut TtyData> {
    match backend {
        Backend::Tty(tty) => Some(tty),
        _ => None,
    }
}

fn apply_pointer_settings(
    device: &mut smithay::reexports::input::Device,
    touchpad: kwm_config::Pointer,
    mouse: kwm_config::Pointer,
) {
    let is_touchpad = device.config_tap_finger_count() > 0;
    let settings = if is_touchpad { touchpad } else { mouse };
    if is_touchpad {
        let _ = device.config_tap_set_enabled(settings.tap);
        let _ = device.config_dwt_set_enabled(settings.disable_while_typing);
    }
    if device.config_scroll_has_natural_scroll() {
        let _ = device.config_scroll_set_natural_scroll_enabled(settings.natural_scroll);
    }
    if device.config_accel_is_available() {
        let _ = device.config_accel_set_speed(settings.accel_speed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(width: i32, height: i32, hz: f64, preferred: bool) -> ModeInfo {
        ModeInfo {
            width,
            height,
            hz,
            preferred,
        }
    }

    #[test]
    fn modes_are_chosen_from_the_config_or_the_screen() {
        let modes = [
            m(1920, 1080, 60.0, false),
            m(1920, 1080, 144.0, true),
            m(1280, 720, 60.0, false),
        ];
        let want = |width, height, refresh| {
            Some(kwm_config::OutputMode {
                width,
                height,
                refresh,
            })
        };
        assert_eq!(choose_mode(&modes, None), Ok(Some(1)));
        assert_eq!(choose_mode(&modes, want(1920, 1080, None)), Ok(Some(1)));
        assert_eq!(
            choose_mode(&modes, want(1920, 1080, Some(59.9))),
            Ok(Some(0))
        );
        assert_eq!(choose_mode(&modes, want(1280, 720, None)), Ok(Some(2)));
        assert_eq!(choose_mode(&modes, want(800, 600, None)), Err(Some(1)));
        let unmarked = [m(1366, 768, 60.0, false)];
        assert_eq!(choose_mode(&unmarked, None), Ok(Some(0)));
        assert_eq!(choose_mode(&[], None), Ok(None));
    }
}
