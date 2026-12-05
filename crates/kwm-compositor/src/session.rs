//! kwm as the compositor of a Plasma session, in KWin's place. systemd starts it as
//! plasma-kwin_wayland.service (see scripts/startplasma-kwm); like kwin_wayland_wrapper it tells
//! the session where the display is and then takes org.kde.KWinWrapper to say it is ready.
//! At logout Plasma asks it to close the windows (org.kde.KWin.Session, served at /Session).

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use kwm_layout::WindowId;
use smithay::reexports::calloop::{
    RegistrationToken,
    channel::{self, Sender},
    timer::{TimeoutAction, Timer},
};
use zbus::{MatchRule, interface, message::Type, zvariant::Value};

use crate::state::{State, toplevel_names};

/// How long windows get to close before the user is asked, and before logging out anyway.
const ASK_AFTER: Duration = Duration::from_secs(10);
const GIVE_UP_AFTER: Duration = Duration::from_secs(120);

pub enum Request {
    CloseWindows(async_channel::Sender<bool>),
    Quit,
}

/// Tells programs started from now on by DBus and systemd where the display is, then says
/// the compositor is ready. The connection holds the name for as long as kwm runs.
pub fn announce(vars: &[(&str, String)]) -> zbus::Result<zbus::blocking::Connection> {
    let conn = zbus::blocking::Connection::session()?;
    let map: HashMap<&str, &str> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
    conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "UpdateActivationEnvironment",
        &(map,),
    )?;
    let list: Vec<String> = vars.iter().map(|(k, v)| format!("{k}={v}")).collect();
    // Without systemd (Plasma's classic boot) the DBus environment is enough.
    if let Err(e) = conn.call_method(
        Some("org.freedesktop.systemd1"),
        "/org/freedesktop/systemd1",
        Some("org.freedesktop.systemd1.Manager"),
        "SetEnvironment",
        &(list,),
    ) {
        tracing::warn!("cannot pass the display to systemd: {e}");
    }
    conn.request_name("org.kde.KWinWrapper")?;
    Ok(conn)
}

pub struct SessionObject {
    pub tx: Sender<Request>,
}

#[interface(name = "org.kde.KWin.Session")]
impl SessionObject {
    #[zbus(name = "setState")]
    fn set_state(&self, _state: u32) {}

    #[zbus(name = "loadSession")]
    fn load_session(&self, _name: String) {}

    #[zbus(name = "aboutToSaveSession")]
    fn about_to_save_session(&self, _name: String) {}

    #[zbus(name = "finishSaveSession")]
    fn finish_save_session(&self, _name: String) {}

    #[zbus(name = "quit")]
    fn quit(&self) {
        let _ = self.tx.send(Request::Quit);
    }

    /// Asks every window to close; true once they all have (the logout goes on), false if
    /// the user cancels.
    #[zbus(name = "closeWaylandWindows")]
    async fn close_wayland_windows(&self) -> zbus::fdo::Result<bool> {
        let (reply, answer) = async_channel::bounded(1);
        self.tx
            .send(Request::CloseWindows(reply))
            .map_err(|_| zbus::fdo::Error::Failed("kwm is stopping".into()))?;
        answer
            .recv()
            .await
            .map_err(|_| zbus::fdo::Error::Failed("kwm is stopping".into()))
    }
}

pub struct Logout {
    windows: HashSet<WindowId>,
    reply: async_channel::Sender<bool>,
    generation: u64,
    notification: Arc<AtomicU32>,
    tokens: Vec<RegistrationToken>,
}

impl State {
    pub fn session_request(&mut self, request: Request) {
        match request {
            Request::Quit => self.loop_signal.stop(),
            Request::CloseWindows(reply) => self.close_all_windows(reply),
        }
    }

    fn close_all_windows(&mut self, reply: async_channel::Sender<bool>) {
        if self.logout.is_some() {
            let _ = reply.try_send(false);
            return;
        }
        let windows: HashSet<WindowId> = self
            .windows
            .keys()
            .copied()
            .filter(|id| !self.shell_windows.contains_key(id))
            .collect();
        tracing::info!(count = windows.len(), "closing the windows for logout");
        if windows.is_empty() {
            let _ = reply.try_send(true);
            return;
        }
        for id in &windows {
            if let Some(t) = self.windows.get(id).and_then(|w| w.toplevel()) {
                t.send_close();
            }
        }
        self.logout_generation += 1;
        let generation = self.logout_generation;
        let mut tokens = Vec::new();
        let ask =
            self.loop_handle
                .insert_source(Timer::from_duration(ASK_AFTER), move |_, _, state| {
                    state.ask_about_logout(generation);
                    TimeoutAction::Drop
                });
        let give_up = self.loop_handle.insert_source(
            Timer::from_duration(GIVE_UP_AFTER),
            move |_, _, state| {
                tracing::info!("not every window closed; logging out anyway");
                state.finish_closing(generation, true);
                TimeoutAction::Drop
            },
        );
        tokens.extend(ask.ok());
        tokens.extend(give_up.ok());
        self.logout = Some(Logout {
            windows,
            reply,
            generation,
            notification: Arc::new(AtomicU32::new(0)),
            tokens,
        });
    }

