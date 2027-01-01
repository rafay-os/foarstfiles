//! FrostFiles: a small, frosted file explorer.
#![windows_subsystem = "windows"]
#![allow(non_snake_case, clippy::upper_case_acronyms)]

mod fs;
mod win;

use fs::{wide, Entry};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::ptr::{null, null_mut};
use win::*;

const ACCENT: u32 = 0xD4A84E;
const TINT: u32 = 0x10161F;

#[derive(Clone, Copy, PartialEq)]
enum Sort { Name, Date, Kind, Size }

#[derive(Clone)]
enum Cmd {
    Go(String), Back, Forward, Up, Reload, Grid, Hidden, SortBy(Sort), Address,
    Tab(usize), NewTab, CloseTab(usize), OpenInTab,
    Item(usize), Open, OpenWith, Copy, Cut, Paste, Rename, Delete(bool), NewFolder, NewText,
    Terminal, Code, CopyPath, Properties,
}

struct Tab {
    path: String,
    back: Vec<String>,
    forward: Vec<String>,
}

enum Editing { Address, Rename(String) }

struct Edit {
    what: Editing,
    text: Vec<char>,
    caret: usize,
    all: bool, // whole text selected: typing replaces it
}

struct App {
    tabs: Vec<Tab>,
    tab: usize,
    entries: Vec<Entry>,
    view: Vec<usize>, // filtered and sorted indexes into entries
    failed: bool,
    selected: BTreeSet<String>,
    cursor: usize,
    anchor: usize,
    scroll: usize, // in rows
    rows: usize,   // rows on screen
    columns: usize,
    grid: bool,
    hidden: bool,
    sort: Sort,
    descending: bool,
    search: String,
    edit: Option<Edit>,
    menu: Option<(i32, i32, Vec<(&'static str, Cmd)>)>,
    zones: Vec<(RECT, Cmd)>,
    favorites: Vec<(&'static str, String)>,
    drives: Vec<fs::Drive>,
    icons: HashMap<(String, bool), H>,
    wallpaper: H,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static WINDOW: Cell<H> = const { Cell::new(null_mut()) };
}

fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(|a| f(a.as_mut().expect("app is created before the window")))
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

fn title(path: &str) -> String {
    if path.is_empty() {
        return "This PC".into();
    }
    let t = path.trim_end_matches('\\');
    t.rsplit('\\').next().unwrap_or(t).to_string()
}

impl App {
    fn path(&self) -> String {
        self.tabs[self.tab].path.clone()
    }

    fn load(&mut self) {
        let result = fs::list(&self.path());
        self.failed = result.is_err();
        self.entries = result.unwrap_or_default();
        self.drives = fs::drives();
        self.arrange();
        let names: BTreeSet<&str> = self.view.iter().map(|&i| self.entries[i].name.as_str()).collect();
        self.selected.retain(|n| names.contains(n.as_str()));
    }

    fn arrange(&mut self) {
        let needle = self.search.to_lowercase();
        let e = &self.entries;
        self.view = (0..e.len())
            .filter(|&i| (self.hidden || !e[i].hidden) && e[i].name.to_lowercase().contains(&needle))
            .collect();
        let (sort, descending) = (self.sort, self.descending);
        self.view.sort_by_cached_key(|&i| (e[i].name.to_lowercase(), i));
        self.view.sort_by(|&a, &b| {
            let (x, y) = (&e[a], &e[b]);
            let o = match sort {
                Sort::Name => std::cmp::Ordering::Equal,
                Sort::Date => (x.modified[1], x.modified[0]).cmp(&(y.modified[1], y.modified[0])),
                Sort::Kind => extension(&x.name).cmp(&extension(&y.name)),
                Sort::Size => x.size.cmp(&y.size),
            };
            // folders always come first; equal items stay in name order
            y.folder.cmp(&x.folder).then(if descending { o.reverse() } else { o })
        });
        if sort == Sort::Name && descending {
            let folders = self.view.iter().filter(|&&i| e[i].folder).count();
            self.view[..folders].reverse();
            self.view[folders..].reverse();
        }
    }

    fn enter(&mut self, path: String) {
        self.tabs[self.tab].path = path;
        self.search.clear();
        self.selected.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.scroll = 0;
        self.load();
    }

    fn go(&mut self, path: String) {
        let old = self.path();
        if old != path {
            self.tabs[self.tab].back.push(old);
            self.tabs[self.tab].forward.clear();
        }
        self.enter(path);
    }

    fn chosen(&self) -> Vec<String> {
        self.view.iter().map(|&i| &self.entries[i])
            .filter(|e| self.selected.contains(&e.name))
            .map(|e| e.path.clone()).collect()
    }

    fn select(&mut self, at: usize, ctrl: bool, shift: bool) {
        if at >= self.view.len() {
            return;
        }
        let name = |a: &App, i: usize| a.entries[a.view[i]].name.clone();
        if shift {
            self.selected.clear();
            for i in self.anchor.min(at)..=self.anchor.max(at).min(self.view.len() - 1) {
                self.selected.insert(name(self, i));
            }
        } else {
            let n = name(self, at);
            if !ctrl {
                self.selected.clear();
                self.selected.insert(n);
            } else if !self.selected.remove(&n) {
                self.selected.insert(n);
            }
            self.anchor = at;
        }
        self.cursor = at;
        let row = at / self.columns.max(1);
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + self.rows {
            self.scroll = row + 1 - self.rows.max(1);
        }
    }

    fn begin_rename(&mut self) {
        let Some(name) = self.selected.iter().next().cloned() else { return };
        if self.path().is_empty() {
            return;
        }
        let folder = self.view.iter().any(|&i| self.entries[i].name == name && self.entries[i].folder);
        let text: Vec<char> = name.chars().collect();
        // put the caret before the extension
        let dot = text.iter().rposition(|&c| c == '.').filter(|&d| d > 0 && !folder);
        let caret = dot.unwrap_or(text.len());
        self.edit = Some(Edit { what: Editing::Rename(name), text, caret, all: false });
    }

    /// Icons come from Windows, cached by file type to stay fast.
    unsafe fn icon(&mut self, e: &Entry, large: bool) -> H {
        let ext = extension(&e.name);
        let own = self.path().is_empty() || matches!(ext.as_str(), "exe" | "lnk" | "ico");
        let key = if own { e.path.clone() } else if e.folder { "<folder>".into() } else { format!(".{ext}") };
        if let Some(&h) = self.icons.get(&(key.clone(), large)) {
            return h;
        }
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let flags = 0x100 | if large { 0 } else { 1 } | if own { 0 } else { 0x10 };
        let path = if own { e.path.clone() } else { format!("x.{ext}") };
        SHGetFileInfoW(wide(&path).as_ptr(), if e.folder { 0x10 } else { 0x80 }, &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32, flags);
        self.icons.insert((key, large), info.icon);
        info.icon
    }
}

// ---------------------------------------------------------------- drawing

fn rgb(c: u32) -> u32 {
    (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16)
}

unsafe fn fill(dc: H, r: RECT, color: u32) {
    let b = CreateSolidBrush(rgb(color));
    FillRect(dc, &r, b);
    DeleteObject(b);
}

/// The desktop wallpaper, shrunk, stretched back and darkened.
unsafe fn make_wallpaper() -> H {
    let (w, h) = (GetSystemMetrics(78).max(1), GetSystemMetrics(79).max(1));
    let screen = GetDC(null_mut());
    let (full, tiny) = (CreateCompatibleDC(screen), CreateCompatibleDC(screen));
    let big = CreateCompatibleBitmap(screen, w, h);
    let small = CreateCompatibleBitmap(screen, w / 24 + 1, h / 24 + 1);
    let shade = CreateCompatibleBitmap(screen, w, h);
    let (old_full, old_tiny) = (SelectObject(full, big), SelectObject(tiny, small));
    let all = RECT { left: 0, top: 0, right: w, bottom: h };
    fill(full, all, TINT);
    PaintDesktop(full);
    SetStretchBltMode(tiny, 4);
    SetStretchBltMode(full, 4);
    StretchBlt(tiny, 0, 0, w / 24, h / 24, full, 0, 0, w, h, 0x00CC_0020);
    StretchBlt(full, 0, 0, w, h, tiny, 0, 0, w / 24, h / 24, 0x00CC_0020);
    SelectObject(tiny, shade);
    fill(tiny, all, 0x555A66);
    BitBlt(full, 0, 0, w, h, tiny, 0, 0, 0x0088_00C6);
    SelectObject(full, old_full);
    SelectObject(tiny, old_tiny);
    DeleteObject(small);
    DeleteObject(shade);
    DeleteDC(full);
    DeleteDC(tiny);
    ReleaseDC(null_mut(), screen);
    big
}

struct Painter { dc: H, scale: f32, font: H, small: H, glyphs: H }

impl Painter {
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale) as i32
    }
    /// align: 0 left, 1 centre, 2 right
    unsafe fn text(&self, t: &str, font: H, color: u32, mut r: RECT, align: u32) {
        SelectObject(self.dc, font);
        SetTextColor(self.dc, rgb(color));
        let w: Vec<u16> = t.encode_utf16().collect();
        DrawTextW(self.dc, w.as_ptr(), w.len() as i32, &mut r, 0x24 | 0x800 | 0x8000 | align);
    }
    unsafe fn glyph(&self, code: char, color: u32, r: RECT) {
        self.text(&code.to_string(), self.glyphs, color, r, 1);
    }
    unsafe fn card(&self, r: RECT, color: u32) {
        let (brush, pen) = (CreateSolidBrush(rgb(color)), CreatePen(0, 1, rgb(color)));
        let (b, p) = (SelectObject(self.dc, brush), SelectObject(self.dc, pen));
        RoundRect(self.dc, r.left, r.top, r.right, r.bottom, self.s(10), self.s(10));
        SelectObject(self.dc, b);
        SelectObject(self.dc, p);
        DeleteObject(brush);
        DeleteObject(pen);
    }
}

fn rc(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT { left, top, right, bottom }
}

unsafe fn font(px: f32, face: &str) -> H {
    CreateFontW(-(px as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr())
}

unsafe fn draw(app: &mut App, dc: H, width: i32, height: i32) {
    let scale = GetDpiForSystem() as f32 / 96.0;
    let g = Painter {
        dc, scale,
        font: font(14.0 * scale, "Segoe UI"),
        small: font(12.0 * scale, "Segoe UI"),
        glyphs: font(14.0 * scale, "Segoe MDL2 Assets"),
    };
    SetBkMode(dc, 1);
    app.zones.clear();
    let side = g.s(206);
    let path = app.path();

    // tabs
    let tab_w = ((width - g.s(60)) / app.tabs.len().max(1) as i32).min(g.s(200));
    for (i, t) in app.tabs.iter().enumerate() {
        let x = g.s(8) + i as i32 * tab_w;
        let r = rc(x, g.s(6), x + tab_w - g.s(4), g.s(36));
        if i == app.tab {
            g.card(r, 0x263142);
        }
        g.text(&title(&t.path), g.small, if i == app.tab { 0xFFFFFF } else { 0x9AA6B6 }, rc(r.left + g.s(12), r.top, r.right - g.s(26), r.bottom), 0);
        app.zones.push((r, Cmd::Tab(i)));
        let close = rc(r.right - g.s(26), r.top, r.right - g.s(4), r.bottom);
        g.glyph('\u{E711}', 0x8591A1, close);
        app.zones.push((close, Cmd::CloseTab(i)));
    }
    let plus = rc(g.s(10) + app.tabs.len() as i32 * tab_w, g.s(6), g.s(42) + app.tabs.len() as i32 * tab_w, g.s(36));
    g.glyph('\u{E710}', 0xDDE3EC, plus);
    app.zones.push((plus, Cmd::NewTab));

    // toolbar
    let (top, bottom) = (g.s(42), g.s(76));
    let buttons = [('\u{E72B}', Cmd::Back), ('\u{E72A}', Cmd::Forward), ('\u{E74A}', Cmd::Up), ('\u{E72C}', Cmd::Reload)];
    for (i, (code, cmd)) in buttons.into_iter().enumerate() {
        let x = g.s(8) + i as i32 * g.s(36);
        let r = rc(x, top, x + g.s(32), bottom);
        g.glyph(code, 0xDDE3EC, r);
        app.zones.push((r, cmd));
    }
    let view_button = rc(width - g.s(44), top, width - g.s(8), bottom);
    g.card(view_button, 0x1A2330);
    g.glyph(if app.grid { '\u{E8FD}' } else { '\u{E80A}' }, 0xDDE3EC, view_button);
    app.zones.push((view_button, Cmd::Grid));
    let search = rc(width - g.s(250), top, width - g.s(50), bottom);
    g.card(search, 0x171F2B);
    let hint = if app.search.is_empty() { "Type to filter this folder" } else { &app.search };
    g.text(hint, g.small, if app.search.is_empty() { 0x748093 } else { 0xFFFFFF }, rc(search.left + g.s(12), top, search.right - g.s(8), bottom), 0);

    let address = rc(side, top, search.left - g.s(8), bottom);
    g.card(address, 0x1A2330);
    let inner = rc(address.left + g.s(10), top, address.right - g.s(10), bottom);
    match &app.edit {
        Some(e) if matches!(e.what, Editing::Address) => draw_edit(&g, e, inner),
        _ => {
            // clickable breadcrumbs, dropping the front ones when there is no room
            let mut crumbs = vec![("This PC".to_string(), String::new())];
            let mut built = String::new();
            for part in path.split('\\').filter(|p| !p.is_empty()) {
                built = if built.is_empty() && path.starts_with("\\\\") { format!("\\\\{part}") }
                    else if built.is_empty() { format!("{part}\\") }
                    else { fs::join(&built, part) };
                crumbs.push((part.to_string(), built.clone()));
            }
            let widths: Vec<i32> = crumbs.iter().map(|c| g.s(8) * c.0.chars().count() as i32 + g.s(20)).collect();
            let mut first = 0;
            while first + 1 < crumbs.len() && widths[first..].iter().sum::<i32>() > inner.right - inner.left - g.s(30) {
                first += 1;
            }
            app.zones.push((address, Cmd::Address));
            let mut x = inner.left;
            for (i, (name, target)) in crumbs.into_iter().enumerate().skip(first) {
                let r = rc(x, top, (x + widths[i]).min(inner.right), bottom);
                g.text(&name, g.font, 0xFFFFFF, r, 1);
                app.zones.push((r, Cmd::Go(target)));
                x = r.right;
                g.text("\u{203A}", g.font, 0x748093, rc(x - g.s(5), top, x + g.s(7), bottom), 1);
            }
        }
    }

    // sidebar
    g.card(rc(g.s(8), g.s(84), side - g.s(8), height - g.s(30)), 0x121924);
    let mut y = g.s(92);
    g.text("Favorites", g.small, 0x8591A1, rc(g.s(20), y, side, y + g.s(24)), 0);
    y += g.s(26);
    for (name, target) in &app.favorites {
        let r = rc(g.s(14), y, side - g.s(14), y + g.s(30));
        if *target == path {
            g.card(r, 0x263142);
        }
        g.glyph('\u{E8B7}', ACCENT, rc(r.left + g.s(4), y, r.left + g.s(26), r.bottom));
        g.text(name, g.font, 0xDDE3EC, rc(r.left + g.s(34), y, r.right, r.bottom), 0);
        app.zones.push((r, Cmd::Go(target.clone())));
        y += g.s(31);
    }
    y += g.s(10);
    g.text("This PC", g.small, 0x8591A1, rc(g.s(20), y, side, y + g.s(24)), 0);
    app.zones.push((rc(g.s(14), y, side - g.s(14), y + g.s(24)), Cmd::Go(String::new())));
    y += g.s(26);
    for d in &app.drives {
        let r = rc(g.s(14), y, side - g.s(14), y + g.s(40));
        if d.path == path {
            g.card(r, 0x263142);
        }
        g.glyph('\u{EDA2}', 0xAEB9C7, rc(r.left + g.s(4), y, r.left + g.s(26), y + g.s(30)));
        g.text(&d.path, g.font, 0xDDE3EC, rc(r.left + g.s(34), y, r.right, y + g.s(30)), 0);
        if d.total > 0 {
            g.text(&format!("{} free", fs::size_text(d.free)), g.small, 0x8591A1, rc(r.left, y, r.right - g.s(6), y + g.s(30)), 2);
            let bar = rc(r.left + g.s(34), y + g.s(31), r.right - g.s(6), y + g.s(34));
            fill(dc, bar, 0x2A3444);
            let used = (d.total - d.free) as f64 / d.total as f64;
            fill(dc, rc(bar.left, bar.top, bar.left + ((bar.right - bar.left) as f64 * used) as i32, bar.bottom), ACCENT);
        }
        app.zones.push((r, Cmd::Go(d.path.clone())));
        y += g.s(42);
    }

    // files: only what is on screen gets drawn, so huge folders stay fast
    let left = side;
    let right = width - g.s(8);
    let mut files_top = g.s(84);
    let files_bottom = height - g.s(30);
    let columns = [
        (Sort::Name, "Name", left + g.s(10), right - g.s(340)),
        (Sort::Date, "Date modified", right - g.s(330), right - g.s(190)),
        (Sort::Kind, "Type", right - g.s(180), right - g.s(100)),
        (Sort::Size, "Size", right - g.s(90), right - g.s(12)),
    ];
    if !app.grid {
        for (key, name, l, r) in columns {
            let cell = rc(l, files_top, r, files_top + g.s(26));
            let mark = if app.sort != key { "" } else if app.descending { "  \u{25BE}" } else { "  \u{25B4}" };
            g.text(&format!("{name}{mark}"), g.small, if app.sort == key { ACCENT } else { 0x9AA6B6 }, cell, 0);
            app.zones.push((cell, Cmd::SortBy(key)));
        }
        files_top += g.s(30);
    }
    let (cell_w, cell_h) = if app.grid { (g.s(116), g.s(100)) } else { (right - left, g.s(30)) };
    app.columns = ((right - left) / cell_w).max(1) as usize;
    app.rows = ((files_bottom - files_top) / cell_h).max(1) as usize;
    let total_rows = app.view.len().div_ceil(app.columns);
    app.scroll = app.scroll.min(total_rows.saturating_sub(app.rows));
    let first = app.scroll * app.columns;
    let last = (first + app.rows * app.columns).min(app.view.len());
    for at in first..last {
        let e = app.entries[app.view[at]].clone();
        let n = at - first;
        let x = left + (n % app.columns) as i32 * cell_w;
        let y = files_top + (n / app.columns) as i32 * cell_h;
        let r = rc(x, y, x + cell_w - g.s(2), y + cell_h - g.s(2));
        let chosen = app.selected.contains(&e.name);
        if chosen {
            g.card(r, 0x2C3F5C);
        }
        let renaming = matches!(&app.edit, Some(Edit { what: Editing::Rename(old), .. }) if *old == e.name);
        let color = if e.hidden { 0x8591A1 } else { 0xEEF2F8 };
        let icon = app.icon(&e, app.grid);
        let name_rect = if app.grid {
            DrawIconEx(dc, x + (cell_w - g.s(32)) / 2, y + g.s(14), icon, g.s(32), g.s(32), 0, null_mut(), 3);
            rc(x + g.s(4), y + g.s(56), r.right - g.s(4), y + g.s(82))
        } else {
            DrawIconEx(dc, x + g.s(10), y + g.s(6), icon, g.s(16), g.s(16), 0, null_mut(), 3);
            rc(x + g.s(36), y, columns[0].3, r.bottom)
        };
        match &app.edit {
            Some(edit) if renaming => {
                g.card(name_rect, 0x0B1018);
                draw_edit(&g, edit, rc(name_rect.left + g.s(4), name_rect.top, name_rect.right, name_rect.bottom));
            }
            _ => g.text(&e.name, if app.grid { g.small } else { g.font }, color, name_rect, if app.grid { 1 } else { 0 }),
        }
        if !app.grid {
            let kind = if e.folder { "Folder".into() } else { extension(&e.name).to_uppercase() };
            let size = if e.folder && !path.is_empty() { String::new() } else { fs::size_text(e.size) };
            for (value, c) in [fs::date_text(e.modified), kind, size].iter().zip(&columns[1..]) {
                g.text(value, g.small, 0xAEB9C7, rc(c.2, y, c.3, r.bottom), 0);
            }
        }
        app.zones.push((r, Cmd::Item(at)));
    }
    if app.view.is_empty() {
        let message = if app.failed { "Windows will not let this folder be read" }
            else if app.search.is_empty() { "This folder is empty" } else { "Nothing matches" };
        g.text(message, g.font, 0x8591A1, rc(left, files_top, right, files_top + g.s(80)), 1);
    }

    let status = format!("{} items    {} selected{}", app.view.len(), app.selected.len(),
        if app.hidden { "    showing hidden files" } else { "" });
    g.text(&status, g.small, 0xAEB9C7, rc(side, files_bottom, right, height), 0);

    // context menu goes on top of everything
    if let Some((mx, my, items)) = &app.menu {
        let (w, row) = (g.s(220), g.s(30));
        let h = row * items.len() as i32 + g.s(12);
        let x = (*mx).min(width - w - g.s(4));
        let y = (*my).min(height - h - g.s(4)).max(0);
        g.card(rc(x - 1, y - 1, x + w + 1, y + h + 1), 0x3A475C);
        g.card(rc(x, y, x + w, y + h), 0x151D29);
        app.zones.clear(); // while the menu is open only the menu is clickable
        for (i, (label, cmd)) in items.iter().enumerate() {
            let r = rc(x + g.s(6), y + g.s(6) + i as i32 * row, x + w - g.s(6), y + g.s(6) + (i as i32 + 1) * row);
            g.text(label, g.font, 0xEEF2F8, rc(r.left + g.s(12), r.top, r.right, r.bottom), 0);
            app.zones.push((r, cmd.clone()));
        }
    }
    SelectObject(dc, GetStockObject(13));
    DeleteObject(g.font);
    DeleteObject(g.small);
    DeleteObject(g.glyphs);
}

/// A text box: the caret is drawn as a bar inside the text.
unsafe fn draw_edit(g: &Painter, e: &Edit, r: RECT) {
    let mut shown: String = e.text.iter().collect();
    if !e.all {
        let at = e.text[..e.caret].iter().map(|c| c.len_utf8()).sum();
        shown.insert(at, '|');
    }
    g.text(&shown, g.font, if e.all { ACCENT } else { 0xFFFFFF }, r, 0);
}

unsafe fn paint(hwnd: H) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(hwnd, &mut ps);
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let (w, h) = (r.right.max(1), r.bottom.max(1));
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(dc, bmp);
    fill(dc, r, TINT);
    // Windows can ask for a repaint while the app is busy (for example while loading an icon).
    APP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else { return };
        let Some(app) = guard.as_mut() else { return };
        let mut origin = POINT::default();
        ClientToScreen(hwnd, &mut origin);
        let source = CreateCompatibleDC(screen);
        let previous = SelectObject(source, app.wallpaper);
        BitBlt(dc, 0, 0, w, h, source, origin.x - GetSystemMetrics(76), origin.y - GetSystemMetrics(77), 0x00CC_0020);
        SelectObject(source, previous);
        DeleteDC(source);
        draw(app, dc, w, h);
    });
    BitBlt(screen, 0, 0, w, h, dc, 0, 0, 0x00CC_0020);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

