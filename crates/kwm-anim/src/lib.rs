//! Animations from layout targets to on-screen positions: springs, or a fixed duration along an
//! easing curve, as in niri.
//!
//! Time is a [`Duration`] on any clock the caller keeps; nothing here reads the system time,
//! so animations are deterministic in tests.

use std::{fmt, str::FromStr, time::Duration};

/// Shape of a spring. The defaults are niri's for window movement: critically damped, so it
/// arrives as fast as it can without overshooting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub damping_ratio: f64,
    pub stiffness: f64,
}

impl Default for SpringParams {
    fn default() -> Self {
        Self {
            damping_ratio: 1.0,
            stiffness: 800.0,
        }
    }
}

/// How progress over a fixed duration turns into distance covered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Linear,
    EaseOutQuad,
    EaseOutCubic,
    EaseOutExpo,
    /// CSS-style cubic Bézier through (0,0), (x1,y1), (x2,y2), (1,1).
    CubicBezier(f64, f64, f64, f64),
}

impl Curve {
    /// Share of the distance covered after share `x` of the time.
    pub fn at(self, x: f64) -> f64 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        match self {
            Curve::Linear => x,
            Curve::EaseOutQuad => 1.0 - (1.0 - x).powi(2),
            Curve::EaseOutCubic => 1.0 - (1.0 - x).powi(3),
            Curve::EaseOutExpo => {
                if x >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f64.powf(-10.0 * x)
                }
            }
            Curve::CubicBezier(x1, y1, x2, y2) => {
                let b = |t: f64, p1: f64, p2: f64| {
                    let u = 1.0 - t;
                    3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
                };
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..60 {
                    let mid = (lo + hi) / 2.0;
                    if b(mid, x1, x2) < x {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                b((lo + hi) / 2.0, y1, y2)
            }
        }
    }
}

impl FromStr for Curve {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut words = s.split_whitespace();
        let curve = match words.next() {
            Some("linear") => Curve::Linear,
            Some("ease-out-quad") => Curve::EaseOutQuad,
            Some("ease-out-cubic") => Curve::EaseOutCubic,
            Some("ease-out-expo") => Curve::EaseOutExpo,
            Some("cubic-bezier") => {
                let n: Vec<f64> = words
                    .by_ref()
                    .map(str::parse)
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("{s:?}: cubic-bezier takes four numbers"))?;
                let [x1, y1, x2, y2] = n[..] else {
                    return Err(format!("{s:?}: cubic-bezier takes four numbers"));
                };
                if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
                    return Err(format!("{s:?}: the x values must be between 0 and 1"));
                }
                Curve::CubicBezier(x1, y1, x2, y2)
            }
            _ => {
                return Err(format!(
                    "unknown curve {s:?}; known: linear, ease-out-quad, ease-out-cubic, \
                     ease-out-expo, cubic-bezier X1 Y1 X2 Y2"
                ));
            }
        };
        if words.next().is_some() {
            return Err(format!("{s:?}: too many values"));
        }
        Ok(curve)
    }
}

impl fmt::Display for Curve {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Curve::Linear => f.write_str("linear"),
            Curve::EaseOutQuad => f.write_str("ease-out-quad"),
            Curve::EaseOutCubic => f.write_str("ease-out-cubic"),
            Curve::EaseOutExpo => f.write_str("ease-out-expo"),
            Curve::CubicBezier(a, b, c, d) => write!(f, "cubic-bezier {a} {b} {c} {d}"),
        }
    }
}

/// How a value travels to a new target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    Spring(SpringParams),
    Easing { duration: Duration, curve: Curve },
}

impl Default for Motion {
    fn default() -> Self {
        Motion::Spring(SpringParams::default())
    }
}

/// Close enough to call a spring finished, in the animated unit (logical pixels).
const DONE_DISTANCE: f64 = 0.1;
const DONE_SPEED: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Spring {
    from: f64,
    to: f64,
    velocity: f64,
    params: SpringParams,
}

