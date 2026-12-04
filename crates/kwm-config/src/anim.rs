use std::time::Duration;

use kwm_anim::{Curve, Motion, SpringParams};
use serde::Deserialize;

use crate::Error;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animations {
    pub enabled: bool,
    /// Animations take this many times longer; for looking at them closely.
    pub slowdown: f64,
    pub window_open: Anim,
    pub window_close: Anim,
    pub window_movement: Anim,
    pub window_resize: Anim,
    pub workspace_switch: Anim,
}

/// One kind of animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anim {
    pub off: bool,
    pub motion: Motion,
    pub style: Style,
    /// Size a window starts from (opening) or shrinks to (closing) with the popin style.
    pub scale: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// For movement and resizing, which have no style.
    Plain,
    Fade,
    Popin,
    Slide,
    SlideVertical,
}

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawAnimations {
    enabled: Option<bool>,
    slowdown: Option<f64>,
    window_open: Option<RawAnim>,
    window_close: Option<RawAnim>,
    window_movement: Option<RawAnim>,
    window_resize: Option<RawAnim>,
    workspace_switch: Option<RawAnim>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
struct RawAnim {
    off: Option<bool>,
    spring: Option<RawSpring>,
    duration_ms: Option<u64>,
    curve: Option<String>,
    style: Option<String>,
    scale: Option<f64>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct RawSpring {
    stiffness: Option<f64>,
    damping_ratio: Option<f64>,
}

const WINDOW_STYLES: &[(&str, Style)] = &[
    ("fade", Style::Fade),
    ("popin", Style::Popin),
    ("slide", Style::Slide),
];
const WORKSPACE_STYLES: &[(&str, Style)] = &[
    ("slide", Style::Slide),
    ("slide-vertical", Style::SlideVertical),
    ("fade", Style::Fade),
];

fn section(
    name: &str,
    base: Option<RawAnim>,
    user: Option<RawAnim>,
    styles: &[(&str, Style)],
) -> Result<Anim, Error> {
    let err = |m: String| Error(format!("animations.{name}: {m}"));
    let base = base.ok_or_else(|| err("missing from the built-in config".into()))?;
    let user = user.unwrap_or_default();
    let base_motion = motion(&base, None).map_err(err)?;
    let motion = motion(&user, Some(base_motion)).map_err(err)?;
    let style = match user.style.or(base.style) {
        None if styles.is_empty() => Style::Plain,
        Some(s) if !styles.is_empty() => styles
            .iter()
            .find(|(n, _)| *n == s)
            .map(|(_, st)| *st)
            .ok_or_else(|| {
                let names: Vec<_> = styles.iter().map(|(n, _)| *n).collect();
                err(format!("unknown style {s:?}; known: {}", names.join(", ")))
            })?,
        Some(_) => return Err(err("this animation has no styles".into())),
        None => return Err(err("needs a style".into())),
    };
    let scale = user.scale.or(base.scale).unwrap_or(1.0);
    if !(0.1..=2.0).contains(&scale) {
        return Err(err("scale must be between 0.1 and 2".into()));
    }
    Ok(Anim {
        off: user.off.or(base.off).unwrap_or(false),
        motion,
        style,
        scale,
    })
}

/// The motion a section asks for; `fallback` when it gives neither a spring nor an easing.
fn motion(raw: &RawAnim, fallback: Option<Motion>) -> Result<Motion, String> {
    let easing = raw.duration_ms.is_some() || raw.curve.is_some();
    match (raw.spring, easing) {
        (Some(_), true) => Err("give either spring or duration_ms and curve, not both".into()),
        (Some(s), false) => {
            let d = SpringParams::default();
            let p = SpringParams {
                stiffness: s.stiffness.unwrap_or(d.stiffness),
                damping_ratio: s.damping_ratio.unwrap_or(d.damping_ratio),
            };
            if p.stiffness <= 0.0 || p.damping_ratio <= 0.0 {
                return Err("spring stiffness and damping_ratio must be above 0".into());
            }
            Ok(Motion::Spring(p))
        }
        (None, true) => {
            let (base_ms, base_curve) = match fallback {
                Some(Motion::Easing { duration, curve }) => (duration.as_millis() as u64, curve),
                _ => (250, Curve::EaseOutCubic),
            };
            let curve = match &raw.curve {
                Some(c) => c.parse()?,
                None => base_curve,
            };
            Ok(Motion::Easing {
                duration: Duration::from_millis(raw.duration_ms.unwrap_or(base_ms)),
                curve,
            })
        }
        (None, false) => fallback.ok_or_else(|| "needs a spring or a duration_ms".into()),
    }
}

pub(crate) fn merge(base: RawAnimations, user: RawAnimations) -> Result<Animations, Error> {
    let slowdown = user.slowdown.or(base.slowdown).unwrap_or(1.0);
    if slowdown <= 0.0 {
        return Err(Error("animations: slowdown must be above 0".into()));
    }
    Ok(Animations {
        enabled: user.enabled.or(base.enabled).unwrap_or(true),
        slowdown,
        window_open: section(
            "window_open",
            base.window_open,
            user.window_open,
            WINDOW_STYLES,
        )?,
        window_close: section(
            "window_close",
            base.window_close,
            user.window_close,
            WINDOW_STYLES,
        )?,
        window_movement: section(
            "window_movement",
            base.window_movement,
            user.window_movement,
            &[],
        )?,
        window_resize: section("window_resize", base.window_resize, user.window_resize, &[])?,
        workspace_switch: section(
            "workspace_switch",
            base.workspace_switch,
            user.workspace_switch,
            WORKSPACE_STYLES,
        )?,
    })
}
