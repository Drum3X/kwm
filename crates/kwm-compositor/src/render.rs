use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, Offscreen, Renderer, Texture, TextureMapping,
            damage::OutputDamageTracker, element::surface::WaylandSurfaceRenderElement,
        },
    },
    desktop::{Space, Window, space::render_output},
    output::Output,
    utils::{Rectangle, Size},
};

use crate::{
    backend::{Backend, winit::CLEAR_COLOR},
    state::State,
};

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
    Window: smithay::backend::renderer::element::AsRenderElements<
            R,
            RenderElement = WaylandSurfaceRenderElement<R>,
        >,
{
    let mode = output
        .current_mode()
        .ok_or_else(|| anyhow!("output has no mode"))?;
    let size: Size<i32, smithay::utils::Buffer> = (mode.size.w, mode.size.h).into();
    let mut buffer = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .context("creating the offscreen buffer")?;
    let mut framebuffer = renderer.bind(&mut buffer).context("binding the buffer")?;
    let mut tracker = OutputDamageTracker::new(mode.size, 1.0, smithay::utils::Transform::Normal);
    render_output::<_, WaylandSurfaceRenderElement<R>, _, _>(
        output,
        renderer,
        &mut framebuffer,
        1.0,
        0,
        [space],
        &[],
        &mut tracker,
        CLEAR_COLOR,
    )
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
