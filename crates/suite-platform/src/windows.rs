//! Windows.

use crate::print::{rows, Row, NO_ROOM};
use crate::Print;
use std::cell::Cell;
use std::ffi::OsStr;
use std::io::{Error, Result};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::*;
use windows_core::{implement, Interface, Ref, GUID, HRESULT, HSTRING, PCWSTR};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_UNABLE_TO_MOVE_REPLACEMENT, HANDLE, HGLOBAL, HWND, RECT};
use windows_sys::Win32::Globalization::{GetDateFormatW, GetTimeFormatW, DATE_SHORTDATE, LOCALE_USER_DEFAULT, TIME_NOSECONDS};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
use windows_sys::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn folder(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(default))
}

pub fn config_parent() -> PathBuf {
    folder("APPDATA", r"AppData\Roaming")
}

pub fn data_parent() -> PathBuf {
    folder("LOCALAPPDATA", r"AppData\Local")
}

/// COM for this thread while it lives. Harmless when the thread has it already.
struct Com(bool);

impl Com {
    fn new() -> Com {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub fn open(target: &OsStr) -> Result<()> {
    let _com = Com::new();
    let r = unsafe { ShellExecuteW(null_mut(), null(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL) };
    if r as usize > 32 {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}

pub fn reveal(path: &Path) -> Result<()> {
    let _com = Com::new();
    unsafe {
        let item = ILCreateFromPathW(wide(path).as_ptr());
        if item.is_null() {
            return Err(Error::last_os_error());
        }
        let r = SHOpenFolderAndSelectItems(item, 0, null(), 0);
        ILFree(item);
        Ok(HRESULT(r).ok()?)
    }
}

/// Stops the deletion of what doesn't fit into a recycle bin, or lies on a drive without one:
/// Windows would delete that for good.
#[implement(IFileOperationProgressSink)]
struct OnlyRecycle;

#[rustfmt::skip]
impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> windows_core::Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 { Ok(()) } else { Err(windows::Win32::Foundation::E_ABORT.into()) }
    }
    fn StartOperations(&self) -> windows_core::Result<()> { Ok(()) }
    fn FinishOperations(&self, _: HRESULT) -> windows_core::Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows_core::Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows_core::Result<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows_core::Result<()> { Ok(()) }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> windows_core::Result<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows_core::Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows_core::Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows_core::Result<()> { Ok(()) }
    fn ResetTimer(&self) -> windows_core::Result<()> { Ok(()) }
    fn PauseTimer(&self) -> windows_core::Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> windows_core::Result<()> { Ok(()) }
}

pub fn trash(path: &Path) -> Result<()> {
    let _com = Com::new();
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        op.SetOperationFlags(FOF_NO_UI | FOF_ALLOWUNDO | FOFX_EARLYFAILURE | FOFX_RECYCLEONDELETE)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let sink: IFileOperationProgressSink = OnlyRecycle.into();
        op.DeleteItem(&item, &sink)?;
        op.PerformOperations()?;
        if op.GetAnyOperationsAborted()?.as_bool() || path.symlink_metadata().is_ok() {
            return Err(Error::other("This can't be moved to the recycle bin."));
        }
    }
    Ok(())
}

pub fn replace_file(new: &Path, target: &Path) -> Result<()> {
    // The file itself, not a link to it.
    let target = &if target.is_symlink() { target.canonicalize()? } else { target.to_path_buf() };
    if unsafe { ReplaceFileW(wide(target).as_ptr(), wide(new).as_ptr(), null(), REPLACEFILE_IGNORE_MERGE_ERRORS, null(), null()) } != 0 {
        return Ok(());
    }
    let e = Error::last_os_error();
    // It can fail between its two steps, with the old file gone: then only the new name is missing.
    if e.raw_os_error() == Some(ERROR_UNABLE_TO_MOVE_REPLACEMENT as i32) && !target.exists() {
        return std::fs::rename(new, target);
    }
    Err(e)
}

/// The taskbar groups this program's windows, and keeps their recent files, under `id`.
pub fn set_app_id(id: &str) {
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide(id).as_ptr()) };
}

