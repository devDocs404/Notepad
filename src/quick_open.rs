//! Quick Open (Ctrl+Shift+P): lightweight fuzzy file picker over the active
//! folder pane root (or the active file's parent folder).

use crate::{dialogs, theme, wide};
use np_core::fuzzy::{collect_files, filter_files};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, DrawTextW, FillRect, FrameRect, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HBRUSH, HDC,
    HFONT, OPAQUE, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAX_FILES: usize = 4000;
const MAX_SHOWN: usize = 60;

const ID_FILTER: usize = 201;
const ID_LIST: usize = 202;

struct State {
    files: Vec<String>,
    shown: Vec<String>,
    chosen: Option<String>,
    done: bool,
    edit: HWND,
    list: HWND,
    font: HFONT,
    bg_brush: HBRUSH,
    ctrl_brush: HBRUSH,
    sel_brush: HBRUSH,
    sep_brush: HBRUSH,
    accent_brush: HBRUSH,
    bg_color: COLORREF,
    ctrl_color: COLORREF,
    fg_color: COLORREF,
    pad_x: i32,
    accent_w: i32,
    edit_frame: RECT,
    list_frame: RECT,
    orig_edit_proc: WNDPROC,
}

static mut STATE: *mut State = std::ptr::null_mut();

/// Open the Quick Open modal dialog and return the chosen full path, if any.
pub fn show(owner: HWND, root: &Path, show_hidden: bool) -> Option<PathBuf> {
    let files = collect_files(root, show_hidden, MAX_FILES);
    if files.is_empty() {
        return None;
    }
    let pal = theme::palette();
    let dpi = unsafe { GetDpiForWindow(owner).max(96) };
    let s = |v: i32| (v * dpi as i32 + 48) / 96;

    let class = wide("NotepadQuickOpen");
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: dialogs::hinstance(),
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        RegisterClassExW(&wc);

        let font = theme::font(theme::ui_face(), 14, dpi);
        let bg_brush = CreateSolidBrush(pal.strip);
        let ctrl_brush = CreateSolidBrush(pal.surface);
        let sel_brush = CreateSolidBrush(pal.selection);
        let sep_brush = CreateSolidBrush(pal.separator);
        let accent_brush = CreateSolidBrush(pal.accent);

        let mut st = Box::new(State {
            files,
            shown: Vec::new(),
            chosen: None,
            done: false,
            edit: std::ptr::null_mut(),
            list: std::ptr::null_mut(),
            font,
            bg_brush,
            ctrl_brush,
            sel_brush,
            sep_brush,
            accent_brush,
            bg_color: pal.strip,
            ctrl_color: pal.surface,
            fg_color: pal.text,
            pad_x: s(10),
            accent_w: s(3).max(2),
            edit_frame: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            list_frame: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            orig_edit_proc: None,
        });
        STATE = &mut *st;

        let w = s(480);
        let h = s(360);
        let title = wide("Quick open");
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0, 0, w, h,
            owner,
            std::ptr::null_mut(),
            dialogs::hinstance(),
            std::ptr::null(),
        );
        theme::apply_window(hwnd);

        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let pad = s(10);
        let eh = s(26);
        let cw = rc.right - pad * 2;
        let ly = pad + eh + s(10);
        let lh = rc.bottom - ly - pad;
        st.edit_frame = RECT { left: pad - 1, top: pad - 1, right: pad + cw + 1, bottom: pad + eh + 1 };
        st.list_frame = RECT { left: pad - 1, top: ly - 1, right: pad + cw + 1, bottom: ly + lh + 1 };

        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | 0x0080u32 /* ES_AUTOHSCROLL */,
            pad, pad, cw, eh,
            hwnd,
            ID_FILTER as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        let list = CreateWindowExW(
            0,
            wide("LISTBOX").as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_TABSTOP | 0x0151u32 /* LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS */,
            pad, ly, cw, lh,
            hwnd,
            ID_LIST as HMENU,
            dialogs::hinstance(),
            std::ptr::null(),
        );
        SendMessageW(edit, WM_SETFONT, font as WPARAM, 0);
        let m = (s(6) as usize) | ((s(6) as usize) << 16);
        SendMessageW(edit, 0x00D3u32 /* EM_SETMARGINS */, 3, m as LPARAM);
        SendMessageW(list, WM_SETFONT, font as WPARAM, 0);
        SendMessageW(list, 0x01A0u32 /* LB_SETITEMHEIGHT */, 0, s(26) as LPARAM);
        theme::apply_control(list, "Explorer");

        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        st.edit = edit;
        st.list = list;
        st.orig_edit_proc = std::mem::transmute::<isize, WNDPROC>(prev);

        refill(&mut st, "");
        dialogs::center_on_owner(hwnd);
        EnableWindow(owner, 0);
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(edit);

        let mut msg: MSG = std::mem::zeroed();
        while !st.done && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        EnableWindow(owner, 1);
        DestroyWindow(hwnd);
        SetFocus(owner);
        DeleteObject(font);
        DeleteObject(bg_brush);
        DeleteObject(ctrl_brush);
        DeleteObject(sel_brush);
        DeleteObject(sep_brush);
        DeleteObject(accent_brush);
        STATE = std::ptr::null_mut();

        st.chosen.map(|rel| root.join(rel.replace('/', "\\")))
    }
}

