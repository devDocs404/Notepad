//! Dark and light mode for a plain Win32 app. The window chrome (tab strip,
//! menu bar, status bar) is painted by hand from `palette()`,
//! which holds the active theme (crates/suite-theme) as COLORREFs. No other file
//! names a fixed color. The rest is the
//! usual set of pieces: uxtheme's (undocumented, ordinal-only) app-mode calls
//! for popup menus and scrollbars, and WM_CTLCOLOR* for the edit and dialogs.

use crate::{muldiv, wide};
use std::sync::atomic::{AtomicPtr, Ordering};
use suite_theme::{App as SuiteApp, Mode, Syntax, Theme};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    AddFontMemResourceEx, CreateDIBSection, CreateFontIndirectW, CreateSolidBrush, DeleteObject,
    EnumFontFamiliesExW, FillRect, GetDC, GetStockObject, GetSysColor, ReleaseDC, SetBkColor, SetDCBrushColor,
    SetPixelV, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, COLOR_WINDOW, COLOR_WINDOWTEXT, DC_BRUSH,
    DEFAULT_CHARSET, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HFONT, LOGFONTW, TEXTMETRICW,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW, GetWindowLongW, GWL_STYLE};

/// `0x00RRGGBB` (themes) to `0x00BBGGRR` (Win32).
const fn colorref(rgb: u32) -> COLORREF {
    (rgb & 0xFF) << 16 | (rgb & 0xFF00) | (rgb >> 16) & 0xFF
}

/// Behind an RTF document that brings its own colors: they expect white paper.
pub const PAPER: COLORREF = 0xFFFFFF;

/// The active theme as COLORREFs, by where the app uses each color.
#[derive(Clone, Copy)]
pub struct Palette {
    /// Tab strip / title bar.
    pub strip: COLORREF,
    /// Active tab, menu bar, status bar, dialogs and cards.
    pub surface: COLORREF,
    /// Inputs, buttons, code blocks and table headers.
    pub control: COLORREF,
    /// Seams between the bars and the editor.
    pub line: COLORREF,
    /// Status bar separators, the lines between inactive tabs, control borders.
    pub separator: COLORREF,
    pub text: COLORREF,
    pub text_secondary: COLORREF,
    pub text_inactive: COLORREF,
    /// Menu-bar item and tab-close hover.
    pub hover: COLORREF,
    pub pressed: COLORREF,
    pub tab_hover: COLORREF,
    pub caption_hover: COLORREF,
    pub caption_pressed: COLORREF,
    pub close_hover: COLORREF,
    pub close_pressed: COLORREF,
    pub close_text: COLORREF,
    /// The accent for thin marks and text: readable on every background.
    pub accent: COLORREF,
    /// The accent as a filled area, and the text on it.
    pub accent_fill: COLORREF,
    pub on_accent: COLORREF,
    /// Behind the selected row of a list or table.
    pub selection: COLORREF,
    pub ok: COLORREF,
    pub warn: COLORREF,
    pub error: COLORREF,
    /// The editor, previews and viewers.
    pub edit_bg: COLORREF,
    pub edit_text: COLORREF,
    pub syntax: Syntax,
    /// Corner radius of tabs and cards at 96 DPI. Buttons use half of it.
    pub radius: i32,
}

impl Palette {
    fn new(t: &Theme) -> Palette {
        let c = &t.colors;
        let s = &t.syntax;
        let r = colorref;
        Palette {
            strip: r(c.bg),
            surface: r(c.surface),
            control: r(c.surface_2),
            line: r(c.border),
            separator: r(c.border_strong),
            text: r(c.text),
            text_secondary: r(c.text_2),
            text_inactive: r(c.text_3),
            hover: r(c.surface_2),
            pressed: r(c.surface_3),
            tab_hover: r(c.surface_2),
            caption_hover: r(c.surface_2),
            caption_pressed: r(c.surface_3),
            close_hover: r(c.error),
            close_pressed: r(c.error),
            close_text: r(suite_theme::ink_on(c.error)),
            accent: r(c.accent_text),
            accent_fill: r(c.accent),
            on_accent: r(c.on_accent),
            selection: r(c.selection),
            ok: r(c.ok),
            warn: r(c.warn),
            error: r(c.error),
            edit_bg: r(c.editor_bg),
            edit_text: r(c.editor_text),
            syntax: Syntax {
                comment: r(s.comment),
                keyword: r(s.keyword),
                string: r(s.string),
                constant: r(s.constant),
                entity: r(s.entity),
                variable: r(s.variable),
                tag: r(s.tag),
                inserted: r(s.inserted),
                deleted: r(s.deleted),
            },
            radius: t.radius,
        }
    }
}

