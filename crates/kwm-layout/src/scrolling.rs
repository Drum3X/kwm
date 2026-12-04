//! Scrollable tiling: an endless horizontal strip of columns, each holding one or more
//! windows stacked vertically. The working area is a viewport onto the strip.

use crate::{CenterColumn, Command, Direction, Layout, Placement, Rect, Settings, Width, WindowId};

const MIN_PROPORTION: f64 = 0.05;
/// Smallest window height inside a column, in logical pixels.
const MIN_HEIGHT: f64 = 50.0;

#[derive(Debug, Clone)]
struct Column {
    windows: Vec<WindowId>,
    active: usize,
    width: Width,
    full_width: bool,
    preset: Option<usize>,
}

impl Column {
    fn new(id: WindowId, width: f64) -> Self {
        Self {
            windows: vec![id],
            active: 0,
            width: Width::Proportion(width),
            full_width: false,
            preset: None,
        }
    }

    fn active_window(&self) -> WindowId {
        self.windows[self.active]
    }
}

#[derive(Debug, Clone)]
pub struct Scrolling {
    columns: Vec<Column>,
    active: usize,
    /// Strip x coordinate shown at the left edge of the working area (inside the outer gap).
    view_offset: f64,
    /// While a column is resized with the mouse: the column and where its left edge sits on
    /// screen. The view keeps it there until the resize ends, as in niri.
    pin: Option<(usize, f64)>,
    /// While a touchpad gesture scrolls the view: where it has taken it.
    gesture: Option<f64>,
    /// The column the view was last placed for, to know where focus came from.
    last_active: Option<usize>,
    /// The view was centred on purpose (center-focused) and may show space past an end.
    free_view: bool,
    /// The column just opened right of the focused one, and the view before it opened: if
    /// it closes before focus moves elsewhere, focus and view go back (as in niri).
    prev_on_removal: Option<(usize, f64)>,
    settings: Settings,
    /// Usable width from the last `arrange`, used to turn fixed widths into proportions.
    last_usable_width: f64,
    /// Usable height from the last `arrange`.
    last_height: f64,
    /// Each window's share of its column's height; 1 when not set (equal shares).
    heights: std::collections::HashMap<WindowId, f64>,
}

impl Scrolling {
    pub fn new(settings: Settings) -> Self {
        Self {
            columns: Vec::new(),
            active: 0,
            view_offset: 0.0,
            pin: None,
            gesture: None,
            last_active: None,
            free_view: false,
            prev_on_removal: None,
            settings,
            last_usable_width: 0.0,
            last_height: 0.0,
            heights: std::collections::HashMap::new(),
        }
    }

    pub fn view_offset(&self) -> f64 {
        self.view_offset
    }

    pub fn column_count(&self) -> usize {
        self.columns.len()
    }

    fn find(&self, id: WindowId) -> Option<(usize, usize)> {
        self.columns
            .iter()
            .enumerate()
            .find_map(|(c, col)| col.windows.iter().position(|w| *w == id).map(|i| (c, i)))
    }

    fn column_width(&self, col: &Column, usable: f64) -> f64 {
        let gap = self.settings.gap;
        let w = if col.full_width {
            usable
        } else {
            match col.width {
                Width::Proportion(p) => p * (usable + gap) - gap,
                Width::Fixed(f) => f.min(usable),
            }
        };
        w.max(1.0)
    }

    fn column_xs(&self, usable: f64) -> Vec<(f64, f64)> {
        let mut x = 0.0;
        self.columns
            .iter()
            .map(|col| {
                let w = self.column_width(col, usable);
                let r = (x, w);
                x += w + self.settings.gap;
                r
            })
            .collect()
    }

    /// Where the view goes to show the active column, as niri computes it.
    fn update_view(&mut self, usable: f64) {
        if self.columns.is_empty() {
            self.view_offset = 0.0;
            self.last_active = None;
            return;
        }
        let xs = self.column_xs(usable);
        if let Some(v) = self.gesture {
            let (lo, hi) = Self::scroll_range(&xs, usable);
            self.view_offset = v.clamp(lo, hi);
            return;
        }
        if let Some((i, kept)) = self.pin
            && let Some(&(cx, cw)) = xs.get(i)
        {
            let pinned = cx - kept;
            self.view_offset = pinned.max(cx - usable + 1.0).min(cx + cw - 1.0);
            return;
        }
        let prev = self.last_active.replace(self.active);
        let (cx, cw) = xs[self.active];
        let view = self.view_offset;
        let mut free = self.free_view || self.centering();
        self.view_offset = if self.centering() {
            centered(usable, cx, cw)
        } else {
            match (self.settings.center_focused_column, prev) {
                (CenterColumn::OnOverflow, Some(prev)) if prev != self.active => {
                    let n = xs.len();
                    let source = if prev > self.active {
                        (self.active + 1).min(n - 1)
                    } else {
                        self.active.saturating_sub(1)
                    };
                    let (sx, sw) = xs[source];
                    let together = if sx < cx { cx - sx + cw } else { sx - cx + sw };
                    // The working area here already leaves out the outer gaps niri adds.
                    if together <= usable {
                        fit(view, usable, cx, cw)
                    } else {
                        free = true;
                        centered(usable, cx, cw)
                    }
                }
                _ => fit(view, usable, cx, cw),
            }
        };
        if !free {
            // No empty space past either end of the strip, as after a column closes or shrinks.
            let total = xs.last().map_or(0.0, |(x, w)| x + w);
            let max = (total - usable).max(0.0);
            let settled = self.view_offset.min(max).max(0.0);
            if cx >= settled && cx + cw <= settled + usable {
                self.view_offset = settled;
            }
        }
    }