// ---------------------------------------------------------------- actions

unsafe fn redraw() {
    InvalidateRect(WINDOW.get(), null(), 0);
    let t = with(|a| title(&a.path()));
    SetWindowTextW(WINDOW.get(), wide(&format!("{t} - FrostFiles")).as_ptr());
}

fn ctrl() -> bool { unsafe { GetKeyState(0x11) < 0 } }
fn shift() -> bool { unsafe { GetKeyState(0x10) < 0 } }

unsafe fn shell(verb: &str, file: &str, args: &str, dir: &str) {
    ShellExecuteW(WINDOW.get(), if verb.is_empty() { null() } else { wide(verb).as_ptr() },
        wide(file).as_ptr(), wide(args).as_ptr(), wide(dir).as_ptr(), 1);
}

/// Creates a new folder or text file without overwriting, then starts renaming it.
fn create(app: &mut App, base: &str, ext: &str, folder: bool) {
    let here = app.path();
    if here.is_empty() {
        return;
    }
    for n in 1..100 {
        let name = if n == 1 { format!("{base}{ext}") } else { format!("{base} ({n}){ext}") };
        let path = fs::join(&here, &name);
        let made = if folder {
            unsafe { CreateDirectoryW(wide(&path).as_ptr(), null_mut()) != 0 }
        } else {
            std::fs::OpenOptions::new().write(true).create_new(true).open(&path).is_ok()
        };
        if made {
            app.search.clear();
            app.load();
            if let Some(at) = app.view.iter().position(|&i| app.entries[i].name == name) {
                app.select(at, false, false);
                app.begin_rename();
            }
            return;
        }
    }
}

