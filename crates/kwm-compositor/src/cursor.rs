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

/// A cursor frame ready to draw, with its hotspot in physical pixels.
pub struct CursorFrame {
    pub buffer: MemoryRenderBuffer,
    pub hotspot: (i32, i32),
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
    pub fn frame(&mut self, name: &str, scale: u32, time: Duration) -> CursorFrame {
        self.load(name);
        self.load("default");
        let images = match self.loaded[name].is_empty() {
            true => &self.loaded["default"],
            false => &self.loaded[name],
        };
        if images.is_empty() {
            return fallback();
        }
        let size = self.size * scale.max(1);
        let nearest = images
            .iter()
            .min_by_key(|i| (i.size as i64 - size as i64).abs())
            .map(|i| i.size)
            .unwrap_or(size);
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
        let hotspot = (image.xhot as i32, image.yhot as i32);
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
        CursorFrame { buffer, hotspot }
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
        hotspot: (0, 0),
    }
}
