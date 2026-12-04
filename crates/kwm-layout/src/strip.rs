//! An endless vertical strip of rows, each holding one or more windows side by side: the
//! scrolling layout turned on its side. Joining a window into the row above or below and
//! the height presets come from the same code paths as columns in scrolling.

use crate::{Command, Direction, Layout, Placement, Rect, Scrolling, Settings, WindowId};

#[derive(Debug, Clone)]
pub struct Strip {
    inner: Scrolling,
}

fn turn(r: Rect) -> Rect {
    Rect::new(r.y, r.x, r.h, r.w)
}

fn turn_dir(d: Direction) -> Direction {
    match d {
        Direction::Left => Direction::Up,
        Direction::Up => Direction::Left,
        Direction::Right => Direction::Down,
        Direction::Down => Direction::Right,
    }
}

impl Strip {
    pub fn new(settings: Settings) -> Self {
        Self {
            inner: Scrolling::new(settings),
        }
    }
}

impl Layout for Strip {
    fn add_window(&mut self, id: WindowId) {
        self.inner.add_window(id);
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        self.inner.remove_window(id)
    }

    fn focused(&self) -> Option<WindowId> {
        self.inner.focused()
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        self.inner.focus_window(id)
    }

    fn windows(&self) -> Vec<WindowId> {
        self.inner.windows()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        let cmd = match cmd {
            Command::Focus(d) => Command::Focus(turn_dir(d)),
            Command::Move(d) => Command::Move(turn_dir(d)),
            // Join the row above or below, whichever way the key points.
            Command::ConsumeOrExpel(Direction::Left | Direction::Up) => {
                Command::ConsumeOrExpel(Direction::Left)
            }
            Command::ConsumeOrExpel(Direction::Right | Direction::Down) => {
                Command::ConsumeOrExpel(Direction::Right)
            }
            Command::Resize { dx, dy, left, top } => Command::Resize {
                dx: dy,
                dy: dx,
                left: top,
                top: left,
            },
            other => other,
        };
        self.inner.apply(cmd)
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        self.inner
            .arrange(turn(area))
            .into_iter()
            .map(|p| Placement {
                rect: turn(p.rect),
                ..p
            })
            .collect()
    }

    fn set_settings(&mut self, settings: Settings) {
        self.inner.set_settings(settings);
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        self.inner.swap_windows(a, b)
    }
    fn reorder(&mut self, order: &[WindowId]) {
        self.inner.reorder(order);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    #[test]
    fn the_held_edge_follows_the_pointer_both_ways() {
        let area = Rect::new(0.0, 0.0, 1000.0, 800.0);
        let mut l = Strip::new(Settings::default());
        l.add_window(WindowId(1));
        l.add_window(WindowId(2));
        let start = rect(&l.arrange(area), 2);
        let mut last = start;
        // Held by its top edge: up grows it, then back down shrinks it below where it began.
        for dy in [-60.0, -60.0, 60.0, 60.0, 60.0] {
            assert!(l.apply(Command::Resize {
                dx: 0.0,
                dy: -dy,
                left: false,
                top: true,
            }));
            let r = rect(&l.arrange(area), 2);
            assert!(
                (r.bottom() - start.bottom()).abs() < 1e-6,
                "{r:?} vs {start:?}"
            );
            assert!(
                (r.y - (last.y + dy)).abs() < 1.0,
                "{r:?} after {dy} from {last:?}"
            );
            last = r;
        }
        // Any other command lets the view settle again.
        l.apply(Command::FocusFirst);
        assert_eq!(rect(&l.arrange(area), 1).y, 8.0);
    }

    #[test]
    fn rows_stack_downwards_and_join_side_by_side() {
        let mut l = Strip::new(Settings::default());
        for i in 1..=3 {
            l.add_window(WindowId(i));
        }
        let area = Rect::new(0.0, 0.0, 1016.0, 616.0);
        let p = l.arrange(area);
        // Half-height rows; the view scrolled down to the newest row.
        assert_eq!(rect(&p, 2), Rect::new(8.0, 8.0, 1000.0, 296.0));
        assert_eq!(rect(&p, 3), Rect::new(8.0, 312.0, 1000.0, 296.0));
        assert!(!p.iter().find(|p| p.id == WindowId(1)).unwrap().visible);

        // Window 3 joins the row of window 2; both rows fit, so the view goes back to the top.
        assert!(l.apply(Command::ConsumeOrExpel(Direction::Up)));
        let p = l.arrange(area);
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 1000.0, 296.0));
        assert_eq!(rect(&p, 2), Rect::new(8.0, 312.0, 496.0, 296.0));
        assert_eq!(rect(&p, 3), Rect::new(512.0, 312.0, 496.0, 296.0));
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert_eq!(l.focused(), Some(WindowId(2)));
        assert!(l.apply(Command::Focus(Direction::Up)));
        assert_eq!(l.focused(), Some(WindowId(1)));
    }
}