/// Anything that may open a Windows dialog runs outside `with`, so repainting stays safe.
unsafe fn run(cmd: Cmd) {
    let hwnd = WINDOW.get();
    let (here, chosen) = with(|a| {
        a.menu = None;
        (a.path(), a.chosen())
    });
    match cmd {
        Cmd::Paste if !here.is_empty() => {
            let (from, cut) = fs::clipboard_files(hwnd);
            let same = from.iter().all(|p| fs::parent(p).eq_ignore_ascii_case(&here));
            if !(cut && same) {
                // allow undo; a copy next to the original gets a new name
                let flags = 0x40 | if same { 0x08 } else { 0 };
                fs::operate(hwnd, if cut { fs::MOVE } else { fs::COPY }, &from, Some(&here), flags);
            }
        }
        Cmd::Delete(forever) if !here.is_empty() => {
            // Recycle Bin, and a warning if something cannot go there. Shift deletes for good.
            fs::operate(hwnd, fs::DELETE, &chosen, None, if forever { 0 } else { 0x40 | 0x4000 });
        }
        Cmd::Copy | Cmd::Cut => fs::copy_files(hwnd, &chosen, matches!(cmd, Cmd::Cut)),
        Cmd::Open | Cmd::OpenInTab => {
            let Some(path) = chosen.first().cloned() else { return };
            let folder = with(|a| a.entries.iter().any(|e| e.path == path && e.folder));
            if folder {
                with(|a| {
                    if matches!(cmd, Cmd::OpenInTab) {
                        a.tabs.push(Tab { path: here.clone(), back: vec![], forward: vec![] });
                        a.tab = a.tabs.len() - 1;
                    }
                    a.go(path);
                });
            } else {
                shell("", &path, "", &here);
            }
        }
        Cmd::OpenWith => {
            if let Some(p) = chosen.first() {
                shell("openas", p, "", &here);
            }
        }
        Cmd::Properties => {
            let target = chosen.first().cloned().unwrap_or_else(|| here.clone());
            SHObjectProperties(hwnd, 2, wide(&target).as_ptr(), null());
        }
        Cmd::CopyPath => copy_text(hwnd, &if chosen.is_empty() { here.clone() } else { chosen.join("\r\n") }),
        Cmd::Terminal if !here.is_empty() => shell("", "cmd.exe", "", &here),
        Cmd::Code if !here.is_empty() => shell("", "cmd.exe", "/c code .", &here),
        _ => {}
    }
    with(|a| match cmd {
        Cmd::Go(p) => a.go(p),
        Cmd::Back => {
            if let Some(p) = a.tabs[a.tab].back.pop() {
                let now = a.path();
                a.tabs[a.tab].forward.push(now);
                a.enter(p);
            }
        }
        Cmd::Forward => {
            if let Some(p) = a.tabs[a.tab].forward.pop() {
                let now = a.path();
                a.tabs[a.tab].back.push(now);
                a.enter(p);
            }
        }
        Cmd::Up if !here.is_empty() => a.go(fs::parent(&here)),
        Cmd::Reload | Cmd::Paste | Cmd::Delete(_) => a.load(),
        Cmd::Grid => {
            a.grid = !a.grid;
            a.scroll = 0;
        }
        Cmd::Hidden => {
            a.hidden = !a.hidden;
            a.load();
        }
        Cmd::SortBy(key) => {
            a.descending = a.sort == key && !a.descending;
            a.sort = key;
            a.arrange();
        }
        Cmd::Address => {
            let text: Vec<char> = here.chars().collect();
            a.edit = Some(Edit { what: Editing::Address, caret: text.len(), text, all: true });
        }
        Cmd::Tab(i) if i < a.tabs.len() => {
            a.tab = i;
            let p = a.path();
            a.enter(p);
        }
        Cmd::NewTab => {
            a.tabs.push(Tab { path: here.clone(), back: vec![], forward: vec![] });
            a.tab = a.tabs.len() - 1;
            a.enter(here.clone());
        }
        Cmd::CloseTab(i) if a.tabs.len() > 1 && i < a.tabs.len() => {
            a.tabs.remove(i);
            if a.tab > i || a.tab == a.tabs.len() {
                a.tab -= 1;
            }
            let p = a.path();
            a.enter(p);
        }
        Cmd::CloseTab(_) => PostQuitMessage(0),
        Cmd::Rename => a.begin_rename(),
        Cmd::NewFolder => create(a, "New folder", "", true),
        Cmd::NewText => create(a, "New Text Document", ".txt", false),
        _ => {}
    });
    redraw();
}