    /// Whether the view always centres the active column.
    fn centering(&self) -> bool {
        self.settings.center_focused_column == CenterColumn::Always
            || (self.settings.always_center_single_column && self.columns.len() <= 1)
    }

    /// How far a gesture may scroll the view: a little past either end.
    fn scroll_range(xs: &[(f64, f64)], usable: f64) -> (f64, f64) {
        let total = xs.last().map_or(0.0, |(x, w)| x + w);
        let slack = usable * 0.25;
        (-slack, (total - usable).max(0.0) + slack)
    }

    /// Ends a gesture as niri does: the view settles on the snapping point (a column's left
    /// edge, right edge or centre) nearest to where the swipe's speed (`velocity`, pixels per
    /// second) would carry it, not past the first or last column unless released beyond
    /// them, and the column furthest in the swipe's direction that is fully in view gets the
    /// focus.
    fn end_scroll(&mut self, velocity: f64) -> bool {
        let Some(current) = self.gesture.take() else {
            return false;
        };
        let usable = self.last_usable_width;
        let xs = self.column_xs(usable);
        if xs.is_empty() {
            return true;
        }
        let target = current + velocity * PROJECTION;
        let centering = self.centering();
        let mut snaps: Vec<(f64, usize)> = Vec::new();
        for (i, &(cx, cw)) in xs.iter().enumerate() {
            snaps.push((centered(usable, cx, cw), i));
            if !centering {
                snaps.push((cx, i));
                snaps.push((cx + cw - usable, i));
            }
        }
        if !centering {
            let (mut left, mut right) = (xs[0].0, {
                let (x, w) = xs[xs.len() - 1];
                x + w - usable
            });
            if left > right {
                std::mem::swap(&mut left, &mut right);
            }
            snaps.retain(|(v, _)| {
                (current < left || left <= *v) && (right < current || *v <= right)
            });
        }
        let Some(&(view, mut col)) = snaps
            .iter()
            .min_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()))
        else {
            return true;
        };
        if !centering {
            if target >= current {
                for (i, &(cx, cw)) in xs.iter().enumerate().skip(col + 1) {
                    if cx + cw > view + usable {
                        break;
                    }
                    col = i;
                }
            } else {
                for (i, &(cx, _)) in xs.iter().enumerate().take(col).rev() {
                    if cx < view {
                        break;
                    }
                    col = i;
                }
            }
        }
        self.active = col;
        self.last_active = Some(col);
        self.view_offset = view;
        true
    }

    fn height_share(&self, id: WindowId) -> f64 {
        self.heights.get(&id).copied().unwrap_or(1.0)
    }

    /// Pixel heights of the windows of column `c`.
    fn window_heights(&self, c: usize, height: f64) -> Vec<f64> {
        let col = &self.columns[c];
        let n = col.windows.len() as f64;
        let avail = (height - (n - 1.0) * self.settings.gap).max(n);
        let total: f64 = col.windows.iter().map(|w| self.height_share(*w)).sum();
        col.windows
            .iter()
            .map(|w| (self.height_share(*w) / total * avail).max(1.0))
            .collect()
    }

    /// Moves the edge the focused window shares with the one above (`from_top`) or below by
    /// `dy` pixels, as mouse resizing does.
    fn resize_height(&mut self, dy: f64, from_top: bool) -> bool {
        let c = self.active;
        let a = self.columns[c].active;
        let n = self.columns[c].windows.len();
        let b = if from_top {
            a.checked_sub(1)
        } else {
            Some(a + 1)
        };
        let Some(b) = b.filter(|b| *b < n) else {
            return false;
        };
        let hs = self.window_heights(c, self.last_height);
        let pair = hs[a] + hs[b];
        let ha = (hs[a] + dy).clamp(
            MIN_HEIGHT.min(pair / 2.0),
            (pair - MIN_HEIGHT).max(pair / 2.0),
        );
        if (ha - hs[a]).abs() < 1e-9 {
            return false;
        }
        self.set_heights(c, |i, h| match i {
            i if i == a => ha,
            i if i == b => pair - ha,
            _ => h,
        })
    }

    /// Gives the focused window `delta` more of its column's height (a share of it); the
    /// others share the rest as before.
    fn adjust_height(&mut self, delta: f64) -> bool {
        let c = self.active;
        let a = self.columns[c].active;
        let n = self.columns[c].windows.len();
        if n < 2 || self.last_height <= 0.0 {
            return false;
        }
        let hs = self.window_heights(c, self.last_height);
        let avail: f64 = hs.iter().sum();
        let others = avail - hs[a];
        let ha = (hs[a] + delta * avail).clamp(MIN_HEIGHT, avail - (n - 1) as f64 * MIN_HEIGHT);
        if (ha - hs[a]).abs() < 1e-9 || others <= 0.0 {
            return false;
        }
        let k = (avail - ha) / others;
        self.set_heights(c, |i, h| if i == a { ha } else { h * k })
    }

    fn set_heights(&mut self, c: usize, f: impl Fn(usize, f64) -> f64) -> bool {
        let hs = self.window_heights(c, self.last_height);
        let total: f64 = hs.iter().sum();
        let n = hs.len() as f64;
        for (i, id) in self.columns[c].windows.clone().into_iter().enumerate() {
            self.heights.insert(id, f(i, hs[i]) / total * n);
        }
        true
    }

    /// Indices of the columns fully in view.
    fn visible_columns(&self, xs: &[(f64, f64)], usable: f64) -> Vec<usize> {
        let v = self.view_offset;
        (0..xs.len())
            .filter(|i| xs[*i].0 >= v - 0.5 && xs[*i].0 + xs[*i].1 <= v + usable + 0.5)
            .collect()
    }

    fn current_proportion(&self, col: &Column) -> f64 {
        if col.full_width {
            return 1.0;
        }
        match col.width {
            Width::Proportion(p) => p,
            Width::Fixed(f) if self.last_usable_width > 0.0 => {
                (f + self.settings.gap) / (self.last_usable_width + self.settings.gap)
            }
            Width::Fixed(_) => self.settings.default_width,
        }
    }

    fn consume_or_expel(&mut self, dir: Direction) -> bool {
        let step: isize = match dir {
            Direction::Left => -1,
            Direction::Right => 1,
            _ => return false,
        };
        let ci = self.active;
        if self.columns[ci].windows.len() > 1 {
            let col = &mut self.columns[ci];
            let id = col.windows.remove(col.active);
            col.active = col.active.min(col.windows.len() - 1);
            let width = self.settings.default_width;
            let at = if step < 0 { ci } else { ci + 1 };
            self.columns.insert(at, Column::new(id, width));
            self.active = at;
            return true;
        }
        let target = ci as isize + step;
        if target < 0 || target as usize >= self.columns.len() {
            return false;
        }
        let target = target as usize;
        let col = self.columns.remove(ci);
        let id = col.windows[0];
        let target = if target > ci { target - 1 } else { target };
        let dest = &mut self.columns[target];
        dest.windows.push(id);
        dest.active = dest.windows.len() - 1;
        self.active = target;
        true
    }
}

