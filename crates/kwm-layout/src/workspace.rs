//! A workspace owns one layout per kind and switches between them while keeping the window
//! order and focus. Windows that share a group in a layout (a column in scrolling, a row in
//! strip) stay together, so there the order is kept as far as the groups allow. A layout
//! left behind keeps its own state (column widths, master ratio) and gets it back when the
//! workspace returns to it.

use std::{fmt, str::FromStr};

use crate::{
    Command, Dwindle, Layout, Master, Monocle, Placement, Rect, Scrolling, Settings, Strip,
    WindowId,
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

    fn build(self, settings: Settings) -> Box<dyn Layout> {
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
    active: Box<dyn Layout>,
    saved: Vec<(LayoutKind, Box<dyn Layout>)>,
    settings: Settings,
}

impl Workspace {
    pub fn new(kind: LayoutKind, settings: Settings) -> Self {
        Self {
            kind,
            active: kind.build(settings.clone()),
            saved: Vec::new(),
            settings,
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
}

impl Layout for Workspace {
    fn add_window(&mut self, id: WindowId) {
        self.active.add_window(id);
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        self.active.remove_window(id)
    }

    fn focused(&self) -> Option<WindowId> {
        self.active.focused()
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        self.active.focus_window(id)
    }

    fn windows(&self) -> Vec<WindowId> {
        self.active.windows()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::SetLayout(kind) => self.set_layout(kind),
            Command::CycleLayout(step) => self.cycle_layout(step),
            _ => self.active.apply(cmd),
        }
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        self.active.arrange(area)
    }

    fn reorder(&mut self, order: &[WindowId]) {
        self.active.reorder(order);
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
        ];
        prop_oneof![
            3 => Just(Op::Add),
            1 => any::<usize>().prop_map(Op::Remove),
            1 => any::<usize>().prop_map(Op::Focus),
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