unsafe fn copy_text(owner: H, s: &str) {
    if OpenClipboard(owner) == 0 {
        return;
    }
    EmptyClipboard();
    let data = wide(s);
    let h = GlobalAlloc(0x42, data.len() * 2);
    let p = GlobalLock(h);
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast::<u16>(), data.len());
        GlobalUnlock(h);
        SetClipboardData(13, h);
    }
    CloseClipboard();
}

/// Enter in a text box.
unsafe fn commit() {
    let Some(edit) = with(|a| a.edit.take()) else { return };
    let text: String = edit.text.iter().collect();
    let text = text.trim().trim_matches('"').to_string();
    let here = with(|a| a.path());
    match edit.what {
        Editing::Address => {
            let mut p = text;
            if p.len() == 2 && p.ends_with(':') {
                p.push('\\');
            }
            if p.is_empty() || fs::list(&p).is_ok() {
                with(|a| a.go(p));
            }
        }
        Editing::Rename(old) => {
            let valid = !text.is_empty() && text != "." && text != ".." && !text.contains(|c| "\\/:*?\"<>|".contains(c));
            if valid && text != old {
                fs::operate(WINDOW.get(), fs::RENAME, &[fs::join(&here, &old)], Some(&fs::join(&here, &text)), 0x40);
                with(|a| {
                    a.load();
                    if let Some(at) = a.view.iter().position(|&i| a.entries[i].name == text) {
                        a.select(at, false, false);
                    }
                });
            }
        }
    }
    redraw();
}

