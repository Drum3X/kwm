//! Global shortcuts as Plasma's kglobalacceld keeps them: components (applications) register
//! actions with keys, the keys are saved in kglobalshortcutsrc, and a key press that matches an
//! active action triggers it. Keys are Qt key combinations (key code | modifier flags), as
//! clients send them over DBus.
//!
//! The behaviour follows kglobalacceld 6.8 (src/globalshortcutsregistry.cpp, kglobalacceld.cpp,
//! component.cpp); writing kglobalshortcutsrc back is not done yet.

use std::{collections::BTreeMap, path::Path};

use crate::qtkeys::{KEY_NAMES, KEYSYM_TO_QT};

pub const SHIFT: i32 = 0x0200_0000;
pub const CTRL: i32 = 0x0400_0000;
pub const ALT: i32 = 0x0800_0000;
pub const META: i32 = 0x1000_0000;
pub const KEYPAD: i32 = 0x2000_0000;
pub const MODIFIER_MASK: i32 = 0x7e00_0000;

const KEY_F1: i32 = 0x0100_0030;
const KEY_SHIFT: i32 = 0x0100_0020;
const KEY_CONTROL: i32 = 0x0100_0021;
const KEY_META: i32 = 0x0100_0022;
const KEY_ALT: i32 = 0x0100_0023;
const KEY_SUPER_L: i32 = 0x0100_0053;
const KEY_SUPER_R: i32 = 0x0100_0054;
const KEY_TAB: i32 = 0x0100_0001;
const KEY_BACKTAB: i32 = 0x0100_0002;
const KEY_PRINT: i32 = 0x0100_0009;
const KEY_SYSREQ: i32 = 0x0100_000a;

/// setShortcutKeys flags.
pub const SET_PRESENT: u32 = 2;
pub const NO_AUTOLOADING: u32 = 4;
pub const IS_DEFAULT: u32 = 8;

/// The Qt key for an xkb keysym, as Qt computes it (without modifiers).
pub fn keysym_to_qt(keysym: u32) -> Option<i32> {
    const XKB_F1: u32 = 0xffbe;
    const XKB_F35: u32 = 0xffe0;
    const XKB_KP_0: u32 = 0xffb0;
    const XKB_KP_9: u32 = 0xffb9;
    if (XKB_F1..=XKB_F35).contains(&keysym) {
        return Some(KEY_F1 + (keysym - XKB_F1) as i32);
    }
    if (XKB_KP_0..=XKB_KP_9).contains(&keysym) {
        return Some(b'0' as i32 + (keysym - XKB_KP_0) as i32);
    }
    if keysym < 0x100 {
        // Latin-1: Qt keys are the upper-case code point.
        let c = char::from_u32(keysym)?;
        let upper = c.to_uppercase().next()?;
        return Some(if (upper as u32) < 0x100 {
            upper as i32
        } else {
            keysym as i32
        });
    }
    KEYSYM_TO_QT
        .binary_search_by_key(&keysym, |(k, _)| *k)
        .ok()
        .map(|i| KEYSYM_TO_QT[i].1 as i32)
}

/// A key combination in QKeySequence's portable text, such as "Meta+Ctrl+A".
pub fn key_to_string(key: i32) -> String {
    let mut s = String::new();
    for (flag, name) in [
        (META, "Meta+"),
        (CTRL, "Ctrl+"),
        (ALT, "Alt+"),
        (SHIFT, "Shift+"),
    ] {
        if key & flag != 0 {
            s.push_str(name);
        }
    }
    if key & KEYPAD != 0 {
        s.push_str("Num+");
    }
    let code = key & !MODIFIER_MASK;
    if let Some((_, name)) = KEY_NAMES.iter().find(|(k, _)| *k as i32 == code) {
        s.push_str(name);
    } else if (KEY_F1..KEY_F1 + 35).contains(&code) {
        s.push_str(&format!("F{}", code - KEY_F1 + 1));
    } else if let Some(c) = char::from_u32(code as u32) {
        s.push(c);
    }
    s
}