/// Seconds of its speed a released swipe carries on for: niri's touchpad deceleration of 0.997
/// per millisecond, -1 / (1000 ln 0.997).
const PROJECTION: f64 = 0.3328;

/// The view that shows a column of width `cw` at `cx`, moving as little as possible from `view`
/// (niri's `compute_new_view_offset`): unchanged when it is fully visible, otherwise aligned to
/// whichever edge is nearer. A column wider than the view is left-aligned.
fn fit(view: f64, usable: f64, cx: f64, cw: f64) -> f64 {
    if cw >= usable {
        return cx;
    }
    if cx >= view && cx + cw <= view + usable {
        return view;
    }
    let to_left = (view - cx).abs();
    let to_right = (view + usable - (cx + cw)).abs();
    if to_left <= to_right {
        cx
    } else {
        cx + cw - usable
    }
}

/// The view with the column centred; a column wider than the view is left-aligned.
fn centered(usable: f64, cx: f64, cw: f64) -> f64 {
    if cw >= usable {
        cx
    } else {
        cx - (usable - cw) / 2.0
    }
}

impl Layout for Scrolling {
    fn add_window(&mut self, id: WindowId) {
        self.pin = None;
        let col = Column::new(id, self.settings.default_width);
        if self.columns.is_empty() {
            self.columns.push(col);
            self.active = 0;
        } else {
            self.active += 1;
            self.columns.insert(self.active, col);
            self.prev_on_removal = Some((self.active, self.view_offset));
        }
    }

