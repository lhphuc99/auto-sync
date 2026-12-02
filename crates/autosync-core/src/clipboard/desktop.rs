//! OS clipboard on macOS, Windows and Linux (X11 + Wayland data-control) via arboard.
use std::borrow::Cow;
use std::sync::Mutex;

use anyhow::{anyhow, Result};
use arboard::{Clipboard, Error as CbError, ImageData};

use super::ClipboardBackend;
use crate::types::ClipContent;

/// Keeps one long-lived `arboard::Clipboard`: on Linux it owns the selection
/// we set, so it must stay alive.
pub struct DesktopClipboard {
    cb: Mutex<Option<Clipboard>>,
    /// Encoding an image to PNG is slow: reuse it while the pixels are unchanged.
    last_image: Mutex<Option<(blake3::Hash, ClipContent)>>,
}

impl Default for DesktopClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopClipboard {
    pub fn new() -> Self {
        DesktopClipboard { cb: Mutex::new(None), last_image: Mutex::new(None) }
    }

    fn with<R>(&self, f: impl FnOnce(&mut Clipboard) -> Result<R, CbError>) -> Result<R> {
        let mut guard = self.cb.lock().unwrap();
        if guard.is_none() {
            *guard = Some(Clipboard::new().map_err(|e| anyhow!("không mở được clipboard: {e}"))?);
        }
        let res = f(guard.as_mut().expect("just set"));
        if matches!(res, Err(CbError::ClipboardNotSupported) | Err(CbError::Unknown { .. })) {
            // Drop it; a fresh handle is created on the next call (e.g. after a compositor restart).
            *guard = None;
        }
        res.map_err(|e| anyhow!("{e}"))
    }

    fn image_to_png(&self, img: ImageData<'_>) -> Result<ClipContent> {
        let key = blake3::hash(&img.bytes);
        if let Some((k, c)) = self.last_image.lock().unwrap().as_ref() {
            if *k == key {
                return Ok(c.clone());
            }
        }
        let (w, h) = (img.width as u32, img.height as u32);
        let buf = image::RgbaImage::from_raw(w, h, img.bytes.into_owned()).ok_or_else(|| anyhow!("ảnh clipboard hỏng"))?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(buf).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let c = ClipContent::Image { png, width: w, height: h };
        *self.last_image.lock().unwrap() = Some((key, c.clone()));
        Ok(c)
    }
}

impl ClipboardBackend for DesktopClipboard {
    fn read(&self) -> Result<Option<ClipContent>> {
        match self.with(|cb| cb.get_text()) {
            Ok(t) if !t.is_empty() => return Ok(Some(ClipContent::Text { text: t })),
            Ok(_) | Err(_) => {}
        }
        match self.with(|cb| cb.get_image()) {
            Ok(img) => self.image_to_png(img).map(Some),
            // Empty clipboard or a format we do not sync (files, rich data only).
            Err(_) => Ok(None),
        }
    }

    fn write(&self, c: &ClipContent) -> Result<()> {
        match c {
            ClipContent::Text { text } => self.with(|cb| cb.set_text(text.clone())),
            ClipContent::Image { png, .. } => {
                let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)?.to_rgba8();
                let (w, h) = img.dimensions();
                let data = ImageData { width: w as usize, height: h as usize, bytes: Cow::Owned(img.into_raw()) };
                self.with(|cb| cb.set_image(data))
            }
        }
    }
}
