//! The set of workspaces. As with KDE's virtual desktops, one workspace is active on every
//! screen at once; within a workspace each screen has its own layout and windows. The count is
//! fixed by the config (later by KDE's virtual desktops); a window belongs to exactly one
//! workspace and one connected screen.
//!
//! When a screen goes away its windows move to another one and go back when it returns.

use std::collections::HashMap;

use crate::{Command, Layout, LayoutKind, Placement, Rect, Settings, WindowId, Workspace};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceTarget {
    /// Zero-based index.
    Index(usize),
    Next,
    Previous,
}

/// Screen name used until the compositor reports real ones.
const PLACEHOLDER: &str = "";

pub struct Workspaces {
    /// `desks[d][s]` is workspace `d` on screen `screens[s]`.
    desks: Vec<Vec<Workspace>>,
    /// Every screen seen so far, connected or not; the second field says whether it is.
    screens: Vec<(String, bool)>,
    active: usize,
    /// Index into `screens`; always a connected one.
    focused_screen: usize,
    home: HashMap<WindowId, (usize, usize)>,
    /// Screens windows were on before it went away, to send them back.
    origin: HashMap<WindowId, usize>,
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
            desks: Vec::new(),
            screens: vec![(PLACEHOLDER.to_string(), true)],
            active: 0,
            focused_screen: 0,
            home: HashMap::new(),
            origin: HashMap::new(),
            default,
            layouts,
            settings,
        };
        ws.set_count(count);
        ws
    }

    fn kind_for(&self, desk: usize) -> LayoutKind {
        self.layouts.get(desk).copied().unwrap_or(self.default)
    }

    fn new_workspace(&self, desk: usize) -> Workspace {
        Workspace::new(self.kind_for(desk), self.settings.clone())
    }

    pub fn count(&self) -> usize {
        self.desks.len()
    }

    pub fn active(&self) -> usize {
        self.active
    }

    /// Names of the connected screens.
    pub fn screens(&self) -> Vec<&str> {
        self.screens
            .iter()
            .filter(|(_, on)| *on)
            .map(|(n, _)| n.as_str())
            .collect()
    }

    pub fn focused_screen(&self) -> &str {
        &self.screens[self.focused_screen].0
    }

    fn screen_index(&self, name: &str) -> Option<usize> {
        self.screens.iter().position(|(n, on)| *on && n == name)
    }

    /// The workspace on the active desk and focused screen.
    pub fn current(&self) -> &Workspace {
        &self.desks[self.active][self.focused_screen]
    }

    fn current_mut(&mut self) -> &mut Workspace {
        &mut self.desks[self.active][self.focused_screen]
    }

    /// Workspace `desk` on screen `screen`.
    pub fn get(&self, desk: usize, screen: &str) -> Option<&Workspace> {
        let s = self.screen_index(screen)?;
        self.desks.get(desk).map(|d| &d[s])
    }

    pub fn workspace_of(&self, id: WindowId) -> Option<usize> {
        self.home.get(&id).map(|(d, _)| *d)
    }

    pub fn screen_of(&self, id: WindowId) -> Option<&str> {
        self.home.get(&id).map(|(_, s)| self.screens[*s].0.as_str())
    }

    /// Windows of workspace `desk` on every screen.
    pub fn windows_on(&self, desk: usize) -> Vec<WindowId> {
        let Some(d) = self.desks.get(desk) else {
            return Vec::new();
        };
        self.screens
            .iter()
            .zip(d)
            .filter(|((_, on), _)| *on)
            .flat_map(|(_, w)| w.windows())
            .collect()
    }

    /// Changes the number of workspaces. Windows of removed workspaces move to the last one
    /// that stays, on the same screen.
    pub fn set_count(&mut self, count: usize) {
        let count = count.max(1);
        while self.desks.len() < count {
            let desk = self.desks.len();
            let row = (0..self.screens.len())
                .map(|_| self.new_workspace(desk))
                .collect();
            self.desks.push(row);
        }
        while self.desks.len() > count {
            let gone = self.desks.pop().expect("more than one workspace");
            let last = self.desks.len() - 1;
            for (s, mut ws) in gone.into_iter().enumerate() {
                for id in ws.windows() {
                    if let Some(t) = ws.take(id) {
                        self.desks[last][s].put(id, t);
                        self.home.insert(id, (last, s));
                    }
                }
            }
        }
        self.active = self.active.min(count - 1);
    }

    pub fn set_defaults(&mut self, default: LayoutKind, layouts: Vec<LayoutKind>) {
        self.default = default;
        self.layouts = layouts;
    }

    /// Tells which screens are connected, in order. Windows of screens that went away move
    /// to the focused screen (or the first one); windows that were moved away from a screen
    /// that is back return to it. An empty list is ignored: windows need somewhere to be.
    pub fn set_screens(&mut self, names: &[&str]) {
        if names.is_empty() {
            return;
        }
        for name in names {
            if !self.screens.iter().any(|(n, _)| n == name) {
                self.screens.push((name.to_string(), false));
                for desk in 0..self.desks.len() {
                    let ws = self.new_workspace(desk);
                    self.desks[desk].push(ws);
                }
            }
        }
        let was_on: Vec<bool> = self.screens.iter().map(|(_, on)| *on).collect();
        for (n, on) in &mut self.screens {
            *on = names.contains(&n.as_str());
        }
        if !self.screens[self.focused_screen].1 {
            self.focused_screen = self
                .screens
                .iter()
                .position(|(_, on)| *on)
                .expect("names is not empty");
        }
        let target = self.focused_screen;
        let gone: Vec<usize> = (0..self.screens.len())
            .filter(|s| was_on[*s] && !self.screens[*s].1)
            .collect();
        for s in gone {
            {
                for desk in 0..self.desks.len() {
                    for id in self.desks[desk][s].windows() {
                        if self.screens[s].0 != PLACEHOLDER {
                            self.origin.entry(id).or_insert(s);
                        }
                        self.move_window(id, desk, target);
                    }
                }
            }
        }
        let back: Vec<(WindowId, usize)> = self
            .origin
            .iter()
            .filter(|(_, s)| self.screens[**s].1)
            .map(|(id, s)| (*id, *s))
            .collect();
        for (id, s) in back {
            self.origin.remove(&id);
            if let Some((desk, _)) = self.home.get(&id).copied() {
                self.move_window(id, desk, s);
            }
        }
    }

    /// Moves a window to `screen` on `desk`, keeping whether it floats.
    fn move_window(&mut self, id: WindowId, desk: usize, screen: usize) -> bool {
        let Some((d, s)) = self.home.get(&id).copied() else {
            return false;
        };
        if (d, s) == (desk, screen) {
            return false;
        }
        let Some(t) = self.desks[d][s].take(id) else {
            return false;
        };
        self.desks[desk][screen].put(id, t);
        self.home.insert(id, (desk, screen));
        true
    }

    fn resolve(&self, target: WorkspaceTarget) -> Option<usize> {
        let i = match target {
            WorkspaceTarget::Index(i) => i,
            WorkspaceTarget::Next => self.active + 1,
            WorkspaceTarget::Previous => self.active.checked_sub(1)?,
        };
        (i < self.desks.len()).then_some(i)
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

    /// Sends the focused window to another workspace on the same screen, where it becomes the
    /// focused window. The view stays on the current workspace.
    pub fn move_focused_to(&mut self, target: WorkspaceTarget) -> bool {
        let Some(i) = self.resolve(target).filter(|i| *i != self.active) else {
            return false;
        };
        let Some(id) = self.focused() else {
            return false;
        };
        self.origin.remove(&id);
        self.move_window(id, i, self.focused_screen)
    }

    /// Moves a window to workspace `desk`, on the same screen; focus and view stay.
    pub fn move_window_to_desk(&mut self, id: WindowId, desk: usize) -> bool {
        let Some((_, s)) = self.home.get(&id).copied() else {
            return false;
        };
        desk < self.desks.len() && self.move_window(id, desk, s)
    }

    /// Removes workspace `desk`; its windows go to the one before it (the next one for the
    /// first), on the same screens. At least one workspace stays.
    pub fn remove_desk(&mut self, desk: usize) -> bool {
        if desk >= self.desks.len() || self.desks.len() < 2 {
            return false;
        }
        let to = if desk == 0 { 1 } else { desk - 1 };
        for s in 0..self.screens.len() {
            for id in self.desks[desk][s].windows() {
                self.move_window(id, to, s);
            }
        }
        self.desks.remove(desk);
        for (d, _) in self.home.values_mut() {
            if *d > desk {
                *d -= 1;
            }
        }
        if self.active > desk || (self.active == desk && desk > 0) {
            self.active -= 1;
        }
        true
    }

    /// Makes `screen` the one that keyboard focus and new windows go to.
    pub fn focus_screen(&mut self, screen: &str) -> bool {
        match self.screen_index(screen) {
            Some(s) if s != self.focused_screen => {
                self.focused_screen = s;
                true
            }
            _ => false,
        }
    }

    /// Moves the focused window to `screen` and follows it there.
    pub fn move_focused_to_screen(&mut self, screen: &str) -> bool {
        let Some(s) = self
            .screen_index(screen)
            .filter(|s| *s != self.focused_screen)
        else {
            return false;
        };
        let Some(id) = self.focused() else {
            return false;
        };
        self.origin.remove(&id);
        if !self.move_window(id, self.active, s) {
            return false;
        }
        self.focused_screen = s;
        self.desks[self.active][s].focus_window(id);
        true
    }

    /// Adds a window to workspace `desk` (the active one when out of range) on the focused
    /// screen, floating with the given size when `floating` is set. A zero size lets the
    /// client choose.
    pub fn add_window_to(
        &mut self,
        desk: Option<usize>,
        id: WindowId,
        floating: Option<(f64, f64)>,
    ) {
        let d = desk
            .filter(|d| *d < self.desks.len())
            .unwrap_or(self.active);
        let s = self.focused_screen;
        match floating {
            Some((w, h)) => self.desks[d][s].add_floating(id, w, h),
            None => self.desks[d][s].add_window(id),
        }
        self.home.insert(id, (d, s));
    }

    pub fn is_floating(&self, id: WindowId) -> bool {
        self.home
            .get(&id)
            .is_some_and(|(d, s)| self.desks[*d][*s].is_floating(id))
    }

    pub fn begin_change(&mut self) {
        self.current_mut().begin_change();
    }

    pub fn end_change(&mut self, changed: bool) {
        self.current_mut().end_change(changed);
    }

    pub fn set_floating_size(&mut self, id: WindowId, w: f64, h: f64) -> bool {
        match self.home.get(&id) {
            Some(&(d, s)) => self.desks[d][s].set_floating_size(id, w, h),
            None => false,
        }
    }

    pub fn set_floating_rect(&mut self, id: WindowId, rect: Rect) -> bool {
        match self.home.get(&id) {
            Some(&(d, s)) => self.desks[d][s].set_floating_rect(id, rect),
            None => false,
        }
    }

    /// Workspaces in order with the layout of the focused screen, every window and the
    /// focused window, for IPC.
    pub fn summary(&self) -> Vec<(LayoutKind, Vec<WindowId>, Option<WindowId>)> {
        (0..self.desks.len())
            .map(|d| {
                let ws = &self.desks[d][self.focused_screen];
                (ws.kind(), self.windows_on(d), ws.focused())
            })
            .collect()
    }

    /// Adds a window on the focused screen of the active workspace and focuses it.
    pub fn add_window(&mut self, id: WindowId) {
        self.add_window_to(None, id, None);
    }

    pub fn remove_window(&mut self, id: WindowId) -> bool {
        self.origin.remove(&id);
        match self.home.remove(&id) {
            Some((d, s)) => self.desks[d][s].remove_window(id),
            None => false,
        }
    }

    /// The focused window of the focused screen.
    pub fn focused(&self) -> Option<WindowId> {
        self.current().focused()
    }

    /// Focusing a window on another workspace or screen switches to it.
    pub fn focus_window(&mut self, id: WindowId) -> bool {
        let Some((d, s)) = self.home.get(&id).copied() else {
            return false;
        };
        self.active = d;
        self.focused_screen = s;
        self.desks[d][s].focus_window(id)
    }

    /// Windows of the active workspace on every screen.
    pub fn windows(&self) -> Vec<WindowId> {
        self.windows_on(self.active)
    }

    /// Runs a command; layout commands go to the focused screen.
    pub fn apply(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::FocusWorkspace(t) => self.switch_to(t),
            Command::MoveToWorkspace(t) => self.move_focused_to(t),
            _ => self.current_mut().apply(cmd),
        }
    }

    /// Places the windows of the active workspace on each screen in `areas`.
    pub fn arrange(&mut self, areas: &[(&str, Rect)]) -> Vec<Placement> {
        let mut out = Vec::new();
        for (name, area) in areas {
            if let Some(s) = self.screen_index(name) {
                out.extend(self.desks[self.active][s].arrange(*area));
            }
        }
        out
    }

    pub fn set_settings(&mut self, settings: Settings) {
        for ws in self.desks.iter_mut().flatten() {
            ws.set_settings(settings.clone());
        }
        self.settings = settings;
    }

    pub fn reorder(&mut self, order: &[WindowId]) {
        self.current_mut().reorder(order);
    }

    /// Swaps two windows of the same workspace and screen.
    pub fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        match (self.home.get(&a), self.home.get(&b)) {
            (Some(&ha), Some(&hb)) if ha == hb => self.desks[ha.0][ha.1].swap_windows(a, b),
            _ => false,
        }
    }

    pub fn end_resize(&mut self) {
        self.current_mut().end_resize();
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

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 800.0,
        h: 600.0,
    };

    fn arrange(w: &mut Workspaces) -> Vec<Placement> {
        w.arrange(&[(PLACEHOLDER, AREA)])
    }

    #[test]
    fn each_workspace_keeps_its_windows_and_layout() {
        let mut w = ws(3);
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.switch_to(Index(1)));
        assert_eq!(w.current().kind(), LayoutKind::Master);
        assert_eq!(w.focused(), None);
        assert!(arrange(&mut w).is_empty());
        w.add_window(WindowId(3));
        w.apply(Command::SetLayout(LayoutKind::Monocle));
        assert!(w.switch_to(Previous));
        assert_eq!(w.windows(), vec![WindowId(1), WindowId(2)]);
        assert_eq!(w.focused(), Some(WindowId(2)));
        assert_eq!(w.get(1, "").unwrap().kind(), LayoutKind::Monocle);
        assert_eq!(w.get(2, "").unwrap().kind(), LayoutKind::Scrolling);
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

    #[test]
    fn every_screen_has_its_own_layout_and_all_switch_together() {
        let mut w = ws(2);
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(w.focused_screen(), "eDP-1");
        w.add_window(WindowId(1));
        assert!(w.focus_screen("HDMI-A-1"));
        assert_eq!(w.focused(), None);
        w.add_window(WindowId(2));
        w.apply(Command::SetLayout(LayoutKind::Master));
        assert_eq!(w.get(0, "eDP-1").unwrap().kind(), LayoutKind::Scrolling);
        assert_eq!(w.screen_of(WindowId(2)), Some("HDMI-A-1"));
        let right = Rect::new(800.0, 0.0, 800.0, 600.0);
        let p = w.arrange(&[("eDP-1", AREA), ("HDMI-A-1", right)]);
        assert_eq!(p.len(), 2);
        assert!(p.iter().any(|p| p.id == WindowId(2) && p.rect.x >= 800.0));
        assert!(w.switch_to(Next));
        assert!(
            w.arrange(&[("eDP-1", AREA), ("HDMI-A-1", right)])
                .is_empty()
        );
        assert!(w.focus_window(WindowId(1)));
        assert_eq!((w.active(), w.focused_screen()), (0, "eDP-1"));
        assert!(w.move_focused_to_screen("HDMI-A-1"));
        assert_eq!(w.focused_screen(), "HDMI-A-1");
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert_eq!(w.windows(), vec![WindowId(2), WindowId(1)]);
        assert!(!w.focus_screen("DP-9"));
    }

    #[test]
    fn windows_move_between_desks_and_desks_go_away() {
        let mut w = ws(4);
        w.add_window(WindowId(1));
        w.add_window(WindowId(2));
        assert!(w.move_window_to_desk(WindowId(2), 2));
        assert_eq!(w.workspace_of(WindowId(2)), Some(2));
        assert_eq!(w.focused(), Some(WindowId(1)));
        assert!(!w.move_window_to_desk(WindowId(2), 9));
        w.switch_to(Index(3));
        assert!(w.remove_desk(2));
        assert_eq!(w.count(), 3);
        assert_eq!(w.workspace_of(WindowId(2)), Some(1));
        assert_eq!(w.active(), 2);
        assert!(w.remove_desk(0));
        assert_eq!(w.workspace_of(WindowId(1)), Some(0));
        assert_eq!(w.workspace_of(WindowId(2)), Some(0));
        w.remove_desk(0);
        assert!(!w.remove_desk(0));
        assert_eq!(w.count(), 1);
        assert_eq!(w.windows().len(), 2);
    }

    #[test]
    fn windows_come_back_when_their_screen_does() {
        let mut w = ws(2);
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        w.add_window(WindowId(1));
        w.focus_screen("HDMI-A-1");
        w.add_window(WindowId(2));
        w.move_focused_to(Next);
        w.add_window(WindowId(3));
        w.set_screens(&["eDP-1"]);
        assert_eq!(w.focused_screen(), "eDP-1");
        assert_eq!(w.screen_of(WindowId(2)), Some("eDP-1"));
        assert_eq!(w.workspace_of(WindowId(2)), Some(1));
        assert_eq!(w.windows(), vec![WindowId(1), WindowId(3)]);
        w.set_screens(&[]);
        assert_eq!(w.screens(), vec!["eDP-1"]);
        w.set_screens(&["eDP-1", "HDMI-A-1"]);
        assert_eq!(w.screen_of(WindowId(2)), Some("HDMI-A-1"));
        assert_eq!(w.screen_of(WindowId(3)), Some("HDMI-A-1"));
        assert_eq!(w.workspace_of(WindowId(2)), Some(1));
        assert_eq!(w.screen_of(WindowId(1)), Some("eDP-1"));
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
        Screens(u8),
        FocusScreen(usize),
        MoveToScreen(usize),
        RemoveDesk(usize),
        MoveToDesk(usize, usize),
    }

    const NAMES: [&str; 3] = ["eDP-1", "HDMI-A-1", "DP-1"];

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
            1 => (0u8..8).prop_map(Op::Screens),
            1 => (0usize..3).prop_map(Op::FocusScreen),
            1 => (0usize..3).prop_map(Op::MoveToScreen),
            1 => (0usize..4).prop_map(Op::RemoveDesk),
            1 => (any::<usize>(), 0usize..4).prop_map(|(a, b)| Op::MoveToDesk(a, b)),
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
                    Op::Screens(mask) => {
                        let names: Vec<&str> = (0..3).filter(|i| mask & (1 << i) != 0).map(|i| NAMES[i]).collect();
                        w.set_screens(&names);
                    }
                    Op::FocusScreen(i) => {
                        w.focus_screen(NAMES[i]);
                    }
                    Op::MoveToScreen(i) => {
                        let before = w.focused();
                        if w.move_focused_to_screen(NAMES[i]) {
                            prop_assert_eq!(w.screen_of(before.unwrap()), Some(NAMES[i]));
                            prop_assert_eq!(w.focused(), before);
                        }
                    }
                    Op::RemoveDesk(d) => {
                        w.remove_desk(d);
                    }
                    Op::MoveToDesk(i, d) if !live.is_empty() => {
                        let id = live[i % live.len()];
                        if w.move_window_to_desk(id, d) {
                            prop_assert_eq!(w.workspace_of(id), Some(d));
                        }
                    }
                    _ => {}
                }
                prop_assert!(w.active() < w.count());
                let screens: Vec<String> = w.screens().iter().map(|s| s.to_string()).collect();
                prop_assert!(screens.iter().any(|s| s == w.focused_screen()));
                let mut all = Vec::new();
                for d in 0..w.count() {
                    for s in &screens {
                        for id in w.get(d, s).unwrap().windows() {
                            prop_assert_eq!(w.workspace_of(id), Some(d));
                            prop_assert_eq!(w.screen_of(id), Some(s.as_str()));
                            all.push(id);
                        }
                    }
                }
                all.sort();
                let mut want = live.clone();
                want.sort();
                prop_assert_eq!(all, want);
                prop_assert_eq!(w.focused().is_some(), !w.current().windows().is_empty());
                if let Some(f) = w.focused() {
                    let areas: Vec<(&str, Rect)> = screens
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.as_str(), Rect::new(i as f64 * 900.0, 0.0, 900.0, 700.0)))
                        .collect();
                    let p = w.arrange(&areas);
                    prop_assert!(p.iter().any(|p| p.id == f && p.visible));
                }
            }
        }
    }
}
