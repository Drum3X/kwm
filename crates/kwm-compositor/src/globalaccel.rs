//! Plasma's global shortcut service (org.kde.kglobalaccel), which KWin runs inside itself:
//! applications register their shortcuts over DBus, kwm matches key presses against them and
//! signals the application. Shortcuts of .desktop files (Ctrl+Alt+T for Konsole and the like)
//! start the program. The registry itself is kwm_kde::globalaccel.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use kwm_kde::globalaccel::{ActionId, Registry, Trigger};
use serde::{Deserialize, Serialize};
use zbus::{
    interface,
    object_server::SignalEmitter,
    zvariant::{OwnedObjectPath, OwnedValue, Type},
};

use crate::state::State;

/// A QKeySequence on the bus: four Qt key combinations, unused ones 0.
#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq)]
pub struct KeySeq {
    keys: Vec<i32>,
}

impl KeySeq {
    fn of(key: i32) -> Self {
        Self {
            keys: vec![key, 0, 0, 0],
        }
    }

    fn first(&self) -> i32 {
        self.keys.first().copied().unwrap_or(0)
    }
}

/// KGlobalShortcutInfo on the bus.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ShortcutInfo {
    unique: String,
    friendly: String,
    component_unique: String,
    component_friendly: String,
    context_unique: String,
    context_friendly: String,
    keys: Vec<i32>,
    default_keys: Vec<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct MatchType {
    value: i32,
}

type Shared = Arc<Mutex<Registry>>;

pub struct GlobalAccel {
    pub registry: Shared,
    /// The focused screen, for org.kde.KWin.activeOutputName.
    pub active_output: Arc<Mutex<String>>,
    conn: zbus::blocking::Connection,
}

fn infos(reg: &Registry, component: &str) -> Vec<ShortcutInfo> {
    let Some(c) = reg.components.get(component) else {
        return Vec::new();
    };
    c.actions
        .iter()
        .map(|a| ShortcutInfo {
            unique: a.unique.clone(),
            friendly: a.friendly.clone(),
            component_unique: c.unique.clone(),
            component_friendly: c.friendly.clone(),
            context_unique: "default".into(),
            context_friendly: "Default Context".into(),
            keys: a.keys.clone(),
            default_keys: a.default_keys.clone(),
        })
        .collect()
}

struct Service {
    reg: Shared,
    /// Set once the connection is up; used to add component objects.
    conn: Arc<std::sync::OnceLock<zbus::blocking::Connection>>,
}

impl Service {
    /// Adds the object of a component. The object server is locked while a call is being
    /// handled, so this happens on another thread once the call is done.
    fn serve_later(&self, unique: &str, path: String) {
        let (Some(conn), reg, unique) = (
            self.conn.get().cloned(),
            self.reg.clone(),
            unique.to_string(),
        ) else {
            return;
        };
        std::thread::spawn(move || {
            let _ = conn
                .object_server()
                .at(path, ComponentObject { reg, unique });
        });
    }
}

#[interface(name = "org.kde.KGlobalAccel")]
impl Service {
    #[zbus(name = "allComponents")]
    fn all_components(&self) -> Vec<OwnedObjectPath> {
        let reg = self.reg.lock().unwrap();
        reg.components
            .values()
            .filter_map(|c| OwnedObjectPath::try_from(c.dbus_path()).ok())
            .collect()
    }

    #[zbus(name = "allMainComponents")]
    fn all_main_components(&self) -> Vec<Vec<String>> {
        let reg = self.reg.lock().unwrap();
        reg.components
            .values()
            .map(|c| {
                vec![
                    c.unique.clone(),
                    String::new(),
                    c.friendly.clone(),
                    String::new(),
                ]
            })
            .collect()
    }

