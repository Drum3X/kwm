pub mod headless;
pub mod inhibit;
pub mod tty;
pub mod winit;

pub enum Backend {
    None,
    Winit(Box<winit::WinitData>),
    Headless(headless::HeadlessData),
    Tty(Box<tty::TtyData>),
}
