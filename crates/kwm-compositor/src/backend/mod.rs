pub mod headless;
pub mod winit;

use smithay::backend::{allocator::dmabuf::Dmabuf, renderer::ImportDma};

pub enum Backend {
    None,
    Winit(Box<winit::WinitData>),
    Headless(headless::HeadlessData),
}

impl Backend {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        match self {
            Backend::Winit(data) => data.backend.renderer().import_dmabuf(dmabuf, None).is_ok(),
            _ => false,
        }
    }
}