    fn remove_window(&mut self, id: WindowId) -> bool {
        self.pin = None;
        self.free_view = false;
        let Some((c, i)) = self.find(id) else {
            return false;
        };
        self.heights.remove(&id);
        let usable = self.last_usable_width;
        let removed_width = self.column_width(&self.columns[c], usable) + self.settings.gap;
        let col = &mut self.columns[c];
        col.windows.remove(i);
        if col.windows.is_empty() {
            self.columns.remove(c);
            let restore = self.prev_on_removal.take();
            if c < self.active {
                // The focused column keeps its place on screen.
                self.active -= 1;
                self.view_offset -= removed_width;
                self.last_active = Some(self.active);
            } else if c == self.active {
                match restore {
                    Some((opened, view)) if opened == c && c > 0 => {
                        self.active = c - 1;
                        self.view_offset = view;
                        self.last_active = Some(self.active);
                    }
                    // The next column slides into its place and gets the focus.
                    _ => self.active = c.min(self.columns.len().saturating_sub(1)),
                }
            }
            self.active = self.active.min(self.columns.len().saturating_sub(1));
        } else if i < col.active || col.active >= col.windows.len() {
            col.active = col.active.saturating_sub(1);
        }
        true
    }

    fn focused(&self) -> Option<WindowId> {
        self.columns.get(self.active).map(Column::active_window)
    }

    fn focus_window(&mut self, id: WindowId) -> bool {
        self.pin = None;
        let Some((c, i)) = self.find(id) else {
            return false;
        };
        if c != self.active {
            self.prev_on_removal = None;
        }
        self.active = c;
        self.columns[c].active = i;
        true
    }

    fn windows(&self) -> Vec<WindowId> {
        self.columns
            .iter()
            .flat_map(|c| c.windows.iter().copied())
            .collect()
    }

    fn apply(&mut self, cmd: Command) -> bool {
        if self.columns.is_empty() {
            return false;
        }
        let n = self.columns.len();
        match cmd {
            Command::ScrollView(dx) => {
                self.pin = None;
                let usable = self.last_usable_width;
                let (lo, hi) = Self::scroll_range(&self.column_xs(usable), usable);
                let v = self.gesture.unwrap_or(self.view_offset) + dx;
                self.gesture = Some(v.clamp(lo, hi));
                return true;
            }
            Command::EndScrollView(velocity) => {
                self.prev_on_removal = None;
                return self.end_scroll(velocity);
            }
            _ => self.gesture = None,
        }
        if let Command::Resize { dx, dy, from_top } = cmd {
            let usable = self.last_usable_width;
            let mut changed = dy != 0.0 && self.resize_height(dy, from_top);
            if dx != 0.0 && usable > 0.0 {
                let (cx, _) = self.column_xs(usable)[self.active];
                let kept = cx - self.view_offset;
                changed |= self.apply(Command::AdjustWidth(dx / (usable + self.settings.gap)));
                self.pin = Some((self.active, kept));
            }
            return changed;
        }
        self.pin = None;
        self.prev_on_removal = None;
        self.free_view = matches!(cmd, Command::CenterFocused);
        match cmd {
            Command::Focus(Direction::Left) if self.active > 0 => self.active -= 1,
            Command::Focus(Direction::Right) if self.active + 1 < n => self.active += 1,
            Command::Focus(Direction::Up) => {
                let col = &mut self.columns[self.active];
                if col.active == 0 {
                    return false;
                }
                col.active -= 1;
            }
            Command::Focus(Direction::Down) => {
                let col = &mut self.columns[self.active];
                if col.active + 1 >= col.windows.len() {
                    return false;
                }
                col.active += 1;
            }
            Command::Move(Direction::Left) if self.active > 0 => {
                self.columns.swap(self.active, self.active - 1);
                self.active -= 1;
            }
            Command::Move(Direction::Right) if self.active + 1 < n => {
                self.columns.swap(self.active, self.active + 1);
                self.active += 1;
            }
            Command::Move(Direction::Up) => {
                let col = &mut self.columns[self.active];
                if col.active == 0 {
                    return false;
                }
                col.windows.swap(col.active, col.active - 1);
                col.active -= 1;
            }
            Command::Move(Direction::Down) => {
                let col = &mut self.columns[self.active];
                if col.active + 1 >= col.windows.len() {
                    return false;
                }
                col.windows.swap(col.active, col.active + 1);
                col.active += 1;
            }
            Command::ConsumeOrExpel(dir) => return self.consume_or_expel(dir),
            Command::CycleWidth => {
                let presets = self.settings.preset_widths.clone();
                if presets.is_empty() {
                    return false;
                }
                let current = self.current_proportion(&self.columns[self.active]);
                let col = &mut self.columns[self.active];
                let next = match col.preset {
                    Some(i) => (i + 1) % presets.len(),
                    None => presets
                        .iter()
                        .position(|p| *p > current + 1e-6)
                        .unwrap_or(0),
                };
                col.preset = Some(next);
                col.full_width = false;
                col.width = Width::Proportion(presets[next]);
            }
            Command::AdjustWidth(delta) => {
                let current = self.current_proportion(&self.columns[self.active]);
                let col = &mut self.columns[self.active];
                col.width = Width::Proportion((current + delta).clamp(MIN_PROPORTION, 1.0));
                col.full_width = false;
                col.preset = None;
            }
            Command::ToggleFullWidth => {
                let col = &mut self.columns[self.active];
                col.full_width = !col.full_width;
            }
            Command::CenterFocused => {
                let usable = self.last_usable_width;
                if usable <= 0.0 {
                    return false;
                }
                let (cx, cw) = self.column_xs(usable)[self.active];
                self.view_offset = cx - (usable - cw) / 2.0;
            }
            Command::AdjustHeight(delta) => return self.adjust_height(delta),
            Command::ResetHeight => {
                let ids = self.columns[self.active].windows.clone();
                let removed = ids
                    .iter()
                    .filter(|id| self.heights.remove(id).is_some())
                    .count();
                return removed > 0;
            }
            Command::ExpandColumn => {
                let usable = self.last_usable_width;
                let xs = self.column_xs(usable);
                let visible = self.visible_columns(&xs, usable);
                if !visible.contains(&self.active) {
                    return false;
                }
                let gap = self.settings.gap;
                let others: f64 = visible
                    .iter()
                    .filter(|i| **i != self.active)
                    .map(|i| xs[*i].1 + gap)
                    .sum();
                let width = usable - others;
                if (width - xs[self.active].1).abs() < 0.5 {
                    return false;
                }
                let first = visible[0];
                let col = &mut self.columns[self.active];
                col.width =
                    Width::Proportion(((width + gap) / (usable + gap)).clamp(MIN_PROPORTION, 1.0));
                col.full_width = false;
                col.preset = None;
                // The visible columns then fill the view exactly.
                self.view_offset = xs[first].0;
            }
            Command::CenterVisible => {
                let usable = self.last_usable_width;
                let xs = self.column_xs(usable);
                let visible = self.visible_columns(&xs, usable);
                let (Some(first), Some(last)) = (visible.first(), visible.last()) else {
                    return false;
                };
                let left = xs[*first].0;
                let right = xs[*last].0 + xs[*last].1;
                self.view_offset = left - (usable - (right - left)) / 2.0;
                self.free_view = true;
            }
            Command::MoveFirst if self.active > 0 => {
                let col = self.columns.remove(self.active);
                self.columns.insert(0, col);
                self.active = 0;
            }
            Command::MoveLast if self.active + 1 < n => {
                let col = self.columns.remove(self.active);
                self.columns.push(col);
                self.active = n - 1;
            }
            Command::FocusFirst => self.active = 0,
            Command::FocusLast => self.active = n - 1,
            _ => return false,
        }
        true
    }