/// Parses one key combination in portable text; None for an empty or unknown one.
pub fn parse_key(text: &str) -> Option<i32> {
    let mut rest = text.trim();
    let mut mods = 0;
    loop {
        let lower = rest.to_ascii_lowercase();
        let found = [
            ("meta+", META),
            ("ctrl+", CTRL),
            ("alt+", ALT),
            ("shift+", SHIFT),
            ("num+", KEYPAD),
        ]
        .into_iter()
        .find(|(p, _)| lower.starts_with(p) && rest.len() > p.len());
        match found {
            Some((p, m)) => {
                mods |= m;
                rest = &rest[p.len()..];
            }
            None => break,
        }
    }
    if rest.is_empty() {
        return None;
    }
    let code = if rest.chars().count() == 1 {
        let c = rest.chars().next()?;
        c.to_uppercase().next()? as i32
    } else if let Some((k, _)) = KEY_NAMES.iter().find(|(_, n)| n.eq_ignore_ascii_case(rest)) {
        *k as i32
    } else if let Some(n) = rest
        .strip_prefix(['F', 'f'])
        .and_then(|n| n.parse::<i32>().ok())
        .filter(|n| (1..=35).contains(n))
    {
        KEY_F1 + n - 1
    } else {
        return None;
    };
    Some(normalize(code | mods))
}

/// What kglobalacceld does to keys before comparing them (Utils::normalizeKey): Backtab is
/// Shift+Tab, and a combination of modifiers only keeps the last one (in the order Meta, Ctrl,
/// Alt, Shift) as its key, so "Meta" alone is Key_Meta and Meta+Shift is Meta | Key_Shift.
pub fn normalize(key: i32) -> i32 {
    let (mut code, mut mods) = (key & !MODIFIER_MASK, key & MODIFIER_MASK);
    if code == KEY_BACKTAB {
        return KEY_TAB | mods | SHIFT;
    }
    let as_mod = modifier_of(code);
    if as_mod != 0 || code == KEY_SUPER_L || code == KEY_SUPER_R {
        mods |= if as_mod != 0 { as_mod } else { META };
        code = 0;
    }
    if code == 0 {
        for (flag, k) in [
            (SHIFT, KEY_SHIFT),
            (ALT, KEY_ALT),
            (CTRL, KEY_CONTROL),
            (META, KEY_META),
        ] {
            if mods & flag != 0 {
                return k | (mods & !flag);
            }
        }
    }
    code | mods
}

/// Splits a KConfig list value at unescaped commas and undoes KConfig's escapes.
fn split_entry(value: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('t') => out.last_mut().unwrap().push('\t'),
                Some('n') => out.last_mut().unwrap().push('\n'),
                Some('s') => out.last_mut().unwrap().push(' '),
                Some(other) => out.last_mut().unwrap().push(other),
                None => {}
            },
            ',' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

fn parse_keys(field: &str) -> Vec<i32> {
    if field == "none" {
        return Vec::new();
    }
    field.split('\t').filter_map(parse_key).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub unique: String,
    pub friendly: String,
    pub keys: Vec<i32>,
    pub default_keys: Vec<i32>,
    /// The application that owns it is running and has registered it.
    pub present: bool,
    /// Never had keys set: the first registration may set them.
    pub fresh: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    pub unique: String,
    pub friendly: String,
    pub actions: Vec<Action>,
    /// A .desktop file launched by its shortcuts ([services] in kglobalshortcutsrc), rather
    /// than an application that listens over DBus.
    pub service: bool,
}

impl Component {
    fn new(unique: &str, friendly: &str, service: bool) -> Self {
        Self {
            unique: unique.into(),
            friendly: friendly.into(),
            actions: Vec::new(),
            service,
        }
    }