/// Puts a file in the recent list of the taskbar button of `id`. A click there starts this program with it.
/// As a link, since Windows leaves out a plain path whose type belongs to another program. Takes a few
/// milliseconds: call it on a thread.
pub fn add_recent(id: &str, path: &Path) {
    let _com = Com::new();
    let _ = recent_link(id, path);
}

fn recent_link(id: &str, path: &Path) -> windows_core::Result<()> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::{StructuredStorage::PROPVARIANT, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
    let exe = HSTRING::from(std::env::current_exe().unwrap_or_default().as_os_str());
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    let mut args = std::ffi::OsString::from("\"");
    args.push(path);
    args.push("\"");
    let id = wide(id);
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&exe)?;
        link.SetArguments(&HSTRING::from(args.as_os_str()))?;
        link.SetDescription(&HSTRING::from(path.as_os_str()))?;
        link.SetIconLocation(&exe, 0)?;
        let store: IPropertyStore = link.cast()?;
        store.SetValue(&TITLE, &PROPVARIANT::from(name.as_str()))?;
        store.Commit()?;
        // SHARDAPPIDINFOLINK: the link, then the id.
        let info = [link.as_raw().cast_const(), id.as_ptr().cast()];
        SHAddToRecentDocs(SHARD_APPIDINFOLINK.0 as u32, Some(info.as_ptr().cast()));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndSession {
    /// The user signs out, or an installer wants to replace the program: may it end?
    Asked,
    /// It does. Windows may stop the program at any time after this.
    Now,
}

type OnEnd = Box<dyn Fn(EndSession) -> bool>;

/// Tells `f` when Windows wants the program to end. Its answer to `Asked`: true lets it. It is called from
/// inside the event loop, so it only takes notes. Call this once, on the thread of the window.
pub fn on_end_session(window: &dyn crate::Parent, f: impl Fn(EndSession) -> bool + 'static) {
    let Some(raw_window_handle::RawWindowHandle::Win32(h)) = window.window_handle().ok().map(|h| h.as_raw()) else { return };
    let f: Box<OnEnd> = Box::new(Box::new(f));
    // Lives as long as the program.
    unsafe { windows_sys::Win32::UI::Shell::SetWindowSubclass(h.hwnd.get() as HWND, Some(end_proc), 1, Box::into_raw(f) as usize) };
}

unsafe extern "system" fn end_proc(w: HWND, msg: u32, wp: usize, lp: isize, _: usize, f: usize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_ENDSESSION, WM_QUERYENDSESSION};
    let f = &*(f as *const OnEnd);
    match msg {
        WM_QUERYENDSESSION => f(EndSession::Asked) as isize,
        WM_ENDSESSION => {
            if wp != 0 {
                f(EndSession::Now);
            }
            0
        }
        _ => windows_sys::Win32::UI::Shell::DefSubclassProc(w, msg, wp, lp),
    }
}

// ---------------------------------------------------------------- one window for all files

/// Marks our own kind of WM_COPYDATA.
const HANDED: usize = 0x5355_4954;
const HANDED_MAX: u32 = 1 << 20;

/// The window property that says which program and profile a window belongs to.
fn mark(id: &str) -> Vec<u16> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    id.hash(&mut h);
    wide(format!("suite-window-{:016x}", h.finish()))
}

/// Lets a later start of the program hand its files to this window: `f` gets the text of `hand_over` with the
/// same `id`, and the window comes to the front. `f` is called from inside the event loop, so it only takes
/// notes. Call this once, on the thread of the window.
pub fn on_handed_over(window: &dyn crate::Parent, id: &str, f: impl Fn(String) + 'static) {
    let Some(w) = hwnd(window) else { return };
    let f: Box<OnHanded> = Box::new(Box::new(f));
    // Lives as long as the program.
    unsafe {
        windows_sys::Win32::UI::Shell::SetWindowSubclass(w, Some(handed_proc), 2, Box::into_raw(f) as usize);
        windows_sys::Win32::UI::WindowsAndMessaging::SetPropW(w, mark(id).as_ptr(), 1 as HANDLE);
    }
}

type OnHanded = Box<dyn Fn(String)>;

