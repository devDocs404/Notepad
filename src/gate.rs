//! In-tab centered gate shown when opening a binary/non-text file or a very
//! large file (VS Code style, non-blocking). Lets the user confirm before
//! loading binary data or megabytes into the Win32 edit control, while
//! keeping other tabs and the folder pane responsive.

use crate::{dialogs, muldiv, theme, wide};
pub use np_core::filekind::{format_size, GateKind};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Default large-file threshold (10 MB). Overridable via NOTEPAD_LARGE_FILE_BYTES.
pub const DEFAULT_THRESHOLD: u64 = 10 * 1024 * 1024;

/// Posted to the main window when the user clicks "Open file" / "Open as text" (wparam = gate HWND).
pub const WM_GATE_OPEN: u32 = WM_APP + 8;
/// Posted to the main window when the user clicks "Close tab" (wparam = gate HWND).
pub const WM_GATE_CLOSE: u32 = WM_APP + 9;
/// Posted to the main window when the user clicks "View hex" on a binary gate (wparam = gate HWND).
pub const WM_GATE_HEX: u32 = WM_APP + 11;

const CLASS: &str = "NotepadGate";

pub fn threshold() -> u64 {
    std::env::var("NOTEPAD_LARGE_FILE_BYTES")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_THRESHOLD)
}

/// Whether the file needs a warning before it loads.
pub fn classify(path: &str, size: u64) -> Option<GateKind> {
    np_core::filekind::classify(path, size, threshold())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Btn {
    None,
    Open,
    Hex,
    Close,
}

struct State {
    parent: HWND,
    name: String,
    size_text: String,
    kind: GateKind,
    hover: Btn,
    pressed: Btn,
    tracking: bool,
    open_rect: RECT,
    hex_rect: RECT,
    close_rect: RECT,
}

fn ensure_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: dialogs::hinstance(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    });
}