    pub fn action(&self, unique: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.unique == unique)
    }

    fn action_mut(&mut self, unique: &str) -> Option<&mut Action> {
        self.actions.iter_mut().find(|a| a.unique == unique)
    }

    /// The DBus object path of the component, as kglobalacceld forms it.
    pub fn dbus_path(&self) -> String {
        let name: String = self
            .unique
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("/component/{name}")
    }
}

/// What a key event triggered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Pressed { component: String, action: String },
    Released { component: String, action: String },
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ModState {
    #[default]
    Normal,
    PressingModifierOnly,
    ReleasingModifierOnly,
}

#[derive(Debug, Default)]
pub struct Registry {
    pub components: BTreeMap<String, Component>,
    blocked: bool,
    state: ModState,
    current_mods: i32,
    last: Option<(String, String)>,
}

/// An actionId as clients send it: component unique, action unique, component friendly name,
/// action friendly name.
pub struct ActionId<'a> {
    pub component: &'a str,
    pub action: &'a str,
    pub component_friendly: &'a str,
    pub action_friendly: &'a str,
}

impl<'a> ActionId<'a> {
    pub fn from_list(list: &'a [String]) -> Option<Self> {
        Some(Self {
            component: list.first()?,
            action: list.get(1)?,
            component_friendly: list.get(2).map_or("", String::as_str),
            action_friendly: list.get(3).map_or("", String::as_str),
        })
    }
}