    /// Called when a window goes away; the logout goes on once the last one has closed.
    pub fn window_closed_for_logout(&mut self, id: WindowId) {
        let Some(closing) = &mut self.logout else {
            return;
        };
        closing.windows.remove(&id);
        if closing.windows.is_empty() {
            let generation = closing.generation;
            self.finish_closing(generation, true);
        }
    }

    fn finish_closing(&mut self, generation: u64, ok: bool) {
        if self.logout.as_ref().map(|c| c.generation) != Some(generation) {
            return;
        }
        let Some(closing) = self.logout.take() else {
            return;
        };
        for token in closing.tokens {
            self.loop_handle.remove(token);
        }
        let id = closing.notification.load(Ordering::Acquire);
        if id != 0 {
            std::thread::spawn(move || close_notification(id));
        }
        tracing::info!(ok, "logout window closing finished");
        let _ = closing.reply.try_send(ok);
    }

    /// Like KWin: a notification naming the programs still open, with Cancel Logout and Log
    /// Out Anyway.
    fn ask_about_logout(&mut self, generation: u64) {
        let Some(closing) = &self.logout else {
            return;
        };
        if closing.generation != generation {
            return;
        }
        let mut apps: Vec<String> = closing
            .windows
            .iter()
            .filter_map(|id| self.windows.get(id)?.toplevel().map(toplevel_names))
            .map(|(app_id, title)| title.or(app_id).unwrap_or_default())
            .filter(|n| !n.is_empty())
            .collect();
        apps.sort();
        apps.dedup();
        let notification = closing.notification.clone();
        let (tx, rx) = channel::channel::<bool>();
        match self.loop_handle.insert_source(rx, move |event, _, state| {
            if let channel::Event::Msg(ok) = event {
                state.finish_closing(generation, ok);
            }
        }) {
            Ok(token) => {
                if let Some(c) = &mut self.logout {
                    c.tokens.push(token);
                }
            }
            Err(e) => {
                tracing::warn!("cannot ask about the logout: {e}");
                return;
            }
        }
        std::thread::spawn(move || {
            match ask(&apps, &notification) {
                Ok(Some(ok)) => {
                    let _ = tx.send(ok);
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("logout notification failed: {e}"),
            };
        });
    }
}

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

/// Shows the notification and waits for the answer: Some(true) to log out anyway,
/// Some(false) to cancel.
fn ask(apps: &[String], id_out: &AtomicU32) -> zbus::Result<Option<bool>> {
    let conn = zbus::blocking::Connection::session()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface(NOTIFICATIONS)?
        .build();
    let signals = zbus::blocking::MessageIterator::for_match_rule(rule, &conn, None)?;
    let body = format!(
        "The following applications did not close:\n{}\nLogging out anyway in 2 minutes.",
        apps.iter()
            .map(|a| format!("• {a}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let hints: HashMap<&str, Value> = HashMap::from([("urgency", Value::U8(2))]);
    let reply = conn.call_method(
        Some(NOTIFICATIONS),
        NOTIFICATIONS_PATH,
        Some(NOTIFICATIONS),
        "Notify",
        &(
            "kwm",
            0u32,
            "system-log-out",
            "Logging out",
            body,
            vec!["cancel", "Cancel Logout", "quit", "Log Out Anyway"],
            hints,
            0i32,
        ),
    )?;
    let id: u32 = reply.body().deserialize()?;
    id_out.store(id, Ordering::Release);
    for message in signals {
        let message = message?;
        let header = message.header();
        match header.member().map(|m| m.as_str()) {
            Some("ActionInvoked") => {
                let (n, action): (u32, String) = message.body().deserialize()?;
                if n == id {
                    return Ok(Some(action == "quit"));
                }
            }
            Some("NotificationClosed") => {
                let (n, _reason): (u32, u32) = message.body().deserialize()?;
                if n == id {
                    return Ok(Some(false));
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

fn close_notification(id: u32) {
    if let Ok(conn) = zbus::blocking::Connection::session() {
        let _ = conn.call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            "CloseNotification",
            &(id,),
        );
    }
}
