use smithay::{
    backend::input::{ButtonState, InputTime, KeyState},
    input::keyboard::Keycode,
};
use std::{
    ffi::OsStr,
    io::{ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
};

use anyhow::Context;
use kwm_config::Action;
use kwm_ipc::{OutputInfo, Reply, Request};
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic};

use crate::state::State;

const MAX_REQUEST: usize = 64 * 1024;

pub fn init(
    handle: &LoopHandle<'static, State>,
    wayland_socket: &OsStr,
) -> anyhow::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .context("XDG_RUNTIME_DIR is not set")?;
    let path = dir.join(format!(
        "kwm.{}.{}.sock",
        wayland_socket.to_string_lossy(),
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let listener =
        UnixListener::bind(&path).with_context(|| format!("binding {}", path.display()))?;
    listener.set_nonblocking(true)?;

    handle
        .insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, listener, state| {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => state.add_ipc_client(stream),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => {
                            tracing::warn!("IPC accept failed: {e}");
                            break;
                        }
                    }
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| anyhow::anyhow!("IPC source: {e}"))?;
    Ok(path)
}

impl State {
    fn add_ipc_client(&mut self, stream: UnixStream) {
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let mut buf = Vec::new();
        let res = self.loop_handle.insert_source(
            Generic::new(stream, Interest::READ, Mode::Level),
            move |_, stream, state| {
                let mut chunk = [0u8; 4096];
                loop {
                    // SAFETY: the stream is not dropped or closed while we hold this reference.
                    let stream = unsafe { stream.get_mut() };
                    match stream.read(&mut chunk) {
                        Ok(0) => return Ok(PostAction::Remove),
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(end) = buf.iter().position(|b| *b == b'\n') {
                                let reply = match serde_json::from_slice::<Request>(&buf[..end]) {
                                    Ok(req) => state.handle_ipc(req),
                                    Err(e) => Reply::Error {
                                        message: format!("bad request: {e}"),
                                    },
                                };
                                let _ = stream.set_nonblocking(false);
                                let _ = stream.write_all(&kwm_ipc::encode(&reply));
                                return Ok(PostAction::Remove);
                            }
                            if buf.len() > MAX_REQUEST {
                                return Ok(PostAction::Remove);
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => {
                            return Ok(PostAction::Continue);
                        }
                        Err(_) => return Ok(PostAction::Remove),
                    }
                }
            },
        );
        if let Err(e) = res {
            tracing::warn!("IPC client source: {e}");
        }
    }

    pub fn handle_ipc(&mut self, request: Request) -> Reply {
        match request {
            Request::Version => Reply::Version {
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            Request::Windows => {
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Windows {
                    windows: self.window_info(),
                }
            }
            Request::Workspaces => Reply::Workspaces {
                workspaces: self.workspace_info(),
            },
            Request::Outputs => Reply::Outputs {
                outputs: self
                    .space
                    .outputs()
                    .filter_map(|o| {
                        let geo = self.space.output_geometry(o)?;
                        Some(OutputInfo {
                            name: o.name(),
                            x: geo.loc.x,
                            y: geo.loc.y,
                            width: geo.size.w,
                            height: geo.size.h,
                            scale: o.current_scale().fractional_scale(),
                            refresh: o.current_mode().map_or(0.0, |m| m.refresh as f64 / 1000.0),
                            focused: o.name() == self.workspaces.focused_screen(),
                        })
                    })
                    .collect(),
            },
            Request::Action { action } => match action.parse::<Action>() {
                Ok(action) => {
                    self.run_action(action);
                    if self.needs_relayout {
                        self.relayout();
                    }
                    Reply::Ok
                }
                Err(message) => Reply::Error { message },
            },
            Request::Swipe {
                phase,
                fingers,
                dx,
                dy,
                time_us,
            } => {
                use kwm_ipc::SwipePhase;
                match phase {
                    SwipePhase::Begin => self.swipe_begin(fingers),
                    SwipePhase::Update => self.swipe_update(dx, dy, time_us),
                    SwipePhase::End => self.swipe_end(false, time_us),
                    SwipePhase::Cancel => self.swipe_end(true, time_us),
                }
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::Key { code, pressed } => {
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                self.handle_key(Keycode::new(code + 8), state, InputTime::now());
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::PointerMotion { x, y } => {
                self.pointer_motion((x, y).into(), InputTime::now());
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::PointerButton { button, pressed } => {
                let state = if pressed {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                self.pointer_button(button, state, InputTime::now());
                if self.needs_relayout {
                    self.relayout();
                }
                Reply::Ok
            }
            Request::Screenshot { path, output } => {
                if self.needs_relayout {
                    self.relayout();
                }
                match self.screenshot(&path, output.as_deref()) {
                    Ok(()) => Reply::Ok,
                    Err(e) => Reply::Error {
                        message: format!("{e:#}"),
                    },
                }
            }
        }
    }
}
