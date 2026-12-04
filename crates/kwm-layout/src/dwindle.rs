//! Binary space partition: each new window splits the focused window's area in two, side by
//! side when the area is wider than tall and stacked otherwise.

use crate::{Command, Direction, Layout, Placement, Rect, Settings, WindowId};

const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    /// Children side by side.
    Horizontal,
    /// Children stacked.
    Vertical,
}

impl Axis {
    fn flip(self) -> Axis {
        match self {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        }
    }
}

#[derive(Debug, Clone)]
enum Node {
    Leaf(WindowId),
    Split(Box<Split>),
}

#[derive(Debug, Clone)]
struct Split {
    /// Set by the user; otherwise follows the shape of the area.
    forced: Option<Axis>,
    /// The axis used in the last arrange.
    last: Axis,
    /// Share of the area that `a` takes.
    ratio: f64,
    a: Node,
    b: Node,
}

#[derive(Debug, Clone)]
pub struct Dwindle {
    root: Option<Node>,
    focus: Option<WindowId>,
    settings: Settings,
    last_area: Option<Rect>,
}

impl Dwindle {
    pub fn new(settings: Settings) -> Self {
        Self {
            root: None,
            focus: None,
            settings,
            last_area: None,
        }
    }

    fn path_to(&self, id: WindowId) -> Option<Vec<bool>> {
        fn walk(node: &Node, id: WindowId, path: &mut Vec<bool>) -> bool {
            match node {
                Node::Leaf(w) => *w == id,
                Node::Split(s) => {
                    for (side, child) in [(false, &s.a), (true, &s.b)] {
                        path.push(side);
                        if walk(child, id, path) {
                            return true;
                        }
                        path.pop();
                    }
                    false
                }
            }
        }
        let mut path = Vec::new();
        walk(self.root.as_ref()?, id, &mut path).then_some(path)
    }

    /// The split directly above the focused window, and whether the window is its `b` side.
    fn focused_parent(&mut self) -> Option<(&mut Split, bool)> {
        let path = self.path_to(self.focus?)?;
        let (&side, up) = path.split_last()?;
        let mut node = self.root.as_mut()?;
        for &step in up {
            let Node::Split(s) = node else { return None };
            node = if step { &mut s.b } else { &mut s.a };
        }
        match node {
            Node::Split(s) => Some((s, side)),
            Node::Leaf(_) => None,
        }
    }

    /// Grows the focused window: each direction moves the nearest split above it that runs
    /// that way, by pixels turned into that split's ratio.
    fn resize(&mut self, dx: f64, dy: f64) -> bool {
        let (Some(id), Some(area)) = (self.focus, self.last_area) else {
            return false;
        };
        let Some(path) = self.path_to(id) else {
            return false;
        };
        let gap = self.settings.gap;
        let mut lens = Vec::new();
        let mut r = area.shrink(self.settings.outer_gap);
        let mut node = self.root.as_ref();
        for &side in &path {
            let Some(Node::Split(s)) = node else { break };
            let (len, child) = match s.last {
                Axis::Horizontal => {
                    let (aw, g, bw) = cut(r.w, s.ratio, gap);
                    let child = if side {
                        Rect::new(r.x + aw + g, r.y, bw, r.h)
                    } else {
                        Rect::new(r.x, r.y, aw, r.h)
                    };
                    (r.w, child)
                }
                Axis::Vertical => {
                    let (ah, g, bh) = cut(r.h, s.ratio, gap);
                    let child = if side {
                        Rect::new(r.x, r.y + ah + g, r.w, bh)
                    } else {
                        Rect::new(r.x, r.y, r.w, ah)
                    };
                    (r.h, child)
                }
            };
            lens.push((s.last, len));
            r = child;
            node = Some(if side { &s.b } else { &s.a });
        }
        let mut changed = false;
        let (mut want_h, mut want_v) = (dx != 0.0, dy != 0.0);
        for depth in (0..lens.len()).rev() {
            let (axis, len) = lens[depth];
            let grow = match axis {
                Axis::Horizontal if want_h => {
                    want_h = false;
                    dx
                }
                Axis::Vertical if want_v => {
                    want_v = false;
                    dy
                }
                _ => continue,
            };
            let mut node = self.root.as_mut();
            for &step in &path[..depth] {
                let Some(Node::Split(s)) = node else { break };
                node = Some(if step { &mut s.b } else { &mut s.a });
            }
            let Some(Node::Split(s)) = node else { continue };
            if len <= 0.0 {
                continue;
            }
            let d = grow / len;
            let next = (s.ratio + if path[depth] { -d } else { d }).clamp(MIN_RATIO, MAX_RATIO);
            if next != s.ratio {
                s.ratio = next;
                changed = true;
            }
        }
        changed
    }

