//! Windows: WIC for pictures, Direct2D for SVG, Windows.Data.Pdf for PDF pages.

use super::PdfError;
use crate::bitmap::{check_size, from_premultiplied, Bitmap};
use std::path::Path;
use windows::core::{IUnknown, Interface, HSTRING};
use windows::Data::Pdf::PdfDocument;
use windows::Storage::StorageFile;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WinRT::Pdf::{IPdfRendererNative, PdfCreateRenderer, PDF_RENDER_PARAMS};
use windows::Win32::UI::Shell::SHCreateMemStream;

pub const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "gif", "bmp", "dib", "ico", "cur", "webp", "tif", "tiff", "dds", "wdp", "jxr", "hdp", "avif", "heic", "heif", "svg", "svgz",
];
pub const PDF: bool = true;

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("{what}: {}", e.message())
}

pub fn decode(bytes: &[u8]) -> Result<Bitmap, String> {
    let head = &bytes[..bytes.len().min(2048)];
    if head.starts_with(&[0x1F, 0x8B]) || head.windows(4).any(|w| w == b"<svg") {
        return decode_svg(bytes);
    }
    struct Com(bool);
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: pairs with the CoInitializeEx that worked.
                unsafe { CoUninitialize() }
            }
        }
    }
    // SAFETY: plain COM calls; the pixels are `h` rows of `w * 4` bytes.
    unsafe {
        let _com = Com(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let bad = err("The picture could not be read");
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(&bad)?;
        let stream = factory.CreateStream().map_err(&bad)?;
        stream.InitializeFromMemory(bytes).map_err(&bad)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).map_err(&bad)?;
        let frame = decoder.GetFrame(0).map_err(&bad)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).map_err(&bad)?;
        check_size(w, h)?;
        let conv = factory.CreateFormatConverter().map_err(&bad)?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(&bad)?;
        let mut rgba = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut rgba).map_err(&bad)?;
        Ok(Bitmap { w, h, rgba })
    }
}

/// A Direct2D context that draws into memory, and the device that it is on.
fn context() -> Result<(IDXGIDevice, ID2D1DeviceContext), String> {
    let bad = err("Direct2D did not start");
    // SAFETY: plain COM calls.
    unsafe {
        let device = |kind| {
            let mut d = None;
            D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d), None, None).map(|_| d)
        };
        let d3d = device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| device(D3D_DRIVER_TYPE_WARP)).map_err(&bad)?.ok_or("Direct3D did not start")?;
        let dxgi: IDXGIDevice = d3d.cast().map_err(&bad)?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).map_err(&bad)?;
        let cx = factory.CreateDevice(&dxgi).and_then(|d| d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)).map_err(&bad)?;
        Ok((dxgi, cx))
    }
}

/// Draws `w` x `h` pixels with `f`: blue, green, red, alpha, multiplied by alpha.
fn draw(cx: &ID2D1DeviceContext, w: u32, h: u32, f: impl FnOnce() -> windows::core::Result<()>) -> Result<Vec<u8>, String> {
    let bad = err("Direct2D could not draw");
    let bitmap = |options| {
        let p = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        // SAFETY: the properties live through the call.
        unsafe { cx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &p) }
    };
    let target = bitmap(D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW).map_err(&bad)?;
    let copy = bitmap(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW).map_err(&bad)?;
    // SAFETY: the mapped rows are `pitch` bytes apart and stay valid until Unmap.
    unsafe {
        cx.SetTarget(&target);
        cx.BeginDraw();
        cx.Clear(None);
        let drawn = f();
        let end = cx.EndDraw(None, None);
        cx.SetTarget(None);
        drawn.and(end).map_err(&bad)?;
        copy.CopyFromBitmap(None, &target, None).map_err(&bad)?;
        let map = copy.Map(D2D1_MAP_OPTIONS_READ).map_err(&bad)?;
        let mut px = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h as usize {
            px.extend_from_slice(std::slice::from_raw_parts(map.bits.add(y * map.pitch as usize), w as usize * 4));
        }
        copy.Unmap().map_err(&bad)?;
        Ok(px)
    }
}