    #[zbus(name = "allActionsForComponent")]
    fn all_actions_for_component(&self, action_id: Vec<String>) -> Vec<Vec<String>> {
        let reg = self.reg.lock().unwrap();
        let Some(c) = action_id.first().and_then(|n| reg.components.get(n)) else {
            return Vec::new();
        };
        c.actions
            .iter()
            .map(|a| {
                vec![
                    c.unique.clone(),
                    a.unique.clone(),
                    c.friendly.clone(),
                    a.friendly.clone(),
                ]
            })
            .collect()
    }

    #[zbus(name = "actionList")]
    fn action_list(&self, key: KeySeq) -> Vec<String> {
        let reg = self.reg.lock().unwrap();
        reg.actions_with_key(key.first())
            .first()
            .map(|(c, a)| {
                vec![
                    c.unique.clone(),
                    a.unique.clone(),
                    c.friendly.clone(),
                    a.friendly.clone(),
                ]
            })
            .unwrap_or_default()
    }

    #[zbus(name = "getComponent")]
    fn get_component(&self, component_unique: String) -> zbus::fdo::Result<OwnedObjectPath> {
        let path = self
            .reg
            .lock()
            .unwrap()
            .ensure_component(&component_unique)
            .dbus_path();
        self.serve_later(&component_unique, path.clone());
        OwnedObjectPath::try_from(path).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }

    #[zbus(name = "shortcutKeys")]
    fn shortcut_keys(&self, action_id: Vec<String>) -> Vec<KeySeq> {
        let reg = self.reg.lock().unwrap();
        ActionId::from_list(&action_id)
            .and_then(|id| reg.find(&id))
            .map(|a| a.keys.iter().map(|k| KeySeq::of(*k)).collect())
            .unwrap_or_default()
    }

    #[zbus(name = "defaultShortcutKeys")]
    fn default_shortcut_keys(&self, action_id: Vec<String>) -> Vec<KeySeq> {
        let reg = self.reg.lock().unwrap();
        ActionId::from_list(&action_id)
            .and_then(|id| reg.find(&id))
            .map(|a| a.default_keys.iter().map(|k| KeySeq::of(*k)).collect())
            .unwrap_or_default()
    }

    #[zbus(name = "setShortcutKeys")]
    async fn set_shortcut_keys(
        &self,
        action_id: Vec<String>,
        keys: Vec<KeySeq>,
        flags: u32,
    ) -> Vec<KeySeq> {
        let Some(id) = ActionId::from_list(&action_id) else {
            return Vec::new();
        };
        let keys: Vec<i32> = keys.iter().map(KeySeq::first).collect();
        let set = self.reg.lock().unwrap().set_keys(&id, &keys, flags);
        set.into_iter().map(KeySeq::of).collect()
    }

    #[zbus(name = "setForeignShortcutKeys")]
    async fn set_foreign_shortcut_keys(
        &self,
        action_id: Vec<String>,
        keys: Vec<KeySeq>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let Some(id) = ActionId::from_list(&action_id) else {
            return;
        };
        let keys: Vec<i32> = keys.iter().map(KeySeq::first).collect();
        let set =
            self.reg
                .lock()
                .unwrap()
                .set_keys(&id, &keys, kwm_kde::globalaccel::NO_AUTOLOADING);
        let _ = Self::your_shortcuts_changed(
            &emitter,
            action_id,
            set.into_iter().map(KeySeq::of).collect(),
        )
        .await;
    }

    #[zbus(name = "setInactive")]
    fn set_inactive(&self, action_id: Vec<String>) {
        if let Some(id) = ActionId::from_list(&action_id) {
            self.reg.lock().unwrap().set_inactive(&id);
        }
    }

    #[zbus(name = "doRegister")]
    fn do_register(&self, action_id: Vec<String>) {
        let Some(id) = ActionId::from_list(&action_id) else {
            return;
        };
        let path = {
            let mut reg = self.reg.lock().unwrap();
            reg.register(&id);
            reg.components.get(id.component).map(|c| c.dbus_path())
        };
        if let Some(path) = path {
            self.serve_later(id.component, path);
        }
    }