impl Spring {
    /// Damped harmonic oscillator with unit mass, solved in closed form: the displacement from
    /// the target and its speed at time `t`. The displacement is `e^(-h t) f(t)`.
    fn state_at(&self, t: f64) -> (f64, f64) {
        let d = self.from - self.to;
        let v0 = self.velocity;
        if d == 0.0 && v0 == 0.0 {
            return (0.0, 0.0);
        }
        let w0 = self.params.stiffness.max(1.0).sqrt();
        let h = self.params.damping_ratio.max(0.01) * w0;
        let (f, df) = if (h - w0).abs() < 1e-9 {
            let c = v0 + w0 * d;
            (d + c * t, c)
        } else if h < w0 {
            let w = (w0 * w0 - h * h).sqrt();
            let b = (h * d + v0) / w;
            let (s, c) = (w * t).sin_cos();
            (d * c + b * s, w * (b * c - d * s))
        } else {
            let w = (h * h - w0 * w0).sqrt();
            let b = (h * d + v0) / w;
            let (s, c) = ((w * t).sinh(), (w * t).cosh());
            (d * c + b * s, w * (d * s + b * c))
        };
        let e = (-h * t).exp();
        (e * f, e * (df - h * f))
    }

    fn value_at(&self, t: f64) -> f64 {
        self.to + self.state_at(t).0
    }

    fn velocity_at(&self, t: f64) -> f64 {
        self.state_at(t).1
    }
}

/// A value moving towards its target. Changing the target starts from where the value is, and
/// a spring also keeps its speed, so motion never jumps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animated {
    from: f64,
    to: f64,
    velocity: f64,
    motion: Motion,
    start: Duration,
}

impl Animated {
    pub fn new(value: f64) -> Self {
        Self {
            from: value,
            to: value,
            velocity: 0.0,
            motion: Motion::default(),
            start: Duration::ZERO,
        }
    }

    fn elapsed(&self, now: Duration) -> f64 {
        now.saturating_sub(self.start).as_secs_f64()
    }

    fn spring(&self, params: SpringParams) -> Spring {
        Spring {
            from: self.from,
            to: self.to,
            velocity: self.velocity,
            params,
        }
    }

    /// Position and speed at `now`, before snapping to the target when done.
    fn state(&self, now: Duration) -> (f64, f64) {
        let t = self.elapsed(now);
        match self.motion {
            Motion::Spring(p) => {
                let s = self.spring(p);
                (s.value_at(t), s.velocity_at(t))
            }
            Motion::Easing { duration, curve } => {
                let d = duration.as_secs_f64();
                if d <= 0.0 || t >= d {
                    return (self.to, 0.0);
                }
                let x = t / d;
                let h = 1e-4;
                let slope = (curve.at(x + h) - curve.at(x)) / h;
                (
                    self.from + (self.to - self.from) * curve.at(x),
                    (self.to - self.from) * slope / d,
                )
            }
        }
    }

    pub fn value(&self, now: Duration) -> f64 {
        if self.is_done(now) {
            return self.to;
        }
        self.state(now).0
    }

    pub fn target(&self) -> f64 {
        self.to
    }

    pub fn is_done(&self, now: Duration) -> bool {
        match self.motion {
            Motion::Spring(_) => {
                let (x, v) = self.state(now);
                (x - self.to).abs() < DONE_DISTANCE && v.abs() < DONE_SPEED
            }
            Motion::Easing { duration, .. } => self.elapsed(now) >= duration.as_secs_f64(),
        }
    }

    /// Heads for `to` from wherever the value is at `now`.
    pub fn set_target(&mut self, to: f64, now: Duration, motion: Motion) {
        if to == self.to && motion == self.motion {
            return;
        }
        let (from, velocity) = if self.is_done(now) {
            (self.to, 0.0)
        } else {
            self.state(now)
        };
        *self = Self {
            from,
            to,
            velocity,
            motion,
            start: now,
        };
    }