/// The active theme and what is made from it.
struct Active {
    theme: Theme,
    palette: Palette,
    /// Windows high contrast is on: the editor and dialogs keep the system's colors.
    high_contrast: bool,
    // HBRUSHes, kept as numbers so the struct can live in a static.
    edit_brush: isize,
    chrome_brush: isize,
    control_brush: isize,
}

static ACTIVE: AtomicPtr<Active> = AtomicPtr::new(std::ptr::null_mut());

fn make_active(theme: Theme) -> Box<Active> {
    let palette = Palette::new(&theme);
    let brush = |c| unsafe { CreateSolidBrush(c) as isize };
    Box::new(Active {
        high_contrast: high_contrast(),
        edit_brush: brush(palette.edit_bg),
        chrome_brush: brush(palette.surface),
        control_brush: brush(palette.control),
        palette,
        theme,
    })
}

fn active() -> &'static Active {
    let p = ACTIVE.load(Ordering::Acquire);
    if !p.is_null() {
        // SAFETY: a published Active is never freed.
        return unsafe { &*p };
    }
    // Nothing set yet (unit tests): the built-in dark theme.
    let new = Box::into_raw(make_active(Theme::builtin(SuiteApp::Notepad, Mode::Dark)));
    match ACTIVE.compare_exchange(std::ptr::null_mut(), new, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => unsafe { &*new },
        Err(first) => unsafe { &*first },
    }
}

/// Make `theme` the active one. False when it already is, and nothing changed.
/// The caller repaints the windows.
pub fn set_theme(theme: Theme) -> bool {
    let old = ACTIVE.load(Ordering::Acquire);
    if !old.is_null() {
        let old = unsafe { &*old };
        if old.theme == theme && old.high_contrast == high_contrast() {
            return false;
        }
    }
    let dark = theme.mode == Mode::Dark;
    // shortcut: the old Active (about 400 bytes) leaks on a theme change, because
    // palette() hands out 'static references. Fine until themes animate.
    ACTIVE.store(Box::into_raw(make_active(theme)), Ordering::Release);
    if !old.is_null() {
        // Only the UI thread asks for brushes, and it uses them at once.
        let old = unsafe { &*old };
        for b in [old.edit_brush, old.chrome_brush, old.control_brush] {
            unsafe { DeleteObject(b as HBRUSH) };
        }
    }
    set_app_dark(dark);
    true
}

pub fn theme() -> &'static Theme {
    &active().theme
}

pub fn is_dark() -> bool {
    active().theme.mode == Mode::Dark
}

pub fn palette() -> &'static Palette {
    &active().palette
}

/// High contrast is on, so the system's own colors stay in editor and dialogs.
pub fn system_colors() -> bool {
    active().high_contrast
}

/// The apps' light/dark setting in Windows. Dark when Windows does not say.
pub fn system_mode() -> Mode {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut v, mut size) = (0u32, 4u32);
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut size) };
    if rc == 0 && v != 0 { Mode::Light } else { Mode::Dark }
}

/// The editor's syntax colors, indexed by the roles of syntax.rs (0 is the
/// plain text), and the editor background.
/// Order: plain, key, string, constant, comment, keyword, entity, variable.
pub fn syntax_colors() -> (COLORREF, [COLORREF; 8]) {
    let a = active();
    if a.high_contrast {
        return unsafe { (GetSysColor(COLOR_WINDOW), [GetSysColor(COLOR_WINDOWTEXT); 8]) };
    }
    let (p, s) = (&a.palette, &a.palette.syntax);
    (p.edit_bg, [p.edit_text, s.tag, s.string, s.constant, s.comment, s.keyword, s.entity, s.variable])
}

/// Windows high contrast is on: the editor keeps the system's two colors.
pub fn high_contrast() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};
    unsafe {
        let mut hc: HIGHCONTRASTW = std::mem::zeroed();
        hc.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, &mut hc as *mut HIGHCONTRASTW as *mut _, 0) != 0 && hc.dwFlags & HCF_HIGHCONTRASTON != 0
    }
}

// ---------------------------------------------------------------- drawing

pub fn fill(hdc: HDC, rc: &RECT, color: COLORREF) {
    unsafe {
        SetDCBrushColor(hdc, color);
        FillRect(hdc, rc, GetStockObject(DC_BRUSH) as HBRUSH);
    }
}