    #[zbus(name = "unregister")]
    fn unregister(&self, component_unique: String, shortcut_unique: String) -> bool {
        self.reg
            .lock()
            .unwrap()
            .unregister(&component_unique, &shortcut_unique)
    }

    #[zbus(name = "activateGlobalShortcutContext")]
    fn activate_global_shortcut_context(&self, _component: String, _context: String) {}

    #[zbus(name = "globalShortcutsByKey")]
    fn global_shortcuts_by_key(&self, key: KeySeq, _match_type: MatchType) -> Vec<ShortcutInfo> {
        let reg = self.reg.lock().unwrap();
        reg.actions_with_key(key.first())
            .into_iter()
            .flat_map(|(c, a)| {
                infos(&reg, &c.unique)
                    .into_iter()
                    .filter(|i| i.unique == a.unique)
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[zbus(name = "globalShortcutAvailable")]
    fn global_shortcut_available(&self, key: KeySeq, component: String) -> bool {
        let reg = self.reg.lock().unwrap();
        reg.actions_with_key(key.first())
            .iter()
            .all(|(c, _)| c.unique == component)
    }

    #[zbus(name = "setInverseShortcutActions")]
    fn set_inverse_shortcut_actions(
        &self,
        _c: String,
        _f: String,
        _b: String,
        _flags: u32,
    ) -> bool {
        false
    }

    #[zbus(name = "blockGlobalShortcuts")]
    fn block_global_shortcuts(&self, blocked: bool) {
        self.reg.lock().unwrap().block(blocked);
    }

    #[zbus(signal, name = "yourShortcutsChanged")]
    async fn your_shortcuts_changed(
        emitter: &SignalEmitter<'_>,
        action_id: Vec<String>,
        new_keys: Vec<KeySeq>,
    ) -> zbus::Result<()>;
}

/// One component's object, /component/<name>.
struct ComponentObject {
    reg: Shared,
    unique: String,
}

#[interface(name = "org.kde.kglobalaccel.Component")]
impl ComponentObject {
    #[zbus(property, name = "friendlyName")]
    fn friendly_name(&self) -> String {
        let reg = self.reg.lock().unwrap();
        reg.components
            .get(&self.unique)
            .map(|c| c.friendly.clone())
            .unwrap_or_default()
    }

    #[zbus(property, name = "uniqueName")]
    fn unique_name(&self) -> String {
        self.unique.clone()
    }

    #[zbus(name = "cleanUp")]
    fn clean_up(&self) -> bool {
        false
    }

    #[zbus(name = "isActive")]
    fn is_active(&self) -> bool {
        let reg = self.reg.lock().unwrap();
        reg.components
            .get(&self.unique)
            .is_some_and(|c| c.service || c.actions.iter().any(|a| a.present))
    }

    #[zbus(name = "shortcutNames")]
    fn shortcut_names(&self) -> Vec<String> {
        let reg = self.reg.lock().unwrap();
        reg.components
            .get(&self.unique)
            .map(|c| c.actions.iter().map(|a| a.unique.clone()).collect())
            .unwrap_or_default()
    }

    #[zbus(name = "allShortcutInfos")]
    fn all_shortcut_infos(&self) -> Vec<ShortcutInfo> {
        infos(&self.reg.lock().unwrap(), &self.unique)
    }

    #[zbus(name = "getShortcutContexts")]
    fn get_shortcut_contexts(&self) -> Vec<String> {
        vec!["default".into()]
    }

    #[zbus(name = "invokeShortcut")]
    async fn invoke_shortcut(
        &self,
        action_name: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let ts = timestamp();
        let _ = Self::pressed(&emitter, action_name.clone(), HashMap::new()).await;
        let _ =
            Self::global_shortcut_pressed(&emitter, self.unique.clone(), action_name.clone(), ts)
                .await;
        let _ = Self::released(&emitter, action_name.clone(), HashMap::new()).await;
        let _ =
            Self::global_shortcut_released(&emitter, self.unique.clone(), action_name, ts).await;
    }

    #[zbus(signal, name = "globalShortcutPressed")]
    async fn global_shortcut_pressed(
        emitter: &SignalEmitter<'_>,
        component_unique: String,
        action_unique: String,
        timestamp: i64,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "globalShortcutReleased")]
    async fn global_shortcut_released(
        emitter: &SignalEmitter<'_>,
        component_unique: String,
        action_unique: String,
        timestamp: i64,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "pressed")]
    async fn pressed(
        emitter: &SignalEmitter<'_>,
        action_id: String,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;

    #[zbus(signal, name = "released")]
    async fn released(
        emitter: &SignalEmitter<'_>,
        action_id: String,
        info: HashMap<String, OwnedValue>,
    ) -> zbus::Result<()>;
}

fn timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl GlobalAccel {
    /// Takes org.kde.kglobalaccel on the session bus, unless something (KWin in a running
    /// Plasma session) already has it.
    pub fn start(
        session: smithay::reexports::calloop::channel::Sender<crate::session::Request>,
    ) -> Option<Self> {
        let path = kglobalshortcutsrc();
        let registry: Shared = Arc::new(Mutex::new(Registry::load(&path)));
        let conn_cell = Arc::new(std::sync::OnceLock::new());
        let service = Service {
            reg: registry.clone(),
            conn: conn_cell.clone(),
        };
        let active_output = Arc::new(Mutex::new(String::new()));
        let kwin = KWinObject {
            active_output: active_output.clone(),
        };
        let conn = zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at("/kglobalaccel", service))
            .and_then(|b| b.serve_at("/KWin", kwin))
            .and_then(|b| b.serve_at("/Session", crate::session::SessionObject { tx: session }))
            .and_then(|b| b.build());
        let conn = match conn {
            Ok(c) => c,
            Err(e) => {
                tracing::info!("global shortcuts are off: no session bus: {e}");
                return None;
            }
        };
        let _ = conn_cell.set(conn.clone());
        let flags = zbus::fdo::RequestNameFlags::DoNotQueue.into();
        match conn.request_name_with_flags("org.kde.kglobalaccel", flags) {
            Ok(zbus::fdo::RequestNameReply::PrimaryOwner) => {}
            other => {
                tracing::info!(
                    ?other,
                    "global shortcuts are off: another program (KWin?) has org.kde.kglobalaccel"
                );
                return None;
            }
        }
        let names: Vec<(String, String)> = registry
            .lock()
            .unwrap()
            .components
            .values()
            .map(|c| (c.unique.clone(), c.dbus_path()))
            .collect();
        for (unique, path) in names {
            let object = ComponentObject {
                reg: registry.clone(),
                unique,
            };
            let _ = conn.object_server().at(path, object);
        }
        tracing::info!(?path, "global shortcuts service running");
        // KWin's name too, when nothing else (a running KWin) has it.
        if !matches!(
            conn.request_name_with_flags("org.kde.KWin", flags),
            Ok(zbus::fdo::RequestNameReply::PrimaryOwner)
        ) {
            tracing::info!("org.kde.KWin is taken; Plasma cannot ask kwm about screens");
        }
        Some(Self {
            registry,
            active_output,
            conn,
        })
    }

    /// Sends what a key event triggered: signals to applications, and for .desktop file
    /// components the program and action to start (returned).
    pub fn send(&self, triggers: Vec<Trigger>) -> Vec<(String, String)> {
        let mut launch = Vec::new();
        for t in triggers {
            let (component, action, pressed) = match t {
                Trigger::Pressed { component, action } => (component, action, true),
                Trigger::Released { component, action } => (component, action, false),
            };
            let (path, service) = {
                let reg = self.registry.lock().unwrap();
                match reg.components.get(&component) {
                    Some(c) => (c.dbus_path(), c.service),
                    None => continue,
                }
            };
            if service {
                if pressed {
                    launch.push((component, action));
                }
                continue;
            }
            let ts = timestamp();
            let iface = "org.kde.kglobalaccel.Component";
            let empty: HashMap<String, OwnedValue> = HashMap::new();
            let (short, long) = if pressed {
                ("pressed", "globalShortcutPressed")
            } else {
                ("released", "globalShortcutReleased")
            };
            if let Err(e) = self
                .conn
                .emit_signal(
                    None::<&str>,
                    path.as_str(),
                    iface,
                    short,
                    &(&action, &empty),
                )
                .and_then(|_| {
                    self.conn.emit_signal(
                        None::<&str>,
                        path.as_str(),
                        iface,
                        long,
                        &(&component, &action, ts),
                    )
                })
            {
                tracing::warn!("cannot send a shortcut signal: {e}");
            }
            tracing::debug!(component, action, pressed, "global shortcut");
        }
        launch
    }
}

fn kglobalshortcutsrc() -> std::path::PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_default()
        .join("kglobalshortcutsrc")
}

