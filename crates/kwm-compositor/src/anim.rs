//! Where windows are drawn. The layout and input work with the target places in the space;
//! drawing follows springs from `kwm-anim` that glide towards them.

use std::time::Duration;

use kwm_anim::{Animated, AnimatedRect};
use kwm_layout::{Layout, WindowId};
use smithay::desktop::Window;

use crate::state::State;

/// Opening animation runs from 0 to this; the spring thresholds are in these units.
const OPEN_DONE: f64 = 100.0;
const OPEN_SCALE: f64 = 0.9;

pub struct WindowAnim {
    pub rect: AnimatedRect,
    /// Fade and grow when the window first shows a buffer.
    open: Option<Animated>,
    /// Whether the layout showed it the last time it was arranged.
    pub shown: bool,
}

/// The view sliding from one workspace to another.
pub struct WorkspaceSlide {
    from: usize,
    offset: Animated,
    /// Distance between the workspaces, signed by the direction of travel.
    step: f64,
}

/// A window to draw: its logical rectangle on the output and its opacity.
pub struct RenderItem {
    pub window: Window,
    pub rect: [f64; 4],
    pub alpha: f32,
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

    fn animating(&self) -> bool {
        self.config.animations.enabled && self.drag.is_none()
    }

    /// Points a window's animation at the place the layout gave it.
    pub fn animate_to(&mut self, id: WindowId, target: [f64; 4], shown: bool) {
        let now = self.anim_now();
        let animate = self.animating();
        let spring = self.config.animations.spring;
        let anim = self.anims.entry(id).or_insert_with(|| WindowAnim {
            rect: AnimatedRect::new(target),
            open: None,
            shown,
        });
        anim.shown = shown;
        if animate {
            anim.rect.set_target(target, now, spring);
        } else {
            anim.rect.jump(target);
        }
    }

    /// Fades and grows a window in once it has shown its first buffer.
    pub fn start_open_animation(&mut self, id: WindowId) {
        let now = self.anim_now();
        let spring = self.config.animations.spring;
        let enabled = self.config.animations.enabled;
        if let Some(anim) = self.anims.get_mut(&id)
            && anim.open.is_none()
        {
            let mut open = Animated::new(if enabled { 0.0 } else { OPEN_DONE });
            open.set_target(OPEN_DONE, now, spring);
            anim.open = Some(open);
        }
    }

    pub fn start_workspace_slide(&mut self, from: usize, to: usize) {
        let Some(area) = self.output_area() else {
            return;
        };
        if !self.config.animations.enabled || from == to {
            return;
        }
        let step = if to > from { area.w } else { -area.w };
        let mut offset = Animated::new(step);
        offset.set_target(0.0, self.anim_now(), self.config.animations.spring);
        self.workspace_slide = Some(WorkspaceSlide { from, offset, step });
    }

    /// Windows to draw this frame, bottom to top.
    pub fn render_items(&mut self) -> Vec<RenderItem> {
        let now = self.anim_now();
        let mut items = Vec::new();

        let slide = self
            .workspace_slide
            .as_ref()
            .filter(|s| !s.offset.is_done(now))
            .map(|s| (s.from, s.offset.value(now), s.step));
        if slide.is_none() {
            self.workspace_slide = None;
        }
        let shift = slide.map_or(0.0, |(_, offset, _)| offset);

        if let Some((from, offset, step)) = slide
            && let Some(ws) = self.workspaces.get(from)
        {
            for id in ws.windows() {
                if let (Some(window), Some(anim)) = (self.windows.get(&id), self.anims.get(&id))
                    && anim.shown
                {
                    let mut rect = anim.rect.value(now);
                    rect[0] += offset - step;
                    items.push(item(window, rect, 1.0));
                }
            }
        }

        // Windows the layout just moved out of view still glide out before they vanish.
        for p in self.placements.iter().filter(|p| !p.visible) {
            if let (Some(window), Some(anim)) = (self.windows.get(&p.id), self.anims.get(&p.id))
                && !anim.rect.is_done(now)
            {
                let mut rect = anim.rect.value(now);
                rect[0] += shift;
                items.push(item(window, rect, 1.0));
            }
        }

        let dragged = self
            .drag
            .filter(|d| d.swap_location().is_some())
            .map(|d| d.id);
        let stack: Vec<Window> = self.space.elements().cloned().collect();
        for window in stack {
            let geo = window.geometry();
            let id = State::window_id(&window);
            let anim = id.and_then(|id| self.anims.get_mut(&id));
            let (mut rect, open) = match anim {
                Some(anim) if id != dragged => {
                    let open = anim.open.map_or(1.0, |o| o.value(now) / OPEN_DONE);
                    (anim.rect.value(now), open.clamp(0.0, 1.0))
                }
                _ => {
                    let Some(loc) = self.space.element_location(&window) else {
                        continue;
                    };
                    let size = geo.size;
                    let rect = [loc.x as f64, loc.y as f64, size.w as f64, size.h as f64];
                    (rect, 1.0)
                }
            };
            if open < 1.0 {
                let s = OPEN_SCALE + (1.0 - OPEN_SCALE) * open;
                let [x, y, w, h] = rect;
                rect = [
                    x + w * (1.0 - s) / 2.0,
                    y + h * (1.0 - s) / 2.0,
                    w * s,
                    h * s,
                ];
            }
            rect[0] += shift;
            items.push(item(&window, rect, open as f32));
        }
        items
    }
}

fn item(window: &Window, rect: [f64; 4], alpha: f32) -> RenderItem {
    RenderItem {
        window: window.clone(),
        rect,
        alpha,
    }
}
