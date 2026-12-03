//! Layout engine: pure geometry, no Wayland.
//!
//! A layout keeps the windows of one workspace and turns them into rectangles for a given
//! working area. The compositor only maps windows to [`WindowId`]s and applies the result.

mod geometry;
pub mod scrolling;

pub use geometry::{Rect, Width};
pub use scrolling::Scrolling;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// Commands from key bindings and IPC. A layout ignores the ones it has no meaning for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Focus(Direction),
    Move(Direction),
    /// Moves the window into the neighbouring column, or out into its own column when it
    /// shares one. Only `Left` and `Right` are meaningful.
    ConsumeOrExpel(Direction),
    CycleWidth,
    /// Changes the focused column's width by a share of the working area.
    AdjustWidth(f64),
    ToggleFullWidth,
    CenterFocused,
    FocusFirst,
    FocusLast,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Gap between windows, in logical pixels.
    pub gap: f64,
    /// Gap between windows and the edge of the working area.
    pub outer_gap: f64,
    /// Widths that [`Command::CycleWidth`] steps through, as shares of the working area.
    pub preset_widths: Vec<f64>,
    pub default_width: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gap: 8.0,
            outer_gap: 8.0,
            preset_widths: vec![1.0 / 3.0, 0.5, 2.0 / 3.0],
            default_width: 0.5,
        }
    }
}

/// Where a window goes. `rect` is in the same coordinates as the working area passed to
/// [`Layout::arrange`]; it can lie partly or fully outside it (scrolled away).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub id: WindowId,
    pub rect: Rect,
    pub visible: bool,
}

pub trait Layout {
    /// Adds a window next to the focused one and focuses it.
    fn add_window(&mut self, id: WindowId);
    /// Returns false when the window is not in this layout.
    fn remove_window(&mut self, id: WindowId) -> bool;
    fn focused(&self) -> Option<WindowId>;
    fn focus_window(&mut self, id: WindowId) -> bool;
    /// All windows in layout order.
    fn windows(&self) -> Vec<WindowId>;
    /// Returns true when the command changed anything.
    fn apply(&mut self, cmd: Command) -> bool;
    fn arrange(&mut self, area: Rect) -> Vec<Placement>;
    fn set_settings(&mut self, settings: Settings);
}