impl State {
    /// Starts a .desktop file's program, or one of its actions, like kglobalacceld: the file
    /// is looked for among the applications, then in kglobalaccel/ (KRunner's is there).
    pub fn launch_desktop_file(&self, name: &str, action: &str) {
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/share".into());
        let home = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
            });
        let roots: Vec<std::path::PathBuf> = home
            .into_iter()
            .chain(dirs.split(':').map(std::path::PathBuf::from))
            .collect();
        let file = ["applications", "kglobalaccel"]
            .iter()
            .flat_map(|sub| roots.iter().map(move |d| d.join(sub).join(name)))
            .find(|p| p.is_file());
        let Some(file) = file else {
            tracing::warn!(name, "desktop file for a shortcut not found");
            return;
        };
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let Some(exec) = desktop_exec(&text, action) else {
            tracing::warn!(name, action, "no Exec for a shortcut in the desktop file");
            return;
        };
        let argv: Vec<String> = shlex::split(exec)
            .unwrap_or_default()
            .into_iter()
            .filter(|a| !(a.len() == 2 && a.starts_with('%')))
            .collect();
        self.spawn(&argv);
    }
}

/// The Exec line of `[Desktop Entry]` for "_launch", or of `[Desktop Action <action>]`.
fn desktop_exec<'a>(text: &'a str, action: &str) -> Option<&'a str> {
    let group = if action == "_launch" {
        "[Desktop Entry]".to_string()
    } else {
        format!("[Desktop Action {action}]")
    };
    text.lines()
        .skip_while(|l| l.trim() != group)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .find_map(|l| l.strip_prefix("Exec="))
}