impl Registry {
    /// Reads kglobalshortcutsrc; a missing or unreadable file gives an empty registry.
    pub fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Self {
        let mut reg = Registry::default();
        let mut current: Option<(String, bool)> = None;
        let mut friendly: BTreeMap<String, String> = BTreeMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                let groups: Vec<&str> = line
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split("][")
                    .collect();
                current = match groups.as_slice() {
                    ["services", name] => Some((name.to_string(), true)),
                    [name] if !name.starts_with('$') && *name != "services" => {
                        Some((name.to_string(), false))
                    }
                    // Contexts and other sub-groups are not supported.
                    _ => None,
                };
                if let Some((name, service)) = &current {
                    reg.components
                        .entry(name.clone())
                        .or_insert_with(|| Component::new(name, name, *service));
                }
                continue;
            }
            let Some((name, service)) = &current else {
                continue;
            };
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if key == "_k_friendly_name" {
                friendly.insert(name.clone(), split_entry(value).concat());
                continue;
            }
            let fields = split_entry(value);
            let action = if *service {
                // Service shortcuts store only the keys.
                let keys = parse_keys(fields.first().map_or("", String::as_str));
                Action {
                    unique: key.into(),
                    friendly: key.into(),
                    keys,
                    default_keys: Vec::new(),
                    present: true,
                    fresh: false,
                }
            } else {
                if fields.len() != 3 {
                    continue;
                }
                Action {
                    unique: key.into(),
                    friendly: fields[2].clone(),
                    keys: parse_keys(&fields[0]),
                    default_keys: parse_keys(&fields[1]),
                    present: false,
                    fresh: false,
                }
            };
            if let Some(c) = reg.components.get_mut(name) {
                c.actions.retain(|a| a.unique != action.unique);
                c.actions.push(action);
            }
        }
        for (name, f) in friendly {
            if let Some(c) = reg.components.get_mut(&name) {
                c.friendly = f;
            }
        }
        reg
    }

    pub fn find(&self, id: &ActionId) -> Option<&Action> {
        self.components.get(id.component)?.action(id.action)
    }

    /// The component named `unique`, created empty if it does not exist yet. Clients send
    /// doRegister without waiting and ask for the component right after; the calls may be
    /// handled out of order.
    pub fn ensure_component(&mut self, unique: &str) -> &Component {
        self.components
            .entry(unique.to_string())
            .or_insert_with(|| Component::new(unique, unique, false))
    }

    /// doRegister: adds the action if it is new and refreshes its friendly names.
    pub fn register(&mut self, id: &ActionId) {
        let comp = self
            .components
            .entry(id.component.to_string())
            .or_insert_with(|| Component::new(id.component, id.component_friendly, false));
        if !id.component_friendly.is_empty() {
            comp.friendly = id.component_friendly.to_string();
        }
        match comp.action_mut(id.action) {
            Some(a) => {
                if !id.action_friendly.is_empty() {
                    a.friendly = id.action_friendly.to_string();
                }
            }
            None => comp.actions.push(Action {
                unique: id.action.into(),
                friendly: id.action_friendly.into(),
                keys: Vec::new(),
                default_keys: Vec::new(),
                present: false,
                fresh: true,
            }),
        }
    }

    /// setShortcutKeys: returns the keys the action now has.
    pub fn set_keys(&mut self, id: &ActionId, keys: &[i32], flags: u32) -> Vec<i32> {
        let Some(action) = self
            .components
            .get_mut(id.component)
            .and_then(|c| c.action_mut(id.action))
        else {
            return Vec::new();
        };
        let mut keys: Vec<i32> = keys
            .iter()
            .copied()
            .filter(|k| *k != 0)
            .map(normalize)
            .collect();
        keys.dedup();
        if flags & IS_DEFAULT != 0 {
            action.default_keys = keys.clone();
            return keys;
        }
        let set_present = flags & SET_PRESENT != 0;
        if flags & NO_AUTOLOADING == 0 && !action.fresh {
            if set_present {
                action.present = true;
            }
            return action.keys.clone();
        }
        action.keys = keys;
        if set_present {
            action.present = true;
        }
        action.fresh = false;
        action.keys.clone()
    }

    pub fn set_inactive(&mut self, id: &ActionId) {
        if let Some(a) = self
            .components
            .get_mut(id.component)
            .and_then(|c| c.action_mut(id.action))
        {
            a.present = false;
        }
    }

    pub fn unregister(&mut self, component: &str, action: &str) -> bool {
        let Some(c) = self.components.get_mut(component) else {
            return false;
        };
        let before = c.actions.len();
        c.actions.retain(|a| a.unique != action);
        before != c.actions.len()
    }

    pub fn block(&mut self, blocked: bool) {
        self.blocked = blocked;
    }

    /// The active action with `key`, if any.
    pub fn action_for_key(&self, key: i32) -> Option<(&Component, &Action)> {
        let key = normalize(key);
        self.components.values().find_map(|c| {
            c.actions
                .iter()
                .find(|a| (a.present || c.service) && a.keys.contains(&key))
                .map(|a| (c, a))
        })
    }

    /// Components and actions that use `key`.
    pub fn actions_with_key(&self, key: i32) -> Vec<(&Component, &Action)> {
        let key = normalize(key);
        self.components
            .values()
            .flat_map(|c| c.actions.iter().map(move |a| (c, a)))
            .filter(|(_, a)| a.keys.contains(&key))
            .collect()
    }

    /// A mouse button was pressed: holding a modifier with the mouse is not a modifier-only
    /// shortcut.
    pub fn pointer_pressed(&mut self) {
        self.state = ModState::Normal;
    }

    /// kwm used the key for one of its own bindings.
    pub fn reset_modifier_only(&mut self) {
        self.state = ModState::Normal;
    }

    /// Feeds a key event: `key` is the Qt key with the modifiers held, as KWin passes it to
    /// kglobalacceld. Returns whether the key was used (and should not reach the client), and
    /// the triggers to send.
    pub fn key_event(&mut self, key: i32, pressed: bool) -> (bool, Vec<Trigger>) {
        let (mut code, mut mods) = (key & !MODIFIER_MASK, key & MODIFIER_MASK);
        match code {
            KEY_SUPER_L | KEY_SUPER_R => {
                code = KEY_META;
                mods |= META;
            }
            KEY_SYSREQ => {
                code = KEY_PRINT;
                mods |= ALT;
            }
            _ => {}
        }
        let mut triggers = Vec::new();
        let mut handled = false;
        match code {
            0 => self.state = ModState::Normal,
            KEY_SHIFT | KEY_CONTROL | KEY_ALT | KEY_META => {
                if pressed {
                    self.state = ModState::PressingModifierOnly;
                    self.current_mods = modifier_of(code) | mods;
                    return (false, triggers);
                }
                if self.state == ModState::PressingModifierOnly {
                    self.state = ModState::ReleasingModifierOnly;
                    let only = self.current_mods;
                    self.process(only, &mut triggers);
                }
                self.current_mods = mods & !modifier_of(code);
                if self.state == ModState::ReleasingModifierOnly && self.current_mods == 0 {
                    self.state = ModState::Normal;
                }
            }
            _ => {
                self.state = ModState::Normal;
                if pressed {
                    self.current_mods = mods;
                    handled = self.process(code | mods, &mut triggers);
                }
            }
        }
        if !pressed && let Some((component, action)) = self.last.take() {
            triggers.push(Trigger::Released { component, action });
        }
        (handled, triggers)
    }

    fn process(&mut self, key: i32, triggers: &mut Vec<Trigger>) -> bool {
        if self.blocked {
            return false;
        }
        let Some((c, a)) = self.action_for_key(key) else {
            return false;
        };
        let found = (c.unique.clone(), a.unique.clone());
        if let Some(last) = self.last.take()
            && last != found
        {
            triggers.push(Trigger::Released {
                component: last.0,
                action: last.1,
            });
        }
        triggers.push(Trigger::Pressed {
            component: found.0.clone(),
            action: found.1.clone(),
        });
        self.last = Some(found);
        true
    }
}