/// Keys and characters while a text box is open.
fn edit_input(e: &mut Edit, key: usize, typed: Option<char>) {
    if let Some(c) = typed {
        if c == '\u{8}' {
            if e.all {
                e.text.clear();
                e.caret = 0;
            } else if e.caret > 0 {
                e.caret -= 1;
                e.text.remove(e.caret);
            }
        } else if !c.is_control() {
            if e.all {
                e.text.clear();
                e.caret = 0;
            }
            e.text.insert(e.caret, c);
            e.caret += 1;
        } else {
            return;
        }
        e.all = false;
        return;
    }
    match key {
        0x25 => e.caret = e.caret.saturating_sub(1),
        0x27 => e.caret = (e.caret + 1).min(e.text.len()),
        0x24 => e.caret = 0,
        0x23 => e.caret = e.text.len(),
        0x2E if e.caret < e.text.len() => {
            e.text.remove(e.caret);
        }
        _ => return,
    }
    e.all = false;
}

unsafe fn key_down(key: usize) {
    if with(|a| a.edit.is_some()) {
        match key {
            0x0D => commit(),
            0x1B => {
                with(|a| a.edit = None);
                redraw();
            }
            _ => {
                with(|a| edit_input(a.edit.as_mut().unwrap(), key, None));
                redraw();
            }
        }
        return;
    }
    if ctrl() {
        let cmd = match key as u8 {
            b'C' => Cmd::Copy,
            b'X' => Cmd::Cut,
            b'V' => Cmd::Paste,
            b'T' => Cmd::NewTab,
            b'W' => Cmd::CloseTab(with(|a| a.tab)),
            b'L' => Cmd::Address,
            b'H' => Cmd::Hidden,
            b'N' if shift() => Cmd::NewFolder,
            b'A' => {
                with(|a| a.selected = a.view.iter().map(|&i| a.entries[i].name.clone()).collect());
                return redraw();
            }
            _ => return,
        };
        return run(cmd);
    }
    let cmd = match key {
        0x0D => Cmd::Open,
        0x71 => Cmd::Rename,
        0x74 => Cmd::Reload,
        0x2E => Cmd::Delete(shift()),
        0x1B => {
            with(|a| {
                a.menu = None;
                a.search.clear();
                a.selected.clear();
                a.arrange();
            });
            return redraw();
        }
        0x21..=0x28 => {
            with(|a| {
                let (cols, page) = (a.columns as isize, (a.rows * a.columns) as isize);
                let step = match key {
                    0x25 => -1, 0x27 => 1, 0x26 => -cols, 0x28 => cols,
                    0x21 => -page, 0x22 => page,
                    0x24 => isize::MIN / 2, _ => isize::MAX / 2,
                };
                if !a.view.is_empty() {
                    let to = if a.selected.is_empty() { 0 } else { (a.cursor as isize + step).clamp(0, a.view.len() as isize - 1) as usize };
                    a.select(to, false, shift());
                }
            });
            return redraw();
        }
        _ => return,
    };
    run(cmd);
}

