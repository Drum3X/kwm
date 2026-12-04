use std::collections::BTreeMap;

use serde::Deserialize;

use crate::Error;

/// Settings for one screen, matched by its connector name such as "eDP-1" or "HDMI-A-1".
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub name: String,
    pub off: bool,
    pub mode: Option<Mode>,
    /// None picks one from the screen's size and resolution.
    pub scale: Option<f64>,
    /// Top-left corner in logical pixels; None places the screen right of the others.
    pub position: Option<(i32, i32)>,
    pub transform: Transform,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mode {
    pub width: i32,
    pub height: i32,
    /// Refresh rate in Hz; None takes the highest one for the size.
    pub refresh: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Transform {
    #[default]
    Normal,
    Rotate90,
    Rotate180,
    Rotate270,
    Flipped,
    Flipped90,
    Flipped180,
    Flipped270,
}

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawOutput {
    off: Option<bool>,
    mode: Option<String>,
    scale: Option<f64>,
    position: Option<RawPosition>,
    transform: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
struct RawPosition {
    x: i32,
    y: i32,
}

pub(crate) fn parse(raw: BTreeMap<String, RawOutput>) -> Result<Vec<Output>, Error> {
    raw.into_iter()
        .map(|(name, r)| {
            let err = |m: String| Error(format!("outputs.{name:?}: {m}"));
            let mode = r.mode.as_deref().map(parse_mode).transpose().map_err(err)?;
            if let Some(s) = r.scale
                && !(0.5..=4.0).contains(&s)
            {
                return Err(err("scale must be between 0.5 and 4".into()));
            }
            let transform = match r.transform.as_deref().unwrap_or("normal") {
                "normal" => Transform::Normal,
                "90" => Transform::Rotate90,
                "180" => Transform::Rotate180,
                "270" => Transform::Rotate270,
                "flipped" => Transform::Flipped,
                "flipped-90" => Transform::Flipped90,
                "flipped-180" => Transform::Flipped180,
                "flipped-270" => Transform::Flipped270,
                other => {
                    return Err(err(format!(
                        "unknown transform {other:?}; known: normal, 90, 180, 270, flipped, \
                         flipped-90, flipped-180, flipped-270"
                    )));
                }
            };
            Ok(Output {
                name,
                off: r.off.unwrap_or(false),
                mode,
                // Clients get the scale in 120ths (wp_fractional_scale_v1).
                scale: r.scale.map(|s| (s * 120.0).round() / 120.0),
                position: r.position.map(|p| (p.x, p.y)),
                transform,
            })
        })
        .collect()
}

/// "1920x1080" or "1920x1080@144" (Hz, decimals allowed).
fn parse_mode(s: &str) -> Result<Mode, String> {
    let bad = || format!("mode {s:?} should look like \"1920x1080\" or \"1920x1080@60\"");
    let (size, refresh) = match s.split_once('@') {
        Some((size, r)) => (size, Some(r.parse::<f64>().map_err(|_| bad())?)),
        None => (s, None),
    };
    let (w, h) = size.split_once('x').ok_or_else(bad)?;
    let (width, height) = (
        w.trim().parse().map_err(|_| bad())?,
        h.trim().parse().map_err(|_| bad())?,
    );
    if width <= 0 || height <= 0 || refresh.is_some_and(|r| r <= 0.0) {
        return Err(bad());
    }
    Ok(Mode {
        width,
        height,
        refresh,
    })
}