fn modifier_of(code: i32) -> i32 {
    match code {
        KEY_SHIFT => SHIFT,
        KEY_CONTROL => CTRL,
        KEY_ALT => ALT,
        KEY_META => META,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r"[kmix]
_k_friendly_name=Audio Volume
increase_volume=Volume Up,Volume Up,Increase Volume
mic_mute=Microphone Mute\tMeta+Volume Mute,Microphone Mute\tMeta+Volume Mute,Mute Microphone

[plasmashell]
_k_friendly_name=plasmashell
activate application launcher=Meta\tAlt+F1,Meta\tAlt+F1,Activate Application Launcher
next activity=none,none,Walk through activities

[services][org.kde.konsole.desktop]
_launch=Ctrl+Alt+T

[$Version]
update_info=kglobalaccel.upd:kde3.4
";

    fn id<'a>(list: &'a [String]) -> ActionId<'a> {
        ActionId::from_list(list).unwrap()
    }

    #[test]
    fn keys_round_trip_through_text() {
        for text in [
            "Meta+Ctrl+A",
            "Volume Up",
            "Shift+Volume Down",
            "Alt+F1",
            "Meta",
            "Print",
            "Ctrl+Alt+T",
            "F12",
        ] {
            let key = parse_key(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(key_to_string(key), text);
        }
        assert_eq!(parse_key("Meta+Ctrl+A"), Some(META | CTRL | 'A' as i32));
        assert_eq!(parse_key("meta+e"), Some(META | 'E' as i32));
        assert_eq!(parse_key(""), None);
        assert_eq!(parse_key("Nonsense Key"), None);
        assert_eq!(keysym_to_qt(0x61), Some('A' as i32));
        assert_eq!(keysym_to_qt(0xffc9), Some(KEY_F1 + 11));
        assert_eq!(keysym_to_qt(0x1008ff13), parse_key("Volume Up"));
        assert_eq!(keysym_to_qt(0xffeb), Some(KEY_SUPER_L));
    }

    #[test]
    fn the_settings_file_is_read() {
        let r = Registry::parse(SAMPLE);
        assert_eq!(r.components.len(), 3);
        let kmix = &r.components["kmix"];
        assert_eq!(kmix.friendly, "Audio Volume");
        assert_eq!(kmix.dbus_path(), "/component/kmix");
        let mic = kmix.action("mic_mute").unwrap();
        assert_eq!(mic.keys.len(), 2);
        assert_eq!(mic.friendly, "Mute Microphone");
        let shell = &r.components["plasmashell"];
        assert_eq!(
            shell.action("next activity").unwrap().keys,
            Vec::<i32>::new()
        );
        let konsole = &r.components["org.kde.konsole.desktop"];
        assert!(konsole.service);
        assert_eq!(konsole.dbus_path(), "/component/org_kde_konsole_desktop");
        assert_eq!(
            konsole.action("_launch").unwrap().keys,
            vec![CTRL | ALT | 'T' as i32]
        );
    }

    #[test]
    fn registering_keeps_saved_keys_and_takes_defaults_for_new_actions() {
        let mut r = Registry::parse(SAMPLE);
        let saved: Vec<String> = ["kmix", "increase_volume", "Audio Volume", "Increase Volume"]
            .map(String::from)
            .into();
        r.register(&id(&saved));
        let volume = parse_key("Volume Up").unwrap();
        // The application asks for its default; the saved key wins.
        let got = r.set_keys(&id(&saved), &[parse_key("F9").unwrap()], SET_PRESENT);
        assert_eq!(got, vec![volume]);
        assert!(r.find(&id(&saved)).unwrap().present);

        let new: Vec<String> = ["myapp", "do-it", "My App", "Do it"]
            .map(String::from)
            .into();
        r.register(&id(&new));
        let f9 = parse_key("Meta+F9").unwrap();
        assert_eq!(r.set_keys(&id(&new), &[f9], SET_PRESENT), vec![f9]);
        // The settings page changes it on purpose.
        let f10 = parse_key("Meta+F10").unwrap();
        assert_eq!(r.set_keys(&id(&new), &[f10], NO_AUTOLOADING), vec![f10]);
        assert_eq!(r.action_for_key(f10).unwrap().1.unique, "do-it");
        r.set_inactive(&id(&new));
        assert!(r.action_for_key(f10).is_none());
        assert!(r.unregister("myapp", "do-it"));
    }

    #[test]
    fn keys_and_a_lone_meta_trigger_shortcuts() {
        let mut r = Registry::parse(SAMPLE);
        let launcher: Vec<String> = ["plasmashell", "activate application launcher", "", ""]
            .map(String::from)
            .into();
        r.set_keys(&id(&launcher), &[], SET_PRESENT);
        let pressed = |a: &str| Trigger::Pressed {
            component: "plasmashell".into(),
            action: a.into(),
        };
        // Meta pressed and released alone.
        assert_eq!(r.key_event(KEY_SUPER_L, true), (false, vec![]));
        let (_, t) = r.key_event(KEY_SUPER_L | META, false);
        assert_eq!(t[0], pressed("activate application launcher"));
        // Meta with another key is not a lone Meta.
        r.key_event(KEY_SUPER_L, true);
        assert_eq!(r.key_event(META | 'Q' as i32, true).1, vec![]);
        r.key_event(META | 'Q' as i32, false);
        assert_eq!(r.key_event(KEY_SUPER_L | META, false).1, vec![]);
        // Alt+F1 presses and releases.
        let (used, t) = r.key_event(ALT | (KEY_F1), true);
        assert!(used);
        assert_eq!(t, vec![pressed("activate application launcher")]);
        let (_, t) = r.key_event(ALT | KEY_F1, false);
        assert!(matches!(t[0], Trigger::Released { .. }));
        // Services work without registering.
        assert!(r.key_event(CTRL | ALT | 'T' as i32, true).0);
        // Not while blocked.
        r.block(true);
        assert!(!r.key_event(CTRL | ALT | 'T' as i32, true).0);
    }
}