unsafe extern "system" fn handed_proc(w: HWND, msg: u32, wp: usize, lp: isize, _: usize, f: usize) -> isize {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_COPYDATA && lp != 0 {
        let d = &*(lp as *const COPYDATASTRUCT);
        if d.dwData == HANDED && d.cbData <= HANDED_MAX && (d.cbData == 0 || !d.lpData.is_null()) {
            let bytes = if d.cbData == 0 { &[] } else { std::slice::from_raw_parts(d.lpData.cast::<u8>(), d.cbData as usize) };
            (*(f as *const OnHanded))(String::from_utf8_lossy(bytes).into_owned());
            to_front(w);
            return 1;
        }
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(w, msg, wp, lp)
}

/// Gives `text` to the window of `id` that was used last. None: there is no such window. False: it did not
/// take it, such as one that runs as administrator.
pub fn hand_over(id: &str, text: &str) -> Option<bool> {
    let w = marked(&mark(id), null_mut());
    (!w.is_null()).then(|| send(w, text))
}

/// The first window that `f` wants, from the top one down.
fn find_window(mut f: impl FnMut(HWND) -> bool) -> HWND {
    struct Search<'a>(&'a mut dyn FnMut(HWND) -> bool, HWND);
    unsafe extern "system" fn each(w: HWND, s: isize) -> i32 {
        let s = &mut *(s as *mut Search);
        if !(s.0)(w) {
            return 1;
        }
        s.1 = w;
        0
    }
    let mut s = Search(&mut f, null_mut());
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows(Some(each), &raw mut s as isize) };
    s.1
}

/// The window with this mark that was used last, but not `own`.
fn marked(mark: &[u16], own: HWND) -> HWND {
    find_window(|w| w != own && unsafe { !windows_sys::Win32::UI::WindowsAndMessaging::GetPropW(w, mark.as_ptr()).is_null() })
}

fn send(w: HWND, text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetWindowThreadProcessId, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA};
    unsafe {
        // The user just used this program, so it may come to the front. It passes that on.
        let mut process = 0;
        GetWindowThreadProcessId(w, &mut process);
        AllowSetForegroundWindow(process);
        let d = COPYDATASTRUCT { dwData: HANDED, cbData: text.len() as u32, lpData: text.as_ptr().cast_mut().cast() };
        let mut answer = 0;
        let sent = SendMessageTimeoutW(w, WM_COPYDATA, 0, &raw const d as isize, SMTO_ABORTIFHUNG, 5000, &mut answer);
        sent != 0 && answer == 1
    }
}

// ---------------------------------------------------------------- a tab that is dropped on another window

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// A tab of another window hangs over the top of this one, or no longer does.
    Over(bool),
    /// This window was carried by its tab and let go over the top of another one: `give` reaches that.
    Dropped,
}

/// The mark of the windows that belong together, the height of the top part, the message for `Over`.
struct Joins {
    mark: Vec<u16>,
    top: f32,
    message: u32,
    f: Box<dyn Fn(Join)>,
}

thread_local! {
    /// The window under the dragged tab, and the last one that was.
    static OVER: Cell<(HWND, HWND)> = const { Cell::new((null_mut(), null_mut())) };
    /// The window follows the mouse by its only tab. Then where it was.
    static CARRY: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

fn join_message() -> u32 {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(wide("suite-tab-over").as_ptr()) }
}

/// Lets tabs move between the windows with this `id`. `top`: the height of the part to drop them on, at 100%.
/// `f` is called from inside the event loop, so it only takes notes. Call this once, on the thread of the window.
pub fn on_join(window: &dyn crate::Parent, id: &str, top: f32, f: impl Fn(Join) + 'static) {
    let Some(w) = hwnd(window) else { return };
    let j = Box::new(Joins { mark: mark(id), top, message: join_message(), f: Box::new(f) });
    // Lives as long as the program.
    unsafe { windows_sys::Win32::UI::Shell::SetWindowSubclass(w, Some(join_proc), 3, Box::into_raw(j) as usize) };
}