    fn rects(&mut self, area: Rect) -> Vec<Placement> {
        fn place(node: &mut Node, r: Rect, gap: f64, out: &mut Vec<Placement>) {
            match node {
                Node::Leaf(id) => out.push(Placement {
                    id: *id,
                    rect: r,
                    visible: true,
                }),
                Node::Split(s) => {
                    let axis = s.forced.unwrap_or(if r.w >= r.h {
                        Axis::Horizontal
                    } else {
                        Axis::Vertical
                    });
                    s.last = axis;
                    let (ra, rb) = match axis {
                        Axis::Horizontal => {
                            let (aw, g, bw) = cut(r.w, s.ratio, gap);
                            (
                                Rect::new(r.x, r.y, aw, r.h),
                                Rect::new(r.x + aw + g, r.y, bw, r.h),
                            )
                        }
                        Axis::Vertical => {
                            let (ah, g, bh) = cut(r.h, s.ratio, gap);
                            (
                                Rect::new(r.x, r.y, r.w, ah),
                                Rect::new(r.x, r.y + ah + g, r.w, bh),
                            )
                        }
                    };
                    place(&mut s.a, ra, gap, out);
                    place(&mut s.b, rb, gap, out);
                }
            }
        }
        let mut out = Vec::new();
        let gap = self.settings.gap;
        if let Some(root) = &mut self.root {
            place(root, area.shrink(self.settings.outer_gap), gap, &mut out);
        }
        out
    }