/// Direct2D's SVG knows no `<style>`: gives each element the rules of its classes.
/// Ceiling: only `.name { ... }` selectors.
fn inline_styles(svg: &str) -> String {
    let css = svg.find("<style").and_then(|s| {
        let from = s + svg[s..].find('>')? + 1;
        Some(&svg[from..from + svg[from..].find("</style>")?])
    });
    let mut rules: Vec<(&str, String)> = Vec::new();
    for block in css.unwrap_or("").split('}') {
        let Some((names, body)) = block.split_once('{') else { continue };
        let body = body.trim().replace("!important", "");
        for name in names.split(',').filter_map(|s| s.trim().strip_prefix('.')) {
            rules.push((name, body.clone()));
        }
    }
    if rules.is_empty() {
        return svg.into();
    }
    let mut out = String::with_capacity(svg.len() * 2);
    let mut rest = svg;
    while let Some((before, (names, after))) = rest.split_once("class=\"").and_then(|(b, a)| Some((b, a.split_once('"')?))) {
        let style: Vec<&str> = names.split_whitespace().flat_map(|n| rules.iter().filter(move |r| r.0 == n)).map(|r| r.1.trim_end_matches(';')).collect();
        out.push_str(before);
        out.push_str(&format!("style=\"{}\"", style.join(";").replace('"', "'")));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Width and height from the `<svg>` tag, or from its viewBox.
fn svg_size(svg: &str) -> (f32, f32) {
    let head = svg.find("<svg").map_or("", |i| &svg[i..]).split('>').next().unwrap_or("");
    let attr = |name: &str| head.split_once(&format!(" {name}=\"")).and_then(|(_, r)| r.split('"').next());
    let number = |name| {
        let v = attr(name)?.trim();
        let end = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
        v[..end].parse::<f32>().ok().filter(|n| *n > 0.0 && !v.ends_with('%'))
    };
    if let (Some(w), Some(h)) = (number("width"), number("height")) {
        return (w, h);
    }
    let v: Vec<f32> = attr("viewBox").unwrap_or("").split([',', ' ']).filter_map(|s| s.parse().ok()).collect();
    match v[..] {
        [_, _, w, h] if w > 0.0 && h > 0.0 => (w, h),
        _ => (512.0, 512.0),
    }
}

fn decode_svg(bytes: &[u8]) -> Result<Bitmap, String> {
    let (data, (w, h)) = match std::str::from_utf8(bytes) {
        Ok(s) => (inline_styles(s).into_bytes(), svg_size(s)),
        // Packed (.svgz): Direct2D unpacks it.
        Err(_) => (bytes.to_vec(), (512.0, 512.0)),
    };
    // Sharp for small icons, not huge for large drawings.
    let long = w.max(h);
    let k = if long > 2048.0 { 2048.0 / long } else { (256.0 / long).clamp(1.0, 4.0) };
    let (pw, ph) = ((w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32);
    let bad = err("The SVG could not be read");
    let (_device, cx) = context()?;
    let cx5: ID2D1DeviceContext5 = cx.cast().map_err(&bad)?;
    // SAFETY: plain COM calls.
    let px = unsafe {
        let stream = SHCreateMemStream(Some(&data)).ok_or("There is no memory for the picture.")?;
        let doc = cx5.CreateSvgDocument(&stream, D2D_SIZE_F { width: w, height: h }).map_err(&bad)?;
        cx.SetDpi(96.0 * k, 96.0 * k);
        draw(&cx, pw, ph, || {
            cx5.DrawSvgDocument(&doc);
            Ok(())
        })?
    };
    Ok(from_premultiplied(pw, ph, px, true))
}

pub struct PdfFile {
    doc: PdfDocument,
    /// Width and height at 96 dots per inch.
    pub pages: Vec<(f32, f32)>,
}

impl PdfFile {
    pub fn open(path: &Path, password: Option<&str>) -> Result<PdfFile, PdfError> {
        let other = |e: windows::core::Error| PdfError::Other(err("The PDF could not be opened")(e));
        let full = std::path::absolute(path).map_err(|e| PdfError::Other(e.to_string()))?;
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(full.as_os_str())).and_then(|f| f.join()).map_err(other)?;
        let doc = match password {
            None => PdfDocument::LoadFromFileAsync(&file),
            Some(p) => PdfDocument::LoadFromFileWithPasswordAsync(&file, &HSTRING::from(p)),
        };
        let doc = doc.and_then(|d| d.join()).map_err(|e| match e.code().0 as u32 {
            // ERROR_WRONG_PASSWORD, ERROR_INVALID_PASSWORD, E_ACCESSDENIED.
            0x8007_052B | 0x8007_0056 | 0x8007_0005 => PdfError::Password,
            _ => other(e),
        })?;
        let pages = (0..doc.PageCount().map_err(other)?)
            .map(|i| {
                let s = doc.GetPage(i)?.Size()?;
                Ok((s.Width, s.Height))
            })
            .collect::<windows::core::Result<_>>()
            .map_err(other)?;
        Ok(PdfFile { doc, pages })
    }
}

/// Belongs to one thread.
pub struct Painter {
    cx: ID2D1DeviceContext,
    renderer: IPdfRendererNative,
}

impl Painter {
    pub fn new() -> Result<Painter, String> {
        let (device, cx) = context()?;
        // SAFETY: a plain COM call.
        let renderer = unsafe { PdfCreateRenderer(&device) }.map_err(err("The PDF renderer did not start"))?;
        Ok(Painter { cx, renderer })
    }

    /// The part `x, y, w, h` of a page drawn at `scale`.
    pub fn paint(&self, file: &PdfFile, page: usize, scale: f32, part: (u32, u32, u32, u32)) -> Result<Vec<u8>, String> {
        let bad = err("The page could not be drawn");
        let page: IUnknown = file.doc.GetPage(page as u32).and_then(|p| p.cast()).map_err(&bad)?;
        let (x, y, w, h) = part;
        let at = |v: u32| v as f32 / scale;
        let white = D2D_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
        let params = PDF_RENDER_PARAMS {
            SourceRect: D2D_RECT_F { left: at(x), top: at(y), right: at(x + w), bottom: at(y + h) },
            DestinationWidth: w,
            DestinationHeight: h,
            BackgroundColor: white,
            IgnoreHighContrast: true,
        };
        // SAFETY: plain COM calls on this thread's objects.
        let mut px = draw(&self.cx, w, h, || unsafe {
            self.cx.Clear(Some(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }));
            self.renderer.RenderPageToDeviceContext(&page, &self.cx, Some(&params))
        })?;
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(px)
    }
}
