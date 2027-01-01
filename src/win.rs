//! The Win32 declarations FrostFiles needs (no external crates).
use std::ffi::c_void;

pub type H = *mut c_void;
pub type W = *const u16;

#[repr(C)] #[derive(Clone, Copy, Default)] pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)] pub struct RECT { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
#[repr(C)] pub struct PAINTSTRUCT { pub hdc: H, pub erase: i32, pub rc: RECT, pub restore: i32, pub inc: i32, pub reserved: [u8; 32] }
#[repr(C)] pub struct MSG { pub hwnd: H, pub message: u32, pub wparam: usize, pub lparam: isize, pub time: u32, pub pt: POINT }
#[repr(C)] pub struct WNDCLASSW {
    pub style: u32, pub proc_: Option<unsafe extern "system" fn(H, u32, usize, isize) -> isize>,
    pub cls_extra: i32, pub wnd_extra: i32, pub instance: H, pub icon: H, pub cursor: H, pub brush: H, pub menu: W, pub class: W,
}
#[repr(C)] pub struct FINDDATA {
    pub attributes: u32, pub created: [u32; 2], pub accessed: [u32; 2], pub modified: [u32; 2],
    pub size_high: u32, pub size_low: u32, pub reserved: [u32; 2], pub name: [u16; 260], pub short_name: [u16; 14],
}
#[repr(C)] #[derive(Default)] pub struct SYSTEMTIME {
    pub year: u16, pub month: u16, pub weekday: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16, pub ms: u16,
}
#[repr(C)] pub struct SHFILEINFOW { pub icon: H, pub index: i32, pub attributes: u32, pub display: [u16; 260], pub kind: [u16; 80] }
#[repr(C)] pub struct SHFILEOPSTRUCTW {
    pub hwnd: H, pub func: u32, pub from: W, pub to: W, pub flags: u16, pub aborted: i32, pub mappings: H, pub title: W,
}
#[repr(C)] pub struct GUID(pub u32, pub u16, pub u16, pub [u8; 8]);

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(ex: u32, class: W, title: W, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, inst: H, p: H) -> H;
    pub fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn GetMessageW(m: *mut MSG, h: H, a: u32, b: u32) -> i32;
    pub fn TranslateMessage(m: *const MSG) -> i32;
    pub fn DispatchMessageW(m: *const MSG) -> isize;
    pub fn PostQuitMessage(code: i32);
    pub fn ShowWindow(h: H, cmd: i32) -> i32;
    pub fn SetWindowTextW(h: H, t: W) -> i32;
    pub fn InvalidateRect(h: H, r: *const RECT, erase: i32) -> i32;
    pub fn BeginPaint(h: H, p: *mut PAINTSTRUCT) -> H;
    pub fn EndPaint(h: H, p: *const PAINTSTRUCT) -> i32;
    pub fn GetClientRect(h: H, r: *mut RECT) -> i32;
    pub fn ClientToScreen(h: H, p: *mut POINT) -> i32;
    pub fn FillRect(dc: H, r: *const RECT, brush: H) -> i32;
    pub fn DrawTextW(dc: H, s: W, n: i32, r: *mut RECT, flags: u32) -> i32;
    pub fn DrawIconEx(dc: H, x: i32, y: i32, icon: H, w: i32, h: i32, step: u32, brush: H, flags: u32) -> i32;
    pub fn DestroyIcon(icon: H) -> i32;
    pub fn PaintDesktop(dc: H) -> i32;
    pub fn GetSystemMetrics(i: i32) -> i32;
    pub fn GetDC(h: H) -> H;
    pub fn ReleaseDC(h: H, dc: H) -> i32;
    pub fn GetDpiForSystem() -> u32;
    pub fn SetProcessDpiAwarenessContext(c: isize) -> i32;
    pub fn LoadCursorW(inst: H, name: W) -> H;
    pub fn LoadIconW(inst: H, name: W) -> H;
    pub fn MessageBoxW(h: H, text: W, title: W, flags: u32) -> i32;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn OpenClipboard(h: H) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn GetClipboardData(format: u32) -> H;
    pub fn SetClipboardData(format: u32, data: H) -> H;
    pub fn RegisterClipboardFormatW(name: W) -> u32;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn CreateCompatibleBitmap(dc: H, w: i32, h: i32) -> H;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn BitBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, sx: i32, sy: i32, rop: u32) -> i32;
    pub fn StretchBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, sx: i32, sy: i32, sw: i32, sh: i32, rop: u32) -> i32;
    pub fn SetStretchBltMode(dc: H, mode: i32) -> i32;
    pub fn CreateSolidBrush(color: u32) -> H;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> H;
    pub fn RoundRect(dc: H, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> i32;
    pub fn CreateFontW(h: i32, w: i32, e: i32, o: i32, weight: i32, i: u32, u: u32, s: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, face: W) -> H;
    pub fn SetTextColor(dc: H, color: u32) -> u32;
    pub fn SetBkMode(dc: H, mode: i32) -> i32;
    pub fn GetStockObject(i: i32) -> H;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: W) -> H;
    pub fn SetErrorMode(mode: u32) -> u32;
    pub fn FindFirstFileW(pattern: W, data: *mut FINDDATA) -> H;
    pub fn FindNextFileW(h: H, data: *mut FINDDATA) -> i32;
    pub fn FindClose(h: H) -> i32;
    pub fn CreateDirectoryW(path: W, security: H) -> i32;
    pub fn GetLogicalDrives() -> u32;
    pub fn GetDriveTypeW(root: W) -> u32;
    pub fn GetDiskFreeSpaceExW(path: W, free_user: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    pub fn FileTimeToLocalFileTime(utc: *const [u32; 2], local: *mut [u32; 2]) -> i32;
    pub fn FileTimeToSystemTime(time: *const [u32; 2], out: *mut SYSTEMTIME) -> i32;
    pub fn GlobalAlloc(flags: u32, bytes: usize) -> H;
    pub fn GlobalLock(h: H) -> *mut u8;
    pub fn GlobalUnlock(h: H) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    pub fn ShellExecuteW(h: H, verb: W, file: W, args: W, dir: W, show: i32) -> isize;
    pub fn SHGetFileInfoW(path: W, attributes: u32, info: *mut SHFILEINFOW, size: u32, flags: u32) -> usize;
    pub fn SHFileOperationW(op: *mut SHFILEOPSTRUCTW) -> i32;
    pub fn SHObjectProperties(h: H, kind: u32, object: W, page: W) -> i32;
    pub fn SHGetKnownFolderPath(id: *const GUID, flags: u32, token: H, path: *mut *mut u16) -> i32;
    pub fn DragQueryFileW(drop: H, index: u32, buf: *mut u16, len: u32) -> u32;
}
#[link(name = "ole32")]
extern "system" {
    pub fn CoInitializeEx(reserved: H, model: u32) -> i32;
    pub fn CoTaskMemFree(p: *mut u16);
}
#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(h: H, attr: u32, value: *const c_void, size: u32) -> i32;
}
