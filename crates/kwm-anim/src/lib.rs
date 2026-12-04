//! Spring animations from layout targets to on-screen positions.
//!
//! Time is a [`Duration`] on any clock the caller keeps; nothing here reads the system time,
//! so animations are deterministic in tests.

use std::time::Duration;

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

/// Close enough to call an animation finished, in the animated unit (logical pixels).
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

/// A value moving towards its target. Changing the target keeps the current position and
/// speed, so motion never jumps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Animated {
    spring: Spring,
    start: Duration,
}

impl Animated {
    pub fn new(value: f64) -> Self {
        Self {
            spring: Spring {
                from: value,
                to: value,
                velocity: 0.0,
                params: SpringParams::default(),
            },
            start: Duration::ZERO,
        }
    }

    fn elapsed(&self, now: Duration) -> f64 {
        now.saturating_sub(self.start).as_secs_f64()
    }

    pub fn value(&self, now: Duration) -> f64 {
        if self.is_done(now) {
            return self.spring.to;
        }
        self.spring.value_at(self.elapsed(now))
    }

    pub fn target(&self) -> f64 {
        self.spring.to
    }

    pub fn is_done(&self, now: Duration) -> bool {
        let t = self.elapsed(now);
        (self.spring.value_at(t) - self.spring.to).abs() < DONE_DISTANCE
            && self.spring.velocity_at(t).abs() < DONE_SPEED
    }

    /// Heads for `to` from wherever the value is at `now`, at the speed it has there.
    pub fn set_target(&mut self, to: f64, now: Duration, params: SpringParams) {
        if to == self.spring.to && params == self.spring.params {
            return;
        }
        let (from, velocity) = if self.is_done(now) {
            (self.spring.to, 0.0)
        } else {
            let t = self.elapsed(now);
            (self.spring.value_at(t), self.spring.velocity_at(t))
        };
        self.spring = Spring {
            from,
            to,
            velocity,
            params,
        };
        self.start = now;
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

    fn parts(&mut self) -> [&mut Animated; 4] {
        [&mut self.x, &mut self.y, &mut self.w, &mut self.h]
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

    pub fn set_target(&mut self, rect: [f64; 4], now: Duration, params: SpringParams) {
        for (a, v) in self.parts().into_iter().zip(rect) {
            a.set_target(v, now, params);
        }
    }

    pub fn jump(&mut self, rect: [f64; 4]) {
        for (a, v) in self.parts().into_iter().zip(rect) {
            a.jump(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn critically_damped_arrives_without_overshoot() {
        let mut a = Animated::new(0.0);
        a.set_target(1000.0, ms(0), SpringParams::default());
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
        let p = SpringParams::default();
        let mut a = Animated::new(0.0);
        a.set_target(1000.0, ms(0), p);
        let (x, before) = (a.value(ms(50)), a.spring.velocity_at(0.05));
        a.set_target(-500.0, ms(50), p);
        assert!((a.value(ms(50)) - x).abs() < 1e-6);
        assert!((a.spring.velocity_at(0.0) - before).abs() < 1.0);
        assert!(a.value(ms(60)) > x, "keeps moving the old way for a moment");
        assert_eq!(a.value(ms(3000)), -500.0);
    }

    #[test]
    fn bouncy_and_slow_springs_still_settle() {
        for params in [
            SpringParams {
                damping_ratio: 0.3,
                stiffness: 800.0,
            },
            SpringParams {
                damping_ratio: 2.0,
                stiffness: 50.0,
            },
        ] {
            let mut a = Animated::new(10.0);
            a.set_target(-90.0, ms(0), params);
            assert!(a.is_done(ms(10_000)), "{params:?}");
            assert_eq!(a.value(ms(10_000)), -90.0);
        }
        let mut b = Animated::new(0.0);
        b.set_target(
            100.0,
            ms(0),
            SpringParams {
                damping_ratio: 0.3,
                stiffness: 800.0,
            },
        );
        assert!(
            (0..500).any(|t| b.value(ms(t)) > 100.5),
            "under-damped overshoots"
        );
    }

    #[test]
    fn rects_and_jumps() {
        let mut r = AnimatedRect::new([0.0, 0.0, 100.0, 100.0]);
        assert!(r.is_done(ms(0)));
        r.set_target([50.0, 0.0, 200.0, 100.0], ms(0), SpringParams::default());
        assert!(!r.is_done(ms(10)));
        assert_eq!(r.target(), [50.0, 0.0, 200.0, 100.0]);
        r.jump([5.0, 6.0, 7.0, 8.0]);
        assert_eq!(r.value(ms(10)), [5.0, 6.0, 7.0, 8.0]);
        assert!(r.is_done(ms(10)));
    }
}
