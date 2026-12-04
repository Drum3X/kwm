//! Where windows are drawn. The layout and input work with the target places in the space;
//! drawing follows animations from `kwm-anim` that glide towards them, each kind set up in
//! `[animations]` of the config.

use std::{rc::Rc, time::Duration};

use kwm_anim::{Animated, AnimatedRect, Curve, Motion};
use kwm_config::{Anim, Style};
use kwm_layout::{Rect, WindowId};
use smithay::desktop::Window;

use crate::{snapshot::Snapshot, state::State};

/// Opening, closing and workspace switches run their progress from 0 to this; spring
/// thresholds are in these units.
pub(crate) const FULL: f64 = 100.0;

const INSTANT: Motion = Motion::Easing {
    duration: Duration::ZERO,
    curve: Curve::Linear,
};

pub struct WindowAnim {
    pub rect: AnimatedRect,
    /// Progress of the opening animation; None once there is nothing to animate.
    open: Option<Animated>,
    /// Whether the layout showed it the last time it was arranged.
    pub shown: bool,
}

pub struct WorkspaceSwitch {
    pub(crate) from: usize,
    pub(crate) progress: Animated,
    /// 1 towards higher workspace numbers, -1 back.
    pub(crate) dir: f64,
    pub(crate) style: Style,
    /// A touchpad gesture holds it where the fingers are.
    pub(crate) held: bool,
}

/// A window that has closed, still drawn from its last picture while it animates away.
pub struct Closing {
    snapshot: Rc<Snapshot>,
    rect: [f64; 4],
    progress: Animated,
    anim: Anim,
    workspace: usize,
    /// Screen it was on and that screen's area.
    screen: Option<(String, Rect)>,
}

pub enum Source {
    Window(Window),
    Snapshot(Rc<Snapshot>),
}

/// Something to draw: its logical rectangle on the output and its opacity.
pub struct RenderItem {
    pub source: Source,
    pub rect: [f64; 4],
    pub alpha: f32,
    /// Only drawn on this screen; None draws it wherever it shows.
    pub output: Option<String>,
}

impl State {
    /// The animation clock; `slowdown` stretches it. It runs on from where it was when the
    /// slowdown changes, so nothing jumps.
    pub fn anim_now(&self) -> Duration {
        let (since, base) = self.anim_epoch;
        base + since.elapsed().div_f64(self.config.animations.slowdown)
    }

    pub fn restart_anim_clock(&mut self) {
        self.anim_epoch = (std::time::Instant::now(), self.anim_now());
    }

    /// How an animation of this kind moves now, or None when it should not animate.
    pub(crate) fn motion(&self, anim: &Anim) -> Option<Motion> {
        (self.config.animations.enabled && !anim.off).then_some(anim.motion)
    }

    /// Points a window's animation at the place the layout gave it.
    pub fn animate_to(&mut self, id: WindowId, target: [f64; 4], shown: bool) {
        let now = self.anim_now();
        let a = &self.config.animations;
        let dragging = self.drag.is_some() || self.gesture.is_view();
        let movement = self.motion(&a.window_movement).filter(|_| !dragging);
        let resize = self.motion(&a.window_resize).filter(|_| !dragging);
        let anim = self.anims.entry(id).or_insert_with(|| WindowAnim {
            rect: AnimatedRect::new(target),
            open: None,
            shown,
        });
        anim.shown = shown;
        anim.rect.set_target(
            target,
            now,
            movement.unwrap_or(INSTANT),
            resize.unwrap_or(INSTANT),
        );
    }

    /// Starts the opening animation once a window shows its first buffer.
    pub fn start_open_animation(&mut self, id: WindowId) {
        let now = self.anim_now();
        let motion = self.motion(&self.config.animations.window_open);
        if let Some(anim) = self.anims.get_mut(&id)
            && anim.open.is_none()
            && let Some(motion) = motion
        {
            let mut open = Animated::new(0.0);
            open.set_target(FULL, now, motion);
            anim.open = Some(open);
        }
    }