unsafe extern "system" fn join_proc(w: HWND, msg: u32, wp: usize, lp: isize, _: usize, j: usize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{WM_EXITSIZEMOVE, WM_MOVING};
    let j = &*(j as *const Joins);
    if msg == j.message {
        (j.f)(Join::Over(wp != 0));
        return 0;
    }
    match msg {
        WM_MOVING if CARRY.get().is_some() => set_over(w, under_mouse(w, &j.mark, j.top, true), true),
        WM_EXITSIZEMOVE => {
            if let Some(from) = CARRY.take() {
                // After Escape the window is back at its old place.
                let to = if corner(w) == from { null_mut() } else { under_mouse(w, &j.mark, j.top, true) };
                set_over(w, to, true);
                set_over(w, null_mut(), true);
                if !to.is_null() {
                    (j.f)(Join::Dropped);
                }
            }
        }
        _ => {}
    }
    windows_sys::Win32::UI::Shell::DefSubclassProc(w, msg, wp, lp)
}

fn corner(w: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(w, &mut r) };
    (r.left, r.top)
}

/// The window with this mark whose top part is under the mouse, with nothing else in between.
fn under_mouse(own: HWND, mark: &[u16], top: f32, through_own: bool) -> HWND {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let w = find_window(|w| {
            if w == own && through_own || IsWindowVisible(w) == 0 || IsIconic(w) != 0 || GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
                return false;
            }
            let mut r = RECT::default();
            GetWindowRect(w, &mut r);
            if !(r.left..r.right).contains(&p.x) || !(r.top..r.bottom).contains(&p.y) {
                return false;
            }
            // Windows of the store's apps and of other desktops are there, but not on the screen.
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(w, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
            cloaked == 0
        });
        if w.is_null() || w == own || GetPropW(w, mark.as_ptr()).is_null() {
            return null_mut();
        }
        let mut c = POINT::default();
        ClientToScreen(w, &mut c);
        if ((p.y - c.y) as f32) < top * GetDpiForWindow(w) as f32 / 96.0 { w } else { null_mut() }
    }
}

/// Tells the windows that the tab came or went. A carried window lets the other one shine through.
fn set_over(own: HWND, to: HWND, carried: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let (old, last) = OVER.get();
    if to == old {
        return;
    }
    OVER.set((to, if to.is_null() { last } else { to }));
    unsafe {
        for (w, on) in [(old, 0), (to, 1)] {
            if !w.is_null() {
                PostMessageW(w, join_message(), on, 0);
            }
        }
        if carried {
            let look = GetWindowLongW(own, GWL_EXSTYLE);
            if to.is_null() {
                SetWindowLongW(own, GWL_EXSTYLE, look & !(WS_EX_LAYERED as i32));
                RedrawWindow(own, null(), null_mut(), RDW_INVALIDATE | RDW_FRAME);
            } else {
                SetWindowLongW(own, GWL_EXSTYLE, look | WS_EX_LAYERED as i32);
                SetLayeredWindowAttributes(own, 0, 150, LWA_ALPHA);
            }
        }
    }
}

/// Says how the next move of the window is meant: true, its only tab takes it along and can be dropped.
pub fn carry(window: &dyn crate::Parent, on: bool) {
    CARRY.set(hwnd(window).filter(|_| on).map(corner));
}

/// While a tab is dragged with the mouse: is it over the top of another window with this `id`?
pub fn over(window: &dyn crate::Parent, id: &str, top: f32) -> bool {
    let Some(w) = hwnd(window) else { return false };
    let to = under_mouse(w, &mark(id), top, false);
    set_over(w, to, false);
    !to.is_null()
}

/// The tab of `over` was dropped or went back.
pub fn leave(window: &dyn crate::Parent) {
    if let Some(w) = hwnd(window) {
        set_over(w, null_mut(), false);
    }
}

/// Is there another window with this `id`?
pub fn others(window: &dyn crate::Parent, id: &str) -> bool {
    hwnd(window).is_some_and(|w| !marked(&mark(id), w).is_null())
}

/// Gives `text` to the window that the tab was dropped on (see `on_handed_over`), or without `dropped`
/// to the other window that was used last.
pub fn give(window: &dyn crate::Parent, id: &str, dropped: bool, text: &str) -> bool {
    let Some(own) = hwnd(window) else { return false };
    let w = if dropped { OVER.get().1 } else { marked(&mark(id), own) };
    !w.is_null() && send(w, text)
}

