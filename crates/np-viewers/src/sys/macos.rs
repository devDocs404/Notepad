//! macOS: ImageIO for pictures, CoreGraphics for PDF pages.

use super::PdfError;
use crate::bitmap::{check_size, from_premultiplied, Bitmap};
use objc2_core_foundation::{CFData, CFDictionary, CFRetained, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGDataProvider, CGImage, CGImageAlphaInfo, CGPDFBox, CGPDFDocument, CGPDFPage};
use std::ffi::CString;
use std::path::Path;
use std::ptr::NonNull;

pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "jfif", "gif", "bmp", "dib", "ico", "cur", "webp", "tif", "tiff", "avif", "heic", "heif"];
pub const PDF: bool = true;

// Two functions of ImageIO do not need a crate.
#[link(name = "ImageIO", kind = "framework")]
extern "C-unwind" {
    fn CGImageSourceCreateWithData(data: &CFData, options: Option<&CFDictionary>) -> Option<NonNull<CFType>>;
    fn CGImageSourceCreateImageAtIndex(source: &CFType, index: usize, options: Option<&CFDictionary>) -> Option<NonNull<CGImage>>;
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect { origin: CGPoint { x, y }, size: CGSize { width: w, height: h } }
}

/// Draws into new pixels: red, green, blue, alpha, multiplied by alpha, from the top row on.
fn draw(w: u32, h: u32, f: impl FnOnce(&CGContext)) -> Result<Vec<u8>, String> {
    let mut px = vec![0u8; w as usize * h as usize * 4];
    let space = CGColorSpace::new_device_rgb();
    // SAFETY: the pixels are `h` rows of `w * 4` bytes and outlive the context.
    let cx = unsafe { CGBitmapContextCreate(px.as_mut_ptr().cast(), w as usize, h as usize, 8, w as usize * 4, space.as_deref(), CGImageAlphaInfo::PremultipliedLast.0) };
    f(&*cx.ok_or("There is no memory for the picture.")?);
    Ok(px)
}

pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
    const BAD: &str = "The picture could not be read.";
    let data = CFData::from_bytes(bytes);
    // SAFETY: both functions follow the "create" rule: the caller owns what they return.
    let image: CFRetained<CGImage> = unsafe {
        let source = CFRetained::from_raw(CGImageSourceCreateWithData(&data, None).ok_or(BAD)?);
        CFRetained::from_raw(CGImageSourceCreateImageAtIndex(&source, 0, None).ok_or(BAD)?)
    };
    let (w, h) = (CGImage::width(Some(&image)) as u32, CGImage::height(Some(&image)) as u32);
    check_size(w, h)?;
    let px = draw(w, h, |cx| CGContext::draw_image(Some(cx), rect(0.0, 0.0, w as f64, h as f64), Some(&image)))?;
    Ok(from_premultiplied(w, h, px, false))
}

pub struct PdfFile {
    doc: CFRetained<CGPDFDocument>,
    /// Width and height at 96 dots per inch.
    pub pages: Vec<(f32, f32)>,
}

// SAFETY: the file is only read, and by one thread at a time: `Pdf` starts one painter.
unsafe impl Send for PdfFile {}
unsafe impl Sync for PdfFile {}

const PT: f64 = 96.0 / 72.0;

impl PdfFile {
    pub fn open(path: &Path, password: Option<&str>) -> Result<PdfFile, PdfError> {
        let bytes = std::fs::read(path).map_err(|e| PdfError::Other(e.to_string()))?;
        let bad = || PdfError::Other("The PDF could not be read.".into());
        let provider = CGDataProvider::with_cf_data(Some(&CFData::from_bytes(&bytes)));
        let doc = CGPDFDocument::with_provider(provider.as_deref()).ok_or_else(bad)?;
        if !CGPDFDocument::is_unlocked(Some(&doc)) {
            let pw = CString::new(password.unwrap_or("")).unwrap_or_default();
            // SAFETY: a C string that lives through the call.
            let ok = unsafe { CGPDFDocument::unlock_with_password(Some(&doc), NonNull::new_unchecked(pw.as_ptr().cast_mut())) };
            if !ok {
                return Err(PdfError::Password);
            }
        }
        let pages = (1..=CGPDFDocument::number_of_pages(Some(&doc)))
            .map(|i| {
                let page = CGPDFDocument::page(Some(&doc), i);
                let s = CGPDFPage::box_rect(page.as_deref(), CGPDFBox::CropBox).size;
                let (w, h) = ((s.width * PT) as f32, (s.height * PT) as f32);
                if CGPDFPage::rotation_angle(page.as_deref()) % 180 == 0 { (w, h) } else { (h, w) }
            })
            .collect();
        Ok(PdfFile { doc, pages })
    }
}

pub struct Painter;

impl Painter {
    pub fn new() -> Result<Painter, String> {
        Ok(Painter)
    }

    /// The part `x, y, w, h` of a page drawn at `scale`.
    pub fn paint(&self, file: &PdfFile, page: usize, scale: f32, part: (u32, u32, u32, u32)) -> Result<Vec<u8>, String> {
        let p = CGPDFDocument::page(Some(&file.doc), page + 1).ok_or("The page is missing.")?;
        let (pw, ph) = file.pages[page];
        let (x, y, w, h) = part;
        draw(w, h, |cx| {
            CGContext::set_rgb_fill_color(Some(cx), 1.0, 1.0, 1.0, 1.0);
            CGContext::fill_rect(Some(cx), rect(0.0, 0.0, w as f64, h as f64));
            // CoreGraphics counts from the bottom.
            CGContext::translate_ctm(Some(cx), -(x as f64), y as f64 + h as f64 - (ph * scale) as f64);
            let k = scale as f64 * PT;
            CGContext::scale_ctm(Some(cx), k, k);
            // This turns and moves the page, but never makes it larger: that is done above.
            let size = rect(0.0, 0.0, pw as f64 / PT, ph as f64 / PT);
            CGContext::concat_ctm(Some(cx), CGPDFPage::drawing_transform(Some(&p), CGPDFBox::CropBox, size, 0, true));
            CGContext::draw_pdf_page(Some(cx), Some(&p));
        })
    }
}
