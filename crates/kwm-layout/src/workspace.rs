//! A workspace owns one layout per kind and switches between them while keeping the window
//! order and focus. Windows that share a group in a layout (a column in scrolling, a row in
//! strip) stay together, so there the order is kept as far as the groups allow. A layout
//! left behind keeps its own state (column widths, master ratio) and gets it back when the
//! workspace returns to it.

use std::{collections::HashMap, fmt, str::FromStr};

use crate::{
    Command, Direction, Dwindle, Layout, Master, Monocle, Placement, Rect, Scrolling, Settings,
    Strip, WindowId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayoutKind {
    Scrolling,
    Strip,
    Master,
    Dwindle,
    Monocle,
}

impl LayoutKind {
    pub const ALL: [LayoutKind; 5] = [
        LayoutKind::Scrolling,
        LayoutKind::Strip,
        LayoutKind::Master,
        LayoutKind::Dwindle,
        LayoutKind::Monocle,
    ];

    pub fn name(self) -> &'static str {
        match self {
            LayoutKind::Scrolling => "scrolling",
            LayoutKind::Strip => "strip",
            LayoutKind::Master => "master",
            LayoutKind::Dwindle => "dwindle",
            LayoutKind::Monocle => "monocle",
        }
    }

    fn build(self, settings: Settings) -> Box<dyn Tiling> {
        match self {
            LayoutKind::Scrolling => Box::new(Scrolling::new(settings)),
            LayoutKind::Strip => Box::new(Strip::new(settings)),
            LayoutKind::Master => Box::new(Master::new(settings)),
            LayoutKind::Dwindle => Box::new(Dwindle::new(settings)),
            LayoutKind::Monocle => Box::new(Monocle::new(settings)),
        }
    }
}

impl fmt::Display for LayoutKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for LayoutKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        LayoutKind::ALL
            .into_iter()
            .find(|k| k.name() == s)
            .ok_or_else(|| {
                let names: Vec<_> = LayoutKind::ALL.iter().map(|k| k.name()).collect();
                format!("unknown layout {s:?}; known: {}", names.join(", "))
            })
    }
}

pub struct Workspace {
    kind: LayoutKind,
    active: Box<dyn Tiling>,
    saved: Vec<(LayoutKind, Box<dyn Tiling>)>,
    settings: Settings,
    /// Floating windows, bottom to top. They are drawn above the tiled ones.
    floating: Vec<Floater>,
    floating_focus: bool,
    /// Where a window floated last time, so toggling brings it back there.
    float_memory: HashMap<WindowId, Floater>,
    last_area: Option<Rect>,
    last_tiled: HashMap<WindowId, Rect>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Taken when a mouse drag starts, kept if the drag changed anything.
    pending: Option<Snapshot>,
}

/// How many changes each workspace can take back.
const UNDO_STEPS: usize = 50;

/// A tiled layout that can be copied, so a workspace can keep earlier states for undo.
pub trait Tiling: Layout {
    fn clone_box(&self) -> Box<dyn Tiling>;
}

impl<T: Layout + Clone + 'static> Tiling for T {
    fn clone_box(&self) -> Box<dyn Tiling> {
        Box::new(self.clone())
    }
}

/// The arrangement of a workspace at one moment: what undo goes back to.
struct Snapshot {
    kind: LayoutKind,
    active: Box<dyn Tiling>,
    saved: Vec<(LayoutKind, Box<dyn Tiling>)>,
    floating: Vec<Floater>,
    floating_focus: bool,
    float_memory: HashMap<WindowId, Floater>,
}

/// A floating window. Position and size are relative to the working area; a size of zero means
/// the client picks it, and no position means centred on the next arrange.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Floater {
    pub id: WindowId,
    pub pos: Option<(f64, f64)>,
    pub w: f64,
    pub h: f64,
}

/// A window taken out of a workspace, to be put into another one as it was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Taken {
    Tiled,
    Floating(Floater),
}