pub fn mix(bg: COLORREF, fg: COLORREF, t: f32) -> COLORREF {
    let ch = |shift: u32| {
        let (b, f) = ((bg >> shift) & 0xFF, (fg >> shift) & 0xFF);
        ((b as f32 + (f as f32 - b as f32) * t).round() as u32) << shift
    };
    ch(0) | ch(8) | ch(16)
}

/// One pixel of a disc edge, antialiased with 4x4 supersampling against a solid `bg`.
#[allow(clippy::too_many_arguments)]
unsafe fn disc_pixel(hdc: HDC, px: i32, py: i32, cx: f32, cy: f32, r: f32, fg: COLORREF, bg: COLORREF) {
    let mut n = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let dx = px as f32 + (sx as f32 + 0.5) / 4.0 - cx;
            let dy = py as f32 + (sy as f32 + 0.5) / 4.0 - cy;
            if dx * dx + dy * dy <= r * r {
                n += 1;
            }
        }
    }
    SetPixelV(hdc, px, py, mix(bg, fg, n as f32 / 16.0));
}

/// Fill a rectangle with rounded corners (all four, or the top two only).
/// GDI has no antialiasing, so the corners are blended by hand; that needs the
/// solid color behind them.
pub fn round_rect(hdc: HDC, rc: RECT, radius: i32, top_only: bool, fg: COLORREF, bg: COLORREF) {
    fill(hdc, &rc, fg);
    let r = radius.min((rc.right - rc.left) / 2).min((rc.bottom - rc.top) / 2);
    if r <= 0 {
        return;
    }
    let mut corners = vec![(rc.left, rc.top), (rc.right - r, rc.top)];
    if !top_only {
        corners.extend([(rc.left, rc.bottom - r), (rc.right - r, rc.bottom - r)]);
    }
    for (x0, y0) in corners {
        // Circle center: the corner square's inner vertex.
        let cx = if x0 == rc.left { rc.left + r } else { rc.right - r } as f32;
        let cy = if y0 == rc.top { rc.top + r } else { rc.bottom - r } as f32;
        for py in y0..y0 + r {
            for px in x0..x0 + r {
                unsafe { disc_pixel(hdc, px, py, cx, cy, r as f32, fg, bg) };
            }
        }
    }
}

pub fn circle(hdc: HDC, cx: f32, cy: f32, r: f32, fg: COLORREF, bg: COLORREF) {
    for py in (cy - r).floor() as i32..(cy + r).ceil() as i32 {
        for px in (cx - r).floor() as i32..(cx + r).ceil() as i32 {
            unsafe { disc_pixel(hdc, px, py, cx, cy, r, fg, bg) };
        }
    }
}

/// 32-bit premultiplied BGRA bitmap of a centered antialiased dot, for native
/// menu items (MIIM_BITMAP). Caller owns the returned HBITMAP (DeleteObject).
pub fn dot_bitmap(size: i32, radius: f32, color: COLORREF) -> HBITMAP {
    if size <= 0 || radius <= 0.0 {
        return std::ptr::null_mut();
    }
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if hbmp.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        let r_ch = color & 0xFF;
        let g_ch = (color >> 8) & 0xFF;
        let b_ch = (color >> 16) & 0xFF;
        let c = size as f32 / 2.0;
        let r2 = radius * radius;
        for py in 0..size {
            for px in 0..size {
                let mut n = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let dx = px as f32 + (sx as f32 + 0.5) / 4.0 - c;
                        let dy = py as f32 + (sy as f32 + 0.5) / 4.0 - c;
                        if dx * dx + dy * dy <= r2 {
                            n += 1;
                        }
                    }
                }
                let a = (n * 255 + 8) / 16;
                let bp = (b_ch * a + 127) / 255;
                let gp = (g_ch * a + 127) / 255;
                let rp = (r_ch * a + 127) / 255;
                pixels[(py * size + px) as usize] = bp | (gp << 8) | (rp << 16) | (a << 24);
            }
        }
        hbmp
    }
}

// ---------------------------------------------------------------- fonts

fn font_exists(face: &str) -> bool {
    unsafe extern "system" fn found(_: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, l: LPARAM) -> i32 {
        *(l as *mut bool) = true;
        0
    }
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfCharSet = DEFAULT_CHARSET;
    for (d, s) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *d = s;
    }
    let mut hit = false;
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExW(hdc, &lf, Some(found), &mut hit as *mut bool as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), hdc);
    }
    hit
}