fn hwnd(window: &dyn crate::Parent) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => None,
    }
}

/// Brings the window over all others and gives it the keyboard.
pub fn raise(window: &dyn crate::Parent) {
    if let Some(w) = hwnd(window) {
        unsafe { to_front(w) };
    }
}

unsafe fn to_front(w: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetLastActivePopup, IsIconic, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_RESTORE};
    if IsIconic(w) != 0 {
        ShowWindow(w, SW_RESTORE);
    }
    // Its open dialog, if it has one: the window itself takes no input then.
    if SetForegroundWindow(GetLastActivePopup(w)) == 0 {
        // Windows keeps the keyboard where it is, but the window can still be seen.
        for z in [HWND_TOPMOST, HWND_NOTOPMOST] {
            SetWindowPos(w, z, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

pub fn local_time() -> (u16, u8, u8, u8, u8) {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    (t.wYear, t.wMonth as u8, t.wDay as u8, t.wHour as u8, t.wMinute as u8)
}

pub fn time_date_text() -> String {
    let (mut time, mut date) = ([0u16; 80], [0u16; 80]);
    let (t, d) = unsafe {
        (
            GetTimeFormatW(LOCALE_USER_DEFAULT, TIME_NOSECONDS, null(), null(), time.as_mut_ptr(), 80),
            GetDateFormatW(LOCALE_USER_DEFAULT, DATE_SHORTDATE, null(), null(), date.as_mut_ptr(), 80),
        )
    };
    let text = |s: &[u16], n: i32| String::from_utf16_lossy(&s[..n.max(1) as usize - 1]);
    format!("{} {}", text(&time, t), text(&date, d))
}

pub fn reduced_motion() -> bool {
    let mut on = 1i32;
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) != 0 && on == 0 }
}

/// Closes a WinHTTP handle when dropped.
struct Http(*mut core::ffi::c_void);

impl Drop for Http {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// Status and body.
pub fn https_get(host: &str, path: &str, agent: &str) -> std::result::Result<(u32, String), String> {
    let fail = |what: &str| format!("{what} failed (error {}).", unsafe { GetLastError() });
    unsafe {
        let session = Http(WinHttpOpen(wide(agent).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0));
        if session.0.is_null() {
            return Err(fail("Starting WinHTTP"));
        }
        WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 10000);
        let conn = Http(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return Err(fail("Connecting"));
        }
        let req = Http(WinHttpOpenRequest(conn.0, wide("GET").as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err(fail("Opening the request"));
        }
        WinHttpAddRequestHeaders(req.0, wide("Accept: application/vnd.github+json\r\n").as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req.0, null_mut()) == 0 {
            return Err(fail("Reaching GitHub"));
        }
        let (mut status, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, null_mut());
        let mut body = Vec::new();
        loop {
            let (mut buf, mut got) = ([0u8; 8192], 0u32);
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got) == 0 {
                return Err(fail("Reading the reply"));
            }
            if got == 0 || body.len() > 4 << 20 {
                break;
            }
            body.extend_from_slice(&buf[..got as usize]);
        }
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    }
}

// ---------------------------------------------------------------- printing

thread_local! {
    /// The printer and its settings from the last print dialog, for the next one.
    static PRINTER: Cell<(HGLOBAL, HGLOBAL)> = const { Cell::new((null_mut(), null_mut())) };
}

pub fn print(parent: Option<&dyn crate::Parent>, p: &Print) -> std::result::Result<bool, String> {
    let owner = match parent.and_then(|w| w.window_handle().ok()).map(|h| h.as_raw()) {
        Some(raw_window_handle::RawWindowHandle::Win32(h)) => h.hwnd.get() as HWND,
        _ => null_mut(),
    };
    unsafe {
        let mut pd: PRINTDLGW = std::mem::zeroed();
        pd.lStructSize = size_of::<PRINTDLGW>() as u32;
        pd.hwndOwner = owner;
        (pd.hDevMode, pd.hDevNames) = PRINTER.get();
        pd.Flags = PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
        let ok = PrintDlgW(&mut pd) != 0;
        PRINTER.set((pd.hDevMode, pd.hDevNames));
        if !ok {
            return if CommDlgExtendedError() == 0 { Ok(false) } else { Err("No printer is available.".into()) };
        }
        if pd.hDC.is_null() {
            return Err("Could not open the printer.".into());
        }
        let r = print_job(pd.hDC, p);
        DeleteDC(pd.hDC);
        r.map(|()| true)
    }
}

unsafe fn print_job(hdc: HDC, p: &Print) -> std::result::Result<(), String> {
    // The margins count from the edge of the paper, drawing from where the printer can print.
    let caps = |what: u32| GetDeviceCaps(hdc, what as i32);
    let [left, top, right, bottom] = p.margins_mm;
    let dots = |mm: f32, dpi: u32| (mm / 25.4 * caps(dpi) as f32).round() as i32;
    let (off_x, off_y) = (caps(PHYSICALOFFSETX), caps(PHYSICALOFFSETY));
    let page = RECT {
        left: (dots(left, LOGPIXELSX) - off_x).max(0),
        top: (dots(top, LOGPIXELSY) - off_y).max(0),
        right: (caps(PHYSICALWIDTH) - dots(right, LOGPIXELSX) - off_x).min(caps(HORZRES)),
        bottom: (caps(PHYSICALHEIGHT) - dots(bottom, LOGPIXELSY) - off_y).min(caps(VERTRES)),
    };
    let pages = Pages::new(hdc, p, page)?;
    let name = wide(p.title);
    let mut doc: DOCINFOW = std::mem::zeroed();
    doc.cbSize = size_of::<DOCINFOW>() as i32;
    doc.lpszDocName = name.as_ptr();
    if StartDocW(hdc, &doc) <= 0 {
        return Err("Printing could not start.".into());
    }
    for n in 0..pages.count() {
        if StartPage(hdc) <= 0 {
            AbortDoc(hdc);
            return Err("Printing failed.".into());
        }
        pages.draw(n);
        if EndPage(hdc) <= 0 {
            AbortDoc(hdc);
            return Err("Printing failed.".into());
        }
    }
    if EndDoc(hdc) <= 0 {
        return Err("Printing failed.".into());
    }
    Ok(())
}

/// The text laid out for a device; that has the font selected while this lives.
struct Pages<'a> {
    hdc: HDC,
    p: &'a Print<'a>,
    /// The paper without the margins.
    page: RECT,
    /// Height of a line.
    line: i32,
    per_page: usize,
    rows: Vec<Row>,
    font: HFONT,
    old: HGDIOBJ,
    /// The font file, which may be one that only the app carries.
    file: HANDLE,
}

