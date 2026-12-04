use std::path::Path;

use anyhow::{Context, anyhow, bail};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture, TextureMapping,
            damage::OutputDamageTracker,
            element::{
                Kind,
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                render_elements,
                surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
                texture::TextureRenderElement,
                utils::RescaleRenderElement,
            },
        },
    },
    desktop::PopupManager,
    output::Output,
    utils::{Logical, Point, Rectangle, Scale, Size},
};

use crate::{
    anim::{RenderItem, Source},
    backend::{Backend, winit::CLEAR_COLOR},
    state::State,
};

/// A notice banner and its size in physical pixels.
pub type Banner = (MemoryRenderBuffer, (i32, i32));

render_elements! {
    pub OutputElement<R> where R: ImportAll + ImportMem;
    Notice=MemoryRenderBufferRenderElement<R>,
    Window=RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    Snapshot=RescaleRenderElement<TextureRenderElement<<R as smithay::backend::renderer::RendererSuper>::TextureId>>,
    Surface=WaylandSurfaceRenderElement<R>,
}

/// Draws `items` (bottom to top) on an output whose top-left corner is `output_loc`, returning
/// render elements front to back. Each window is scaled from the size of its buffer to the
/// rectangle its animation is at. Popups come first so that a menu reaching past its own
/// window is drawn over the neighbouring windows instead of under them.
pub fn output_elements<R>(
    renderer: &mut R,
    items: &[RenderItem],
    output_loc: Point<i32, Logical>,
    output_scale: f64,
    notice: Option<&Banner>,
    output_width: i32,
    output: Option<&Output>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    use smithay::wayland::shell::wlr_layer::Layer;
    let output_name = output.map(Output::name);
    let output_name = output_name.as_deref();
    let scale = Scale::from(output_scale);
    let mut popups = Vec::new();
    if let Some((buffer, (w, _))) = notice {
        let top = (16.0 * output_scale).round();
        let at =
            Point::<f64, smithay::utils::Physical>::from((((output_width - w) / 2) as f64, top));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            buffer,
            None,
            None,
            None,
            Kind::Unspecified,
        ) {
            Ok(e) => popups.push(OutputElement::Notice(e)),
            Err(e) => tracing::warn!("cannot draw the notice: {e:?}"),
        }
    }
    let mut windows = Vec::new();
    for item in items.iter().rev() {
        if let (Some(only), Some(name)) = (&item.output, output_name)
            && only != name
        {
            continue;
        }
        let [x, y, w, h] = item.rect;
        let at: Point<f64, Logical> = (x - output_loc.x as f64, y - output_loc.y as f64).into();
        let origin = at.to_physical_precise_round(scale);
        let window = match &item.source {
            Source::Window(window) => window,
            Source::Snapshot(snap) => {
                let resize = Scale {
                    x: w / snap.size.w.max(1) as f64,
                    y: h / snap.size.h.max(1) as f64,
                };
                windows.extend(
                    snap.elements(origin.to_f64(), scale, item.alpha)
                        .into_iter()
                        .map(|e| {
                            OutputElement::Snapshot(RescaleRenderElement::from_element(
                                e, origin, resize,
                            ))
                        }),
                );
                continue;
            }
        };
        let Some(toplevel) = window.toplevel() else {
            continue;
        };
        let geo = window.geometry();
        let resize = Scale {
            x: if geo.size.w > 0 {
                w / geo.size.w as f64
            } else {
                1.0
            },
            y: if geo.size.h > 0 {
                h / geo.size.h as f64
            } else {
                1.0
            },
        };
        let location = origin - geo.loc.to_physical_precise_round(scale);
        let surface = toplevel.wl_surface();
        for (popup, offset) in PopupManager::popups_for_surface(surface) {
            let offset = (geo.loc + offset - popup.geometry().loc).to_physical_precise_round(scale);
            popups.extend(
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    popup.wl_surface(),
                    location + offset,
                    scale,
                    item.alpha,
                    Kind::Unspecified,
                )
                .into_iter()
                .map(|e| {
                    OutputElement::Window(RescaleRenderElement::from_element(e, origin, resize))
                }),
            );
        }
        windows.extend(
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                surface,
                location,
                scale,
                item.alpha,
                Kind::Unspecified,
            )
            .into_iter()
            .map(|e| OutputElement::Window(RescaleRenderElement::from_element(e, origin, resize))),
        );
    }
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            &[Layer::Overlay, Layer::Top],
            scale,
        ));
    }
    popups.extend(windows);
    if let Some(output) = output {
        popups.extend(layer_elements(
            renderer,
            output,
            &[Layer::Bottom, Layer::Background],
            scale,
        ));
    }
    popups
}

impl State {
    /// The notice banner, shown on the focused screen.
    pub fn banner(&mut self, output: &Output) -> Option<Banner> {
        if self.space.outputs().count() > 1 && output.name() != self.workspaces.focused_screen() {
            return None;
        }
        let width = output.current_mode()?.size.w;
        self.notice_picture(width, output.current_scale().integer_scale())
    }