unsafe fn typed(c: char) {
    if ctrl() {
        return;
    }
    let up = with(|a| {
        a.menu = None;
        if let Some(e) = a.edit.as_mut() {
            edit_input(e, 0, Some(c));
        } else if c == '\u{8}' {
            if a.search.pop().is_none() {
                return true; // Backspace with nothing typed goes up
            }
            a.arrange();
        } else if !c.is_control() {
            a.search.push(c);
            a.scroll = 0;
            a.selected.clear();
            a.arrange();
        }
        false
    });
    if up { run(Cmd::Up) } else { redraw() }
}

/// button: 0 left, 1 right, 2 left double, 3 middle
unsafe fn mouse(x: i32, y: i32, button: u8) {
    let (hit, menu_open) = with(|a| {
        let hit = a.zones.iter().rev()
            .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map(|z| z.1.clone());
        (hit, a.menu.is_some())
    });
    if menu_open {
        match hit {
            Some(cmd) if button != 3 => run(cmd),
            _ => {
                with(|a| a.menu = None);
                redraw();
            }
        }
        return;
    }
    if with(|a| a.edit.is_some()) {
        commit(); // clicking elsewhere accepts the text
        return;
    }
    match (hit, button) {
        (Some(Cmd::Item(at)), 0) => with(|a| a.select(at, ctrl(), shift())),
        (Some(Cmd::Item(at)), 2) => {
            with(|a| a.select(at, false, false));
            return run(Cmd::Open);
        }
        (Some(Cmd::Item(at)), 3) => {
            with(|a| a.select(at, false, false));
            return run(Cmd::OpenInTab);
        }
        (Some(Cmd::Item(at)), 1) => with(|a| {
            if at < a.view.len() && !a.selected.contains(&a.entries[a.view[at]].name) {
                a.select(at, false, false);
            }
            a.menu = Some((x, y, if a.path().is_empty() {
                vec![("Open", Cmd::Open), ("Open in new tab", Cmd::OpenInTab), ("Properties", Cmd::Properties)]
            } else {
                vec![("Open", Cmd::Open), ("Open in new tab", Cmd::OpenInTab), ("Open with...", Cmd::OpenWith),
                    ("Cut", Cmd::Cut), ("Copy", Cmd::Copy), ("Copy path", Cmd::CopyPath), ("Rename", Cmd::Rename),
                    ("Delete", Cmd::Delete(false)), ("Properties", Cmd::Properties)]
            }));
        }),
        (_, 1) => with(|a| {
            a.selected.clear();
            if !a.path().is_empty() {
                a.menu = Some((x, y, vec![("New folder", Cmd::NewFolder), ("New text file", Cmd::NewText),
                    ("Paste", Cmd::Paste), ("Refresh", Cmd::Reload), ("Show / hide hidden", Cmd::Hidden),
                    ("Open terminal", Cmd::Terminal), ("Open with Code", Cmd::Code),
                    ("Copy path", Cmd::CopyPath), ("Properties", Cmd::Properties)]));
            }
        }),
        (Some(cmd), 0) | (Some(cmd), 2) => return run(cmd),
        (None, 0) => with(|a| a.selected.clear()),
        _ => {}
    }
    redraw();
}

