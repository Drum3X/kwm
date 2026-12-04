//! Master and stack: one or more main windows in a column on the left, the rest stacked on
//! the right.

use std::collections::HashMap;

use crate::{Command, Direction, Layout, Placement, Rect, Settings, WindowId};

const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;
/// Smallest height a window gets when its neighbour is made taller with the mouse.
const MIN_HEIGHT: f64 = 50.0;

#[derive(Debug, Clone)]
pub struct Master {
    windows: Vec<WindowId>,
    active: usize,
    count: usize,
    ratio: f64,
    settings: Settings,
    /// Width the master ratio applies to, from the last arrange.
    last_width: f64,
    last_height: f64,
    /// Share of its column's height each window takes, relative to the others; 1 when absent.
    weights: HashMap<WindowId, f64>,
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
            last_height: 0.0,
            weights: HashMap::new(),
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

    fn weight(&self, id: WindowId) -> f64 {
        self.weights.get(&id).copied().unwrap_or(1.0)
    }

    /// Moves the edge between the focused window and its neighbour above (`from_top`) or
    /// below by `dy` pixels, within the focused window's column.
    fn resize_height(&mut self, dy: f64, from_top: bool) -> bool {
        let (n, m, a) = (self.windows.len(), self.masters(), self.active);
        if dy == 0.0 || a >= n || self.last_height <= 0.0 {
            return false;
        }
        let group = if a < m { 0..m } else { m..n };
        let b = if from_top {
            a.checked_sub(1)
        } else {
            Some(a + 1)
        };
        let Some(b) = b.filter(|b| group.contains(b)) else {
            return false;
        };
        let ids: Vec<WindowId> = self.windows[group].to_vec();
        let total: f64 = ids.iter().map(|id| self.weight(*id)).sum();
        let avail = self.last_height - (ids.len() as f64 - 1.0) * self.settings.gap;
        if avail <= 2.0 * MIN_HEIGHT {
            return false;
        }
        let px = |w: f64| w / total * avail;
        let (wa, wb) = (self.weight(self.windows[a]), self.weight(self.windows[b]));
        let pair = px(wa) + px(wb);
        let ha = (px(wa) + dy).clamp(
            MIN_HEIGHT.min(pair / 2.0),
            (pair - MIN_HEIGHT).max(pair / 2.0),
        );
        if (ha - px(wa)).abs() < 1e-9 {
            return false;
        }
        let to_weight = |h: f64| h / avail * total;
        self.weights.insert(self.windows[a], to_weight(ha));
        self.weights.insert(self.windows[b], to_weight(pair - ha));
        true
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

/// Stacks windows in a column, each as tall as its share of the weights.
fn split(x: f64, y: f64, w: f64, h: f64, weights: &[f64], gap: f64) -> Vec<Rect> {
    let avail = (h - (weights.len() as f64 - 1.0) * gap).max(0.0);
    let total: f64 = weights.iter().sum();
    let mut top = y;
    weights
        .iter()
        .map(|wt| {
            let each = (avail * wt / total).max(1.0);
            let r = Rect::new(x, top, w, each);
            top += each + gap;
            r
        })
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
        self.weights.remove(&id);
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
            Command::Resize { dx, dy, from_top } => {
                let m = self.masters();
                let mut changed = self.resize_height(dy, from_top);
                if dx != 0.0 && m > 0 && m < n && self.last_width > 0.0 {
                    let grow = if self.active < m { dx } else { -dx };
                    changed |= self.apply(Command::AdjustWidth(grow / self.last_width));
                }
                return changed;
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
        self.last_height = work.h;
        let wts: Vec<f64> = self.windows.iter().map(|id| self.weight(*id)).collect();
        let rects = if m == 0 || m == n {
            split(work.x, work.y, work.w, work.h, &wts, gap)
        } else {
            let mw = (self.ratio * (work.w + gap) - gap).max(1.0);
            let sw = (work.w - mw - gap).max(1.0);
            let mut r = split(work.x, work.y, mw, work.h, &wts[..m], gap);
            r.extend(split(work.x + mw + gap, work.y, sw, work.h, &wts[m..], gap));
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
        if !crate::swap_in(&mut self.windows, a, b) {
            return false;
        }
        let (wa, wb) = (self.weight(a), self.weight(b));
        self.weights.insert(a, wb);
        self.weights.insert(b, wa);
        self.focus_window(a)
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

    fn at(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    #[test]
    fn stack_heights_move_with_the_shared_edge() {
        let area = Rect::new(0.0, 0.0, 1000.0, 816.0);
        let resize = |dy: f64, from_top: bool| Command::Resize {
            dx: 0.0,
            dy,
            from_top,
        };
        let mut l = layout(3);
        let p = l.arrange(area);
        let (s2, s3) = (at(&p, 2), at(&p, 3));
        assert_eq!((s2.h, s3.h), (396.0, 396.0));

        // Window 2 held by its bottom edge: the edge to window 3 moves, the outer edges stay.
        l.focus_window(WindowId(2));
        assert!(l.apply(resize(100.0, false)));
        let p = l.arrange(area);
        assert_eq!((at(&p, 2).y, at(&p, 2).h), (s2.y, 496.0));
        assert_eq!((at(&p, 3).y, at(&p, 3).h), (s3.y + 100.0, 296.0));
        assert_eq!(at(&p, 3).bottom(), s3.bottom());
        assert_eq!(at(&p, 1).h, 800.0);

        // Held by its top edge, the top window of the stack has nothing to push against.
        assert!(!l.apply(resize(50.0, true)));
        // The neighbour never shrinks below the minimum.
        assert!(l.apply(resize(5000.0, false)));
        assert_eq!(at(&l.arrange(area), 3).h, MIN_HEIGHT);

        // Swapping keeps the geometry; closing a window gives its height back.
        let before = l.arrange(area);
        assert!(l.swap_windows(WindowId(3), WindowId(2)));
        let after = l.arrange(area);
        assert_eq!(at(&after, 3), at(&before, 2));
        assert!(l.remove_window(WindowId(2)));
        assert!((at(&l.arrange(area), 3).h - 800.0).abs() < 1e-6);
    }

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
