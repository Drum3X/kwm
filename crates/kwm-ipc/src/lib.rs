//! IPC between the compositor and `kwm msg`: one JSON request per connection, one JSON
//! reply, each on a single line.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// Environment variable the compositor sets for its children.
pub const SOCKET_ENV: &str = "KWM_SOCKET";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum Request {
    Version,
    Windows,
    Outputs,
    Workspaces,
    /// An action in config syntax, e.g. `"focus-left"` or `"spawn foot"`.
    Action {
        action: String,
    },
    /// Renders a screen (the first one when not given) into a PNG file.
    Screenshot {
        path: PathBuf,
        #[serde(default)]
        output: Option<String>,
    },
    /// Feeds a key event through the normal keyboard path, as if typed. `code` is the Linux
    /// evdev key code (KEY_A is 30). Meant for tests and debugging.
    Key {
        code: u32,
        pressed: bool,
    },
    /// Feeds a touchpad swipe as if made with `fingers` fingers: begins it, moves it by `dx`,
    /// `dy` at `time_us`, or ends it. Meant for tests and debugging.
    Swipe {
        phase: SwipePhase,
        fingers: u32,
        dx: f64,
        dy: f64,
        time_us: u64,
    },
    /// Moves the pointer to a position in logical output coordinates, as if the mouse moved.
    PointerMotion {
        x: f64,
        y: f64,
    },
    /// Presses or releases a mouse button (Linux code: BTN_LEFT is 272, BTN_RIGHT 273).
    PointerButton {
        button: u32,
        pressed: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "kebab-case")]
pub enum Reply {
    Ok,
    Version { version: String },
    Windows { windows: Vec<WindowInfo> },
    Outputs { outputs: Vec<OutputInfo> },
    Workspaces { workspaces: Vec<WorkspaceInfo> },
    Error { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwipePhase {
    Begin,
    Update,
    End,
    Cancel,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: u64,
    pub app_id: Option<String>,
    pub title: Option<String>,
    /// Logical position and size of the window's geometry on the output.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub focused: bool,
    pub visible: bool,
    /// One-based workspace number.
    #[serde(default)]
    pub workspace: usize,
    #[serde(default)]
    pub floating: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    /// One-based, as in `focus-workspace N`.
    pub number: usize,
    pub layout: String,
    /// Window ids in layout order.
    pub windows: Vec<u64>,
    pub focused_window: Option<u64>,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputInfo {
    pub name: String,
    #[serde(default)]
    pub x: i32,
    #[serde(default)]
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    /// Refresh rate in Hz.
    #[serde(default)]
    pub refresh: f64,
    /// Keyboard focus and new windows go to this screen.
    #[serde(default)]
    pub focused: bool,
}

#[derive(Debug)]
pub enum Error {
    NoSocket,
    Io(std::io::Error),
    Json(serde_json::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoSocket => write!(f, "{SOCKET_ENV} is not set; is kwm running?"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Json(e) => write!(f, "bad message: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

pub fn socket_from_env() -> Result<PathBuf, Error> {
    std::env::var_os(SOCKET_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or(Error::NoSocket)
}

pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(msg).expect("IPC messages always serialize");
    line.push(b'\n');
    line
}

pub fn send(socket: &Path, request: &Request) -> Result<Reply, Error> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.write_all(&encode(request))?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let req = Request::Action {
            action: "focus-left".into(),
        };
        assert_eq!(
            encode(&req),
            b"{\"request\":\"action\",\"action\":\"focus-left\"}\n"
        );
        let reply: Reply = serde_json::from_str(r#"{"reply":"error","message":"nope"}"#).unwrap();
        assert_eq!(
            reply,
            Reply::Error {
                message: "nope".into()
            }
        );
    }

    #[test]
    fn round_trip_over_a_socket() {
        let dir = std::env::temp_dir().join(format!("kwm-ipc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let req: Request = serde_json::from_str(&line).unwrap();
            assert_eq!(req, Request::Version);
            (&stream)
                .write_all(&encode(&Reply::Version {
                    version: "x".into(),
                }))
                .unwrap();
        });
        let reply = send(&path, &Request::Version).unwrap();
        server.join().unwrap();
        assert_eq!(
            reply,
            Reply::Version {
                version: "x".into()
            }
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