    /// The nearest window in `dir` that overlaps the focused one across that direction.
    fn neighbour(&mut self, dir: Direction) -> Option<WindowId> {
        let focus = self.focus?;
        let Some(area) = self.last_area else {
            let all = self.windows();
            let i = all.iter().position(|w| *w == focus)?;
            return match dir {
                Direction::Left | Direction::Up => i.checked_sub(1).map(|j| all[j]),
                Direction::Right | Direction::Down => all.get(i + 1).copied(),
            };
        };
        let placements = self.rects(area);
        let f = placements.iter().find(|p| p.id == focus)?.rect;
        let eps = 0.5;
        placements
            .iter()
            .filter(|p| p.id != focus)
            .filter_map(|p| {
                let c = p.rect;
                let (gap, overlap, offset) = match dir {
                    Direction::Left => (
                        f.x - c.right(),
                        c.y < f.bottom() && c.bottom() > f.y,
                        c.y - f.y,
                    ),
                    Direction::Right => (
                        c.x - f.right(),
                        c.y < f.bottom() && c.bottom() > f.y,
                        c.y - f.y,
                    ),
                    Direction::Up => (
                        f.y - c.bottom(),
                        c.x < f.right() && c.right() > f.x,
                        c.x - f.x,
                    ),
                    Direction::Down => (
                        c.y - f.bottom(),
                        c.x < f.right() && c.right() > f.x,
                        c.x - f.x,
                    ),
                };
                (gap >= -eps && overlap).then_some((gap, offset.abs(), p.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(_, _, id)| id)
    }

    fn swap(&mut self, x: WindowId, y: WindowId) {
        fn walk(node: &mut Node, x: WindowId, y: WindowId) {
            match node {
                Node::Leaf(w) if *w == x => *w = y,
                Node::Leaf(w) if *w == y => *w = x,
                Node::Leaf(_) => {}
                Node::Split(s) => {
                    walk(&mut s.a, x, y);
                    walk(&mut s.b, x, y);
                }
            }
        }
        if let Some(root) = &mut self.root {
            walk(root, x, y);
        }
    }
}

/// Splits a length into two parts and the gap between them. Both parts stay inside the
/// length, so nested splits never overlap; with very many windows they get thin instead,
/// and the gap shrinks before they drop under one pixel.
fn cut(len: f64, ratio: f64, gap: f64) -> (f64, f64, f64) {
    let gap = gap.min((len - 2.0).max(0.0));
    let room = len - gap;
    let a = if room >= 2.0 {
        (ratio * (len + gap) - gap).clamp(1.0, room - 1.0)
    } else {
        room / 2.0
    };
    (a, gap, room - a)
}

fn leaves(node: &Node, out: &mut Vec<WindowId>) {
    match node {
        Node::Leaf(w) => out.push(*w),
        Node::Split(s) => {
            leaves(&s.a, out);
            leaves(&s.b, out);
        }
    }
}

fn remove(node: Node, id: WindowId) -> (Option<Node>, bool) {
    match node {
        Node::Leaf(w) if w == id => (None, true),
        Node::Leaf(_) => (Some(node), false),
        Node::Split(s) => {
            let Split {
                forced,
                last,
                ratio,
                a,
                b,
            } = *s;
            let (a, found) = remove(a, id);
            if found {
                let node = match a {
                    Some(a) => rebuild(forced, last, ratio, a, b),
                    None => b,
                };
                return (Some(node), true);
            }
            let a = a.expect("not found leaves the node in place");
            let (b, found) = remove(b, id);
            match b {
                Some(b) => (Some(rebuild(forced, last, ratio, a, b)), found),
                None => (Some(a), found),
            }
        }
    }
}

fn rebuild(forced: Option<Axis>, last: Axis, ratio: f64, a: Node, b: Node) -> Node {
    Node::Split(Box::new(Split {
        forced,
        last,
        ratio,
        a,
        b,
    }))
}

impl Layout for Dwindle {
    fn add_window(&mut self, id: WindowId) {
        fn split(node: &mut Node, target: WindowId, new: WindowId) -> bool {
            match node {
                Node::Leaf(w) if *w == target => {
                    *node = rebuild(
                        None,
                        Axis::Horizontal,
                        0.5,
                        Node::Leaf(target),
                        Node::Leaf(new),
                    );
                    true
                }
                Node::Leaf(_) => false,
                Node::Split(s) => split(&mut s.a, target, new) || split(&mut s.b, target, new),
            }
        }
        match (&mut self.root, self.focus) {
            (Some(root), Some(focus)) => {
                split(root, focus, id);
            }
            _ => self.root = Some(Node::Leaf(id)),
        }
        self.focus = Some(id);
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        let Some(root) = self.root.take() else {
            return false;
        };
        let order = self.windows_of(&root);
        let (root, found) = remove(root, id);
        self.root = root;
        if found && self.focus == Some(id) {
            let i = order.iter().position(|w| *w == id).unwrap_or(0);
            let rest = self.windows();
            self.focus = rest
                .get(i.saturating_sub(1).min(rest.len().saturating_sub(1)))
                .copied();
            if i == 0 {
                self.focus = rest.first().copied();
            }
        }
        found
    }

    fn focused(&self) -> Option<WindowId> {
        self.focus
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        if self.windows().contains(&id) {
            self.focus = Some(id);
            true
        } else {
            false
        }
    }

    fn windows(&self) -> Vec<WindowId> {
        self.root
            .as_ref()
            .map(|r| self.windows_of(r))
            .unwrap_or_default()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        let Some(focus) = self.focus else {
            return false;
        };
        match cmd {
            Command::Focus(dir) => match self.neighbour(dir) {
                Some(id) => self.focus = Some(id),
                None => return false,
            },
            Command::Move(dir) => match self.neighbour(dir) {
                Some(id) => self.swap(focus, id),
                None => return false,
            },
            Command::FocusFirst | Command::FocusLast => {
                let all = self.windows();
                let target = if cmd == Command::FocusFirst {
                    all.first()
                } else {
                    all.last()
                };
                if target == Some(&focus) {
                    return false;
                }
                self.focus = target.copied();
            }
            Command::AdjustWidth(delta) => {
                let Some((split, in_b)) = self.focused_parent() else {
                    return false;
                };
                let next =
                    (split.ratio + if in_b { -delta } else { delta }).clamp(MIN_RATIO, MAX_RATIO);
                if next == split.ratio {
                    return false;
                }
                split.ratio = next;
            }
            Command::Resize { dx, dy, .. } => return self.resize(dx, dy),
            Command::ToggleSplit => {
                let Some((split, _)) = self.focused_parent() else {
                    return false;
                };
                split.forced = Some(split.last.flip());
            }
            _ => return false,
        }
        true
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        self.last_area = Some(area);
        self.rects(area)
    }

    fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        fn swap(node: &mut Node, a: WindowId, b: WindowId) {
            match node {
                Node::Leaf(w) if *w == a => *w = b,
                Node::Leaf(w) if *w == b => *w = a,
                Node::Leaf(_) => {}
                Node::Split(s) => {
                    swap(&mut s.a, a, b);
                    swap(&mut s.b, a, b);
                }
            }
        }
        if a == b || self.path_to(a).is_none() || self.path_to(b).is_none() {
            return false;
        }
        if let Some(root) = &mut self.root {
            swap(root, a, b);
        }
        self.focus = Some(a);
        true
    }
    fn reorder(&mut self, order: &[WindowId]) {
        fn assign(node: &mut Node, ids: &mut std::vec::IntoIter<WindowId>) {
            match node {
                Node::Leaf(w) => *w = ids.next().expect("same number of windows"),
                Node::Split(s) => {
                    assign(&mut s.a, ids);
                    assign(&mut s.b, ids);
                }
            }
        }
        let mut ids = self.windows();
        ids.sort_by_key(crate::rank(order));
        if let Some(root) = &mut self.root {
            assign(root, &mut ids.into_iter());
        }
    }
}

impl Dwindle {
    fn windows_of(&self, root: &Node) -> Vec<WindowId> {
        let mut out = Vec::new();
        leaves(root, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 1016.0,
        h: 616.0,
    };

    fn layout(n: u64) -> Dwindle {
        let mut l = Dwindle::new(Settings::default());
        for i in 1..=n {
            l.add_window(WindowId(i));
        }
        l
    }

    fn rect(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    #[test]
    fn each_window_halves_the_focused_area() {
        let mut l = layout(3);
        let p = l.arrange(AREA);
        // 1000x600 work area: 1 | (2 over 3).
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 496.0, 600.0));
        assert_eq!(rect(&p, 2), Rect::new(512.0, 8.0, 496.0, 296.0));
        assert_eq!(rect(&p, 3), Rect::new(512.0, 312.0, 496.0, 296.0));
    }

    #[test]
    fn focus_and_move_follow_geometry() {
        let mut l = layout(3);
        l.arrange(AREA);
        assert!(l.apply(Command::Focus(Direction::Up)));
        assert_eq!(l.focused(), Some(WindowId(2)));
        assert!(l.apply(Command::Focus(Direction::Left)));
        assert_eq!(l.focused(), Some(WindowId(1)));
        assert!(!l.apply(Command::Focus(Direction::Left)));
        assert!(l.apply(Command::Move(Direction::Right)));
        assert_eq!(l.focused(), Some(WindowId(1)));
        let p = l.arrange(AREA);
        assert_eq!(rect(&p, 1).x, 512.0);
        assert_eq!(rect(&p, 2).x, 8.0);
    }

    #[test]
    fn removing_merges_the_sibling() {
        let mut l = layout(3);
        assert!(l.remove_window(WindowId(2)));
        assert_eq!(l.focused(), Some(WindowId(3)));
        let p = l.arrange(AREA);
        assert_eq!(rect(&p, 3), Rect::new(512.0, 8.0, 496.0, 600.0));
        assert!(l.remove_window(WindowId(1)));
        assert_eq!(
            rect(&l.arrange(AREA), 3),
            Rect::new(8.0, 8.0, 1000.0, 600.0)
        );
    }

    #[test]
    fn toggle_split_and_resize() {
        let mut l = layout(2);
        l.arrange(AREA);
        assert!(l.apply(Command::ToggleSplit));
        let p = l.arrange(AREA);
        assert_eq!(rect(&p, 1), Rect::new(8.0, 8.0, 1000.0, 296.0));
        // Focused window 2 is the second half; growing it moves the split up.
        assert!(l.apply(Command::AdjustWidth(0.25)));
        let p = l.arrange(AREA);
        assert!(rect(&p, 2).h > rect(&p, 1).h);
    }
}
