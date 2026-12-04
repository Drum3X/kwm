//! Config file, schema and defaults.

mod action;
mod anim;
mod output;
mod rule;

use std::{collections::BTreeMap, fmt, path::Path};

pub use action::Action;
pub use anim::{Anim, Animations, Style};
pub use output::{Mode as OutputMode, Output, Transform as OutputTransform};
pub use rule::{Rule, WindowSettings, settings_for};
use serde::Deserialize;

const DEFAULT: &str = include_str!("default.toml");

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub startup: Vec<Vec<String>>,
    pub mod_key: ModKey,
    pub keyboard: Keyboard,
    pub touchpad: Pointer,
    pub mouse: Pointer,
    pub layout: kwm_layout::Settings,
    /// Layout a new workspace starts with.
    pub default_layout: kwm_layout::LayoutKind,
    pub workspaces: Workspaces,
    pub rules: Vec<Rule>,
    pub animations: Animations,
    pub outputs: Vec<Output>,
    pub xwayland: Xwayland,
    pub binds: Vec<Bind>,
}

/// X11 programs through xwayland-satellite; read only when kwm starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Xwayland {
    pub off: bool,
    /// The xwayland-satellite to run; by default the one kwm was built with, else from PATH.
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspaces {
    pub count: usize,
    /// Starting layout per workspace, in order; workspaces past the end use `layout.default`.
    pub layouts: Vec<kwm_layout::LayoutKind>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModKey {
    Auto,
    Super,
    Alt,
    Ctrl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyboard {
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub repeat_delay: i32,
    pub repeat_rate: i32,
}

/// Settings for a touchpad or a mouse; tap and disable_while_typing only apply to touchpads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub tap: bool,
    pub natural_scroll: bool,
    pub disable_while_typing: bool,
    /// From -1 (slowest) to 1 (fastest).
    pub accel_speed: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_: bool,
    /// The configurable "Mod" key, resolved by the compositor.
    pub mod_: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    pub mods: Mods,
    /// XKB keysym name, matched case-insensitively.
    pub key: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    startup: Option<Vec<String>>,
    mod_key: Option<String>,
    input: Option<RawInput>,
    layout: Option<RawLayout>,
    workspaces: Option<RawWorkspaces>,
    rules: Option<Vec<rule::RawRule>>,
    animations: Option<anim::RawAnimations>,
    outputs: Option<BTreeMap<String, output::RawOutput>>,
    xwayland: Option<RawXwayland>,
    binds: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawInput {
    keyboard: Option<RawKeyboard>,
    touchpad: Option<RawPointer>,
    mouse: Option<RawPointer>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawKeyboard {
    layout: Option<String>,
    variant: Option<String>,
    options: Option<String>,
    repeat_delay: Option<i32>,
    repeat_rate: Option<i32>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct RawPointer {
    tap: Option<bool>,
    natural_scroll: Option<bool>,
    disable_while_typing: Option<bool>,
    accel_speed: Option<f64>,
}

fn pointer(
    name: &str,
    base: Option<RawPointer>,
    user: Option<RawPointer>,
) -> Result<Pointer, Error> {
    let (b, u) = (base.unwrap_or_default(), user.unwrap_or_default());
    let accel_speed = u.accel_speed.or(b.accel_speed).unwrap_or(0.0);
    if !(-1.0..=1.0).contains(&accel_speed) {
        return Err(Error(format!(
            "input.{name}.accel_speed must be between -1 and 1"
        )));
    }
    Ok(Pointer {
        tap: u.tap.or(b.tap).unwrap_or(true),
        natural_scroll: u.natural_scroll.or(b.natural_scroll).unwrap_or(false),
        disable_while_typing: u
            .disable_while_typing
            .or(b.disable_while_typing)
            .unwrap_or(true),
        accel_speed,
    })
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawXwayland {
    off: Option<bool>,
    path: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawWorkspaces {
    count: Option<usize>,
    layouts: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    gap: Option<f64>,
    outer_gap: Option<f64>,
    preset_widths: Option<Vec<f64>>,
    default_width: Option<f64>,
    default: Option<String>,
    master_ratio: Option<f64>,
    master_count: Option<usize>,
    center_focused_column: Option<String>,
    always_center_single_column: Option<bool>,
    avoid_panels: Option<bool>,
}

impl Default for Config {
    fn default() -> Self {
        Self::parse("").expect("built-in default config is valid")
    }
}

impl Config {
    /// Settings for the screen named `name`, if the config has any.
    pub fn output(&self, name: &str) -> Option<&Output> {
        self.outputs.iter().find(|o| o.name == name)
    }

    /// Parses a user config and merges it over the built-in defaults.
    pub fn parse(user: &str) -> Result<Self, Error> {
        let base: RawConfig =
            toml::from_str(DEFAULT).map_err(|e| Error(format!("built-in config: {e}")))?;
        let user: RawConfig = toml::from_str(user).map_err(|e| Error(e.to_string()))?;
        merge(base, user)
    }

    /// Reads `path`; a missing file gives the defaults.
    pub fn load(path: &Path) -> Result<Self, Error> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| Error(format!("{}: {e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error(format!("{}: {e}", path.display()))),
        }
    }

    /// `$XDG_CONFIG_HOME/kwm/config.toml`, falling back to `~/.config`.
    pub fn default_path() -> Option<std::path::PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")))?;
        Some(base.join("kwm").join("config.toml"))
    }
}

fn merge(base: RawConfig, user: RawConfig) -> Result<Config, Error> {
    let startup = user.startup.or(base.startup).unwrap_or_default();
    let startup = startup
        .iter()
        .map(|s| shlex::split(s).ok_or_else(|| Error(format!("startup: cannot parse {s:?}"))))
        .collect::<Result<Vec<_>, _>>()?;

    let mod_key = match user.mod_key.or(base.mod_key).as_deref() {
        None | Some("auto") => ModKey::Auto,
        Some("super") => ModKey::Super,
        Some("alt") => ModKey::Alt,
        Some("ctrl") => ModKey::Ctrl,
        Some(other) => return Err(Error(format!("mod_key: unknown value {other:?}"))),
    };

    let (bi, ui) = (
        base.input.unwrap_or_default(),
        user.input.unwrap_or_default(),
    );
    let touchpad = pointer("touchpad", bi.touchpad, ui.touchpad)?;
    let mouse = pointer("mouse", bi.mouse, ui.mouse)?;
    let bk = bi.keyboard.unwrap_or_default();
    let uk = ui.keyboard.unwrap_or_default();
    let keyboard = Keyboard {
        layout: uk.layout.or(bk.layout).unwrap_or_default(),
        variant: uk.variant.or(bk.variant).unwrap_or_default(),
        options: uk.options.or(bk.options).unwrap_or_default(),
        repeat_delay: uk.repeat_delay.or(bk.repeat_delay).unwrap_or(600),
        repeat_rate: uk.repeat_rate.or(bk.repeat_rate).unwrap_or(25),
    };

    let bl = base.layout.unwrap_or_default();
    let ul = user.layout.unwrap_or_default();
    let defaults = kwm_layout::Settings::default();
    let layout = kwm_layout::Settings {
        gap: ul.gap.or(bl.gap).unwrap_or(defaults.gap),
        outer_gap: ul.outer_gap.or(bl.outer_gap).unwrap_or(defaults.outer_gap),
        preset_widths: ul
            .preset_widths
            .or(bl.preset_widths)
            .unwrap_or(defaults.preset_widths),
        default_width: ul
            .default_width
            .or(bl.default_width)
            .unwrap_or(defaults.default_width),
        master_ratio: ul
            .master_ratio
            .or(bl.master_ratio)
            .unwrap_or(defaults.master_ratio),
        master_count: ul
            .master_count
            .or(bl.master_count)
            .unwrap_or(defaults.master_count),
        center_focused_column: match ul
            .center_focused_column
            .or(bl.center_focused_column)
            .as_deref()
        {
            None | Some("never") => kwm_layout::CenterColumn::Never,
            Some("always") => kwm_layout::CenterColumn::Always,
            Some("on-overflow") => kwm_layout::CenterColumn::OnOverflow,
            Some(other) => {
                return Err(Error(format!(
                    "layout.center_focused_column: unknown value {other:?}; known: never, always, on-overflow"
                )));
            }
        },
        always_center_single_column: ul
            .always_center_single_column
            .or(bl.always_center_single_column)
            .unwrap_or(defaults.always_center_single_column),
        avoid_panels: ul
            .avoid_panels
            .or(bl.avoid_panels)
            .unwrap_or(defaults.avoid_panels),
    };
    let default_layout = match ul.default.or(bl.default) {
        Some(name) => name
            .parse()
            .map_err(|e| Error(format!("layout.default: {e}")))?,
        None => kwm_layout::LayoutKind::Scrolling,
    };
    if !(0.1..=0.9).contains(&layout.master_ratio) {
        return Err(Error(
            "layout: master_ratio must be between 0.1 and 0.9".into(),
        ));
    }
    if layout.gap < 0.0 || layout.outer_gap < 0.0 {
        return Err(Error("layout: gaps cannot be negative".into()));
    }
    let share = |v: f64| v > 0.0 && v <= 1.0;
    if !share(layout.default_width) || !layout.preset_widths.iter().all(|w| share(*w)) {
        return Err(Error(
            "layout: widths are shares of the screen, between 0 and 1".into(),
        ));
    }

    let bw = base.workspaces.unwrap_or_default();
    let uw = user.workspaces.unwrap_or_default();
    let count = uw.count.or(bw.count).unwrap_or(4);
    if !(1..=20).contains(&count) {
        return Err(Error("workspaces: count must be between 1 and 20".into()));
    }
    let layouts = uw
        .layouts
        .or(bw.layouts)
        .unwrap_or_default()
        .iter()
        .map(|n| {
            n.parse()
                .map_err(|e| Error(format!("workspaces.layouts: {e}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let workspaces = Workspaces { count, layouts };

    let animations = anim::merge(
        base.animations.unwrap_or_default(),
        user.animations.unwrap_or_default(),
    )?;

    let mut raw_outputs = base.outputs.unwrap_or_default();
    raw_outputs.extend(user.outputs.unwrap_or_default());
    let outputs = output::parse(raw_outputs)?;
    let (bx, ux) = (
        base.xwayland.unwrap_or_default(),
        user.xwayland.unwrap_or_default(),
    );
    let xwayland = Xwayland {
        off: ux.off.or(bx.off).unwrap_or(false),
        path: ux.path.or(bx.path).filter(|p| !p.is_empty()),
    };

    let rules = base
        .rules
        .unwrap_or_default()
        .into_iter()
        .chain(user.rules.unwrap_or_default())
        .enumerate()
        .map(|(i, r)| r.build(i + 1))
        .collect::<Result<Vec<_>, _>>()?;

    let mut binds: BTreeMap<(Mods, String), Action> = BTreeMap::new();
    for (key, action) in base
        .binds
        .unwrap_or_default()
        .into_iter()
        .chain(user.binds.unwrap_or_default())
    {
        let (mods, keysym) = parse_key(&key)?;
        let id = (mods, keysym.to_lowercase());
        if action.trim() == "none" {
            binds.remove(&id);
            continue;
        }
        let action = action
            .parse::<Action>()
            .map_err(|e| Error(format!("binds.{key:?}: {e}")))?;
        binds.insert(id, action);
    }
    let binds = binds
        .into_iter()
        .map(|((mods, key), action)| Bind { mods, key, action })
        .collect();

    Ok(Config {
        startup,
        mod_key,
        keyboard,
        touchpad,
        mouse,
        layout,
        default_layout,
        workspaces,
        rules,
        animations,
        outputs,
        xwayland,
        binds,
    })
}

impl PartialOrd for Mods {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Mods {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let key = |m: &Mods| (m.ctrl, m.alt, m.shift, m.super_, m.mod_);
        key(self).cmp(&key(other))
    }
}

fn parse_key(spec: &str) -> Result<(Mods, String), Error> {
    let mut mods = Mods::default();
    let mut parts: Vec<&str> = spec.split('+').map(str::trim).collect();
    let key = parts.pop().filter(|k| !k.is_empty());
    let Some(key) = key else {
        return Err(Error(format!("binds: {spec:?} has no key")));
    };
    for m in parts {
        match m.to_ascii_lowercase().as_str() {
            "mod" => mods.mod_ = true,
            "super" | "meta" | "win" => mods.super_ = true,
            "alt" => mods.alt = true,
            "ctrl" | "control" => mods.ctrl = true,
            "shift" => mods.shift = true,
            _ => return Err(Error(format!("binds: unknown modifier {m:?} in {spec:?}"))),
        }
    }
    Ok((mods, key.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kwm_layout::{Command, Direction};

    fn bind<'a>(c: &'a Config, mods: Mods, key: &str) -> Option<&'a Action> {
        c.binds
            .iter()
            .find(|b| b.mods == mods && b.key == key)
            .map(|b| &b.action)
    }

    const MOD: Mods = Mods {
        ctrl: false,
        alt: false,
        shift: false,
        super_: false,
        mod_: true,
    };

    #[test]
    fn defaults_parse() {
        let c = Config::default();
        assert_eq!(c.mod_key, ModKey::Auto);
        assert_eq!(c.layout.gap, 8.0);
        assert_eq!(
            bind(&c, MOD, "h"),
            Some(&Action::Layout(Command::Focus(Direction::Left)))
        );
        assert_eq!(
            bind(&c, MOD, "return"),
            Some(&Action::Spawn(vec!["konsole".into()]))
        );
    }

    #[test]
    fn user_values_override_and_none_removes() {
        let c = Config::parse(
            r#"
            mod_key = "super"
            startup = ["foot --server", "sh -c 'echo hi'"]
            [layout]
            gap = 0
            [input.keyboard]
            layout = "tr"
            [binds]
            "Mod+Return" = "spawn foot"
            "Mod+Q" = "none"
            "Super+Ctrl+X" = "quit"
            "#,
        )
        .unwrap();
        assert_eq!(c.mod_key, ModKey::Super);
        assert_eq!(c.layout.gap, 0.0);
        assert_eq!(c.layout.outer_gap, 8.0);
        assert_eq!(c.keyboard.layout, "tr");
        assert_eq!(c.startup[1], vec!["sh", "-c", "echo hi"]);
        assert_eq!(
            bind(&c, MOD, "return"),
            Some(&Action::Spawn(vec!["foot".into()]))
        );
        assert_eq!(bind(&c, MOD, "q"), None);
        let sx = Mods {
            super_: true,
            ctrl: true,
            ..Mods::default()
        };
        assert_eq!(bind(&c, sx, "x"), Some(&Action::Quit));
    }

    #[test]
    fn screens() {
        let c = Config::parse(
            "[outputs.\"eDP-1\"]\nscale = 1.3\nmode = \"1920x1080@144\"\n[outputs.\"HDMI-A-1\"]\nposition = { x = -1920, y = 0 }\ntransform = \"90\"\noff = true",
        )
        .unwrap();
        let e = c.output("eDP-1").unwrap();
        assert_eq!(e.scale, Some(1.3));
        assert_eq!(e.mode.unwrap().refresh, Some(144.0));
        assert_eq!(
            (e.mode.unwrap().width, e.mode.unwrap().height),
            (1920, 1080)
        );
        let h = c.output("HDMI-A-1").unwrap();
        assert!(h.off && h.position == Some((-1920, 0)));
        assert_eq!(h.transform, OutputTransform::Rotate90);
        assert!(c.output("DP-1").is_none());
        for bad in [
            "scale = 9.0",
            "mode = \"wide\"",
            "transform = \"sideways\"",
            "zoom = 2",
        ] {
            assert!(
                Config::parse(&format!("[outputs.x]\n{bad}")).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            Config::parse("[outputs.x]\nscale = 1.33333")
                .unwrap()
                .outputs[0]
                .scale,
            Some(160.0 / 120.0)
        );
    }

    #[test]
    fn touchpad_and_mouse_settings() {
        let d = Config::default();
        assert!(d.touchpad.tap && !d.touchpad.natural_scroll && d.touchpad.disable_while_typing);
        let c = Config::parse(
            "[input.touchpad]\nnatural_scroll = true\n[input.mouse]\naccel_speed = -0.5",
        )
        .unwrap();
        assert!(c.touchpad.natural_scroll && c.touchpad.tap);
        assert_eq!(c.mouse.accel_speed, -0.5);
        assert!(Config::parse("[input.mouse]\naccel_speed = 2.0").is_err());
        assert!(Config::parse("[input.touchpad]\nspeed = 1.0").is_err());
    }

    #[test]
    fn rules_parse_and_merge() {
        let c = Config::parse(
            r#"
            [[rules]]
            app_id = "^org\\.kde\\."
            floating = true
            width = 400

            [[rules]]
            app_id = "kcalc"
            title = "Calculator"
            workspace = 3
            floating = false
            "#,
        )
        .unwrap();
        assert_eq!(c.rules.len(), 2);
        let s = settings_for(&c.rules, "org.kde.kcalc", "KCalc");
        assert_eq!(s.floating, Some(true));
        assert_eq!(s.width, Some(400));
        let s = settings_for(&c.rules, "org.kde.kcalc", "Calculator");
        assert_eq!((s.floating, s.workspace), (Some(false), Some(3)));
        assert_eq!(
            settings_for(&c.rules, "foot", "x"),
            WindowSettings::default()
        );
        assert!(Config::parse("[[rules]]\nfloating = true").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"(\"").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"a\"\nworkspace = 0").is_err());
        assert!(Config::parse("[[rules]]\napp_id = \"a\"\nopacity = 1").is_err());
    }

    #[test]
    fn nested_test_config_parses() {
        let c = Config::parse(include_str!("../../../docs/ic-ice.toml")).unwrap();
        let mods = Mods { ctrl: true, ..MOD };
        assert_eq!(
            bind(&c, mods, "2").map(ToString::to_string).as_deref(),
            Some("move-to-workspace 2")
        );
        assert_eq!(bind(&c, Mods { shift: true, ..MOD }, "2"), None);
    }

    #[test]
    fn animations_per_kind() {
        use kwm_anim::{Curve, Motion};
        let d = Config::default().animations;
        assert_eq!(d.window_open.style, Style::Popin);
        assert_eq!(d.workspace_switch.style, Style::Slide);
        assert!(matches!(d.window_movement.motion, Motion::Spring(_)));
        let c = Config::parse(
            r#"
            [animations]
            enabled = false
            [animations.window_open]
            style = "slide"
            duration_ms = 300
            curve = "cubic-bezier 0.05 0.9 0.1 1.05"
            [animations.window_movement]
            spring = { stiffness = 300 }
            [animations.workspace_switch]
            style = "fade"
            off = true
            "#,
        )
        .unwrap();
        let a = c.animations;
        assert!(!a.enabled);
        assert_eq!(a.window_open.style, Style::Slide);
        assert_eq!(
            a.window_open.motion,
            Motion::Easing {
                duration: std::time::Duration::from_millis(300),
                curve: Curve::CubicBezier(0.05, 0.9, 0.1, 1.05)
            }
        );
        let Motion::Spring(s) = a.window_movement.motion else {
            panic!("movement should be a spring");
        };
        assert_eq!((s.stiffness, s.damping_ratio), (300.0, 1.0));
        assert!(a.workspace_switch.off);
        assert_eq!(a.window_close, d.window_close);

        // Only the duration given: the built-in curve stays.
        let c = Config::parse("[animations.window_close]\nduration_ms = 500").unwrap();
        let Motion::Easing { duration, curve } = c.animations.window_close.motion else {
            panic!("close should be an easing");
        };
        let Motion::Easing {
            curve: default_curve,
            ..
        } = d.window_close.motion
        else {
            panic!("close should be an easing");
        };
        assert_eq!((duration.as_millis(), curve), (500, default_curve));

        for bad in [
            "[animations.window_open]\nstyle = \"gnomed\"",
            "[animations.window_movement]\nstyle = \"fade\"",
            "[animations.workspace_switch]\nstyle = \"popin\"",
            "[animations.window_open]\ncurve = \"bounce\"",
            "[animations.window_open]\nduration_ms = 100\nspring = { stiffness = 5 }",
            "[animations.window_open]\nscale = 0",
            "[animations.window_resize]\nspring = { damping_ratio = 0 }",
            "[animations]\nstiffness = 800",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn errors_are_reported() {
        assert!(Config::parse("nonsense = 1").is_err());
        assert!(Config::parse("[binds]\n\"Mod+Q\" = \"fly\"").is_err());
        assert!(Config::parse("[binds]\n\"Hyper+Q\" = \"quit\"").is_err());
        assert!(Config::parse("[layout]\ndefault_width = 2").is_err());
        assert!(Config::parse("[layout]\ndefault = \"tabs\"").is_err());
        assert!(Config::parse("[layout]\nmaster_ratio = 1.0").is_err());
        let c = Config::parse("[layout]\ndefault = \"master\"").unwrap();
        assert_eq!(c.default_layout, kwm_layout::LayoutKind::Master);
        assert!(Config::parse("mod_key = \"shift\"").is_err());
        assert!(Config::parse("[workspaces]\ncount = 0").is_err());
        assert!(Config::parse("[workspaces]\nlayouts = [\"tabs\"]").is_err());
        let c =
            Config::parse("[workspaces]\ncount = 6\nlayouts = [\"master\", \"dwindle\"]").unwrap();
        assert_eq!(c.workspaces.count, 6);
        assert_eq!(c.workspaces.layouts[1], kwm_layout::LayoutKind::Dwindle);
        assert_eq!(Config::default().workspaces.count, 4);
        assert!(Config::default().animations.enabled);
        assert!(Config::parse("[animations]\nslowdown = 0").is_err());
    }
}