    /// A value at `value` moving at `velocity` (units per second) at `now`, so that the next
    /// [`Animated::set_target`] carries that speed on, as when a gesture lets go.
    pub fn moving(value: f64, velocity: f64, now: Duration) -> Self {
        Self {
            from: value,
            to: value,
            velocity,
            motion: Motion::Spring(SpringParams::default()),
            start: now,
        }
    }

    /// Moves straight to `to` with no animation.
    pub fn jump(&mut self, to: f64) {
        *self = Self::new(to);
    }
}

/// A rectangle whose position and size animate independently.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimatedRect {
    pub x: Animated,
    pub y: Animated,
    pub w: Animated,
    pub h: Animated,
}

impl AnimatedRect {
    pub fn new(rect: [f64; 4]) -> Self {
        let [x, y, w, h] = rect.map(Animated::new);
        Self { x, y, w, h }
    }

    pub fn value(&self, now: Duration) -> [f64; 4] {
        [self.x, self.y, self.w, self.h].map(|a| a.value(now))
    }

    pub fn target(&self) -> [f64; 4] {
        [self.x, self.y, self.w, self.h].map(|a| a.target())
    }

    pub fn is_done(&self, now: Duration) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|a| a.is_done(now))
    }

    /// Position follows `movement`, size follows `resize`.
    pub fn set_target(&mut self, rect: [f64; 4], now: Duration, movement: Motion, resize: Motion) {
        let [x, y, w, h] = rect;
        self.x.set_target(x, now, movement);
        self.y.set_target(y, now, movement);
        self.w.set_target(w, now, resize);
        self.h.set_target(h, now, resize);
    }

    pub fn jump(&mut self, rect: [f64; 4]) {
        *self = Self::new(rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn spring(damping_ratio: f64, stiffness: f64) -> Motion {
        Motion::Spring(SpringParams {
            damping_ratio,
            stiffness,
        })
    }

    #[test]
    fn a_released_gesture_keeps_its_speed() {
        let mut a = Animated::moving(50.0, 400.0, ms(100));
        a.set_target(50.0 + 1e-9, ms(100), spring(1.0, 800.0));
        let ahead = a.value(ms(110));
        assert!(ahead > 52.0, "{ahead}");
        let mut b = Animated::moving(50.0, 0.0, ms(100));
        b.set_target(100.0, ms(100), spring(1.0, 800.0));
        let mut c = Animated::moving(50.0, 800.0, ms(100));
        c.set_target(100.0, ms(100), spring(1.0, 800.0));
        assert!(c.value(ms(120)) > b.value(ms(120)));
        assert!(c.is_done(ms(2000)) && c.value(ms(2000)) == 100.0);
    }

    #[test]
    fn critically_damped_arrives_without_overshoot() {
        let mut a = Animated::new(0.0);
        a.set_target(1000.0, ms(0), Motion::default());
        let mut last = 0.0;
        for t in 1..2000 {
            let v = a.value(ms(t));
            assert!(v >= last - 1e-9 && v <= 1000.0, "t={t}ms v={v}");
            last = v;
        }
        assert!(a.value(ms(100)) > 500.0);
        assert!(a.is_done(ms(1000)));
        assert_eq!(a.value(ms(1000)), 1000.0);
    }

    #[test]
    fn retargeting_keeps_position_and_speed() {
        let mut a = Animated::new(0.0);
        a.set_target(1000.0, ms(0), Motion::default());
        let (x, before) = a.state(ms(50));
        a.set_target(-500.0, ms(50), Motion::default());
        assert!((a.value(ms(50)) - x).abs() < 1e-6);
        assert!((a.state(ms(50)).1 - before).abs() < 1.0);
        assert!(a.value(ms(60)) > x, "keeps moving the old way for a moment");
        assert_eq!(a.value(ms(3000)), -500.0);
    }

    #[test]
    fn bouncy_and_slow_springs_still_settle() {
        for motion in [spring(0.3, 800.0), spring(2.0, 50.0)] {
            let mut a = Animated::new(10.0);
            a.set_target(-90.0, ms(0), motion);
            assert!(a.is_done(ms(10_000)), "{motion:?}");
            assert_eq!(a.value(ms(10_000)), -90.0);
        }
        let mut b = Animated::new(0.0);
        b.set_target(100.0, ms(0), spring(0.3, 800.0));
        assert!(
            (0..500).any(|t| b.value(ms(t)) > 100.5),
            "under-damped overshoots"
        );
    }

    #[test]
    fn easing_takes_exactly_its_duration() {
        for curve in [
            Curve::Linear,
            Curve::EaseOutQuad,
            Curve::EaseOutCubic,
            Curve::EaseOutExpo,
            Curve::CubicBezier(0.05, 0.9, 0.1, 1.05),
        ] {
            let motion = Motion::Easing {
                duration: ms(200),
                curve,
            };
            let mut a = Animated::new(0.0);
            a.set_target(100.0, ms(0), motion);
            assert_eq!(a.value(ms(0)), 0.0, "{curve}");
            assert!(!a.is_done(ms(199)), "{curve}");
            assert!(
                a.value(ms(100)) > 0.0 && a.value(ms(100)) < 101.0,
                "{curve}"
            );
            assert!(a.is_done(ms(200)), "{curve}");
            assert_eq!(a.value(ms(200)), 100.0, "{curve}");
        }
        let mut lin = Animated::new(0.0);
        lin.set_target(
            100.0,
            ms(0),
            Motion::Easing {
                duration: ms(100),
                curve: Curve::Linear,
            },
        );
        assert!((lin.value(ms(25)) - 25.0).abs() < 1e-9);
        assert!(Curve::EaseOutExpo.at(0.5) > Curve::EaseOutQuad.at(0.5));
    }

    #[test]
    fn bezier_matches_known_points_and_parses() {
        let ease = Curve::CubicBezier(0.25, 0.1, 0.25, 1.0);
        assert!((ease.at(0.5) - 0.8024).abs() < 1e-3, "{}", ease.at(0.5));
        let lin = Curve::CubicBezier(0.0, 0.0, 1.0, 1.0);
        assert!((lin.at(0.3) - 0.3).abs() < 1e-6);
        for s in [
            "linear",
            "ease-out-quad",
            "ease-out-cubic",
            "ease-out-expo",
            "cubic-bezier 0.05 0.9 0.1 1.05",
        ] {
            let c: Curve = s.parse().unwrap();
            assert_eq!(c.to_string(), s);
        }
        for bad in [
            "bounce",
            "cubic-bezier 1 2",
            "cubic-bezier 2 0 0 1",
            "linear 3",
        ] {
            assert!(bad.parse::<Curve>().is_err(), "{bad}");
        }
    }

    #[test]
    fn rects_move_and_resize_separately() {
        let fast = Motion::Easing {
            duration: ms(10),
            curve: Curve::Linear,
        };
        let slow = Motion::Easing {
            duration: ms(1000),
            curve: Curve::Linear,
        };
        let mut r = AnimatedRect::new([0.0, 0.0, 100.0, 100.0]);
        assert!(r.is_done(ms(0)));
        r.set_target([50.0, 0.0, 200.0, 100.0], ms(0), fast, slow);
        let [x, _, w, _] = r.value(ms(20));
        assert_eq!(x, 50.0);
        assert!(w < 200.0);
        assert_eq!(r.target(), [50.0, 0.0, 200.0, 100.0]);
        r.jump([5.0, 6.0, 7.0, 8.0]);
        assert_eq!(r.value(ms(10)), [5.0, 6.0, 7.0, 8.0]);
    }
}
