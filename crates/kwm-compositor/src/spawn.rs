use std::{os::unix::process::CommandExt, process::Command};

use crate::state::State;

impl State {
    /// Starts a program as a client of this compositor. It runs in its own process group so
    /// it survives the compositor's terminal, and a thread reaps it when it exits.
    pub fn spawn(&self, argv: &[String]) {
        let Some((program, args)) = argv.split_first() else {
            return;
        };
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env("WAYLAND_DISPLAY", &self.socket_name)
            .env(kwm_ipc::SOCKET_ENV, &self.ipc_path)
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .envs(
                self.satellite
                    .as_ref()
                    .map(|s| ("DISPLAY", s.display_name.as_str())),
            )
            .process_group(0);
        match cmd.spawn() {
            Ok(mut child) => {
                let name = program.clone();
                std::thread::spawn(move || match child.wait() {
                    Ok(status) if !status.success() => {
                        tracing::debug!("{name} exited with {status}")
                    }
                    Err(e) => tracing::warn!("waiting for {name}: {e}"),
                    _ => {}
                });
            }
            Err(e) => tracing::warn!("cannot start {program}: {e}"),
        }
    }
}