/// Give this process the bundled Geist Mono. It works by name, but Windows never
/// lists it: `font_exists` and the font dialog do not see it.
pub fn load_suite_fonts() -> bool {
    static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *LOADED.get_or_init(|| {
        const GEIST_MONO: &[u8] = include_bytes!("../vendor/suite-tokens/fonts/GeistMono.ttf");
        let mut count: u32 = 0;
        !unsafe { AddFontMemResourceEx(GEIST_MONO.as_ptr().cast(), GEIST_MONO.len() as u32, std::ptr::null(), &raw mut count) }.is_null()
    })
}

/// The bars' and dialogs' font. Not the suite's Geist: GDI takes about 10 ms to
/// prepare it at each start (measured 2026-12-27), a fifth of the start time.
pub fn ui_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_exists("Segoe UI Variable Text") { "Segoe UI Variable Text" } else { "Segoe UI" })
}

/// Icon font for caption buttons and the like: Windows 11's, else Windows 10's.
pub fn glyph_face() -> &'static str {
    static F: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_exists("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" })
}

/// A font `px` pixels tall at 96 DPI, scaled to `dpi`.
pub fn font(face: &str, px: i32, dpi: u32) -> HFONT {
    font_weight(face, px, dpi, 400)
}

pub fn font_weight(face: &str, px: i32, dpi: u32, weight: i32) -> HFONT {
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfHeight = -muldiv(px, dpi as i32, 96);
    lf.lfWeight = weight;
    lf.lfCharSet = DEFAULT_CHARSET;
    lf.lfQuality = CLEARTYPE_QUALITY;
    for (d, s) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *d = s;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

// ---------------------------------------------------------------- app mode

// uxtheme ordinals (stable since Windows 10 1903).
type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32; // #135
type AllowDarkModeForWindow = unsafe extern "system" fn(HWND, i32) -> i32; // #133
type FlushMenuThemes = unsafe extern "system" fn(); // #136
type RefreshImmersiveColorPolicyState = unsafe extern "system" fn(); // #104

struct UxTheme {
    set_app_mode: Option<SetPreferredAppMode>,
    allow_window: Option<AllowDarkModeForWindow>,
    flush_menus: Option<FlushMenuThemes>,
    refresh_policy: Option<RefreshImmersiveColorPolicyState>,
}

fn uxtheme() -> &'static UxTheme {
    static U: std::sync::OnceLock<UxTheme> = std::sync::OnceLock::new();
    U.get_or_init(|| unsafe {
        let name = wide("uxtheme.dll");
        let lib = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        let ord = |n: usize| if lib.is_null() { None } else { GetProcAddress(lib, n as *const u8) };
        UxTheme {
            set_app_mode: ord(135).map(|f| std::mem::transmute(f)),
            allow_window: ord(133).map(|f| std::mem::transmute(f)),
            flush_menus: ord(136).map(|f| std::mem::transmute(f)),
            refresh_policy: ord(104).map(|f| std::mem::transmute(f)),
        }
    })
}

/// Process-wide mode: popup menus, context menus and scrollbars follow this.
fn set_app_dark(dark: bool) {
    let u = uxtheme();
    unsafe {
        if let Some(f) = u.set_app_mode {
            f(if dark { 2 } else { 3 }); // ForceDark / ForceLight
        }
        if let Some(f) = u.refresh_policy {
            f();
        }
        if let Some(f) = u.flush_menus {
            f();
        }
    }
}

/// Title bar (dialogs) / window border (main window) + per-window opt-in.
pub fn apply_window(hwnd: HWND) {
    let dark = is_dark();
    unsafe {
        if let Some(f) = uxtheme().allow_window {
            f(hwnd, dark as i32);
        }
        let v: i32 = dark as i32;
        DwmSetWindowAttribute(hwnd, 20, (&v as *const i32).cast(), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
    }
}

/// Dark scrollbars etc. on a child control.
pub fn apply_control(hwnd: HWND, dark_theme: &str) {
    unsafe {
        if let Some(f) = uxtheme().allow_window {
            f(hwnd, is_dark() as i32);
        }
        let t = wide(if is_dark() { dark_theme } else { "Explorer" });
        SetWindowTheme(hwnd, t.as_ptr(), std::ptr::null());
    }
}

/// WM_CTLCOLOREDIT answer for the editor; None in high contrast (use DefWindowProc).
pub fn edit_color(hdc: HDC) -> Option<isize> {
    let a = active();
    if a.high_contrast {
        return None;
    }
    unsafe {
        SetTextColor(hdc, a.palette.edit_text);
        SetBkColor(hdc, a.palette.edit_bg);
    }
    Some(a.edit_brush)
}

/// Dialog controls: edits/combos get the control background, everything else chrome.
pub fn dialog_ctlcolor(msg: u32, hdc: HDC) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX};
    let a = active();
    if a.high_contrast {
        return None;
    }
    let (bg, brush) = if msg == WM_CTLCOLOREDIT || msg == WM_CTLCOLORLISTBOX {
        (a.palette.control, a.control_brush)
    } else {
        (a.palette.surface, a.chrome_brush)
    };
    unsafe {
        SetTextColor(hdc, a.palette.text);
        SetBkColor(hdc, bg);
    }
    Some(brush)
}

