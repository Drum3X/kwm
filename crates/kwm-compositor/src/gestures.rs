//! Touchpad swipes. Three fingers sideways scroll the scrolling layout's view; four fingers
//! sideways switch workspaces. Both follow the fingers and, on release, settle with the speed
//! the fingers had.

use kwm_anim::Animated;
use kwm_layout::{Command, LayoutKind, WorkspaceTarget};

use crate::{
    anim::{FULL, WorkspaceSwitch},
    state::State,
};

/// Finger travel before the direction is decided.
const DECIDE: f64 = 16.0;
/// Finger travel for a whole workspace switch, as in niri.
const WORKSPACE_TRAVEL: f64 = 300.0;
/// Finger travel that scrolls the view by one screen width, as in niri.
const VIEW_TRAVEL: f64 = 1200.0;
/// Touchpad deceleration per millisecond after a release, as in niri.
const DECELERATION: f64 = 0.997;
/// How far back finger movement counts for the speed.
const HISTORY_US: u64 = 150_000;

#[derive(Debug, Default)]
pub enum Gesture {
    #[default]
    None,
    /// Fingers down, direction not known yet.
    Pending {
        fingers: u32,
        dx: f64,
        dy: f64,
    },
    View(Tracker),
    Workspace {
        from: usize,
        /// Finger travel so far; negative (to the left) heads for the next workspace.
        travel: f64,
        tracker: Tracker,
    },
}

impl Gesture {
    pub fn is_view(&self) -> bool {
        matches!(self, Gesture::View(_))
    }
}

/// Finger movement and its speed over the last moments; niri's SwipeTracker.
#[derive(Debug, Default, Clone)]
pub struct Tracker {
    history: std::collections::VecDeque<(f64, u64)>,
}

impl Tracker {
    fn push(&mut self, delta: f64, time_us: u64) {
        if self.history.back().is_some_and(|(_, t)| time_us < *t) {
            return;
        }
        self.history.push_back((delta, time_us));
        while self
            .history
            .front()
            .is_some_and(|(_, t)| *t + HISTORY_US < time_us)
        {
            self.history.pop_front();
        }
    }

    /// Units per second.
    fn velocity(&self) -> f64 {
        let (Some((_, first)), Some((_, last))) = (self.history.front(), self.history.back())
        else {
            return 0.0;
        };
        let span = (last - first) as f64 / 1e6;
        if span <= 0.0 {
            return 0.0;
        }
        self.history.iter().map(|(d, _)| d).sum::<f64>() / span
    }

    /// How much further the movement goes while it slows down to a stop.
    fn carry(&self) -> f64 {
        -self.velocity() / (1000.0 * DECELERATION.ln())
    }
}

impl State {
    pub fn swipe_begin(&mut self, fingers: u32) {
        self.gesture = match fingers {
            3 | 4 => Gesture::Pending {
                fingers,
                dx: 0.0,
                dy: 0.0,
            },
            _ => Gesture::None,
        };
    }

    pub fn swipe_update(&mut self, dx: f64, dy: f64, time_us: u64) {
        match &mut self.gesture {
            Gesture::None => {}
            Gesture::Pending {
                fingers,
                dx: x,
                dy: y,
            } => {
                *x += dx;
                *y += dy;
                let (fingers, x, y) = (*fingers, *x, *y);
                if x.hypot(y) < DECIDE {
                    return;
                }
                self.gesture = Gesture::None;
                if x.abs() < y.abs() {
                    return;
                }
                match fingers {
                    3 if self.workspaces.current().kind() == LayoutKind::Scrolling => {
                        self.gesture = Gesture::View(Tracker::default());
                    }
                    4 => {
                        self.gesture = Gesture::Workspace {
                            from: self.workspaces.active(),
                            travel: 0.0,
                            tracker: Tracker::default(),
                        };
                    }
                    _ => return,
                }
                self.swipe_update(x, 0.0, time_us);
            }
            Gesture::View(tracker) => {
                tracker.push(dx, time_us);
                let norm = self.view_norm();
                if self.workspaces.apply(Command::ScrollView(-dx * norm)) {
                    self.needs_relayout = true;
                }
            }
            Gesture::Workspace {
                from,
                travel,
                tracker,
            } => {
                tracker.push(dx, time_us);
                *travel += dx;
                let (from, p) = (*from, -*travel / WORKSPACE_TRAVEL);
                self.hold_workspace_switch(from, p);
            }
        }
    }

