//! Linux: the `image` crate. PDF files open in the system's app.

use super::PdfError;
use crate::bitmap::{check_size, Bitmap};
use std::io::Cursor;
use std::path::Path;

pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "jfif", "gif", "bmp", "dib", "webp"];
pub const PDF: bool = false;

pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
    let bad = |e: image::ImageError| format!("The picture could not be read: {e}");
    let r = || image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
    let (w, h) = r()?.into_dimensions().map_err(bad)?;
    check_size(w, h)?;
    let im = r()?.decode().map_err(bad)?.into_rgba8();
    Ok(Bitmap { w: im.width(), h: im.height(), rgba: im.into_raw() })
}

/// Never made here: `PDF` is false.
pub struct PdfFile {
    pub pages: Vec<(f32, f32)>,
}

impl PdfFile {
    pub fn open(_: &Path, _: Option<&str>) -> Result<PdfFile, PdfError> {
        Err(PdfError::Other("PDF files open in another app on this system.".into()))
    }
}

pub struct Painter;

impl Painter {
    pub fn new() -> Result<Painter, String> {
        Ok(Painter)
    }
    pub fn paint(&self, _: &PdfFile, _: usize, _: f32, _: (u32, u32, u32, u32)) -> Result<Vec<u8>, String> {
        Err(String::new())
    }
}