    /// Saves screen `output` (the first one by default) as a PNG file.
    pub fn screenshot(&mut self, path: &Path, output: Option<&str>) -> anyhow::Result<()> {
        let output = match output {
            Some(name) => self
                .output_named(name)
                .cloned()
                .ok_or_else(|| anyhow!("no screen named {name}"))?,
            None => self
                .space
                .outputs()
                .next()
                .cloned()
                .ok_or_else(|| anyhow!("no screen"))?,
        };
        let items = self.render_items();
        let banner = self.banner(&output);
        let (width, height, rgba) = match &mut self.backend {
            Backend::Headless(data) => {
                capture::<_, smithay::reexports::pixman::Image<'static, 'static>>(
                    &mut data.renderer,
                    &output,
                    &self.space,
                    &items,
                    banner.as_ref(),
                )?
            }
            Backend::Winit(data) => {
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    data.backend.renderer(),
                    &output,
                    &self.space,
                    &items,
                    banner.as_ref(),
                )?
            }
            Backend::Tty(tty) => {
                let primary = tty.primary;
                let mut renderer = tty
                    .gpus
                    .single_renderer(&primary)
                    .map_err(|e| anyhow!("renderer: {e}"))?;
                capture::<_, smithay::backend::renderer::gles::GlesRenderbuffer>(
                    &mut renderer,
                    &output,
                    &self.space,
                    &items,
                    banner.as_ref(),
                )?
            }
            Backend::None => bail!("no output yet"),
        };
        self.refresh_snapshots();
        write_png(path, width, height, &rgba)
    }
}

fn capture<R, T>(
    renderer: &mut R,
    output: &Output,
    space: &smithay::desktop::Space<smithay::desktop::Window>,
    items: &[RenderItem],
    banner: Option<&Banner>,
) -> anyhow::Result<(u32, u32, Vec<u8>)>
where
    R: Renderer + ImportAll + ImportMem + Offscreen<T> + Bind<T> + ExportMem,
    R::TextureId: Clone + Texture + Send + 'static,
    R::Error: Send + Sync + 'static,
{
    let mode = output
        .current_mode()
        .ok_or_else(|| anyhow!("output has no mode"))?;
    let size: Size<i32, smithay::utils::Buffer> = (mode.size.w, mode.size.h).into();
    let mut buffer = renderer
        .create_buffer(Fourcc::Abgr8888, size)
        .context("creating the offscreen buffer")?;
    let output_loc = space
        .output_geometry(output)
        .map(|g| g.loc)
        .unwrap_or_default();
    let elements = output_elements(
        renderer,
        items,
        output_loc,
        output.current_scale().fractional_scale(),
        banner,
        mode.size.w,
        Some(output),
    );
    let mut framebuffer = renderer.bind(&mut buffer).context("binding the buffer")?;
    let mut tracker = OutputDamageTracker::new(
        mode.size,
        output.current_scale().fractional_scale(),
        smithay::utils::Transform::Normal,
    );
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

/// The pointer at `pos` (logical, relative to the screen's top-left corner), as niri draws
/// it: a client's cursor surface, or a named cursor whose image was picked for the screen's
/// integer scale and is drawn at its buffer scale, so it has the theme size at any scale.
pub fn cursor_elements<R>(
    renderer: &mut R,
    cursor: crate::cursor::RenderCursor,
    pos: Point<f64, Logical>,
    scale: Scale<f64>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    use crate::cursor::RenderCursor;
    match cursor {
        RenderCursor::Hidden => Vec::new(),
        RenderCursor::Surface { hotspot, surface } => {
            let at = (pos - hotspot.to_f64()).to_physical_precise_round(scale);
            render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                renderer,
                &surface,
                at,
                scale,
                1.0,
                Kind::Cursor,
            )
            .into_iter()
            .map(OutputElement::Surface)
            .collect()
        }
        RenderCursor::Named {
            scale: image_scale,
            buffer,
            hotspot,
        } => {
            let hotspot = hotspot.to_logical(image_scale);
            let at: Point<f64, smithay::utils::Physical> =
                (pos - hotspot.to_f64()).to_physical_precise_round(scale);
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                at,
                &buffer,
                None,
                None,
                None,
                Kind::Cursor,
            ) {
                Ok(e) => vec![OutputElement::Notice(e)],
                Err(e) => {
                    tracing::warn!("cannot draw the cursor: {e:?}");
                    Vec::new()
                }
            }
        }
    }
}

/// The layer surfaces of `output` on `layers`, and their popups, front to back.
fn layer_elements<R>(
    renderer: &mut R,
    output: &Output,
    layers: &[smithay::wayland::shell::wlr_layer::Layer],
    scale: Scale<f64>,
) -> Vec<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Clone + Texture + Send + 'static,
{
    let map = smithay::desktop::layer_map_for_output(output);
    let mut out = Vec::new();
    for layer in layers {
        for surface in map.layers_on(*layer).rev() {
            let Some(geo) = map.layer_geometry(surface) else {
                continue;
            };
            let at = geo.loc.to_physical_precise_round(scale);
            let wl = surface.wl_surface();
            for (popup, offset) in PopupManager::popups_for_surface(wl) {
                let offset = (offset - popup.geometry().loc).to_physical_precise_round(scale);
                out.extend(
                    render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                        renderer,
                        popup.wl_surface(),
                        at + offset,
                        scale,
                        1.0,
                        Kind::Unspecified,
                    )
                    .into_iter()
                    .map(OutputElement::Surface),
                );
            }
            out.extend(
                render_elements_from_surface_tree::<_, WaylandSurfaceRenderElement<R>>(
                    renderer,
                    wl,
                    at,
                    scale,
                    1.0,
                    Kind::Unspecified,
                )
                .into_iter()
                .map(OutputElement::Surface),
            );
        }
    }
    out
}
