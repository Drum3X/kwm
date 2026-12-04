//! The set of workspaces. Each has its own layout and windows; only the active one is shown.
//! The count is fixed by the config (later by KDE's virtual desktops); a window belongs to
//! exactly one workspace.

use std::collections::HashMap;

use crate::{Command, Layout, LayoutKind, Placement, Rect, Settings, WindowId, Workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTarget {
    /// Zero-based index.
    Index(usize),
    Next,
    Previous,
}

pub struct Workspaces {
    list: Vec<Workspace>,
    active: usize,
    home: HashMap<WindowId, usize>,
    default: LayoutKind,
    layouts: Vec<LayoutKind>,
    settings: Settings,
}

impl Workspaces {
    /// `layouts[i]` is the starting layout of workspace `i`; missing entries use `default`.
    pub fn new(
        count: usize,
        default: LayoutKind,
        layouts: Vec<LayoutKind>,
        settings: Settings,
    ) -> Self {
        let mut ws = Self {
            list: Vec::new(),
            active: 0,
            home: HashMap::new(),
            default,
            layouts,
            settings,
        };
        ws.set_count(count);
        ws
    }

    fn kind_for(&self, i: usize) -> LayoutKind {
        self.layouts.get(i).copied().unwrap_or(self.default)
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn current(&self) -> &Workspace {
        &self.list[self.active]
    }

    pub fn get(&self, i: usize) -> Option<&Workspace> {
        self.list.get(i)
    }

    pub fn workspace_of(&self, id: WindowId) -> Option<usize> {
        self.home.get(&id).copied()
    }

    /// Changes the number of workspaces. Windows of removed workspaces move to the last one
    /// that stays.
    pub fn set_count(&mut self, count: usize) {
        let count = count.max(1);
        while self.list.len() < count {
            let kind = self.kind_for(self.list.len());
            self.list.push(Workspace::new(kind, self.settings.clone()));
        }
        while self.list.len() > count {
            let gone = self.list.pop().expect("more than one workspace");
            let last = self.list.len() - 1;
            let mut gone = gone;
            for id in gone.windows() {
                if let Some(t) = gone.take(id) {
                    self.list[last].put(id, t);
                    self.home.insert(id, last);
                }
            }
        }
        self.active = self.active.min(count - 1);
    }

    pub fn set_defaults(&mut self, default: LayoutKind, layouts: Vec<LayoutKind>) {
        self.default = default;
        self.layouts = layouts;
    }

    fn resolve(&self, target: WorkspaceTarget) -> Option<usize> {
        let i = match target {
            WorkspaceTarget::Index(i) => i,
            WorkspaceTarget::Next => self.active + 1,
            WorkspaceTarget::Previous => self.active.checked_sub(1)?,
        };
        (i < self.list.len()).then_some(i)
    }

    pub fn switch_to(&mut self, target: WorkspaceTarget) -> bool {
        match self.resolve(target) {
            Some(i) if i != self.active => {
                self.active = i;
                true
            }
            _ => false,
        }
    }

    /// Sends the focused window to another workspace, where it becomes the focused window.
    /// The view stays on the current workspace.
    pub fn move_focused_to(&mut self, target: WorkspaceTarget) -> bool {
        let Some(i) = self.resolve(target).filter(|i| *i != self.active) else {
            return false;
        };
        let Some(id) = self.list[self.active].focused() else {
            return false;
        };
        let Some(t) = self.list[self.active].take(id) else {
            return false;
        };
        self.list[i].put(id, t);
        self.home.insert(id, i);
        true
    }

    /// Adds a window to workspace `i` (the active one when out of range), floating with the
    /// given size when `floating` is set. A zero size lets the client choose.
    pub fn add_window_to(&mut self, i: Option<usize>, id: WindowId, floating: Option<(f64, f64)>) {
        let i = i.filter(|i| *i < self.list.len()).unwrap_or(self.active);
        match floating {
            Some((w, h)) => self.list[i].add_floating(id, w, h),
            None => self.list[i].add_window(id),
        }
        self.home.insert(id, i);
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.workspace_of(id)
            .is_some_and(|i| self.list[i].is_floating(id))
    }

    pub fn begin_change(&mut self) {
        self.list[self.active].begin_change();
    }

    pub fn end_change(&mut self, changed: bool) {
        self.list[self.active].end_change(changed);
    }

    pub fn set_floating_size(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        match self.workspace_of(id) {
            Some(i) => self.list[i].set_floating_size(id, w, h),
            None => false,
        }
    }

    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) -> bool {
        match self.workspace_of(id) {
            Some(i) => self.list[i].set_floating_rect(id, rect),
            None => false,
        }
    }

    /// Workspaces and their windows in order, for IPC.
    pub fn summary(&self) -> Vec<(LayoutKind, Vec<WindowId>, Option<WindowId>)> {
        self.list
            .iter()
            .map(|w| (w.kind(), w.windows(), w.focused()))
            .collect()
    }
}

impl Layout for Workspaces {
    fn add_window(&mut self, id: WindowId) {
        self.list[self.active].add_window(id);
        self.home.insert(id, self.active);
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        match self.home.remove(&id) {
            Some(i) => self.list[i].remove_window(id),
            None => false,
        }
    }

    fn focused(&self) -> Option<WindowId> {
        self.current().focused()
    }

    /// Focusing a window on another workspace switches to that workspace.
    fn focus_window(&mut self, id: WindowId) -> bool {
        let Some(i) = self.workspace_of(id) else {
            return false;
        };
        self.active = i;
        self.list[i].focus_window(id)
    }

    fn windows(&self) -> Vec<WindowId> {
        self.current().windows()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::FocusWorkspace(t) => self.switch_to(t),
            Command::MoveToWorkspace(t) => self.move_focused_to(t),
            _ => self.list[self.active].apply(cmd),
        }
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        self.list[self.active].arrange(area)
    }

    fn set_settings(&mut self, settings: Settings) {
        for w in &mut self.list {
            w.set_settings(settings.clone());
        }
        self.settings = settings;
    }

    fn reorder(&mut self, order: &[WindowId]) {
        self.list[self.active].reorder(order);
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        self.list[self.active].swap_windows(a, b)
    }

    fn end_resize(&mut self) {
        self.list[self.active].end_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use WorkspaceTarget::*;

    fn ws(count: usize) -> Workspaces {
        Workspaces::new(
            count,
            LayoutKind::Scrolling,
            vec![LayoutKind::Scrolling, LayoutKind::Master],
            Settings::default(),
        )
    }

    #[test]
    fn each_workspace_keeps_its_windows_and_layout() {
        let mut w = ws(3);
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.switch_to(Index(1)));
        assert_eq!(w.current().kind(), LayoutKind::Master);
        assert_eq!(w.focused(), None);
        assert!(w.arrange(Rect::new(0.0, 0.0, 800.0, 600.0)).is_empty());
        w.add_window(WindowId(3));
        w.apply(Command::SetLayout(LayoutKind::Monocle));
        assert!(w.switch_to(Previous));
        assert_eq!(w.windows(), vec![WindowId(1), WindowId(2)]);
        assert_eq!(w.focused(), Some(WindowId(2)));
        assert_eq!(w.get(1).unwrap().kind(), LayoutKind::Monocle);
        assert_eq!(w.get(2).unwrap().kind(), LayoutKind::Scrolling);
        assert!(!w.switch_to(Previous));
        assert!(!w.switch_to(Index(3)));
        assert!(!w.switch_to(Index(0)));
    }

    #[test]
    fn moving_a_window_keeps_the_view() {
        let mut w = ws(2);
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.move_focused_to(Next));
        assert_eq!(w.active(), 0);
        assert_eq!(w.windows(), vec![WindowId(1)]);
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert_eq!(w.workspace_of(WindowId(2)), Some(1));
        assert!(!w.move_focused_to(Index(0)));
        assert!(w.focus_window(WindowId(2)));
        assert_eq!(w.active(), 1);
        assert!(w.remove_window(WindowId(2)));
        assert!(!w.remove_window(WindowId(2)));
        assert_eq!(w.focused(), None);
        assert!(!w.move_focused_to(Index(0)));
    }

    #[test]
    fn shrinking_keeps_every_window() {
        let mut w = ws(4);
        for i in 0..4 {
            w.switch_to(Index(i));
            w.add_window(WindowId(i as u64 + 1));
        }
        w.set_count(2);
        assert_eq!(w.count(), 2);
        assert_eq!(w.active(), 1);
        assert_eq!(w.windows(), vec![WindowId(2), WindowId(3), WindowId(4)]);
        assert_eq!(w.workspace_of(WindowId(4)), Some(1));
        w.set_count(0);
        assert_eq!(w.count(), 1);
        assert_eq!(w.current().windows().len(), 4);
    }

    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum Op {
        Add,
        Remove(usize),
        Focus(usize),
        Switch(usize),
        Move(usize),
        Next(bool),
        Count(usize),
        Layout(usize),
        Float,
        SwitchLayer,
        FloatMove(usize),
        Undo(bool),
    }

    proptest! {
        #[test]
        fn every_window_lives_in_exactly_one_workspace(ops in prop::collection::vec(prop_oneof![
            3 => Just(Op::Add),
            1 => any::<usize>().prop_map(Op::Remove),
            1 => any::<usize>().prop_map(Op::Focus),
            2 => (0usize..6).prop_map(Op::Switch),
            2 => (0usize..6).prop_map(Op::Move),
            1 => any::<bool>().prop_map(Op::Next),
            1 => (0usize..6).prop_map(Op::Count),
            1 => (0usize..5).prop_map(Op::Layout),
            2 => Just(Op::Float),
            1 => Just(Op::SwitchLayer),
            1 => (0usize..4).prop_map(Op::FloatMove),
            2 => any::<bool>().prop_map(Op::Undo),
        ], 0..80)) {
            let mut w = ws(3);
            let mut live: Vec<WindowId> = Vec::new();
            let mut next = 1;
            for op in ops {
                match op {
                    Op::Add => {
                        w.add_window(WindowId(next));
                        live.push(WindowId(next));
                        next += 1;
                    }
                    Op::Remove(i) if !live.is_empty() => {
                        let id = live.remove(i % live.len());
                        prop_assert!(w.remove_window(id));
                    }
                    Op::Focus(i) if !live.is_empty() => {
                        let id = live[i % live.len()];
                        prop_assert!(w.focus_window(id));
                        prop_assert_eq!(w.focused(), Some(id));
                    }
                    Op::Switch(i) => {
                        w.apply(Command::FocusWorkspace(Index(i)));
                    }
                    Op::Move(i) => {
                        let before = w.focused();
                        if w.apply(Command::MoveToWorkspace(Index(i))) {
                            prop_assert_eq!(w.workspace_of(before.unwrap()), Some(i));
                        }
                    }
                    Op::Next(fwd) => {
                        w.apply(Command::FocusWorkspace(if fwd { Next } else { Previous }));
                    }
                    Op::Undo(back) => {
                        w.apply(if back { Command::Undo } else { Command::Redo });
                    }
                    Op::Count(n) => w.set_count(n),
                    Op::Float => {
                        let id = w.focused();
                        let was = id.is_some_and(|id| w.is_floating(id));
                        if w.apply(Command::ToggleFloating) {
                            prop_assert_eq!(w.is_floating(id.unwrap()), !was);
                            prop_assert_eq!(w.focused(), id);
                        }
                    }
                    Op::SwitchLayer => {
                        w.apply(Command::SwitchFocusFloating);
                    }
                    Op::FloatMove(d) => {
                        let dirs = [crate::Direction::Left, crate::Direction::Right, crate::Direction::Up, crate::Direction::Down];
                        w.apply(Command::Move(dirs[d]));
                        w.apply(Command::Focus(dirs[d]));
                    }
                    Op::Layout(k) => {
                        w.apply(Command::SetLayout(LayoutKind::ALL[k]));
                    }
                    _ => {}
                }
                prop_assert!(w.active() < w.count());
                let mut all = Vec::new();
                for i in 0..w.count() {
                    for id in w.get(i).unwrap().windows() {
                        prop_assert_eq!(w.workspace_of(id), Some(i));
                        all.push(id);
                    }
                }
                all.sort();
                let mut want = live.clone();
                want.sort();
                prop_assert_eq!(all, want);
                prop_assert_eq!(w.focused().is_some(), !w.windows().is_empty());
                if let Some(f) = w.focused() {
                    let p = w.arrange(Rect::new(0.0, 0.0, 900.0, 700.0));
                    prop_assert!(p.iter().any(|p| p.id == f && p.visible));
                }
            }
        }
    }
}