    /// Animates a window that just closed from the picture taken of it, if it was on screen.
    pub fn start_close_animation(&mut self, id: WindowId, snapshot: Option<Snapshot>) {
        let close = self.config.animations.window_close;
        let (Some(motion), Some(snapshot), Some(anim)) =
            (self.motion(&close), snapshot, self.anims.get(&id))
        else {
            return;
        };
        let workspace = self.workspaces.workspace_of(id);
        if !anim.shown || workspace != Some(self.workspaces.active()) {
            return;
        }
        let now = self.anim_now();
        let mut rect = anim.rect.value(now);
        if let Some(open) = anim.open {
            rect = self
                .styled(
                    rect,
                    open.value(now) / FULL,
                    &self.config.animations.window_open,
                    self.window_area(id),
                )
                .0;
        }
        let mut progress = Animated::new(FULL);
        progress.set_target(0.0, now, motion);
        self.closing.push(Closing {
            snapshot: Rc::new(snapshot),
            rect,
            progress,
            anim: close,
            workspace: self.workspaces.active(),
            screen: self
                .workspaces
                .screen_of(id)
                .and_then(|s| Some((s.to_string(), self.screen_area(s)?))),
        });
    }

    pub fn start_workspace_switch(&mut self, from: usize, to: usize) {
        let anim = self.config.animations.workspace_switch;
        let Some(motion) = self.motion(&anim) else {
            return;
        };
        if from == to || self.output_area().is_none() {
            return;
        }
        let mut progress = Animated::new(0.0);
        progress.set_target(FULL, self.anim_now(), motion);
        self.workspace_switch = Some(WorkspaceSwitch {
            from,
            progress,
            dir: if to > from { 1.0 } else { -1.0 },
            style: anim.style,
            held: false,
        });
    }

    /// A window's rectangle and opacity part way (`p` from 0 to 1) through appearing with the
    /// style of `anim`; closing runs the same way backwards.
    fn styled(&self, rect: [f64; 4], p: f64, anim: &Anim, area: Option<Rect>) -> ([f64; 4], f32) {
        let p = p.clamp(0.0, 1.0);
        let [x, y, w, h] = rect;
        match anim.style {
            Style::Popin => {
                let s = anim.scale + (1.0 - anim.scale) * p;
                let r = [
                    x + w * (1.0 - s) / 2.0,
                    y + h * (1.0 - s) / 2.0,
                    w * s,
                    h * s,
                ];
                (r, p as f32)
            }
            Style::Slide | Style::SlideVertical => {
                let area = area.unwrap_or(Rect::new(0.0, 0.0, w, h));
                let gaps = [
                    (x + w - area.x, -1.0, 0.0),
                    (area.right() - x, 1.0, 0.0),
                    (y + h - area.y, 0.0, -1.0),
                    (area.bottom() - y, 0.0, 1.0),
                ];
                let (dist, dx, dy) = gaps
                    .into_iter()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap_or((0.0, 0.0, 0.0));
                let off = dist * (1.0 - p);
                ([x + dx * off, y + dy * off, w, h], 1.0)
            }
            Style::Fade | Style::Plain => (rect, p as f32),
        }
    }