/// Creates a hidden in-tab gate child window for a large or binary file.
pub fn create(parent: HWND, path: &str, size: u64, kind: GateKind) -> HWND {
    ensure_class();
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let st = Box::new(State {
        parent,
        name,
        size_text: format_size(size),
        kind,
        hover: Btn::None,
        pressed: Btn::None,
        tracking: false,
        open_rect: zero,
        hex_rect: zero,
        close_rect: zero,
    });
    let cls = wide(CLASS);
    unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP,
            0,
            0,
            0,
            0,
            parent,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            Box::into_raw(st).cast(),
        )
    }
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    r.right > r.left && x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn hit(st: &State, x: i32, y: i32) -> Btn {
    if contains(&st.open_rect, x, y) {
        Btn::Open
    } else if contains(&st.hex_rect, x, y) {
        Btn::Hex
    } else if contains(&st.close_rect, x, y) {
        Btn::Close
    } else {
        Btn::None
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_secondary_btn(
    mem: HDC,
    r: RECT,
    label: &str,
    rad: i32,
    hovered: bool,
    pressed: bool,
    card_bg: u32,
    border: u32,
) {
    let p = theme::palette();
    let bg = if pressed { p.surface } else if hovered { p.pressed } else { p.control };
    theme::round_rect(mem, r, rad, false, border, card_bg);
    let inner = RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 };
    theme::round_rect(mem, inner, (rad - 1).max(1), false, bg, border);
    SetTextColor(mem, p.text);
    let mut tr = r;
    let w = wide(label);
    DrawTextW(mem, w.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
}

unsafe fn paint(hwnd: HWND, st: &mut State) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        EndPaint(hwnd, &ps);
        return;
    }

    let dpi = GetDpiForWindow(hwnd).max(96);
    let s = |v: i32| muldiv(v, dpi as i32, 96);
    let p = theme::palette();

    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, w, h);
    let old_bmp = SelectObject(mem, bmp);

    let bg = p.edit_bg;
    let card_bg = p.surface;
    let border = p.separator;
    theme::fill(mem, &rc, bg);

    let is_binary = matches!(st.kind, GateKind::Binary { .. });
    let base_w = if is_binary { 480 } else { 440 };
    let card_w = s(base_w).min(w - s(32)).max(s(280));
    let card_h = s(if is_binary { 206 } else { 196 });
    let cx = (w - card_w) / 2;
    let cy = ((h - card_h) / 2).max(s(16));
    let card = RECT { left: cx, top: cy, right: cx + card_w, bottom: cy + card_h };

    theme::round_rect(mem, card, s(p.radius), false, border, bg);
    let inner = RECT { left: card.left + 1, top: card.top + 1, right: card.right - 1, bottom: card.bottom - 1 };
    theme::round_rect(mem, inner, s(p.radius) - 1, false, card_bg, border);

    SetBkMode(mem, TRANSPARENT as i32);

    let face = theme::ui_face();
    let title_font = theme::font_weight(face, 16, dpi, 600);
    let body_font = theme::font(face, 13, dpi);
    let btn_font = theme::font_weight(face, 13, dpi, 600);

    let old_font = SelectObject(mem, title_font);
    SetTextColor(mem, p.text);
    let mut r_title = RECT {
        left: card.left + s(24),
        top: card.top + s(22),
        right: card.right - s(24),
        bottom: card.top + s(50),
    };
    let title = format!("{} ({})", st.name, st.size_text);
    let tw = wide(&title);
    DrawTextW(mem, tw.as_ptr(), -1, &mut r_title, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    SelectObject(mem, body_font);
    SetTextColor(mem, p.text_secondary);
    let mut r_body = RECT {
        left: card.left + s(24),
        top: card.top + s(58),
        right: card.right - s(24),
        bottom: card.top + s(134),
    };
    let body = match st.kind {
        GateKind::Large => {
            "This file is very large and may take a moment to load. Syntax highlighting and JSON auto-formatting will be turned off to keep editing responsive."
        }
        GateKind::Binary { also_large: false } => {
            "This file is binary or uses an unsupported text encoding, so it will not display cleanly as text. Opening it as text is read-only to prevent corrupting the file."
        }
        GateKind::Binary { also_large: true } => {
            "This file is binary and very large. You can inspect it safely in hex, or open it as read-only text with syntax highlighting turned off."
        }
    };
    let bw = wide(body);
    DrawTextW(mem, bw.as_ptr(), -1, &mut r_body, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);

    let btn_h = s(34);
    let gap = s(10);
    let by = card.bottom - s(22) - btn_h;
    let open_label = if is_binary { "Open as text" } else { "Open file" };
    let open_w = s(if is_binary { 116 } else { 108 });
    let close_w = s(100);
    st.open_rect = RECT { left: card.left + s(24), top: by, right: card.left + s(24) + open_w, bottom: by + btn_h };
    if is_binary {
        let hex_w = s(96);
        st.hex_rect = RECT { left: st.open_rect.right + gap, top: by, right: st.open_rect.right + gap + hex_w, bottom: by + btn_h };
        st.close_rect = RECT { left: st.hex_rect.right + gap, top: by, right: st.hex_rect.right + gap + close_w, bottom: by + btn_h };
    } else {
        st.hex_rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        st.close_rect = RECT { left: st.open_rect.right + gap, top: by, right: st.open_rect.right + gap + close_w, bottom: by + btn_h };
    }

    let open_bg = match (st.hover == Btn::Open, st.pressed == Btn::Open) {
        (_, true) => theme::mix(p.accent_fill, card_bg, 0.24),
        (true, _) => theme::mix(p.accent_fill, card_bg, 0.12),
        _ => p.accent_fill,
    };
    theme::round_rect(mem, st.open_rect, s(p.radius / 2), false, open_bg, card_bg);
    SelectObject(mem, btn_font);
    SetTextColor(mem, p.on_accent);
    let mut r_open = st.open_rect;
    let ow = wide(open_label);
    DrawTextW(mem, ow.as_ptr(), -1, &mut r_open, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    if is_binary {
        paint_secondary_btn(mem, st.hex_rect, "View hex", s(p.radius / 2), st.hover == Btn::Hex, st.pressed == Btn::Hex, card_bg, border);
    }
    paint_secondary_btn(mem, st.close_rect, "Close tab", s(p.radius / 2), st.hover == Btn::Close, st.pressed == Btn::Close, card_bg, border);

    SelectObject(mem, old_font);
    DeleteObject(title_font);
    DeleteObject(body_font);
    DeleteObject(btn_font);

    BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old_bmp);
    DeleteObject(bmp);
    DeleteDC(mem);
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return 1;
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(hwnd, st);
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if !st.tracking {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                st.tracking = true;
            }
            let h = hit(st, x, y);
            if h != st.hover {
                st.hover = h;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking = false;
            if st.hover != Btn::None || st.pressed != Btn::None {
                st.hover = Btn::None;
                st.pressed = Btn::None;
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(hwnd);
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            st.pressed = hit(st, x, y);
            InvalidateRect(hwnd, std::ptr::null(), 0);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let up = hit(st, x, y);
            let was = st.pressed;
            st.pressed = Btn::None;
            InvalidateRect(hwnd, std::ptr::null(), 0);
            if up != Btn::None && up == was {
                let post = match up {
                    Btn::Open => WM_GATE_OPEN,
                    Btn::Hex => WM_GATE_HEX,
                    Btn::Close => WM_GATE_CLOSE,
                    Btn::None => 0,
                };
                if post != 0 {
                    PostMessageW(st.parent, post, hwnd as WPARAM, 0);
                }
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_RETURN {
                PostMessageW(st.parent, WM_GATE_OPEN, hwnd as WPARAM, 0);
                return 0;
            } else if vk == VK_ESCAPE {
                PostMessageW(st.parent, WM_GATE_CLOSE, hwnd as WPARAM, 0);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