    fn arrange(&mut self, area: Rect) -> Vec<Placement> {
        let outer = self.settings.outer_gap;
        let gap = self.settings.gap;
        let work = area.shrink(outer);
        self.last_usable_width = work.w;
        self.last_height = work.h;
        self.update_view(work.w);

        let xs = self.column_xs(work.w);
        let mut out = Vec::with_capacity(self.windows().len());
        for (c, (col, (cx, cw))) in self.columns.iter().zip(xs).enumerate() {
            let mut y = work.y;
            for (id, h) in col.windows.iter().zip(self.window_heights(c, work.h)) {
                let rect = Rect::new(work.x + cx - self.view_offset, y, cw, h);
                y += h + gap;
                out.push(Placement {
                    id: *id,
                    rect,
                    visible: rect.intersects(&work),
                });
            }
        }
        out
    }

    fn set_settings(&mut self, settings: Settings) {
        self.settings = settings;
    }

    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool {
        self.pin = None;
        let find = |id: WindowId| {
            self.columns
                .iter()
                .enumerate()
                .find_map(|(ci, c)| c.windows.iter().position(|w| *w == id).map(|wi| (ci, wi)))
        };
        let (Some((ca, wa)), Some((cb, wb))) = (find(a), find(b)) else {
            return false;
        };
        if a == b {
            return false;
        }
        self.columns[ca].windows[wa] = b;
        self.columns[cb].windows[wb] = a;
        let (ha, hb) = (self.heights.remove(&a), self.heights.remove(&b));
        if let Some(h) = ha {
            self.heights.insert(b, h);
        }
        if let Some(h) = hb {
            self.heights.insert(a, h);
        }
        self.focus_window(a)
    }
    fn end_resize(&mut self) {
        self.pin = None;
    }