impl<'a> Pages<'a> {
    unsafe fn new(hdc: HDC, p: &'a Print, page: RECT) -> std::result::Result<Self, String> {
        let mut fonts = 0u32;
        let file = if p.font_data.is_empty() { null_mut() } else { AddFontMemResourceEx(p.font_data.as_ptr().cast(), p.font_data.len() as u32, null(), &raw mut fonts) };
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -(p.points * GetDeviceCaps(hdc, LOGPIXELSY as i32) as f32 / 72.0).round() as i32;
        lf.lfWeight = 400;
        lf.lfCharSet = DEFAULT_CHARSET;
        for (d, s) in lf.lfFaceName.iter_mut().zip(p.font.encode_utf16().take(31)) {
            *d = s;
        }
        let font = CreateFontIndirectW(&lf);
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(hdc, &mut tm);
        let line = (tm.tmHeight + tm.tmExternalLeading).max(1);
        // Two lines each for the title and the page number.
        let per_page = (page.bottom - page.top) / line - 4;
        let width = page.right - page.left;
        let mut pages = Pages { hdc, p, page, line, per_page: per_page.max(1) as usize, rows: Vec::new(), font, old, file };
        if per_page < 1 || width < tm.tmAveCharWidth {
            return Err(NO_ROOM.into());
        }
        pages.rows = rows(p.text, width as f32, (8 * tm.tmAveCharWidth) as f32, p.wrap, |s| advances(hdc, s));
        Ok(pages)
    }

    fn count(&self) -> usize {
        self.rows.len().div_ceil(self.per_page).max(1)
    }

