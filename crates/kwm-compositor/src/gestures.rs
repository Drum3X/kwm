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
/// View pixels per unit of finger travel.
const VIEW_SPEED: f64 = 1.5;
/// How far, in seconds of its speed, a released swipe is carried on.
const CARRY: f64 = 0.15;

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

/// Smoothed finger speed in units per second.
#[derive(Debug, Default, Clone, Copy)]
pub struct Tracker {
    velocity: f64,
    last_us: Option<u64>,
}

impl Tracker {
    fn push(&mut self, delta: f64, time_us: u64) {
        if let Some(last) = self.last_us {
            let dt = (time_us.saturating_sub(last) as f64 / 1e6).max(1e-3);
            self.velocity = 0.6 * self.velocity + 0.4 * (delta / dt);
        }
        self.last_us = Some(time_us);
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
                if self.workspaces.apply(Command::ScrollView(-dx * VIEW_SPEED)) {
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

    pub fn swipe_end(&mut self, cancelled: bool) {
        match std::mem::take(&mut self.gesture) {
            Gesture::View(tracker) => {
                let velocity = if cancelled { 0.0 } else { tracker.velocity };
                self.workspaces
                    .apply(Command::EndScrollView(-velocity * VIEW_SPEED));
                self.needs_relayout = true;
            }
            Gesture::Workspace {
                from,
                travel,
                tracker,
            } => {
                let p = -travel / WORKSPACE_TRAVEL;
                let speed = -tracker.velocity / WORKSPACE_TRAVEL;
                let commit = !cancelled && (p + speed * CARRY).abs() > 0.5;
                self.release_workspace_switch(from, p, speed, commit);
            }
            _ => {}
        }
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