unsafe fn refill(st: &mut State, query: &str) {
    SendMessageW(st.list, WM_SETREDRAW, 0, 0);
    SendMessageW(st.list, 0x0184u32, 0, 0);
    st.shown = filter_files(&st.files, query, MAX_SHOWN)
        .into_iter()
        .map(String::from)
        .collect();
    for item in &st.shown {
        let w = wide(item);
        SendMessageW(st.list, 0x0180u32, 0, w.as_ptr() as LPARAM);
    }
    if !st.shown.is_empty() {
        SendMessageW(st.list, 0x0186u32, 0, 0);
    }
    SendMessageW(st.list, WM_SETREDRAW, 1, 0);
}

unsafe fn accept(st: &mut State) {
    let idx = SendMessageW(st.list, 0x0188u32, 0, 0);
    if idx >= 0 && (idx as usize) < st.shown.len() {
        st.chosen = Some(st.shown[idx as usize].clone());
    }
    st.done = true;
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if STATE.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *STATE;
    if msg == WM_KEYDOWN {
        let vk = wp as u16;
        if vk == VK_ESCAPE {
            st.done = true;
            return 0;
        }
        if vk == VK_RETURN {
            accept(st);
            return 0;
        }
        if vk == VK_DOWN || vk == VK_UP {
            let cur = SendMessageW(st.list, 0x0188u32, 0, 0);
            let count = st.shown.len() as isize;
            if count > 0 {
                let next = if vk == VK_DOWN { (cur + 1).min(count - 1) } else { (cur - 1).max(0) };
                SendMessageW(st.list, 0x0186u32, next as WPARAM, 0);
            }
            return 0;
        }
    }
    CallWindowProcW(st.orig_edit_proc, hwnd, msg, wp, lp)
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if STATE.is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let st = &mut *STATE;
    match msg {
        WM_CLOSE => {
            st.done = true;
            0
        }
        WM_ERASEBKGND => {
            let hdc = wp as HDC;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            FillRect(hdc, &rc, st.bg_brush);
            FrameRect(hdc, &st.edit_frame, st.sep_brush);
            FrameRect(hdc, &st.list_frame, st.sep_brush);
            1
        }
        WM_DRAWITEM => {
            let dis = &*(lp as *const DRAWITEMSTRUCT);
            if dis.itemID == u32::MAX {
                return 1;
            }
            let selected = (dis.itemState & 0x0001) != 0;
            FillRect(dis.hDC, &dis.rcItem, if selected { st.sel_brush } else { st.ctrl_brush });
            if selected {
                let bar = RECT {
                    left: dis.rcItem.left,
                    top: dis.rcItem.top + 3,
                    right: dis.rcItem.left + st.accent_w,
                    bottom: dis.rcItem.bottom - 3,
                };
                FillRect(dis.hDC, &bar, st.accent_brush);
            }
            if let Some(item) = st.shown.get(dis.itemID as usize) {
                let mut tr = dis.rcItem;
                tr.left += st.pad_x;
                tr.right -= st.pad_x / 2;
                let prev = SelectObject(dis.hDC, st.font);
                SetBkMode(dis.hDC, TRANSPARENT as i32);
                SetTextColor(dis.hDC, st.fg_color);
                let w = wide(item);
                DrawTextW(
                    dis.hDC,
                    w.as_ptr(),
                    (w.len().saturating_sub(1)) as i32,
                    &mut tr,
                    DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                SelectObject(dis.hDC, prev);
            }
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wp as HDC;
            SetTextColor(hdc, st.fg_color);
            SetBkColor(hdc, st.ctrl_color);
            SetBkMode(hdc, OPAQUE as i32);
            st.ctrl_brush as LRESULT
        }
        WM_CTLCOLORSTATIC => {
            let hdc = wp as HDC;
            SetTextColor(hdc, st.fg_color);
            SetBkColor(hdc, st.bg_color);
            st.bg_brush as LRESULT
        }
        WM_COMMAND => {
            let id = wp & 0xFFFF;
            let code = ((wp >> 16) & 0xFFFF) as u32;
            if id == ID_FILTER && code == EN_CHANGE {
                let q = dialogs::get_text(st.edit);
                refill(st, &q);
            } else if id == ID_LIST && code == 2u32 /* LBN_DBLCLK */ {
                accept(st);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