/// The beginning of KWin's own DBus interface (org.kde.KWin, /KWin), which Plasma asks for
/// things such as the screen the launcher should open on.
struct KWinObject {
    active_output: Arc<Mutex<String>>,
}

#[interface(name = "org.kde.KWin")]
impl KWinObject {
    #[zbus(name = "activeOutputName")]
    fn active_output_name(&self) -> String {
        self.active_output.lock().unwrap().clone()
    }

    #[zbus(name = "reconfigure")]
    fn reconfigure(&self) {}

    #[zbus(name = "currentDesktop")]
    fn current_desktop(&self) -> i32 {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::desktop_exec;

    const SPECTACLE: &str = "[Desktop Entry]\nName=Spectacle\nActions=FullScreenScreenShot;\n\n\
        [Desktop Action FullScreenScreenShot]\nExec=spectacle -f\n\n[Desktop Action Other]\nName=x\n";

    #[test]
    fn launch_and_actions() {
        assert_eq!(
            desktop_exec(SPECTACLE, "FullScreenScreenShot"),
            Some("spectacle -f")
        );
        assert_eq!(desktop_exec(SPECTACLE, "_launch"), None);
        assert_eq!(desktop_exec(SPECTACLE, "Other"), None);
        assert_eq!(
            desktop_exec("[Desktop Entry]\nExec=krunner\n", "_launch"),
            Some("krunner")
        );
    }
}