    unsafe fn draw(&self, n: usize) {
        let centered = |text: &str, top: i32| {
            let text: Vec<u16> = text.encode_utf16().collect();
            let mut r = RECT { top, bottom: top + self.line, ..self.page };
            DrawTextW(self.hdc, text.as_ptr(), text.len() as i32, &mut r, DT_CENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
        };
        centered(self.p.title, self.page.top);
        for (i, row) in self.rows.iter().skip(n * self.per_page).take(self.per_page).enumerate() {
            for (x, piece) in row {
                let text: Vec<u16> = self.p.text[piece.clone()].encode_utf16().collect();
                TextOutW(self.hdc, self.page.left + *x as i32, self.page.top + self.line * (i as i32 + 2), text.as_ptr(), text.len() as i32);
            }
        }
        centered(&format!("Page {}", n + 1), self.page.bottom - self.line);
    }
}

impl Drop for Pages<'_> {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old);
            DeleteObject(self.font);
            if !self.file.is_null() {
                RemoveFontMemResourceEx(self.file);
            }
        }
    }
}

/// The width of each character in the selected font.
unsafe fn advances(hdc: HDC, s: &str) -> Vec<f32> {
    let mut out = Vec::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    // The function takes 8192 units at most.
    for part in chars.chunks(4096) {
        let units: Vec<u16> = part.iter().collect::<String>().encode_utf16().collect();
        let mut ends = vec![0i32; units.len()];
        let mut size = std::mem::zeroed();
        GetTextExtentExPointW(hdc, units.as_ptr(), units.len() as i32, 0, null_mut(), ends.as_mut_ptr(), &mut size);
        let (mut unit, mut before) = (0, 0);
        for c in part {
            unit += c.len_utf16();
            out.push((ends[unit - 1] - before) as f32);
            before = ends[unit - 1];
        }
    }
    out
}

// ------------------------------------------------------------ spelling

/// The user's languages, such as "en-IN": the region's first, then those of Windows itself.
pub fn languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let mut b = [0u16; 512];
    let n = unsafe { GetUserDefaultLocaleName(b.as_mut_ptr(), b.len() as i32) }.max(1) as usize - 1;
    let mut all = vec![String::from_utf16_lossy(&b[..n])];
    let (mut count, mut len) = (0, b.len() as u32);
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, b.as_mut_ptr(), &mut len) } != 0 {
        all.extend(b[..len as usize].split(|&u| u == 0).map(String::from_utf16_lossy));
    }
    let mut seen = Vec::new();
    all.retain(|l| !l.is_empty() && !seen.contains(l) && { seen.push(l.clone()); true });
    all
}

/// The checkers of the user's languages. A word is right when one of them knows it.
struct Spelling {
    all: Vec<(crate::spell::Script, windows::Win32::Globalization::ISpellChecker)>,
    /// Last: the checkers go before COM does.
    _com: Com,
}

pub fn spell_checker() -> Option<Box<dyn crate::spell::Checker>> {
    use windows::Win32::Globalization::{ISpellCheckerFactory, SpellCheckerFactory};
    let com = Com::new();
    let factory: ISpellCheckerFactory = unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_ALL) }.ok()?;
    let mut all = Vec::new();
    for l in languages() {
        let Some(script) = crate::spell::Script::of_language(&l) else { continue };
        let tag = HSTRING::from(&l);
        if unsafe { factory.IsSupported(&tag) }.is_ok_and(|b| b.as_bool()) {
            all.extend(unsafe { factory.CreateSpellChecker(&tag) }.ok().map(|c| (script, c)));
        }
    }
    (!all.is_empty()).then(|| Box::new(Spelling { all, _com: com }) as _)
}

impl Spelling {
    fn of(&self, word: &str) -> impl Iterator<Item = &windows::Win32::Globalization::ISpellChecker> {
        let script = crate::spell::Script::of_word(word);
        self.all.iter().filter(move |c| Some(c.0) == script).map(|c| &c.1)
    }
}

impl crate::spell::Checker for Spelling {
    fn wrong(&self, word: &str) -> bool {
        let text = HSTRING::from(word);
        let mut any = false;
        for c in self.of(word) {
            let mut first = None;
            let known = unsafe { c.Check(&text).map(|e| e.Next(&mut first)) };
            if known.is_err() || first.is_none() {
                return false;
            }
            any = true;
        }
        any
    }

