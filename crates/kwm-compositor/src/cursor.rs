//! The pointer image when kwm draws the screen itself: the client's own cursor surface, or a
//! named cursor from the XCursor theme ($XCURSOR_THEME, $XCURSOR_SIZE).

use std::{collections::HashMap, time::Duration};

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};
use xcursor::{CursorTheme, parser::Image};

pub struct Cursors {
    theme: CursorTheme,
    size: u32,
    /// Frames of each named cursor, loaded on first use; empty when the theme lacks it.
    loaded: HashMap<String, Vec<Image>>,
    buffers: HashMap<(String, u32, usize), MemoryRenderBuffer>,
}

/// A cursor frame ready to draw: its hotspot in physical pixels and the logical size to draw
/// it at, so it has the theme's size at any scale, fractional ones too.
pub struct CursorFrame {
    pub buffer: MemoryRenderBuffer,
    pub hotspot: (f64, f64),
    pub size: (i32, i32),
}

impl Default for Cursors {
    fn default() -> Self {
        let name = std::env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into());
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(24);
        Self {
            theme: CursorTheme::load(&name),
            size,
            loaded: HashMap::new(),
            buffers: HashMap::new(),
        }
    }
}

impl Cursors {
    pub fn frame(&mut self, name: &str, scale: f64, time: Duration) -> CursorFrame {
        self.load(name);
        self.load("default");
        let images = match self.loaded[name].is_empty() {
            true => &self.loaded["default"],
            false => &self.loaded[name],
        };
        if images.is_empty() {
            return fallback();
        }
        let target = self.size as f64 * scale;
        let nearest = images
            .iter()
            .min_by(|a, b| {
                (a.size as f64 - target)
                    .abs()
                    .total_cmp(&(b.size as f64 - target).abs())
            })
            .map(|i| i.size.max(1))
            .unwrap_or(1);
        let frames: Vec<(usize, &Image)> = images
            .iter()
            .enumerate()
            .filter(|(_, i)| i.size == nearest)
            .collect();
        let total: u32 = frames.iter().map(|(_, i)| i.delay).sum();
        let mut t = if total > 0 {
            time.as_millis() as u32 % total
        } else {
            0
        };
        let (index, image) = frames
            .iter()
            .find(|(_, i)| {
                let hit = t < i.delay;
                t = t.saturating_sub(i.delay);
                hit
            })
            .copied()
            .unwrap_or(frames[0]);
        // Physical pixels per pixel of the image, and logical size per pixel of it.
        let k = target / nearest as f64;
        let logical = self.size as f64 / nearest as f64;
        let hotspot = (image.xhot as f64 * k, image.yhot as f64 * k);
        let size = (
            (image.width as f64 * logical).round() as i32,
            (image.height as f64 * logical).round() as i32,
        );
        let key = (name.to_string(), nearest, index);
        let buffer = match self.buffers.get(&key) {
            Some(b) => b.clone(),
            None => {
                let buffer = MemoryRenderBuffer::from_slice(
                    &image.pixels_rgba,
                    Fourcc::Abgr8888,
                    (image.width as i32, image.height as i32),
                    1,
                    Transform::Normal,
                    None,
                );
                self.buffers.insert(key, buffer.clone());
                buffer
            }
        };
        CursorFrame {
            buffer,
            hotspot,
            size,
        }
    }

    fn load(&mut self, name: &str) {
        if !self.loaded.contains_key(name) {
            let images = self
                .theme
                .load_icon(name)
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|data| xcursor::parser::parse_xcursor(&data))
                .unwrap_or_default();
            if images.is_empty() {
                tracing::debug!(name, "cursor not in the theme");
            }
            self.loaded.insert(name.to_string(), images);
        }
    }
}

/// A plain arrow for systems without any cursor theme.
fn fallback() -> CursorFrame {
    const N: usize = 16;
    let mut px = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..=y.min(N - 1) {
            let edge = x == 0 || x == y || y == N - 1;
            let c = if edge { 0 } else { 255 };
            px[(y * N + x) * 4..][..4].copy_from_slice(&[c, c, c, 255]);
        }
    }
    CursorFrame {
        buffer: MemoryRenderBuffer::from_slice(
            &px,
            Fourcc::Abgr8888,
            (N as i32, N as i32),
            1,
            Transform::Normal,
            None,
        ),
        hotspot: (0.0, 0.0),
        size: (N as i32, N as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(size: u32, hot: u32) -> Image {
        Image {
            size,
            width: size,
            height: size,
            xhot: hot,
            yhot: hot,
            delay: 0,
            pixels_rgba: vec![0; (size * size * 4) as usize],
            pixels_argb: Vec::new(),
        }
    }

    #[test]
    fn cursors_keep_their_size_at_any_scale() {
        let mut c = Cursors {
            size: 24,
            ..Default::default()
        };
        c.loaded
            .insert("default".into(), vec![image(24, 4), image(48, 8)]);
        let f = c.frame("default", 1.25, Duration::ZERO);
        assert_eq!(f.size, (24, 24));
        assert_eq!(f.hotspot, (5.0, 5.0));
        let f = c.frame("default", 2.0, Duration::ZERO);
        assert_eq!(f.size, (24, 24));
        assert_eq!(f.hotspot, (8.0, 8.0));
        let f = c.frame("kwm-test-no-such-cursor", 1.0, Duration::ZERO);
        assert_eq!((f.size, f.hotspot), ((24, 24), (4.0, 4.0)));
    }
}
