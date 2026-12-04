//! The pointer image when kwm draws the screen itself: the client's own cursor surface, or a
//! named cursor (from the client through cursor-shape, or kwm's default) from the XCursor
//! theme in $XCURSOR_THEME and $XCURSOR_SIZE.
//!
//! Adapted from niri's src/cursor.rs (https://github.com/YaLTeR/niri, commit 531038d,
//! GPL-3.0-or-later), as is resources/cursor.rgba.

use std::{collections::HashMap, rc::Rc};

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Physical, Point, Transform},
    wayland::compositor::with_states,
};
use xcursor::{
    CursorTheme,
    parser::{Image, parse_xcursor},
};

/// A plain `left_ptr` for systems without any cursor theme.
static FALLBACK_CURSOR_DATA: &[u8] = include_bytes!("../resources/cursor.rgba");

pub struct Cursors {
    theme: CursorTheme,
    size: i32,
    named: HashMap<(CursorIcon, i32), Option<Rc<XCursor>>>,
    textures: HashMap<(CursorIcon, i32), Vec<MemoryRenderBuffer>>,
}

/// The cursor to draw now.
pub enum RenderCursor {
    Hidden,
    Surface {
        hotspot: Point<i32, Logical>,
        surface: WlSurface,
    },
    Named {
        /// Integer scale the image was picked for; it is drawn with this buffer scale.
        scale: i32,
        buffer: MemoryRenderBuffer,
        /// In the image's own pixels.
        hotspot: Point<i32, Physical>,
    },
}

impl Default for Cursors {
    fn default() -> Self {
        let theme = std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|s| s.parse().ok())
            .filter(|s| *s > 0)
            .unwrap_or(24);
        // Clients started by kwm then pick the same theme and size for their own cursors.
        // SAFETY: set while kwm starts, before any other thread runs.
        unsafe {
            std::env::set_var("XCURSOR_THEME", &theme);
            std::env::set_var("XCURSOR_SIZE", size.to_string());
        }
        Self {
            theme: CursorTheme::load(&theme),
            size,
            named: HashMap::new(),
            textures: HashMap::new(),
        }
    }
}

impl Cursors {
    /// What to draw for `status` on a screen whose integer scale is `scale` (the fractional
    /// scale rounded up), at `millis` into animated cursors.
    pub fn render_cursor(
        &mut self,
        status: &CursorImageStatus,
        scale: i32,
        millis: u32,
    ) -> RenderCursor {
        let icon = match status {
            CursorImageStatus::Hidden => return RenderCursor::Hidden,
            CursorImageStatus::Surface(surface) if surface.alive() => {
                let hotspot = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|d| d.lock().unwrap().hotspot)
                        .unwrap_or_default()
                });
                return RenderCursor::Surface {
                    hotspot,
                    surface: surface.clone(),
                };
            }
            CursorImageStatus::Surface(_) => CursorIcon::Default,
            CursorImageStatus::Named(icon) => *icon,
        };
        let (icon, cursor) = match self.named(icon, scale) {
            Some(c) => (icon, c),
            None => (CursorIcon::Default, self.default_cursor(scale)),
        };
        let (idx, frame) = cursor.frame(millis);
        let hotspot = XCursor::hotspot(frame);
        let buffer = self.textures.entry((icon, scale)).or_insert_with(|| {
            cursor
                .frames()
                .iter()
                .map(|frame| {
                    MemoryRenderBuffer::from_slice(
                        &frame.pixels_rgba,
                        Fourcc::Argb8888,
                        (frame.width as i32, frame.height as i32),
                        scale,
                        Transform::Normal,
                        None,
                    )
                })
                .collect()
        })[idx]
            .clone();
        RenderCursor::Named {
            scale,
            buffer,
            hotspot,
        }
    }

    fn default_cursor(&mut self, scale: i32) -> Rc<XCursor> {
        self.named(CursorIcon::Default, scale)
            .expect("the default cursor always has a fallback")
    }

    /// The named cursor for `icon` at `scale`, loaded on first use.
    fn named(&mut self, icon: CursorIcon, scale: i32) -> Option<Rc<XCursor>> {
        let (theme, size) = (&self.theme, self.size);
        self.named
            .entry((icon, scale))
            .or_insert_with(|| {
                let size = size * scale;
                let mut cursor = load_xcursor(theme, icon.name(), size);
                // Some themes only have the older names.
                if cursor.is_none() {
                    cursor = icon
                        .alt_names()
                        .iter()
                        .find_map(|name| load_xcursor(theme, name, size));
                }
                if cursor.is_none() {
                    tracing::debug!(name = icon.name(), size, "cursor not in the theme");
                }
                if icon == CursorIcon::Default && cursor.is_none() {
                    cursor = Some(fallback_cursor());
                }
                cursor.map(Rc::new)
            })
            .clone()
    }
}

/// Loads the cursor `name` from the theme, keeping only the images of the size closest to
/// `size`.
fn load_xcursor(theme: &CursorTheme, name: &str, size: i32) -> Option<XCursor> {
    let path = theme.load_icon(name)?;
    let data = std::fs::read(path).ok()?;
    let mut images = parse_xcursor(&data)?;
    let (width, height) = images
        .iter()
        .min_by_key(|image| (size - image.size as i32).abs())
        .map(|image| (image.width, image.height))?;
    images.retain(|image| image.width == width && image.height == height);
    let animation_duration = images.iter().map(|image| image.delay).sum();
    Some(XCursor {
        images,
        animation_duration,
    })
}

fn fallback_cursor() -> XCursor {
    XCursor {
        images: vec![Image {
            size: 32,
            width: 64,
            height: 64,
            xhot: 1,
            yhot: 1,
            delay: 0,
            pixels_rgba: Vec::from(FALLBACK_CURSOR_DATA),
            pixels_argb: Vec::new(),
        }],
        animation_duration: 0,
    }
}

/// The frames of a named cursor at one size.
pub struct XCursor {
    images: Vec<Image>,
    /// Total length of the animation in milliseconds.
    animation_duration: u32,
}

impl XCursor {
    /// The frame to show `millis` into the animation, which repeats.
    pub fn frame(&self, mut millis: u32) -> (usize, &Image) {
        if self.animation_duration == 0 {
            return (0, &self.images[0]);
        }
        millis %= self.animation_duration;
        let mut res = 0;
        for (i, img) in self.images.iter().enumerate() {
            if millis < img.delay {
                res = i;
                break;
            }
            millis -= img.delay;
        }
        (res, &self.images[res])
    }

    pub fn frames(&self) -> &[Image] {
        &self.images
    }

    pub fn hotspot(image: &Image) -> Point<i32, Physical> {
        (image.xhot as i32, image.yhot as i32).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(size: u32, hot: u32, delay: u32) -> Image {
        Image {
            size,
            width: size,
            height: size,
            xhot: hot,
            yhot: hot,
            delay,
            pixels_rgba: vec![0; (size * size * 4) as usize],
            pixels_argb: Vec::new(),
        }
    }

    #[test]
    fn animated_cursors_loop() {
        let c = XCursor {
            images: vec![image(24, 1, 10), image(24, 2, 30)],
            animation_duration: 40,
        };
        assert_eq!(c.frame(5).0, 0);
        assert_eq!(c.frame(15).0, 1);
        assert_eq!(c.frame(45).0, 0);
    }

    #[test]
    fn the_fallback_cursor_is_complete() {
        let f = fallback_cursor();
        let i = &f.images[0];
        assert_eq!(i.pixels_rgba.len(), (i.width * i.height * 4) as usize);
    }
}
