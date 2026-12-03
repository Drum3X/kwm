use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, Offscreen, Renderer, Texture, TextureMapping,
            damage::OutputDamageTracker,
            element::{
                Kind,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            },
        },
    },
    desktop::{PopupManager, Space, Window},
    output::Output,
    utils::{Rectangle, Scale, Size},
};

use crate::{
    backend::{Backend, winit::CLEAR_COLOR},
    state::State,
};

/// Everything visible on `output`, front to back. Popups come first so that a menu reaching
/// past its own window is drawn over the neighbouring windows instead of under them.
pub fn output_elements<R>(
    renderer: &mut R,
    space: &Space<Window>,
    output: &Output,
) -> Vec<WaylandSurfaceRenderElement<R>>
where
    R: Renderer + ImportAll,
    R::TextureId: Clone + Texture + 'static,
{
    let output_loc = space
        .output_geometry(output)
        .map(|g| g.loc)
        .unwrap_or_default();
    let scale = Scale::from(output.current_scale().fractional_scale());
    let mut popups = Vec::new();
    let mut windows = Vec::new();
    let stack: Vec<&Window> = space.elements().collect();
    for window in stack.into_iter().rev() {
        let (Some(loc), Some(toplevel)) = (space.element_location(window), window.toplevel())
        else {
            continue;
        };
        let geo = window.geometry();
        let location = (loc - geo.loc - output_loc).to_physical_precise_round(scale);
        let surface = toplevel.wl_surface();
        for (popup, offset) in PopupManager::popups_for_surface(surface) {
            let offset = (geo.loc + offset - popup.geometry().loc).to_physical_precise_round(scale);
            popups.extend(render_elements_from_surface_tree(
                renderer,
                popup.wl_surface(),
                location + offset,
                scale,
                1.0,
                Kind::Unspecified,
            ));
        }
        windows.extend(render_elements_from_surface_tree(
            renderer,
            surface,
            location,
            scale,
            1.0,
            Kind::Unspecified,
        ));
    }
    popups.extend(windows);
    popups
}

impl State {
    pub fn screenshot(&mut self, path: &Path) -> anyhow::Result<()> {
        let (width, height, rgba) = match &mut self.backend {
            Backend::Headless(data) => capture::<
                _,
                smithay::reexports::pixman::Image<'static, 'static>,
            >(&mut data.renderer, &data.output, &self.space)?,
            Backend::Winit(data) => {
                let output = data.output.clone();
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    data.backend.renderer(),
                    &output,
                    &self.space,
                )?
            }
            Backend::None => bail!("no output yet"),
        };
        write_png(path, width, height, &rgba)
    }
}

fn capture<R, T>(
    renderer: &mut R,
    output: &Output,
    space: &Space<Window>,
) -> anyhow::Result<(u32, u32, Vec<u8>)>
where
    R: Renderer + ImportAll + Offscreen<T> + Bind<T> + ExportMem,
    R::TextureId: Clone + Texture + 'static,
    R::Error: Send + Sync + 'static,
{
    let mode = output
        .current_mode()
        .ok_or_else(|| anyhow!("output has no mode"))?;
    let size: Size<i32, smithay::utils::Buffer> = (mode.size.w, mode.size.h).into();
    let mut buffer = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .context("creating the offscreen buffer")?;
    let elements = output_elements(renderer, space, output);
    let mut framebuffer = renderer.bind(&mut buffer).context("binding the buffer")?;
    let mut tracker = OutputDamageTracker::new(mode.size, 1.0, smithay::utils::Transform::Normal);
    tracker
        .render_output(renderer, &mut framebuffer, 0, &elements, CLEAR_COLOR)
        .map_err(|e| anyhow!("rendering: {e:?}"))?;
    let mapping = renderer
        .copy_framebuffer(&framebuffer, Rectangle::from_size(size), Fourcc::Abgr8888)
        .context("reading the buffer")?;
    let flipped =
        mapping.flipped() ^ (output.current_transform() == smithay::utils::Transform::Flipped180);
    let bytes = renderer
        .map_texture(&mapping)
        .context("mapping the buffer")?;
    let (w, h) = (size.w as usize, size.h as usize);
    let mut rgba = bytes.to_vec();
    if flipped {
        let row = w * 4;
        rgba = (0..h)
            .rev()
            .flat_map(|y| bytes[y * row..(y + 1) * row].iter().copied())
            .collect();
    }
    Ok((w as u32, h as u32, rgba))
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<()> {
    let file =
        std::fs::File::create(path).with_context(|| format!("creating {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    Ok(())
}