    fn reorder(&mut self, order: &[WindowId]) {
        self.pin = None;
        let focus = self.focused();
        let rank = crate::rank(order);
        for col in &mut self.columns {
            col.windows.sort_by_key(&rank);
        }
        self.columns
            .sort_by_key(|c| c.windows.iter().map(&rank).min().unwrap_or(usize::MAX));
        if let Some(id) = focus {
            self.focus_window(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const AREA: Rect = Rect::new(0.0, 0.0, 1920.0, 1080.0);

    fn layout() -> Scrolling {
        Scrolling::new(Settings::default())
    }

    fn rect_of(p: &[Placement], id: u64) -> Rect {
        p.iter().find(|p| p.id == WindowId(id)).unwrap().rect
    }

    #[test]
    fn closing_the_last_column_leaves_no_empty_space() {
        let mut l = layout();
        for i in 1..=4 {
            l.add_window(WindowId(i));
        }
        l.arrange(AREA);
        let before = l.view_offset();
        assert!(l.remove_window(WindowId(4)));
        let p = l.arrange(AREA);
        assert!(l.view_offset() < before);
        assert_eq!(rect_of(&p, 3).right(), 1920.0 - 8.0);
        assert_eq!(l.focused(), Some(WindowId(3)));
        // A gesture then starts from where the view is, without a jump.
        let x3 = rect_of(&p, 3).x;
        l.apply(Command::ScrollView(-10.0));
        assert_eq!(rect_of(&l.arrange(AREA), 3).x, x3 + 10.0);
        // Centring on purpose may still show space past the end.
        l.apply(Command::EndScrollView(0.0));
        l.apply(Command::FocusLast);
        l.apply(Command::CenterFocused);
        let p = l.arrange(AREA);
        assert!(rect_of(&p, 3).right() < 1900.0);
    }

    #[test]
    fn a_gesture_scrolls_the_view_and_settles_on_a_column() {
        let mut l = layout();
        for i in 1..=4 {
            l.add_window(WindowId(i));
        }
        l.apply(Command::FocusFirst);
        let x1 = rect_of(&l.arrange(AREA), 1).x;
        assert_eq!(l.view_offset(), 0.0);
        l.apply(Command::ScrollView(300.0));
        assert_eq!(rect_of(&l.arrange(AREA), 1).x, x1 - 300.0);
        assert_eq!(l.focused(), Some(WindowId(1)));
        // It goes only a little past the ends.
        l.apply(Command::ScrollView(-5000.0));
        assert_eq!(rect_of(&l.arrange(AREA), 1).x, 8.0 + 476.0);
        l.apply(Command::ScrollView(5000.0));
        assert!(l.apply(Command::EndScrollView(0.0)));
        assert_eq!(l.focused(), Some(WindowId(4)));
        assert_eq!(rect_of(&l.arrange(AREA), 4).right(), 1912.0);
        assert!(!l.apply(Command::EndScrollView(0.0)));
        // Speed carries it on past the nearest column.
        l.apply(Command::FocusFirst);
        l.arrange(AREA);
        l.apply(Command::ScrollView(100.0));
        l.apply(Command::EndScrollView(1000.0));
        assert_eq!(l.focused(), Some(WindowId(2)));
    }

    #[test]
    fn two_half_columns_fill_the_area() {
        let mut l = layout();
        l.add_window(WindowId(1));
        l.add_window(WindowId(2));
        let p = l.arrange(AREA);
        let a = rect_of(&p, 1);
        let b = rect_of(&p, 2);
        assert_eq!(a.x, 8.0);
        assert_eq!(a.y, 8.0);
        assert_eq!(a.h, 1064.0);
        assert!((b.x - (a.right() + 8.0)).abs() < 1e-9);
        assert!((b.right() - 1912.0).abs() < 1e-9);
        assert!(p.iter().all(|p| p.visible));
    }

    #[test]
    fn new_window_opens_right_of_focus_and_takes_focus() {
        let mut l = layout();
        l.add_window(WindowId(1));
        l.add_window(WindowId(2));
        l.apply(Command::Focus(Direction::Left));
        l.add_window(WindowId(3));
        assert_eq!(l.windows(), vec![WindowId(1), WindowId(3), WindowId(2)]);
        assert_eq!(l.focused(), Some(WindowId(3)));
    }

    #[test]
    fn view_scrolls_to_keep_focus_visible() {
        let mut l = layout();
        for i in 1..=4 {
            l.add_window(WindowId(i));
        }
        let p = l.arrange(AREA);
        let r4 = rect_of(&p, 4);
        assert!(AREA.shrink(8.0).contains_rect(&r4, 1e-6));
        assert!(!p.iter().find(|p| p.id == WindowId(1)).unwrap().visible);

        l.apply(Command::FocusFirst);
        let p = l.arrange(AREA);
        assert_eq!(rect_of(&p, 1).x, 8.0);
    }

    #[test]
    fn closing_a_column_focuses_as_niri_does() {
        let mut l = layout();
        for i in 1..=3 {
            l.add_window(WindowId(i));
        }
        l.arrange(AREA);
        // A column just opened and closed again: focus and view go back to where they were.
        let view = l.view_offset();
        l.add_window(WindowId(4));
        l.arrange(AREA);
        assert!(l.view_offset() > view);
        l.remove_window(WindowId(4));
        assert_eq!(l.focused(), Some(WindowId(3)));
        l.arrange(AREA);
        assert_eq!(l.view_offset(), view);
        // Otherwise the next column slides into its place and gets the focus.
        l.apply(Command::Focus(Direction::Left));
        l.arrange(AREA);
        l.remove_window(WindowId(2));
        assert_eq!(l.focused(), Some(WindowId(3)));
        l.remove_window(WindowId(3));
        assert_eq!(l.focused(), Some(WindowId(1)));
        l.remove_window(WindowId(1));
        assert_eq!(l.focused(), None);
    }

    #[test]
    fn windows_in_a_column_have_their_own_heights() {
        let mut l = layout();
        l.add_window(WindowId(1));
        l.add_window(WindowId(2));
        l.apply(Command::ConsumeOrExpel(Direction::Left));
        l.apply(Command::Focus(Direction::Up));
        let p = l.arrange(AREA);
        let (a, b) = (rect_of(&p, 1), rect_of(&p, 2));
        assert_eq!(a.h, b.h);
        // Dragging the bottom edge of the top window down.
        assert!(l.apply(Command::Resize {
            dx: 0.0,
            dy: 100.0,
            from_top: false
        }));
        let p = l.arrange(AREA);
        assert!((rect_of(&p, 1).h - (a.h + 100.0)).abs() < 1e-6);
        assert!((rect_of(&p, 2).y - (b.y + 100.0)).abs() < 1e-6);
        // No window above the top one.
        assert!(!l.apply(Command::Resize {
            dx: 0.0,
            dy: 50.0,
            from_top: true
        }));
        assert!(l.apply(Command::AdjustHeight(-0.2)));
        let p = l.arrange(AREA);
        let total = rect_of(&p, 1).h + rect_of(&p, 2).h;
        assert!((rect_of(&p, 1).h - (a.h + 100.0 - 0.2 * total)).abs() < 1e-6);
        assert!(l.apply(Command::ResetHeight));
        let p = l.arrange(AREA);
        assert_eq!(rect_of(&p, 1).h, rect_of(&p, 2).h);
        assert!(!l.apply(Command::ResetHeight));
    }

    #[test]
    fn expanding_centring_and_moving_columns() {
        let mut l = layout();
        for i in 1..=3 {
            l.add_window(WindowId(i));
        }
        l.apply(Command::FocusFirst);
        l.apply(Command::AdjustWidth(-0.2));
        l.arrange(AREA);
        // Columns 1 (narrow) and 2 (a half) are in view; 1 grows into the space left.
        assert!(l.apply(Command::ExpandColumn));
        let p = l.arrange(AREA);
        assert_eq!(rect_of(&p, 1).x, 8.0);
        assert!((rect_of(&p, 2).right() - 1912.0).abs() < 1e-6);
        assert!(!l.apply(Command::ExpandColumn));
        l.apply(Command::AdjustWidth(-0.2));
        l.arrange(AREA);
        assert!(l.apply(Command::CenterVisible));
        let p = l.arrange(AREA);
        let (a, b) = (rect_of(&p, 1), rect_of(&p, 2));
        assert!(
            ((a.x - 8.0) - (1912.0 - b.right())).abs() < 1e-6,
            "{a:?} {b:?}"
        );
        assert!(l.apply(Command::MoveLast));
        assert_eq!(l.windows(), vec![WindowId(2), WindowId(3), WindowId(1)]);
        assert_eq!(l.focused(), Some(WindowId(1)));
        assert!(!l.apply(Command::MoveLast));
        assert!(l.apply(Command::MoveFirst));
        assert_eq!(l.windows(), vec![WindowId(1), WindowId(2), WindowId(3)]);
    }

    #[test]
    fn closing_a_column_on_the_left_keeps_the_focused_one_in_place() {
        let mut l = layout();
        for i in 1..=4 {
            l.add_window(WindowId(i));
        }
        let x = rect_of(&l.arrange(AREA), 4).x;
        l.remove_window(WindowId(2));
        assert_eq!(rect_of(&l.arrange(AREA), 4).x, x);
    }

    #[test]
    fn centring_modes() {
        let mut l = Scrolling::new(Settings {
            center_focused_column: CenterColumn::Always,
            ..Settings::default()
        });
        l.add_window(WindowId(1));
        let r = rect_of(&l.arrange(AREA), 1);
        assert_eq!(r.x - 8.0, 1904.0 - (r.x - 8.0 + r.w));
        let mut l = Scrolling::new(Settings {
            center_focused_column: CenterColumn::OnOverflow,
            preset_widths: vec![0.75],
            ..Settings::default()
        });
        for i in 1..=3 {
            l.add_window(WindowId(i));
        }
        l.apply(Command::FocusFirst);
        l.arrange(AREA);
        // Two half columns fit together: the view only scrolls.
        l.apply(Command::Focus(Direction::Right));
        let r = rect_of(&l.arrange(AREA), 2);
        assert_eq!(r.right(), 1912.0);
        // A wide column does not fit with its neighbour: it is centred.
        l.apply(Command::CycleWidth);
        l.apply(Command::Focus(Direction::Left));
        l.arrange(AREA);
        l.apply(Command::Focus(Direction::Right));
        let r = rect_of(&l.arrange(AREA), 2);
        assert!((r.x - 8.0 - (1904.0 - r.w) / 2.0).abs() < 1e-9, "{r:?}");
    }

    #[test]
    fn consume_and_expel() {
        let mut l = layout();
        l.add_window(WindowId(1));
        l.add_window(WindowId(2));
        assert!(l.apply(Command::ConsumeOrExpel(Direction::Left)));
        assert_eq!(l.column_count(), 1);
        assert_eq!(l.focused(), Some(WindowId(2)));
        let p = l.arrange(AREA);
        let (a, b) = (rect_of(&p, 1), rect_of(&p, 2));
        assert_eq!(a.x, b.x);
        assert!((b.y - (a.bottom() + 8.0)).abs() < 1e-9);

        assert!(l.apply(Command::ConsumeOrExpel(Direction::Right)));
        assert_eq!(l.column_count(), 2);
        assert_eq!(l.windows(), vec![WindowId(1), WindowId(2)]);
        assert_eq!(l.focused(), Some(WindowId(2)));
    }

    #[test]
    fn cycle_width_steps_through_presets() {
        let mut l = layout();
        l.add_window(WindowId(1));
        let usable = 1920.0 - 16.0;
        let width = |l: &mut Scrolling| rect_of(&l.arrange(AREA), 1).w;
        width(&mut l);
        l.apply(Command::CycleWidth);
        assert!((width(&mut l) - ((2.0 / 3.0) * (usable + 8.0) - 8.0)).abs() < 1e-6);
        l.apply(Command::CycleWidth);
        assert!((width(&mut l) - ((1.0 / 3.0) * (usable + 8.0) - 8.0)).abs() < 1e-6);
        l.apply(Command::ToggleFullWidth);
        assert!((width(&mut l) - usable).abs() < 1e-6);
    }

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
        let cmd = prop_oneof![
            dir.clone().prop_map(Command::Focus),
            dir.clone().prop_map(Command::Move),
            dir.prop_map(Command::ConsumeOrExpel),
            Just(Command::CycleWidth),
            (-0.5f64..0.5).prop_map(Command::AdjustWidth),
            Just(Command::ToggleFullWidth),
            Just(Command::CenterFocused),
            Just(Command::FocusFirst),
            Just(Command::FocusLast),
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
        fn invariants_hold(ops in prop::collection::vec(op(), 0..80), w in 400.0f64..4000.0, h in 300.0f64..2500.0) {
            let area = Rect::new(13.0, 27.0, w, h);
            let mut l = layout();
            let mut live: Vec<WindowId> = Vec::new();
            let mut next = 1;
            for op in ops {
                match op {
                    Op::Add => {
                        l.add_window(WindowId(next));
                        live.push(WindowId(next));
                        next += 1;
                    }
                    Op::Remove(i) if !live.is_empty() => {
                        let id = live.remove(i % live.len());
                        prop_assert!(l.remove_window(id));
                    }
                    Op::Focus(i) if !live.is_empty() => {
                        prop_assert!(l.focus_window(live[i % live.len()]));
                    }
                    Op::Cmd(c) => {
                        l.apply(c);
                    }
                    _ => {}
                }
                let placements = l.arrange(area);

                let mut got: Vec<_> = placements.iter().map(|p| p.id).collect();
                got.sort();
                let mut want = live.clone();
                want.sort();
                prop_assert_eq!(got, want);

                prop_assert_eq!(l.focused().is_some(), !live.is_empty());

                for (i, a) in placements.iter().enumerate() {
                    prop_assert!(a.rect.w >= 1.0 && a.rect.h >= 1.0);
                    for b in &placements[i + 1..] {
                        prop_assert!(!a.rect.intersects(&b.rect), "{:?} overlaps {:?}", a, b);
                    }
                }

                if let Some(f) = l.focused() {
                    let r = placements.iter().find(|p| p.id == f).unwrap().rect;
                    let work = area.shrink(8.0);
                    prop_assert!(r.x >= work.x - 1e-6, "focused window starts left of the view");
                    if r.w <= work.w + 1e-6 {
                        prop_assert!(work.contains_rect(&r, 1e-6), "focused window not fully visible");
                    }
                }
            }
        }
    }
}