    fn suggest(&self, word: &str) -> Vec<String> {
        let text = HSTRING::from(word);
        let mut out = Vec::new();
        for c in self.of(word) {
            let Ok(list) = (unsafe { c.Suggest(&text) }) else { continue };
            loop {
                let (mut one, mut n) = ([windows_core::PWSTR::null()], 0);
                let _ = unsafe { list.Next(&mut one, Some(&mut n)) };
                if n == 0 || one[0].is_null() {
                    break;
                }
                let s = unsafe { one[0].to_string() };
                unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(one[0].0 as _)) };
                out.extend(s.ok().filter(|s| s != word && !out.contains(s)));
            }
        }
        out
    }

    fn add(&self, word: &str) -> std::result::Result<(), String> {
        let text = HSTRING::from(word);
        self.of(word).try_for_each(|c| unsafe { c.Add(&text) }.map_err(|e| e.message()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Uses the real list of recent files, under a made-up id: `cargo test -- --ignored`. Fails when
    /// Windows is set not to show recent files.
    #[test]
    #[ignore]
    fn a_recent_file_reaches_the_taskbar() {
        let dir = folder("APPDATA", "").join(r"Microsoft\Windows\Recent\AutomaticDestinations");
        let list = || std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).collect::<std::collections::HashSet<_>>();
        let old = list();
        let file = std::env::temp_dir().join("suite recent ü.txt");
        std::fs::write(&file, "x").unwrap();
        let _com = Com::new();
        recent_link(&format!("Suite.Test.{}", std::process::id()), &file).expect("the link");
        std::thread::sleep(std::time::Duration::from_secs(3));
        let new: Vec<_> = list().difference(&old).cloned().collect();
        let name: Vec<u8> = "suite recent ü.txt".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let found = new.iter().filter(|f| std::fs::read(f).unwrap().windows(name.len()).any(|w| w == name)).inspect(|f| std::fs::remove_file(f).unwrap()).count();
        std::fs::remove_file(file).unwrap();
        assert_eq!(found, 1);
    }

    /// Draws a page into a picture, as a printer isn't always there.
    #[test]
    fn pages_stay_within_the_margins() {
        let font: &[u8] = include_bytes!("../../../vendor/suite-tokens/fonts/GeistMono.ttf");
        let text = "Hello, wörld\tПривет 漢字 🙂 e\u{301}\nשלום עולם\n".to_string() + &"A line that is long enough to go over the right margin of the page, twice even. ".repeat(3) + "\n" + &"row\n".repeat(120);
        let p = Print { title: "Notes – été.txt", text: &text, font: "Geist Mono", font_data: font, points: 11.0, margins_mm: [0.0; 4], wrap: true };
        let (w, h) = (794, 1123);
        let page = RECT { left: 80, top: 100, right: w - 80, bottom: h - 100 };
        unsafe {
            let hdc = CreateCompatibleDC(null_mut());
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..info.bmiHeader };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(hdc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(hdc, bmp);
            PatBlt(hdc, 0, 0, w, h, WHITENESS);
            let pages = Pages::new(hdc, &p, page).unwrap();
            assert_eq!(pages.count(), 126usize.div_ceil(pages.per_page));
            pages.draw(0);
            drop(pages);
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (w * h) as usize);
            if let Some(to) = std::env::var_os("SUITE_TEST_BMP") {
                let mut file = b"BM".to_vec();
                file.extend([54 + pixels.len() as u32 * 4, 0, 54, 40, w as u32, h as u32, 32 << 16 | 1, 0, 0, 0, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()));
                file.extend(pixels.as_flattened());
                std::fs::write(to, file).unwrap(); // to look at it
            }
            let ink: Vec<i32> = (0..w * h).filter(|&i| pixels[i as usize][0] < 128).collect();
            assert!(ink.len() > 2000);
            assert!(ink.iter().all(|i| (page.left - 2..page.right + 2).contains(&(i % w)) && (page.top..page.bottom).contains(&(h - 1 - i / w))));
            SelectObject(hdc, old);
            DeleteObject(bmp);
            DeleteDC(hdc);
        }
    }
}