/// Theme every child of a dialog by its window class.
pub fn apply_dialog(hwnd: HWND) {
    apply_window(hwnd);
    unsafe extern "system" fn each(child: HWND, _: LPARAM) -> i32 {
        let mut cls = [0u16; 64];
        let n = GetClassNameW(child, cls.as_mut_ptr(), 64) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]).to_ascii_lowercase();
        match cls.as_str() {
            "button" => apply_control(child, "DarkMode_Explorer"),
            "edit" | "combobox" | "comboboxex32" => apply_control(child, "DarkMode_CFD"),
            "listbox" | "scrollbar" | "syslistview32" => apply_control(child, "DarkMode_Explorer"),
            _ => {}
        }
        1
    }
    unsafe { EnumChildWindows(hwnd, Some(each), 0) };
}

/// Is this button a checkbox/radio? Their themed text ignores WM_CTLCOLOR, so our
/// own dialogs draw them caption-less with a separate label.
pub fn is_check_or_radio(hwnd: HWND) -> bool {
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & 0xF;
    matches!(style, 2 | 3 | 4 | 5 | 6 | 9)
}

/// For dialog procs: handle the color messages in one place.
pub fn dialog_color_msg(msg: u32, wparam: WPARAM) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        WM_CTLCOLORBTN, WM_CTLCOLORDLG, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC,
    };
    match msg {
        WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            dialog_ctlcolor(msg, wparam as HDC)
        }
        _ => None,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, DIBSECTION};

    /// Every color comes from the theme, or a user's theme leaves odd patches.
    #[test]
    fn no_fixed_colors_outside_the_theme() {
        fn scan(dir: &std::path::Path, bad: &mut Vec<String>) {
            for p in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
                if p.is_dir() {
                    scan(&p, bad);
                    continue;
                }
                // theme.rs makes the colors; the others hold them only as test data.
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if ["theme.rs", "markdown.rs", "invariants.rs"].contains(&name.as_str()) {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                for (i, l) in text.split("#[cfg(test)]").next().unwrap_or("").lines().enumerate() {
                    let hex = l.split("0x").skip(1).any(|h| h.bytes().take_while(u8::is_ascii_hexdigit).count() == 6);
                    if hex || l.contains("rgb(") {
                        bad.push(format!("{name}:{}: {}", i + 1, l.trim()));
                    }
                }
            }
        }
        let mut bad = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
        assert!(bad.is_empty(), "use theme::palette():\n{}", bad.join("\n"));
    }

    const ACCENT: COLORREF = colorref(0xE89B12);

    #[test]
    fn dot_bitmap_renders_centered_disc() {
        assert!(dot_bitmap(0, 3.0, ACCENT).is_null());
        assert!(dot_bitmap(16, 0.0, ACCENT).is_null());
        let hbmp = dot_bitmap(16, 3.0, ACCENT);
        assert!(!hbmp.is_null());
        unsafe {
            let mut ds: DIBSECTION = std::mem::zeroed();
            let got = GetObjectW(hbmp, std::mem::size_of::<DIBSECTION>() as i32, (&mut ds as *mut DIBSECTION).cast());
            assert_eq!(got as usize, std::mem::size_of::<DIBSECTION>());
            assert_eq!(ds.dsBm.bmWidth, 16);
            assert_eq!(ds.dsBm.bmHeight, 16);
            let pixels = std::slice::from_raw_parts(ds.dsBm.bmBits as *const u32, 16 * 16);
            // Corner is fully transparent.
            assert_eq!(pixels[0], 0);
            // The center pixel is fully opaque (COLORREF 0x129BE8 -> BGRA 0xFFE89B12).
            let center = pixels[8 * 16 + 8];
            assert_eq!(center, 0xFFE89B12);
            DeleteObject(hbmp);
        }
    }
}