const FLOAT_STEP: f64 = 40.0;
const FLOAT_MIN: f64 = 50.0;

impl Workspace {
    pub fn new(kind: LayoutKind, settings: Settings) -> Self {
        Self {
            kind,
            active: kind.build(settings.clone()),
            saved: Vec::new(),
            settings,
            floating: Vec::new(),
            floating_focus: false,
            float_memory: HashMap::new(),
            last_area: None,
            last_tiled: HashMap::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
        }
    }

    pub fn kind(&self) -> LayoutKind {
        self.kind
    }

    pub fn set_layout(&mut self, kind: LayoutKind) -> bool {
        if kind == self.kind {
            return false;
        }
        let order = self.active.windows();
        let focus = self.active.focused();
        let mut next = match self.saved.iter().position(|(k, _)| *k == kind) {
            Some(i) => self.saved.swap_remove(i).1,
            None => kind.build(self.settings.clone()),
        };
        for id in next.windows() {
            if !order.contains(&id) {
                next.remove_window(id);
            }
        }
        let known = next.windows();
        let mut last = known.last().copied();
        for id in &order {
            if !known.contains(id) {
                if let Some(prev) = last {
                    next.focus_window(prev);
                }
                next.add_window(*id);
                last = Some(*id);
            }
        }
        next.reorder(&order);
        if let Some(id) = focus {
            next.focus_window(id);
        }
        let prev = std::mem::replace(&mut self.active, next);
        self.saved.push((self.kind, prev));
        self.kind = kind;
        true
    }

