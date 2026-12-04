//! One window at a time, filling the working area.

use crate::{Command, Direction, Layout, Placement, Rect, Settings, WindowId};

#[derive(Debug, Clone)]
pub struct Monocle {
    windows: Vec<WindowId>,
    active: usize,
    settings: Settings,
}

impl Monocle {
    pub fn new(settings: Settings) -> Self {
        Self {
            windows: Vec::new(),
            active: 0,
            settings,
        }
    }
}

impl Layout for Monocle {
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
        if i < self.active || (i == self.active && i > 0) {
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
        if n == 0 {
            return false;
        }
        let a = self.active;
        use Direction::*;
        let target = match cmd {
            Command::Focus(Left | Up) if a > 0 => a - 1,
            Command::Focus(Right | Down) if a + 1 < n => a + 1,
            Command::FocusFirst => 0,
            Command::FocusLast => n - 1,
            Command::Move(Left | Up) if a > 0 => {
                self.windows.swap(a, a - 1);
                a - 1
            }
            Command::Move(Right | Down) if a + 1 < n => {
                self.windows.swap(a, a + 1);
                a + 1
            }
            _ => return false,
        };
        let changed = target != a;
        self.active = target;
        changed
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        let rect = area.shrink(self.settings.outer_gap);
        self.windows
            .iter()
            .enumerate()
            .map(|(i, id)| Placement {
                id: *id,
                rect,
                visible: i == self.active,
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

    #[test]
    fn only_the_focused_window_is_visible() {
        let mut l = Monocle::new(Settings::default());
        for i in 1..=3 {
            l.add_window(WindowId(i));
        }
        let area = Rect::new(0.0, 0.0, 100.0, 100.0);
        let shown: Vec<_> = l
            .arrange(area)
            .iter()
            .filter(|p| p.visible)
            .map(|p| p.id)
            .collect();
        assert_eq!(shown, vec![WindowId(3)]);
        assert!(l.apply(Command::Focus(Direction::Left)));
        let p = l.arrange(area);
        assert!(p.iter().all(|p| p.rect == Rect::new(8.0, 8.0, 84.0, 84.0)));
        assert_eq!(p.iter().find(|p| p.visible).unwrap().id, WindowId(2));
    }
}
