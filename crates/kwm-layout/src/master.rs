//! Master and stack: one or more main windows in a column on the left, the rest stacked on
//! the right.

use crate::{Command, Direction, Layout, Placement, Rect, Settings, WindowId};

const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;

#[derive(Debug, Clone)]
pub struct Master {
    windows: Vec<WindowId>,
    active: usize,
    count: usize,
    ratio: f64,
    settings: Settings,
    /// Width the master ratio applies to, from the last arrange.
    last_width: f64,
}

impl Master {
    pub fn new(settings: Settings) -> Self {
        Self {
            windows: Vec::new(),
            active: 0,
            count: settings.master_count,
            ratio: settings.master_ratio,
            settings,
            last_width: 0.0,
        }
    }

    pub fn master_count(&self) -> usize {
        self.count
    }

    pub fn ratio(&self) -> f64 {
        self.ratio
    }

    fn masters(&self) -> usize {
        self.count.min(self.windows.len())
    }

    fn in_master(&self, i: usize) -> bool {
        i < self.masters()
    }

    fn swap_to(&mut self, j: usize) -> bool {
        if j >= self.windows.len() || j == self.active {
            return false;
        }
        self.windows.swap(self.active, j);
        self.active = j;
        true
    }
}

fn split(x: f64, y: f64, w: f64, h: f64, n: usize, gap: f64) -> Vec<Rect> {
    let nf = n as f64;
    let each = ((h - (nf - 1.0) * gap) / nf).max(1.0);
    (0..n)
        .map(|k| Rect::new(x, y + k as f64 * (each + gap), w, each))
        .collect()
}

