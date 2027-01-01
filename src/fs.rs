//! Folders, drives, the clipboard and file operations (done by Windows itself).
use crate::win::*;
use std::ptr::{null, null_mut};

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub hidden: bool,
    pub size: u64,
    pub modified: [u32; 2],
}

pub struct Drive {
    pub path: String,
    pub total: u64,
    pub free: u64,
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn text(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn join(folder: &str, name: &str) -> String {
    format!("{}\\{}", folder.trim_end_matches('\\'), name)
}

/// The folder above, or "" which means This PC.
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('\\');
    match trimmed.rfind('\\') {
        Some(i) if i == 2 && trimmed.as_bytes()[1] == b':' => trimmed[..3].to_string(),
        Some(i) if i > 1 => trimmed[..i].to_string(),
        _ => String::new(),
    }
}

pub fn list(folder: &str) -> Result<Vec<Entry>, ()> {
    if folder.is_empty() {
        return Ok(drives()
            .into_iter()
            .map(|d| Entry { name: d.path.clone(), path: d.path, folder: true, hidden: false, size: d.total, modified: [0, 0] })
            .collect());
    }
    let mut out = vec![];
    unsafe {
        let mut d: FINDDATA = std::mem::zeroed();
        let h = FindFirstFileW(wide(&join(folder, "*")).as_ptr(), &mut d);
        if h as isize == -1 {
            return Err(());
        }
        loop {
            let name = text(&d.name);
            if name != "." && name != ".." {
                out.push(Entry {
                    path: join(folder, &name),
                    name,
                    folder: d.attributes & 0x10 != 0,
                    hidden: d.attributes & 0x02 != 0,
                    size: (d.size_high as u64) << 32 | d.size_low as u64,
                    modified: d.modified,
                });
            }
            if FindNextFileW(h, &mut d) == 0 {
                break;
            }
        }
        FindClose(h);
    }
    Ok(out)
}

pub fn drives() -> Vec<Drive> {
    let mut out = vec![];
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let path = format!("{}:\\", (b'A' + i) as char);
            let root = wide(&path);
            let (mut a, mut total, mut free) = (0, 0, 0);
            // only fixed and USB drives are measured: network and disc drives can stall
            if matches!(GetDriveTypeW(root.as_ptr()), 2 | 3) {
                GetDiskFreeSpaceExW(root.as_ptr(), &mut a, &mut total, &mut free);
            }
            out.push(Drive { path, total, free });
        }
    }
    out
}

/// Desktop, Downloads and the other user folders, wherever they were moved to.
pub fn favorites() -> Vec<(&'static str, String)> {
    let ids = [
        ("Desktop", GUID(0xB4BFCC3A, 0xDB2C, 0x424C, [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41])),
        ("Downloads", GUID(0x374DE290, 0x123F, 0x4565, [0x91, 0x64, 0x39, 0xC4, 0x92, 0x5E, 0x46, 0x7B])),
        ("Documents", GUID(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7])),
        ("Pictures", GUID(0x33E28130, 0x4E1E, 0x4676, [0x83, 0x5A, 0x98, 0x39, 0x5C, 0x3B, 0xC3, 0xBB])),
        ("Music", GUID(0x4BD8D571, 0x6D19, 0x48D3, [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43])),
        ("Videos", GUID(0x18989B1D, 0x99B5, 0x455B, [0x84, 0x1C, 0xAB, 0x7C, 0x74, 0xE4, 0xDD, 0xFC])),
    ];
    let mut out = vec![];
    for (name, id) in ids {
        unsafe {
            let mut p = null_mut();
            if SHGetKnownFolderPath(&id, 0, null_mut(), &mut p) == 0 {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                out.push((name, String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
            }
            CoTaskMemFree(p);
        }
    }
    out
}

/// The list format Windows wants: each path ends in 0, the whole list in another 0.
fn path_list(paths: &[String]) -> Vec<u16> {
    let mut out: Vec<u16> = paths.iter().flat_map(|p| wide(p)).collect();
    out.push(0);
    out
}

pub const MOVE: u32 = 1;
pub const COPY: u32 = 2;
pub const DELETE: u32 = 3;
pub const RENAME: u32 = 4;

/// Windows does the work, so you get its progress window, conflict questions and Undo.
pub unsafe fn operate(owner: H, func: u32, from: &[String], to: Option<&str>, flags: u16) {
    // An empty or relative source could hit the wrong files, so refuse it.
    if from.is_empty() || from.iter().any(|p| p.len() < 4) {
        return;
    }
    let from = path_list(from);
    let to = to.map(|t| path_list(&[t.to_string()]));
    let mut op = SHFILEOPSTRUCTW {
        hwnd: owner, func, from: from.as_ptr(), to: to.as_ref().map_or(null(), |t| t.as_ptr()),
        flags, aborted: 0, mappings: null_mut(), title: null(),
    };
    SHFileOperationW(&mut op);
}

unsafe fn global(bytes: &[u8]) -> H {
    let h = GlobalAlloc(0x42, bytes.len()); // movable, zeroed
    let p = GlobalLock(h);
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        GlobalUnlock(h);
    }
    h
}

/// Same clipboard format as Explorer, so copy and paste work between the two.
pub unsafe fn copy_files(owner: H, paths: &[String], cut: bool) {
    if paths.is_empty() || OpenClipboard(owner) == 0 {
        return;
    }
    EmptyClipboard();
    // DROPFILES header: offset of the list, a point, a flag, "names are wide"
    let mut data: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    data.extend(path_list(paths).iter().flat_map(|c| c.to_le_bytes()));
    SetClipboardData(15, global(&data));
    let effect = RegisterClipboardFormatW(wide("Preferred DropEffect").as_ptr());
    SetClipboardData(effect, global(&(if cut { 2u32 } else { 5 }).to_le_bytes()));
    CloseClipboard();
}

/// (paths, was it a cut)
pub unsafe fn clipboard_files(owner: H) -> (Vec<String>, bool) {
    let (mut paths, mut cut) = (vec![], false);
    if OpenClipboard(owner) == 0 {
        return (paths, cut);
    }
    let drop = GetClipboardData(15);
    if !drop.is_null() {
        for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
            let len = DragQueryFileW(drop, i, null_mut(), 0);
            let mut buf = vec![0u16; len as usize + 1];
            DragQueryFileW(drop, i, buf.as_mut_ptr(), len + 1);
            paths.push(text(&buf));
        }
    }
    let effect = GetClipboardData(RegisterClipboardFormatW(wide("Preferred DropEffect").as_ptr()));
    if !effect.is_null() {
        let p = GlobalLock(effect);
        if !p.is_null() {
            cut = *p & 2 != 0;
            GlobalUnlock(effect);
        }
    }
    CloseClipboard();
    (paths, cut)
}

pub fn size_text(bytes: u64) -> String {
    let mut v = bytes as f64;
    for unit in ["B", "KB", "MB", "GB"] {
        if v < 1024.0 {
            return if unit == "B" { format!("{bytes} B") } else { format!("{v:.1} {unit}") };
        }
        v /= 1024.0;
    }
    format!("{v:.1} TB")
}

pub fn date_text(utc: [u32; 2]) -> String {
    if utc == [0, 0] {
        return String::new();
    }
    let (mut local, mut t) = ([0; 2], SYSTEMTIME::default());
    unsafe {
        FileTimeToLocalFileTime(&utc, &mut local);
        FileTimeToSystemTime(&local, &mut t);
    }
    format!("{:02}-{:02}-{} {:02}:{:02}", t.day, t.month, t.year, t.hour, t.minute)
}
