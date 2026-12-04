//! Layout engine: pure geometry, no Wayland.
//!
//! A layout keeps the windows of one workspace and turns them into rectangles for a given
//! working area. The compositor only maps windows to [`WindowId`]s and applies the result.

pub mod dwindle;
mod geometry;
pub mod master;
pub mod monocle;
pub mod scrolling;
pub mod strip;
pub mod workspace;
pub mod workspaces;

pub use dwindle::Dwindle;
pub use geometry::{Rect, Width};
pub use master::Master;
pub use monocle::Monocle;
pub use scrolling::Scrolling;
pub use strip::Strip;
pub use workspace::{Floater, LayoutKind, Taken, Tiling, Workspace};
pub use workspaces::{WorkspaceTarget, Workspaces};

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
    /// Master layout: moves the focused window to the front, or the second one to the front
    /// when the focused window already is first.
    Promote,
    /// Master layout: changes how many windows share the master area.
    AdjustMasterCount(i32),
    SetLayout(LayoutKind),
    /// Steps through the layouts in a fixed order; negative goes backwards.
    CycleLayout(isize),
    /// Dwindle layout: turns the split the focused window sits in by 90 degrees.
    ToggleSplit,
    FocusWorkspace(WorkspaceTarget),
    /// Sends the focused window to another workspace without following it.
    MoveToWorkspace(WorkspaceTarget),
    /// Moves the focused window between the tiled layout and the floating layer.
    ToggleFloating,
    /// Moves focus between the floating layer and the tiled layout.
    SwitchFocusFloating,
    /// Takes back the last change to the workspace's arrangement.
    Undo,
    /// Applies again a change taken back with [`Command::Undo`].
    Redo,
    /// Grows the focused window by this many logical pixels in each direction (negative
    /// shrinks), as far as the layout lets it. Mouse resizing sends this.
    /// `from_top` says the window is held by its top edge; layouts that move an edge shared
    /// with a neighbour use it to pick the neighbour above rather than below.
    Resize {
        dx: f64,
        dy: f64,
        from_top: bool,
    },
    /// Gives the focused window this much more of its column's height, as a share of it
    /// (scrolling layout; in strip, of its row's width).
    AdjustHeight(f64),
    /// Makes the windows of the focused column share its height equally again.
    ResetHeight,
    /// Widens the focused column to fill the space the other visible columns leave.
    ExpandColumn,
    /// Centres the columns that are fully in view.
    CenterVisible,
    /// Moves the focused column to the start or the end of the strip.
    MoveFirst,
    MoveLast,
    /// A touchpad gesture scrolls the view by this many logical pixels (scrolling layout).
    ScrollView(f64),
    /// The gesture ended, moving this many pixels per second; the view settles on a column.
    EndScrollView(f64),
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
    /// Share of the working area the master column takes.
    pub master_ratio: f64,
    pub master_count: usize,
    /// Scrolling layout: when the view centres the focused column, as in niri.
    pub center_focused_column: CenterColumn,
    /// Scrolling layout: a lone column is always centred.
    pub always_center_single_column: bool,
    /// Panels on an edge of the screen keep windows out of their space even when they do
    /// not reserve it themselves (Plasma's "windows can cover" panels).
    pub avoid_panels: bool,
}

/// When the scrolling layout centres the focused column (niri's `center-focused-column`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CenterColumn {
    /// Only scroll as far as needed to show it.
    #[default]
    Never,
    Always,
    /// Centre it when it does not fit on screen together with the column focused before.
    OnOverflow,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            gap: 8.0,
            outer_gap: 8.0,
            preset_widths: vec![1.0 / 3.0, 0.5, 2.0 / 3.0],
            default_width: 0.5,
            master_ratio: 0.55,
            master_count: 1,
            center_focused_column: CenterColumn::Never,
            always_center_single_column: false,
            avoid_panels: true,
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

pub(crate) fn rank(order: &[WindowId]) -> impl Fn(&WindowId) -> usize + '_ {
    move |id| order.iter().position(|w| w == id).unwrap_or(usize::MAX)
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
    /// Puts the windows in the order of `order` (which holds the same windows) while keeping
    /// focus and any grouping the layout has, such as columns.
    fn reorder(&mut self, order: &[WindowId]);
    /// Swaps the places of two windows and focuses `a`. Returns false when either is missing.
    fn swap_windows(&mut self, a: WindowId, b: WindowId) -> bool;
    /// A mouse resize has ended. Scrolling layouts keep the view still while one goes on, as
    /// niri does, and bring the window into view afterwards.
    fn end_resize(&mut self) {}
}

/// Swaps two windows in a list; false when either is missing or they are the same.
pub(crate) fn swap_in(list: &mut [WindowId], a: WindowId, b: WindowId) -> bool {
    match (
        list.iter().position(|w| *w == a),
        list.iter().position(|w| *w == b),
    ) {
        (Some(i), Some(j)) if i != j => {
            list.swap(i, j);
            true
        }
        _ => false,
    }
}