impl Layout for Master {
    fn add_window(&mut self, id: WindowId) {
        if self.windows.is_empty() {
            self.windows.push(id);
            self.active = 0;
        } else {
            self.active += 1;
            self.windows.insert(self.active, id);
        }
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        let Some(i) = self.windows.iter().position(|w| *w == id) else {
            return false;
        };
        self.windows.remove(i);
        if i < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.windows.len().saturating_sub(1));
        true
    }

    fn focused(&self) -> Option<WindowId> {
        self.windows.get(self.active).copied()
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        match self.windows.iter().position(|w| *w == id) {
            Some(i) => {
                self.active = i;
                true
            }
            None => false,
        }
    }

    fn windows(&self) -> Vec<WindowId> {
        self.windows.clone()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        let n = self.windows.len();
        match cmd {
            Command::AdjustMasterCount(delta) => {
                let next = (self.count as i64 + delta as i64).max(0) as usize;
                if next == self.count {
                    return false;
                }
                self.count = next;
                return true;
            }
            Command::Resize { dx, .. } => {
                let m = self.masters();
                if dx == 0.0 || m == 0 || m >= n || self.last_width <= 0.0 {
                    return false;
                }
                let grow = if self.active < m { dx } else { -dx };
                return self.apply(Command::AdjustWidth(grow / self.last_width));
            }
            Command::AdjustWidth(delta) => {
                let next = (self.ratio + delta).clamp(MIN_RATIO, MAX_RATIO);
                if next == self.ratio {
                    return false;
                }
                self.ratio = next;
                return true;
            }
            _ => {}
        }
        if n == 0 {
            return false;
        }
        let a = self.active;
        let stack_start = self.masters();
        match cmd {
            Command::Focus(Direction::Up) if a > 0 => self.active -= 1,
            Command::Focus(Direction::Down) if a + 1 < n => self.active += 1,
            Command::Focus(Direction::Left) if !self.in_master(a) => self.active = 0,
            Command::Focus(Direction::Right) if self.in_master(a) && stack_start < n => {
                self.active = stack_start
            }
            Command::FocusFirst if a != 0 => self.active = 0,
            Command::FocusLast if a + 1 != n => self.active = n - 1,
            Command::Move(Direction::Up) if a > 0 => return self.swap_to(a - 1),
            Command::Move(Direction::Down) => return self.swap_to(a + 1),
            Command::Move(Direction::Left) | Command::Promote if a != 0 => {
                let id = self.windows.remove(a);
                self.windows.insert(0, id);
                self.active = 0;
            }
            Command::Promote if n > 1 => return self.swap_to(1),
            Command::Move(Direction::Right) if self.in_master(a) && stack_start < n => {
                return self.swap_to(stack_start);
            }
            _ => return false,
        }
        true
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        let gap = self.settings.gap;
        let work = area.shrink(self.settings.outer_gap);
        let n = self.windows.len();
        self.last_width = work.w + gap;
        let m = self.masters();
        let rects = if m == 0 || m == n {
            split(work.x, work.y, work.w, work.h, n, gap)
        } else {
            let mw = (self.ratio * (work.w + gap) - gap).max(1.0);
            let sw = (work.w - mw - gap).max(1.0);
            let mut r = split(work.x, work.y, mw, work.h, m, gap);
            r.extend(split(work.x + mw + gap, work.y, sw, work.h, n - m, gap));
            r
        };
        self.windows
            .iter()
            .zip(rects)
            .map(|(id, rect)| Placement {
                id: *id,
                rect,
                visible: true,
            })
            .collect()
    }

    fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        crate::swap_in(&mut self.windows, a, b) && self.focus_window(a)
    }
    fn reorder(&mut self, order: &[WindowId]) {
        let focus = self.focused();
        self.windows.sort_by_key(crate::rank(order));
        if let Some(id) = focus {
            self.focus_window(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(n: u64) -> Master {
        let mut l = Master::new(Settings {
            master_ratio: 0.5,
            ..Settings::default()
        });
        for i in 1..=n {
            l.add_window(WindowId(i));
        }
        l
    }

    fn rect(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1016.0,
        h: 616.0,
    };

    #[test]
    fn one_master_and_a_stack() {
        let mut l = layout(3);
        let p = l.arrange(AREA);
        // Work area 1000x600; half of (1000 + 8) minus the gap.
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 496.0, 600.0));
        assert_eq!(rect(&p, 2), Rect::new(512.0, 8.0, 496.0, 296.0));
        assert_eq!(rect(&p, 3), Rect::new(512.0, 312.0, 496.0, 296.0));
    }

    #[test]
    fn single_window_fills_the_area() {
        let mut l = layout(1);
        assert_eq!(
            rect(&l.arrange(AREA), 1),
            Rect::new(8.0, 8.0, 1000.0, 600.0)
        );
    }

    #[test]
    fn promote_and_master_count() {
        let mut l = layout(3);
        assert_eq!(l.focused(), Some(WindowId(3)));
        assert!(l.apply(Command::Promote));
        assert_eq!(l.windows(), vec![WindowId(3), WindowId(1), WindowId(2)]);
        assert!(l.apply(Command::Promote));
        assert_eq!(l.windows(), vec![WindowId(1), WindowId(3), WindowId(2)]);

        assert!(l.apply(Command::AdjustMasterCount(1)));
        let p = l.arrange(AREA);
        assert_eq!(rect(&p, 1).h, 296.0);
        assert_eq!(rect(&p, 2).h, 600.0);
        assert!(l.apply(Command::AdjustMasterCount(-5)));
        assert_eq!(l.master_count(), 0);
        assert_eq!(rect(&l.arrange(AREA), 1).w, 1000.0);
    }

    #[test]
    fn focus_moves_between_areas() {
        let mut l = layout(3);
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert_eq!(l.focused(), Some(WindowId(1)));
        assert!(!l.apply(Command::Focus(Direction::Left)));
        assert!(l.apply(Command::Focus(Direction::Right)));
        assert_eq!(l.focused(), Some(WindowId(2)));
        assert!(l.apply(Command::Focus(Direction::Down)));
        assert_eq!(l.focused(), Some(WindowId(3)));
    }

    #[test]
    fn removing_keeps_focus_near() {
        let mut l = layout(3);
        l.focus_window(WindowId(2));
        l.remove_window(WindowId(2));
        assert_eq!(l.focused(), Some(WindowId(3)));
        l.remove_window(WindowId(3));
        assert_eq!(l.focused(), Some(WindowId(1)));
    }
}