    pub fn swipe_end(&mut self, cancelled: bool, time_us: u64) {
        match std::mem::take(&mut self.gesture) {
            Gesture::View(mut tracker) => {
                // A pause before lifting the fingers slows the swipe down.
                tracker.push(0.0, time_us);
                let velocity = if cancelled { 0.0 } else { tracker.velocity() };
                let norm = self.view_norm();
                self.workspaces
                    .apply(Command::EndScrollView(-velocity * norm));
                self.needs_relayout = true;
            }
            Gesture::Workspace {
                from,
                travel,
                mut tracker,
            } => {
                tracker.push(0.0, time_us);
                let p = -travel / WORKSPACE_TRAVEL;
                let speed = -tracker.velocity() / WORKSPACE_TRAVEL;
                let end = p - tracker.carry() / WORKSPACE_TRAVEL;
                let commit = !cancelled && end.abs() > 0.5 && end.signum() == p.signum();
                self.release_workspace_switch(from, p, speed, commit);
            }
            _ => {}
        }
    }

    /// View pixels per unit of finger travel on the focused screen.
    fn view_norm(&self) -> f64 {
        self.output_area().map_or(1.0, |a| a.w / VIEW_TRAVEL)
    }

    /// Shows the switch from workspace `from` towards its neighbour `p` of the way (negative
    /// towards the previous one), the neighbour being the active workspace meanwhile.
    fn hold_workspace_switch(&mut self, from: usize, p: f64) {
        let count = self.workspaces.count();
        let to = match p {
            p if p > 0.0 && from + 1 < count => Some(from + 1),
            p if p < 0.0 && from > 0 => Some(from - 1),
            _ => None,
        };
        let Some(to) = to else {
            if self.workspaces.switch_to(WorkspaceTarget::Index(from)) {
                self.needs_relayout = true;
            }
            self.workspace_switch = None;
            return;
        };
        if self.workspaces.switch_to(WorkspaceTarget::Index(to)) {
            self.needs_relayout = true;
        }
        let style = self.config.animations.workspace_switch.style;
        self.workspace_switch = Some(WorkspaceSwitch {
            from,
            progress: Animated::new(p.abs().min(1.0) * FULL),
            dir: p.signum(),
            style,
            held: true,
        });
    }

    /// Lets go of a held switch: it finishes, or goes back to `from`, carrying on at
    /// `speed` (share of a switch per second, positive towards the next workspace).
    fn release_workspace_switch(&mut self, from: usize, p: f64, speed: f64, commit: bool) {
        let Some(switch) = self.workspace_switch.take() else {
            return;
        };
        let now = self.anim_now();
        let anim = self.config.animations.workspace_switch;
        let motion = self.motion(&anim);
        let done = p.abs().min(1.0) * FULL;
        let along = speed * switch.dir * FULL;
        let (from, progress) = if commit {
            (from, Animated::moving(done, along, now))
        } else {
            let to = self.workspaces.active();
            self.workspaces.switch_to(WorkspaceTarget::Index(from));
            self.needs_relayout = true;
            (to, Animated::moving(FULL - done, -along, now))
        };
        let Some(motion) = motion else {
            return;
        };
        let mut progress = progress;
        progress.set_target(FULL, now, motion);
        self.workspace_switch = Some(WorkspaceSwitch {
            from,
            progress,
            dir: if commit { switch.dir } else { -switch.dir },
            style: switch.style,
            held: false,
        });
    }
}
