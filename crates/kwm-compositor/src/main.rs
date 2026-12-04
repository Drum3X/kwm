mod backend;
mod handlers;
mod input;
mod ipc;
mod render;
mod spawn;
mod state;

use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use kwm_ipc::{Reply, Request};
use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use crate::state::State;

#[derive(Parser)]
#[command(
    name = "kwm",
    version,
    about = "Tiling Wayland compositor for KDE Plasma"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,

    /// Where to show the output: a window inside the current session, or nowhere (tests).
    #[arg(long, value_enum, default_value_t = BackendKind::Winit)]
    backend: BackendKind,

    /// Extra config file, read over $XDG_CONFIG_HOME/kwm/config.toml (repeatable; later files
    /// win).
    #[arg(long)]
    config: Vec<PathBuf>,

    /// Output size for the headless backend.
    #[arg(long, default_value = "1920x1080", value_parser = parse_size)]
    size: (i32, i32),

    /// Program to start once the compositor is ready (repeatable).
    #[arg(long = "spawn", value_name = "COMMAND")]
    spawn: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendKind {
    Winit,
    Headless,
}

#[derive(Subcommand)]
enum Cmd {
    /// Talk to a running kwm (uses $KWM_SOCKET).
    Msg {
        /// Print the raw JSON reply.
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        request: MsgCmd,
    },
}

#[derive(Subcommand)]
enum MsgCmd {
    Version,
    Windows,
    Outputs,
    Workspaces,
    /// Run an action in config syntax, e.g. `kwm msg action focus-left`.
    Action {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        action: Vec<String>,
    },
    /// Save the first output as a PNG file.
    Screenshot {
        path: PathBuf,
    },
    /// Press or release a key by its Linux evdev code, e.g. `kwm msg key 31 down` for S.
    Key {
        code: u32,
        #[arg(value_parser = ["down", "up"])]
        state: String,
    },
}

fn parse_size(s: &str) -> Result<(i32, i32), String> {
    let (w, h) = s.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    let w: i32 = w.parse().map_err(|_| "bad width")?;
    let h: i32 = h.parse().map_err(|_| "bad height")?;
    if w < 64 || h < 64 {
        return Err("size is too small".into());
    }
    Ok((w, h))
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Cmd::Msg { json, request }) => msg(json, request),
        None => run(cli),
    }
}

fn msg(json: bool, cmd: MsgCmd) -> anyhow::Result<()> {
    let request = match cmd {
        MsgCmd::Version => Request::Version,
        MsgCmd::Windows => Request::Windows,
        MsgCmd::Outputs => Request::Outputs,
        MsgCmd::Workspaces => Request::Workspaces,
        MsgCmd::Action { action } => Request::Action {
            action: action.join(" "),
        },
        MsgCmd::Screenshot { path } => Request::Screenshot {
            path: std::path::absolute(&path)?,
        },
        MsgCmd::Key { code, state } => Request::Key {
            code,
            pressed: state == "down",
        },
    };
    let socket = kwm_ipc::socket_from_env()?;
    let reply = kwm_ipc::send(&socket, &request)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
        return Ok(());
    }
    match reply {
        Reply::Ok => {}
        Reply::Version { version } => println!("{version}"),
        Reply::Windows { windows } => {
            for w in windows {
                println!(
                    "{}{} ws{} {} {:?} {}x{}+{}+{}{}{}",
                    if w.focused { "*" } else { " " },
                    w.id,
                    w.workspace,
                    w.app_id.as_deref().unwrap_or("-"),
                    w.title.as_deref().unwrap_or(""),
                    w.width,
                    w.height,
                    w.x,
                    w.y,
                    if w.floating { " (floating)" } else { "" },
                    if w.visible { "" } else { " (hidden)" },
                );
            }
        }
        Reply::Outputs { outputs } => {
            for o in outputs {
                println!("{} {}x{} scale {}", o.name, o.width, o.height, o.scale);
            }
        }
        Reply::Workspaces { workspaces } => {
            for w in workspaces {
                let ids: Vec<String> = w
                    .windows
                    .iter()
                    .map(|id| match w.focused_window == Some(*id) {
                        true => format!("*{id}"),
                        false => id.to_string(),
                    })
                    .collect();
                println!(
                    "{}{} {} [{}]",
                    if w.active { "*" } else { " " },
                    w.number,
                    w.layout,
                    ids.join(" ")
                );
            }
        }
        Reply::Error { message } => bail!(message),
    }
    Ok(())
}

fn run(cli: Cli) -> anyhow::Result<()> {
    init_logging();

    let config_files: Vec<(PathBuf, bool)> = kwm_config::Config::default_path()
        .map(|p| (p, true))
        .into_iter()
        .chain(cli.config.into_iter().map(|p| (p, false)))
        .collect();
    let config = load_config(&config_files).context("loading config")?;

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    let display: Display<State> = Display::new()?;
    let mut state = State::new(&mut event_loop, display, config, config_files, cli.backend)?;

    match cli.backend {
        BackendKind::Winit => backend::winit::init(&mut event_loop, &mut state)?,
        BackendKind::Headless => backend::headless::init(&mut event_loop, &mut state, cli.size)?,
    }

    for cmd in state.config.startup.clone() {
        state.spawn(&cmd);
    }
    for cmd in &cli.spawn {
        match shlex_split(cmd) {
            Some(argv) => state.spawn(&argv),
            None => tracing::warn!("cannot parse --spawn {cmd:?}"),
        }
    }

    tracing::info!(
        socket = ?state.socket_name,
        ipc = %state.ipc_path.display(),
        "kwm is running"
    );
    let result = event_loop.run(None, &mut state, |state| state.after_dispatch());
    let _ = std::fs::remove_file(&state.ipc_path);
    result?;
    Ok(())
}

fn shlex_split(s: &str) -> Option<Vec<String>> {
    shlex::split(s).filter(|v| !v.is_empty())
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

pub fn load_config(files: &[(PathBuf, bool)]) -> Result<kwm_config::Config, kwm_config::Error> {
    let files: Vec<_> = files.iter().map(|(p, o)| (p.as_path(), *o)).collect();
    kwm_config::Config::load_files(&files)
}