    fn cycle_layout(&mut self, step: isize) -> bool {
        let all = LayoutKind::ALL;
        let i = all.iter().position(|k| *k == self.kind).unwrap_or(0) as isize;
        let n = all.len() as isize;
        self.set_layout(all[(i + step).rem_euclid(n) as usize])
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            kind: self.kind,
            active: self.active.clone_box(),
            saved: self
                .saved
                .iter()
                .map(|(k, l)| (*k, l.clone_box()))
                .collect(),
            floating: self.floating.clone(),
            floating_focus: self.floating_focus,
            float_memory: self.float_memory.clone(),
        }
    }

    /// Puts back an earlier arrangement and returns the current one. Windows closed since
    /// then are left out; windows opened since then keep their current layer and join the
    /// tiled layout next to the focused window. Focus stays on the same window.
    fn restore(&mut self, s: Snapshot) -> Snapshot {
        let current = self.snapshot();
        let live = self.windows();
        let focus = self.focused();
        let live_floating = std::mem::take(&mut self.floating);
        self.kind = s.kind;
        self.active = s.active;
        self.saved = s.saved;
        self.floating_focus = s.floating_focus;
        self.float_memory = s.float_memory;
        self.floating = s
            .floating
            .into_iter()
            .filter(|f| live.contains(&f.id))
            .collect();
        for id in self.active.windows() {
            if !live.contains(&id) || self.is_floating(id) {
                self.active.remove_window(id);
            }
        }
        for id in live {
            if self.is_floating(id) || self.active.windows().contains(&id) {
                continue;
            }
            match live_floating.iter().find(|f| f.id == id) {
                Some(f) => self.floating.push(*f),
                None => self.active.add_window(id),
            }
        }
        if self.floating.is_empty() {
            self.floating_focus = false;
        }
        if let Some(id) = focus {
            self.focus_window(id);
        }
        current
    }

    fn remember(&mut self, before: Snapshot) {
        if self.undo.len() == UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
    }

    fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else {
            return false;
        };
        let now = self.restore(s);
        self.redo.push(now);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else {
            return false;
        };
        let now = self.restore(s);
        self.undo.push(now);
        true
    }

    /// Starts a change made of many steps, such as a mouse drag, that undo takes back at once.
    pub fn begin_change(&mut self) {
        self.pending = Some(self.snapshot());
    }

    pub fn end_change(&mut self, changed: bool) {
        if let Some(before) = self.pending.take()
            && changed
        {
            self.remember(before);
        }
    }

    fn apply_now(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::SetLayout(kind) => self.set_layout(kind),
            Command::CycleLayout(step) => self.cycle_layout(step),
            Command::ToggleFloating => self.toggle_floating(),
            Command::SwitchFocusFloating => self.switch_focus_floating(),
            _ if self.on_floating() => self.apply_floating(cmd).unwrap_or(false),
            _ => self.active.apply(cmd),
        }
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.floating.iter().any(|f| f.id == id)
    }

    pub fn floating(&self) -> &[Floater] {
        &self.floating
    }

    /// Adds a floating window on top and focuses it. A zero size lets the client choose.
    pub fn add_floating(&mut self, id: WindowId, w: f64, h: f64) {
        self.floating.push(Floater {
            id,
            pos: None,
            w,
            h,
        });
        self.floating_focus = true;
    }

    /// Sets the size of a floating window, keeping its centre where it was.
    pub fn set_floating_size(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        let Some(f) = self.floating.iter_mut().find(|f| f.id == id) else {
            return false;
        };
        if let Some((x, y)) = &mut f.pos
            && f.w > 0.0
        {
            *x += (f.w - w) / 2.0;
            *y += (f.h - h) / 2.0;
        } else {
            f.pos = None;
        }
        f.w = w;
        f.h = h;
        true
    }

    /// Moves and resizes a floating window; `rect` is in the coordinates given to `arrange`.
    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) -> bool {
        let origin = self.last_area.map(|a| (a.x, a.y)).unwrap_or_default();
        let Some(f) = self.floating.iter_mut().find(|f| f.id == id) else {
            return false;
        };
        f.pos = Some((rect.x - origin.0, rect.y - origin.1));
        f.w = rect.w.max(FLOAT_MIN);
        f.h = rect.h.max(FLOAT_MIN);
        true
    }

    pub fn take(&mut self, id: WindowId) -> Option<Taken> {
        if let Some(i) = self.floating.iter().position(|f| f.id == id) {
            let f = self.floating.remove(i);
            if self.floating.is_empty() {
                self.floating_focus = false;
            }
            return Some(Taken::Floating(f));
        }
        self.active.remove_window(id).then_some(Taken::Tiled)
    }

    pub fn put(&mut self, id: WindowId, taken: Taken) {
        match taken {
            Taken::Tiled => self.add_window(id),
            Taken::Floating(f) => {
                self.floating.push(Floater { id, ..f });
                self.floating_focus = true;
            }
        }
    }

    fn toggle_floating(&mut self) -> bool {
        let Some(id) = self.focused() else {
            return false;
        };
        match self.take(id) {
            Some(Taken::Floating(f)) => {
                self.float_memory.insert(id, f);
                self.add_window(id);
            }
            Some(Taken::Tiled) => {
                let f = self.float_memory.remove(&id).unwrap_or_else(|| {
                    let (w, h) = self
                        .last_tiled
                        .get(&id)
                        .map(|r| (r.w, r.h))
                        .unwrap_or_default();
                    Floater {
                        id,
                        pos: None,
                        w,
                        h,
                    }
                });
                self.put(id, Taken::Floating(f));
            }
            None => return false,
        }
        true
    }

    fn switch_focus_floating(&mut self) -> bool {
        let want = !self.on_floating();
        if want && self.floating.is_empty() || !want && self.active.focused().is_none() {
            return false;
        }
        self.floating_focus = want;
        true
    }

    /// Whether focus is on the floating layer: chosen, or the only place with windows.
    fn on_floating(&self) -> bool {
        !self.floating.is_empty() && (self.floating_focus || self.active.focused().is_none())
    }

    fn raise(&mut self, id: WindowId) {
        if let Some(i) = self.floating.iter().position(|f| f.id == id) {
            let f = self.floating.remove(i);
            self.floating.push(f);
        }
    }

    fn floating_rect(&self, f: &Floater, area: Rect) -> Rect {
        let (x, y) = f
            .pos
            .unwrap_or(((area.w - f.w) / 2.0, (area.h - f.h) / 2.0));
        Rect::new(area.x + x, area.y + y, f.w, f.h)
    }

    /// Commands for the focused floating window. Returns None for those it has no meaning for.
    fn apply_floating(&mut self, cmd: Command) -> Option<bool> {
        let area = self
            .last_area
            .unwrap_or(Rect::new(0.0, 0.0, 1000.0, 1000.0));
        let top = *self.floating.last()?;
        let rect = self.floating_rect(&top, area);
        let changed = match cmd {
            Command::Focus(dir) => {
                let center = |r: Rect| (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let (cx, cy) = center(rect);
                let next = self
                    .floating
                    .iter()
                    .filter(|f| f.id != top.id)
                    .filter_map(|f| {
                        let (x, y) = center(self.floating_rect(f, area));
                        let (dx, dy) = (x - cx, y - cy);
                        let ahead = match dir {
                            Direction::Left => -dx,
                            Direction::Right => dx,
                            Direction::Up => -dy,
                            Direction::Down => dy,
                        };
                        (ahead > 0.0).then_some((f.id, dx * dx + dy * dy))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                match next {
                    Some((id, _)) => {
                        self.raise(id);
                        true
                    }
                    None => false,
                }
            }
            Command::Move(dir) => {
                let (dx, dy) = match dir {
                    Direction::Left => (-FLOAT_STEP, 0.0),
                    Direction::Right => (FLOAT_STEP, 0.0),
                    Direction::Up => (0.0, -FLOAT_STEP),
                    Direction::Down => (0.0, FLOAT_STEP),
                };
                let r = Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h);
                self.set_floating_rect(top.id, r)
            }
            Command::AdjustWidth(d) => {
                let (w, h) = (
                    (rect.w + d * area.w).max(FLOAT_MIN),
                    (rect.h + d * area.h).max(FLOAT_MIN),
                );
                self.set_floating_size(top.id, w, h)
            }
            Command::CenterFocused => {
                if let Some(f) = self.floating.last_mut() {
                    f.pos = None;
                }
                true
            }
            _ => return None,
        };
        Some(changed)
    }
}

impl Layout for Workspace {
    fn add_window(&mut self, id: WindowId) {
        self.active.add_window(id);
        self.floating_focus = false;
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        self.float_memory.remove(&id);
        self.last_tiled.remove(&id);
        self.take(id).is_some()
    }

    fn focused(&self) -> Option<WindowId> {
        match self.floating.last() {
            Some(f) if self.on_floating() => Some(f.id),
            _ => self.active.focused(),
        }
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        if self.is_floating(id) {
            self.raise(id);
            self.floating_focus = true;
            return true;
        }
        let ok = self.active.focus_window(id);
        if ok {
            self.floating_focus = false;
        }
        ok
    }

    /// Tiled windows in layout order, then floating ones from bottom to top.
    fn windows(&self) -> Vec<WindowId> {
        let mut all = self.active.windows();
        all.extend(self.floating.iter().map(|f| f.id));
        all
    }

    /// Changes to the arrangement are remembered for undo; moving focus and the steps of a
    /// mouse resize (remembered as a whole by [`Workspace::begin_change`]) are not.
    fn apply(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::Focus(_)
            | Command::FocusFirst
            | Command::FocusLast
            | Command::SwitchFocusFloating
            | Command::CenterFocused
            | Command::Resize { .. }
            | Command::ScrollView(_)
            | Command::EndScrollView(_)
            | Command::FocusWorkspace(_)
            | Command::MoveToWorkspace(_) => self.apply_now(cmd),
            _ => {
                let before = self.snapshot();
                let changed = self.apply_now(cmd);
                if changed {
                    self.remember(before);
                }
                changed
            }
        }
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        self.last_area = Some(area);
        let mut out = self.active.arrange(area);
        self.last_tiled = out.iter().map(|p| (p.id, p.rect)).collect();
        for i in 0..self.floating.len() {
            let f = self.floating[i];
            let rect = self.floating_rect(&f, area);
            if f.pos.is_none() && f.w > 0.0 {
                self.floating[i].pos = Some((rect.x - area.x, rect.y - area.y));
            }
            out.push(Placement {
                id: f.id,
                rect,
                visible: true,
            });
        }
        out
    }

    fn reorder(&mut self, order: &[WindowId]) {
        let tiled: Vec<_> = order
            .iter()
            .copied()
            .filter(|id| !self.is_floating(*id))
            .collect();
        self.active.reorder(&tiled);
    }

    fn end_resize(&mut self) {
        self.active.end_resize();
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        if self.is_floating(a) || self.is_floating(b) {
            return false;
        }
        let ok = self.active.swap_windows(a, b);
        if ok {
            self.floating_focus = false;
        }
        ok
    }

    fn set_settings(&mut self, settings: Settings) {
        self.active.set_settings(settings.clone());
        for (_, l) in &mut self.saved {
            l.set_settings(settings.clone());
        }
        self.settings = settings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(n: u64) -> Workspace {
        let mut w = Workspace::new(LayoutKind::Scrolling, Settings::default());
        for i in 1..=n {
            w.add_window(WindowId(i));
        }
        w
    }

    #[test]
    fn switching_keeps_order_and_focus() {
        let mut w = ws(4);
        w.focus_window(WindowId(2));
        for kind in [
            LayoutKind::Master,
            LayoutKind::Monocle,
            LayoutKind::Scrolling,
        ] {
            assert!(w.set_layout(kind));
            assert_eq!(
                w.windows(),
                (1..=4).map(WindowId).collect::<Vec<_>>(),
                "{kind}"
            );
            assert_eq!(w.focused(), Some(WindowId(2)), "{kind}");
        }
        assert!(!w.set_layout(LayoutKind::Scrolling));
    }

    #[test]
    fn returning_restores_layout_state_and_syncs_windows() {
        let mut w = ws(2);
        w.apply(Command::ToggleFullWidth);
        let area = Rect::new(0.0, 0.0, 1016.0, 616.0);
        let wide = w.arrange(area);
        w.set_layout(LayoutKind::Master);
        w.add_window(WindowId(3));
        w.remove_window(WindowId(1));
        w.apply(Command::FocusFirst);
        w.set_layout(LayoutKind::Scrolling);
        assert_eq!(w.windows(), vec![WindowId(2), WindowId(3)]);
        assert_eq!(w.focused(), Some(WindowId(2)));
        let p = w.arrange(area);
        let r2 = p.iter().find(|p| p.id == WindowId(2)).unwrap().rect;
        assert_eq!(
            r2.w,
            wide.iter().find(|p| p.id == WindowId(2)).unwrap().rect.w
        );
    }

    #[test]
    fn floating_toggles_and_keeps_its_place() {
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let mut w = ws(2);
        let before = w.arrange(area);
        let tiled = before.iter().find(|p| p.id == WindowId(2)).unwrap().rect;
        assert!(w.apply(Command::ToggleFloating));
        assert!(w.is_floating(WindowId(2)));
        assert_eq!(w.focused(), Some(WindowId(2)));
        let p = w.arrange(area);
        assert_eq!(p.last().unwrap().id, WindowId(2));
        let r = p.last().unwrap().rect;
        assert_eq!((r.w, r.h), (tiled.w, tiled.h));
        assert_eq!(r.x + r.w / 2.0, 500.0);

        assert!(w.apply(Command::Move(Direction::Right)));
        let moved = w.arrange(area).last().unwrap().rect;
        assert_eq!(moved.x, r.x + FLOAT_STEP);
        assert!(w.apply(Command::ToggleFloating));
        assert!(!w.is_floating(WindowId(2)));
        assert_eq!(w.windows(), vec![WindowId(1), WindowId(2)]);
        assert!(w.apply(Command::ToggleFloating));
        assert_eq!(w.arrange(area).last().unwrap().rect, moved);
    }

    #[test]
    fn focus_moves_between_layers() {
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let mut w = ws(2);
        w.add_floating(WindowId(10), 200.0, 100.0);
        w.add_floating(WindowId(11), 0.0, 0.0);
        assert_eq!(w.focused(), Some(WindowId(11)));
        let p = w.arrange(area);
        assert_eq!(p.last().unwrap().rect.w, 0.0);
        assert!(w.set_floating_size(WindowId(11), 300.0, 200.0));
        let r = w.arrange(area).last().unwrap().rect;
        assert_eq!((r.x, r.y, r.w, r.h), (350.0, 200.0, 300.0, 200.0));

        assert!(w.apply(Command::SwitchFocusFloating));
        assert_eq!(w.focused(), Some(WindowId(2)));
        assert!(w.apply(Command::Focus(Direction::Left)));
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert!(w.focus_window(WindowId(10)));
        assert_eq!(w.arrange(area).last().unwrap().id, WindowId(10));
        assert!(w.remove_window(WindowId(10)));
        assert_eq!(w.focused(), Some(WindowId(11)));
        assert!(w.remove_window(WindowId(11)));
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert!(!w.apply(Command::SwitchFocusFloating));
    }

    #[test]
    fn swapping_and_resizing_in_every_layout() {
        let area = Rect::new(0.0, 0.0, 1200.0, 800.0);
        for kind in LayoutKind::ALL {
            let mut w = ws(3);
            w.set_layout(kind);
            let before = w.arrange(area);
            let at =
                |p: &[Placement], id: u64| p.iter().find(|p| p.id == WindowId(id)).unwrap().rect;
            assert!(w.swap_windows(WindowId(1), WindowId(3)), "{kind}");
            assert_eq!(w.focused(), Some(WindowId(1)), "{kind}");
            let after = w.arrange(area);
            if kind != LayoutKind::Monocle {
                assert_eq!(at(&after, 1), at(&before, 3), "{kind}");
                assert_eq!(at(&after, 3), at(&before, 1), "{kind}");
            }
            assert!(!w.swap_windows(WindowId(1), WindowId(9)), "{kind}");

            w.focus_window(WindowId(2));
            let r = at(&w.arrange(area), 2);
            let grew = w.apply(Command::Resize {
                dx: 100.0,
                dy: 100.0,
                from_top: false,
            });
            let r2 = at(&w.arrange(area), 2);
            match kind {
                LayoutKind::Monocle => assert!(!grew),
                LayoutKind::Strip => assert!(grew && r2.h > r.h, "{kind}: {r:?} -> {r2:?}"),
                LayoutKind::Dwindle => {
                    assert!(grew && r2.w > r.w && r2.h > r.h, "{kind}: {r:?} -> {r2:?}")
                }
                _ => assert!(grew && r2.w > r.w, "{kind}: {r:?} -> {r2:?}"),
            }
        }
    }

    #[test]
    fn undo_and_redo_take_back_arrangement_changes() {
        let mut w = ws(3);
        let order = |w: &Workspace| w.windows();
        assert!(!w.apply(Command::Undo));
        assert!(w.apply(Command::Move(Direction::Left)));
        let moved = order(&w);
        assert_ne!(moved, vec![WindowId(1), WindowId(2), WindowId(3)]);
        // Moving focus is not a change undo goes back over.
        assert!(w.apply(Command::Focus(Direction::Left)));
        let focus = w.focused();
        assert!(w.apply(Command::Undo));
        assert_eq!(order(&w), vec![WindowId(1), WindowId(2), WindowId(3)]);
        assert_eq!(w.focused(), focus);
        assert!(!w.apply(Command::Undo));
        assert!(w.apply(Command::Redo));
        assert_eq!(order(&w), moved);
        assert!(!w.apply(Command::Redo));

        // Layout switches and floating come back too.
        w.apply(Command::SetLayout(LayoutKind::Master));
        w.apply(Command::ToggleFloating);
        let floated = w.focused().unwrap();
        assert!(w.is_floating(floated));
        w.apply(Command::Undo);
        assert!(!w.is_floating(floated));
        w.apply(Command::Undo);
        assert_eq!(w.kind(), LayoutKind::Scrolling);
        // A new change drops what could be redone.
        w.apply(Command::Promote);
        w.apply(Command::CycleWidth);
        assert!(!w.apply(Command::Redo));
    }

    #[test]
    fn undo_keeps_the_windows_that_exist_now() {
        let mut w = ws(3);
        w.apply(Command::SetLayout(LayoutKind::Master));
        w.remove_window(WindowId(2));
        w.add_window(WindowId(4));
        w.add_floating(WindowId(5), 100.0, 100.0);
        assert!(w.apply(Command::Undo));
        assert_eq!(w.kind(), LayoutKind::Scrolling);
        let mut all = w.windows();
        all.sort();
        assert_eq!(
            all,
            vec![WindowId(1), WindowId(3), WindowId(4), WindowId(5)]
        );
        assert!(w.is_floating(WindowId(5)));
        assert_eq!(w.focused(), Some(WindowId(5)));
    }

    #[test]
    fn a_drag_is_one_step_and_history_is_bounded() {
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let mut w = ws(2);
        let start = w.arrange(area);
        w.begin_change();
        for _ in 0..10 {
            w.apply(Command::Resize {
                dx: 10.0,
                dy: 0.0,
                from_top: false,
            });
            w.arrange(area);
        }
        w.end_change(true);
        assert!(w.apply(Command::Undo));
        assert_eq!(w.arrange(area), start);
        assert!(!w.apply(Command::Undo));
        w.begin_change();
        w.end_change(false);
        assert!(!w.apply(Command::Undo));

        for _ in 0..UNDO_STEPS + 10 {
            w.apply(Command::CycleWidth);
        }
        let mut steps = 0;
        while w.apply(Command::Undo) {
            steps += 1;
        }
        assert_eq!(steps, UNDO_STEPS);
    }

    #[test]
    fn cycle_wraps_around() {
        let mut w = ws(1);
        assert!(w.apply(Command::CycleLayout(-1)));
        assert_eq!(w.kind(), LayoutKind::Monocle);
        assert!(w.apply(Command::CycleLayout(1)));
        assert_eq!(w.kind(), LayoutKind::Scrolling);
        assert_eq!("master".parse::<LayoutKind>(), Ok(LayoutKind::Master));
        assert!("tabs".parse::<LayoutKind>().is_err());
    }

    use crate::Direction;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Add,
        Remove(usize),
        Focus(usize),
        Swap(usize, usize),
        EndResize,
        Cmd(Command),
    }

    fn op() -> impl Strategy<Value = Op> {
        let dir = prop_oneof![
            Just(Direction::Left),
            Just(Direction::Right),
            Just(Direction::Up),
            Just(Direction::Down)
        ];
        let kind = prop_oneof![
            Just(LayoutKind::Scrolling),
            Just(LayoutKind::Strip),
            Just(LayoutKind::Master),
            Just(LayoutKind::Dwindle),
            Just(LayoutKind::Monocle)
        ];
        let cmd = prop_oneof![
            dir.clone().prop_map(Command::Focus),
            dir.clone().prop_map(Command::Move),
            dir.prop_map(Command::ConsumeOrExpel),
            (-0.5f64..0.5).prop_map(Command::AdjustWidth),
            Just(Command::CycleWidth),
            Just(Command::Promote),
            Just(Command::ToggleSplit),
            (-2i32..3).prop_map(Command::AdjustMasterCount),
            kind.prop_map(Command::SetLayout),
            (-1isize..2).prop_map(Command::CycleLayout),
            Just(Command::Undo),
            Just(Command::Redo),
            (-300.0f64..300.0, -300.0f64..300.0).prop_map(|(dx, dy)| Command::Resize {
                dx,
                dy,
                from_top: dy < 0.0
            }),
        ];
        prop_oneof![
            3 => Just(Op::Add),
            1 => any::<usize>().prop_map(Op::Remove),
            1 => any::<usize>().prop_map(Op::Focus),
            1 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Op::Swap(a, b)),
            1 => Just(Op::EndResize),
            6 => cmd.prop_map(Op::Cmd),
        ]
    }

    proptest! {
        #[test]
        fn invariants_hold_across_layouts(ops in prop::collection::vec(op(), 0..80), w in 400.0f64..4000.0, h in 300.0f64..2500.0) {
            let area = Rect::new(13.0, 27.0, w, h);
            let mut ws = Workspace::new(LayoutKind::Scrolling, Settings::default());
            let mut live: Vec<WindowId> = Vec::new();
            let mut next = 1;
            for op in ops {
                let before = ws.windows();
                match op.clone() {
                    Op::Add => {
                        ws.add_window(WindowId(next));
                        live.push(WindowId(next));
                        next += 1;
                    }
                    Op::Remove(i) if !live.is_empty() => {
                        let id = live.remove(i % live.len());
                        prop_assert!(ws.remove_window(id));
                    }
                    Op::Focus(i) if !live.is_empty() => {
                        prop_assert!(ws.focus_window(live[i % live.len()]));
                    }
                    Op::EndResize => ws.end_resize(),
                    Op::Swap(i, j) if !live.is_empty() => {
                        let (a, b) = (live[i % live.len()], live[j % live.len()]);
                        let order = ws.windows();
                        let swapped = ws.swap_windows(a, b);
                        prop_assert_eq!(swapped, a != b);
                        if swapped {
                            prop_assert_eq!(ws.focused(), Some(a));
                            let want: Vec<_> = order.iter().map(|w| if *w == a { b } else if *w == b { a } else { *w }).collect();
                            prop_assert_eq!(ws.windows(), want);
                        }
                    }
                    Op::Cmd(c) => {
                        ws.apply(c);
                    }
                    _ => {}
                }
                let placements = ws.arrange(area);
                let mut got: Vec<_> = placements.iter().map(|p| p.id).collect();
                got.sort();
                let mut want = live.clone();
                want.sort();
                prop_assert_eq!(got, want);
                prop_assert_eq!(ws.focused().is_some(), !live.is_empty());

                let shown: Vec<_> = placements.iter().filter(|p| p.visible).collect();
                for (i, a) in shown.iter().enumerate() {
                    // Dwindle lets windows get thinner than a pixel rather than overlap.
                    let min = if ws.kind() == LayoutKind::Dwindle { 0.0 } else { 1.0 };
                    prop_assert!(a.rect.w >= min && a.rect.h >= min && a.rect.w > 0.0 && a.rect.h > 0.0);
                    for b in &shown[i + 1..] {
                        let ow = a.rect.right().min(b.rect.right()) - a.rect.x.max(b.rect.x);
                        let oh = a.rect.bottom().min(b.rect.bottom()) - a.rect.y.max(b.rect.y);
                        prop_assert!(ow <= 1e-6 || oh <= 1e-6, "{:?} overlaps {:?} in {}", a, b, ws.kind());
                    }
                }
                // Columns and rows keep windows that share one together, so there the order can
                // differ.
                if let Op::Cmd(Command::SetLayout(_) | Command::CycleLayout(_)) = op
                    && !matches!(ws.kind(), LayoutKind::Scrolling | LayoutKind::Strip)
                {
                    prop_assert_eq!(ws.windows(), before.clone(), "order changed on switching to {}", ws.kind());
                }
                if let Some(f) = ws.focused() {
                    let p = placements.iter().find(|p| p.id == f).unwrap();
                    prop_assert!(p.visible, "focused window hidden in {}", ws.kind());
                }
            }
        }
    }
}
