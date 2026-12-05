mod anim;
mod backend;
mod cursor;
mod gestures;
mod globalaccel;
mod handlers;
mod input;
mod ipc;
mod kde;
mod layers;
mod notice;
mod outputs;
mod render;
mod session;
mod snapshot;
mod spawn;
mod state;
mod virtual_desktops;
mod window_management;
mod xkb;
mod xwayland;

use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand, ValueEnum};
use kwm_ipc::{Reply, Request};
use smithay::reexports::{
    calloop::{
        EventLoop, channel, ping,
        timer::{TimeoutAction, Timer},
    },
    wayland_server::Display,
};

use crate::state::State;

/// How often kwm looks at the config file for changes.
const CONFIG_CHECK: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Parser)]
#[command(
    name = "kwm",
    version,
    about = "Tiling Wayland compositor for KDE Plasma"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,

    /// Where to show the output: a window inside the current session (winit), the real
    /// screens from a TTY (tty), or nowhere (headless, for tests). By default a window when
    /// started inside a graphical session, the screens otherwise.
    #[arg(long, value_enum)]
    backend: Option<BackendKind>,

    /// Config file; default is $XDG_CONFIG_HOME/kwm/config.toml.
    #[arg(long)]
    config: Option<PathBuf>,

    /// Screen sizes for the headless backend, one per screen: 1920x1080,1280x1024
    #[arg(long, default_value = "1920x1080", value_parser = parse_size, value_delimiter = ',')]
    size: Vec<(i32, i32)>,

    /// Program to start once the compositor is ready (repeatable).
    #[arg(long = "spawn", value_name = "COMMAND")]
    spawn: Vec<String>,

    /// Run as the compositor of a Plasma session, in place of KWin (started by
    /// startplasma-kwm through systemd). Implies the tty backend.
    #[arg(long)]
    plasma_session: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum BackendKind {
    Winit,
    Headless,
    Tty,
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
    /// Check a config file without starting kwm; default is $XDG_CONFIG_HOME/kwm/config.toml.
    CheckConfig { path: Option<PathBuf> },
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
    /// Save a screen (the first one by default) as a PNG file.
    Screenshot {
        path: PathBuf,
        #[arg(long)]
        output: Option<String>,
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
        Some(Cmd::CheckConfig { path }) => check_config(path.or(cli.config)),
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
        MsgCmd::Screenshot { path, output } => Request::Screenshot {
            path: std::path::absolute(&path)?,
            output,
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
                println!(
                    "{}{} {}x{}+{}+{} scale {} {:.2} Hz",
                    if o.focused { "*" } else { " " },
                    o.name,
                    o.width,
                    o.height,
                    o.x,
                    o.y,
                    o.scale,
                    o.refresh
                );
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
    let session_backend = cli.plasma_session.then_some(BackendKind::Tty);
    let backend_kind = cli.backend.or(session_backend).unwrap_or_else(|| {
        let graphical = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
            .iter()
            .any(|v| std::env::var_os(v).is_some());
        if graphical {
            BackendKind::Winit
        } else {
            BackendKind::Tty
        }
    });
    init_logging(backend_kind == BackendKind::Tty);
    if backend_kind == BackendKind::Tty {
        set_session_env();
    }

    let config_path = cli.config.or_else(kwm_config::Config::default_path);
    // A broken config never stops kwm: it starts with the defaults and shows the error.
    let (config, config_error) = match config_path.as_deref().map(kwm_config::Config::load) {
        Some(Ok(config)) => (config, None),
        Some(Err(e)) => {
            tracing::warn!("config not loaded, using the defaults: {e}");
            (kwm_config::Config::default(), Some(e))
        }
        None => (kwm_config::Config::default(), None),
    };

    let mut event_loop: EventLoop<State> = EventLoop::try_new()?;
    stop_on_signals(&event_loop)?;
    let display: Display<State> = Display::new()?;
    let mut state = State::new(&mut event_loop, display, config, config_path, backend_kind)?;
    state.config_stamp = state.config_file_stamp();
    if let Some(e) = config_error {
        state.show_notice(
            notice::NoticeKind::Error,
            format!("Config error, using the defaults:\n{e}"),
        );
    }
    event_loop
        .handle()
        .insert_source(Timer::from_duration(CONFIG_CHECK), |_, _, state| {
            state.check_config_file();
            TimeoutAction::ToDuration(CONFIG_CHECK)
        })
        .map_err(|e| anyhow::anyhow!("config timer: {e}"))?;

    match backend_kind {
        BackendKind::Winit => backend::winit::init(&mut event_loop, &mut state)?,
        BackendKind::Tty => backend::tty::init(&mut event_loop, &mut state)?,
        BackendKind::Headless => backend::headless::init(&mut event_loop, &mut state, &cli.size)?,
    }

    // Tests run headless and must not take the session's shortcut service; KWM_GLOBAL_SHORTCUTS
    // (0 or 1) overrides.
    let wanted = match std::env::var("KWM_GLOBAL_SHORTCUTS").as_deref() {
        Ok("0") => false,
        Ok(_) => true,
        Err(_) => backend_kind != BackendKind::Headless,
    };
    if wanted {
        let (tx, rx) = channel::channel();
        event_loop
            .handle()
            .insert_source(rx, |event, _, state| {
                if let channel::Event::Msg(request) = event {
                    state.session_request(request);
                }
            })
            .map_err(|e| anyhow::anyhow!("session channel: {e}"))?;
        state.globalaccel = globalaccel::GlobalAccel::start(tx);
    }
    state.setup_xwayland();
    if cli.plasma_session {
        let mut vars = vec![
            (
                "WAYLAND_DISPLAY",
                state.socket_name.to_string_lossy().into_owned(),
            ),
            (
                kwm_ipc::SOCKET_ENV,
                state.ipc_path.to_string_lossy().into_owned(),
            ),
        ];
        if let Some(sat) = &state.satellite {
            vars.push(("DISPLAY", sat.display_name.clone()));
        }
        state.session_bus = Some(session::announce(&vars).context("announcing the session")?);
        tracing::info!("Plasma session: ready");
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

static STOP: std::sync::OnceLock<ping::Ping> = std::sync::OnceLock::new();

extern "C" fn on_stop_signal(_: libc::c_int) {
    if let Some(p) = STOP.get() {
        p.ping();
    }
}

/// SIGTERM (systemd stopping the session) and SIGINT end kwm cleanly. A handler rather than
/// a blocked signal mask, so programs kwm starts get the default behaviour.
fn stop_on_signals(event_loop: &EventLoop<State>) -> anyhow::Result<()> {
    let (ping, source) = ping::make_ping()?;
    event_loop
        .handle()
        .insert_source(source, |_, _, state| {
            tracing::info!("asked to stop");
            state.loop_signal.stop();
        })
        .map_err(|e| anyhow::anyhow!("signal source: {e}"))?;
    let _ = STOP.set(ping);
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler only reads a OnceLock and writes to an eventfd.
        unsafe {
            libc::signal(signal, on_stop_signal as *const () as libc::sighandler_t);
        }
    }
    Ok(())
}

fn shlex_split(s: &str) -> Option<Vec<String>> {
    shlex::split(s).filter(|v| !v.is_empty())
}

fn init_logging(to_file: bool) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    // On a TTY the screen belongs to kwm, so the log goes to a file that outlives a crash.
    let file = to_file.then(log_file).flatten();
    match file {
        Some((path, file)) => {
            eprintln!("kwm: log in {}", path.display());
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .init();
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                tracing::error!(
                    "kwm crashed: {info}\n{}",
                    std::backtrace::Backtrace::force_capture()
                );
                default_hook(info);
            }));
        }
        None => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}

/// $XDG_STATE_HOME/kwm/kwm.log; the log of the previous run is kept as kwm.log.old.
fn log_file() -> Option<(PathBuf, std::fs::File)> {
    let dir = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?
        .join("kwm");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("kwm.log");
    let _ = std::fs::rename(&path, dir.join("kwm.log.old"));
    let file = std::fs::File::create(&path).ok()?;
    Some((path, file))
}

/// What programs started in a session of their own expect to find.
fn set_session_env() {
    // SAFETY: called before any other thread is started.
    unsafe {
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
        if std::env::var_os("XDG_CURRENT_DESKTOP").is_none() {
            std::env::set_var("XDG_CURRENT_DESKTOP", "KDE");
            std::env::set_var("KDE_SESSION_VERSION", "6");
        }
    }
}

fn check_config(path: Option<PathBuf>) -> anyhow::Result<()> {
    let Some(path) = path.or_else(kwm_config::Config::default_path) else {
        bail!("no config path: set XDG_CONFIG_HOME or HOME");
    };
    if !path.exists() {
        println!(
            "{} does not exist; kwm would use the defaults",
            path.display()
        );
        return Ok(());
    }
    kwm_config::Config::load(&path)?;
    println!("{} is valid", path.display());
    Ok(())
}