    /// Things to draw this frame, bottom to top.
    pub fn render_items(&mut self) -> Vec<RenderItem> {
        let now = self.anim_now();
        let mut items = Vec::new();

        if self
            .workspace_switch
            .as_ref()
            .is_some_and(|s| !s.held && s.progress.is_done(now))
        {
            self.workspace_switch = None;
        }
        self.closing.retain(|c| !c.progress.is_done(now));

        // How the workspace being left (old) and the one arriving are drawn on a screen with
        // the given area: shift and opacity. Each screen slides by its own size.
        let switch = self.workspace_switch.as_ref().map(|s| {
            let p = (s.progress.value(now) / FULL).clamp(0.0, 1.0);
            (s.from, p, s.dir, s.style)
        });
        let look = |area: Option<Rect>, old: bool| -> ((f64, f64), f32) {
            let (Some((_, p, dir, style)), Some(area)) = (switch, area) else {
                return ((0.0, 0.0), 1.0);
            };
            let (shift, alpha) = match (style, old) {
                (Style::Fade, false) => ((0.0, 0.0), p as f32),
                (Style::Fade, true) => ((0.0, 0.0), 1.0 - p as f32),
                (Style::SlideVertical, false) => ((0.0, dir * area.h * (1.0 - p)), 1.0),
                (Style::SlideVertical, true) => ((0.0, -dir * area.h * p), 1.0),
                (_, false) => ((dir * area.w * (1.0 - p), 0.0), 1.0),
                (_, true) => ((-dir * area.w * p, 0.0), 1.0),
            };
            (shift, alpha)
        };
        let switching = switch.is_some();
        let shifted = |mut r: [f64; 4], (dx, dy): (f64, f64)| {
            r[0] += dx;
            r[1] += dy;
            r
        };
        // Tiled windows only show on their own screen, so a column scrolled half out of view
        // does not spill onto the next one; floating windows may cross screens.
        let screen_of = |id: WindowId| -> Option<String> {
            let tiled = !self.workspaces.is_floating(id);
            (tiled || switching)
                .then(|| self.workspaces.screen_of(id).map(str::to_string))
                .flatten()
        };

        if let Some((from, ..)) = switch {
            for id in self.workspaces.windows_on(from) {
                if let (Some(window), Some(anim)) = (self.windows.get(&id), self.anims.get(&id))
                    && anim.shown
                {
                    let (shift, alpha) = look(self.window_area(id), true);
                    items.push(RenderItem {
                        source: Source::Window(window.clone()),
                        rect: shifted(anim.rect.value(now), shift),
                        alpha,
                        output: screen_of(id),
                    });
                }
            }
            for c in self.closing.iter().filter(|c| c.workspace == from) {
                let look = look(c.screen.as_ref().map(|s| s.1), true);
                items.push(self.closing_item(c, now, look));
            }
        }

        // Windows the layout just moved out of view still glide out before they vanish.
        for p in self.placements.iter().filter(|p| !p.visible) {
            if let (Some(window), Some(anim)) = (self.windows.get(&p.id), self.anims.get(&p.id))
                && !anim.rect.is_done(now)
            {
                let (shift, alpha) = look(self.window_area(p.id), false);
                items.push(RenderItem {
                    source: Source::Window(window.clone()),
                    rect: shifted(anim.rect.value(now), shift),
                    alpha,
                    output: screen_of(p.id),
                });
            }
        }

        let dragged = self
            .drag
            .filter(|d| d.swap_location().is_some())
            .map(|d| d.id);
        let open_anim = self.config.animations.window_open;
        let stack: Vec<Window> = self.space.elements().cloned().collect();
        for window in stack {
            let id = State::window_id(&window);
            let area = id.and_then(|id| self.window_area(id));
            let anim = id
                .and_then(|id| self.anims.get(&id))
                .filter(|_| id != dragged);
            let (rect, alpha) = match anim {
                Some(anim) => {
                    let rect = anim.rect.value(now);
                    match anim.open.filter(|o| !o.is_done(now)) {
                        Some(open) => self.styled(rect, open.value(now) / FULL, &open_anim, area),
                        None => (rect, 1.0),
                    }
                }
                None => {
                    let Some(loc) = self.space.element_location(&window) else {
                        continue;
                    };
                    let size = window.geometry().size;
                    (
                        [loc.x as f64, loc.y as f64, size.w as f64, size.h as f64],
                        1.0,
                    )
                }
            };
            let (shift, switch_alpha) = look(area, false);
            let output = match id {
                Some(id) if Some(id) != dragged => screen_of(id),
                _ => None,
            };
            items.push(RenderItem {
                source: Source::Window(window),
                rect: shifted(rect, shift),
                alpha: alpha * switch_alpha,
                output,
            });
        }

        let active = self.workspaces.active();
        for c in self.closing.iter().filter(|c| c.workspace == active) {
            let look = look(c.screen.as_ref().map(|s| s.1), false);
            items.push(self.closing_item(c, now, look));
        }
        items
    }

    fn closing_item(
        &self,
        c: &Closing,
        now: Duration,
        ((dx, dy), alpha): ((f64, f64), f32),
    ) -> RenderItem {
        let area = c.screen.as_ref().map(|s| s.1);
        let (mut rect, a) = self.styled(c.rect, c.progress.value(now) / FULL, &c.anim, area);
        rect[0] += dx;
        rect[1] += dy;
        RenderItem {
            source: Source::Snapshot(c.snapshot.clone()),
            rect,
            alpha: a * alpha,
            output: c.screen.as_ref().map(|s| s.0.clone()),
        }
    }
}