unsafe extern "system" fn window_proc(hwnd: H, msg: u32, wp: usize, lp: isize) -> isize {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    // messages can arrive before the window handle is stored
    if WINDOW.get().is_null() {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    match msg {
        0x000F => paint(hwnd),
        0x0014 => return 1,
        0x0003 | 0x0005 => { InvalidateRect(hwnd, null(), 0); }
        0x0006 if wp & 0xFFFF != 0 => {
            // back in front: pick up changes made elsewhere
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(a) = a.as_mut() {
                        a.load();
                    }
                }
            });
            InvalidateRect(hwnd, null(), 0);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        0x0002 => PostQuitMessage(0),
        0x0201 => mouse(x, y, 0),
        0x0203 => mouse(x, y, 2),
        0x0204 => mouse(x, y, 1),
        0x0207 => mouse(x, y, 3),
        0x020A => {
            let up = ((wp >> 16) as u16 as i16) > 0;
            with(|a| {
                a.menu = None;
                a.scroll = if up { a.scroll.saturating_sub(3) } else { a.scroll + 3 };
            });
            redraw();
        }
        0x0100 => key_down(wp),
        0x0104 if matches!(wp, 0x25 | 0x26 | 0x27) => {
            run(match wp { 0x25 => Cmd::Back, 0x27 => Cmd::Forward, _ => Cmd::Up });
        }
        0x0102 => {
            if let Some(c) = char::from_u32(wp as u32) {
                if c != '\r' && c != '\u{1b}' {
                    typed(c);
                }
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(-4);
        SetErrorMode(1); // no "insert a disc" pop-ups
        CoInitializeEx(null_mut(), 2);
        let favorites = fs::favorites();
        let start = std::env::args().nth(1).unwrap_or_default();
        let mut app = App {
            tabs: vec![Tab { path: start, back: vec![], forward: vec![] }], tab: 0,
            entries: vec![], view: vec![], failed: false, selected: BTreeSet::new(),
            cursor: 0, anchor: 0, scroll: 0, rows: 1, columns: 1, grid: false, hidden: false,
            sort: Sort::Name, descending: false, search: String::new(), edit: None, menu: None,
            zones: vec![], favorites, drives: vec![], icons: HashMap::new(), wallpaper: make_wallpaper(),
        };
        app.load();
        APP.set(Some(app));

        let instance = GetModuleHandleW(null());
        let class = wide("FrostFilesWindow");
        RegisterClassW(&WNDCLASSW {
            style: 8, proc_: Some(window_proc), cls_extra: 0, wnd_extra: 0, instance,
            icon: LoadIconW(null_mut(), 32512 as W), cursor: LoadCursorW(null_mut(), 32512 as W),
            brush: null_mut(), menu: null(), class: class.as_ptr(),
        });
        let s = |v: u32| (v * GetDpiForSystem() / 96) as i32;
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("FrostFiles").as_ptr(), 0x00CF_0000,
            s(100), s(60), s(1040), s(680), null_mut(), null_mut(), instance, null_mut());
        if hwnd.is_null() {
            return;
        }
        WINDOW.set(hwnd);
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
        ShowWindow(hwnd, 1);
        redraw();
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with(|a| {
            for &icon in a.icons.values() {
                DestroyIcon(icon);
            }
            DeleteObject(a.wallpaper);
        });
    }
}
