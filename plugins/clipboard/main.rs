//! An on-demand viewer of Windows clipboard history. No background listener,
//! secondary clipboard database, cloud service or persistent copy of the entries.
#![windows_subsystem = "windows"]
use std::{cell::RefCell, collections::HashSet, io::BufRead, sync::mpsc};
use windows::{
    ApplicationModel::DataTransfer::*,
    Graphics::Imaging::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, WinRT::*},
        UI::{
            HiDpi::*, Input::KeyboardAndMouse::SetFocus, Shell::ShellExecuteW,
            WindowsAndMessaging::*,
        },
    },
    core::{Result, w},
};
const WIDTH: i32 = 392;
const HEIGHT: i32 = 552;
const ROW: i32 = 68;
const START: i32 = 164;
const LIMIT: usize = 25;
struct Thumb {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}
struct Row {
    id: String,
    kind: usize,
    label: String,
    picture: Option<Thumb>,
    item: Option<ClipboardHistoryItem>,
}
fn kind(text: &str) -> usize {
    let lower = text.trim_start().to_ascii_lowercase();
    if ["https://", "http://", "ftp://", "mailto:", "www."]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
    {
        3
    } else {
        1
    }
}
fn current_native() -> Option<Row> {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }
    unsafe {
        OpenClipboard(None).ok()?;
        let _guard = Guard;
        let mut row = Row {
            id: String::new(),
            label: String::new(),
            kind: 1,
            picture: None,
            item: None,
        };
        if let Ok(handle) = GetClipboardData(15) {
            let h = HDROP(handle.0);
            let count = DragQueryFileW(h, u32::MAX, None);
            let mut buf = [0; 1024];
            let n = DragQueryFileW(h, 0, Some(&mut buf)) as usize;
            row.kind = 4;
            row.label = format!(
                "{} 个文件 · {}",
                count,
                String::from_utf16_lossy(&buf[..n.min(buf.len())])
            );
            return Some(row);
        }
        for format in [8, 13] {
            let Ok(handle) = GetClipboardData(format) else {
                continue;
            };
            let h = HGLOBAL(handle.0);
            let n = GlobalSize(h);
            let p = GlobalLock(h);
            if p.is_null() {
                continue;
            }
            if format == 13 {
                let buf = std::slice::from_raw_parts(p.cast::<u16>(), (n / 2).min(4096));
                row.label = String::from_utf16_lossy(
                    &buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())],
                );
                row.kind = kind(&row.label);
            } else if n >= 40 {
                let hdr = std::ptr::read_unaligned(p.cast::<BITMAPINFOHEADER>());
                row.kind = 2;
                row.label = format!("图片   {} × {}", hdr.biWidth, hdr.biHeight.unsigned_abs());
                let (w, h) = (hdr.biWidth as usize, hdr.biHeight.unsigned_abs() as usize);
                let off = hdr.biSize as usize;
                if w > 0
                    && h > 0
                    && w <= 32768
                    && h <= 32768
                    && hdr.biBitCount == 32
                    && hdr.biCompression == 0
                    && off + 4 * w * h <= n
                {
                    let raw = std::slice::from_raw_parts(p.cast::<u8>().add(off), 4 * w * h);
                    let step = w.max(h).div_ceil(96);
                    let mut pixels = Vec::new();
                    for y in (0..h).step_by(step) {
                        for x in (0..w).step_by(step) {
                            let i = 4 * ((if hdr.biHeight < 0 { y } else { h - 1 - y }) * w + x);
                            pixels.extend_from_slice(&raw[i..i + 4]);
                        }
                    }
                    row.picture = Some(Thumb {
                        w: w.div_ceil(step) as i32,
                        h: h.div_ceil(step) as i32,
                        pixels,
                    });
                }
            }
            let _ = GlobalUnlock(h);
            if !row.label.is_empty() {
                return Some(row);
            }
        }
        None
    }
}
fn picture(view: &DataPackageView) -> Result<(String, Thumb)> {
    let stream = view.GetBitmapAsync()?.join()?.OpenReadAsync()?.join()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
    let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    let ratio = (108. / w.max(h).max(1) as f64).min(1.);
    let (sw, sh) = (
        ((w as f64 * ratio) as u32).max(1),
        ((h as f64 * ratio) as u32).max(1),
    );
    let t = BitmapTransform::new()?;
    t.SetScaledWidth(sw)?;
    t.SetScaledHeight(sh)?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &t,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .join()?
        .DetachPixelData()?
        .to_vec();
    Ok((
        format!("图片   {w} × {h}"),
        Thumb {
            w: sw as i32,
            h: sh as i32,
            pixels,
        },
    ))
}
fn entry(view: DataPackageView, item: Option<ClipboardHistoryItem>) -> Result<Option<Row>> {
    let id = item
        .as_ref()
        .and_then(|v| v.Id().ok())
        .map(|v| v.to_string())
        .unwrap_or_default();
    let (kind, label, picture) = if view.Contains(&StandardDataFormats::Bitmap()?)? {
        let (label, img) =
            picture(&view).map_or_else(|_| ("图片".into(), None), |(l, p)| (l, Some(p)));
        (2, label, img)
    } else if view.Contains(&StandardDataFormats::StorageItems()?)? {
        let files = view.GetStorageItemsAsync()?.join()?;
        (
            4,
            format!("{} 个文件 · {}", files.Size()?, files.GetAt(0)?.Name()?),
            None,
        )
    } else if view.Contains(&StandardDataFormats::Text()?)? {
        let text = view.GetTextAsync()?.join()?.to_string();
        let label = text
            .chars()
            .take(4096)
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (kind(&label), label, None)
    } else {
        return Ok(None);
    };
    Ok(Some(Row {
        id,
        kind,
        label,
        picture,
        item,
    }))
}
fn load() -> Result<(Vec<Row>, String)> {
    let mut rows = vec![];
    let mut status = "系统历史未开启，仅显示当前内容";
    if Clipboard::IsHistoryEnabled().unwrap_or(false)
        && let Ok(history) = Clipboard::GetHistoryItemsAsync().and_then(|op| op.join())
    {
        if history.Status()? == ClipboardHistoryItemsResultStatus::Success {
            status = "点击内容复制";
            let list = history.Items()?;
            for i in 0..list.Size()?.min(LIMIT as u32) {
                if let Ok(it) = list.GetAt(i)
                    && let Ok(view) = it.Content()
                    && let Ok(Some(row)) = entry(view, Some(it))
                {
                    rows.push(row);
                }
            }
        } else {
            status = "系统历史不可用";
        }
    }
    // Large screenshots may exceed the Windows history item size limit.
    if let Some(current) = current_native().or_else(|| {
        Clipboard::GetContent()
            .ok()
            .and_then(|v| entry(v, None).ok().flatten())
    }) {
        let duplicate = rows.first().is_some_and(|row| {
            row.label == current.label
                && row.picture.as_ref().map(|p| &p.pixels)
                    == current.picture.as_ref().map(|p| &p.pixels)
        });
        if !duplicate {
            rows.insert(0, current);
        }
    }
    Ok((rows, status.into()))
}
#[derive(Default)]
struct State {
    rows: Vec<Row>,
    query: String,
    favorites: HashSet<String>,
    groups: std::collections::HashMap<String, String>,
    drag: Option<String>,
    rename: Option<String>,
    stars: bool,
    filter: usize,
    offset: usize,
    note: String,
    confirm: bool,
    scale: f32,
    limit: usize,
    pinned: bool,
    theme: Vec<[u8; 3]>,
    loading: bool,
}
impl State {
    fn group(&mut self, from: String, to: String) {
        let name = self
            .groups
            .get(&to)
            .cloned()
            .unwrap_or_else(|| format!("分组 {}", self.groups.len() + 1));
        self.groups.insert(from, name.clone());
        self.groups.insert(to, name.clone());
        self.rename = Some(name);
    }
    fn indices(&self) -> Vec<usize> {
        let query = self.query.to_lowercase();
        let mut result: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .take(self.limit)
            .filter(|(_, r)| {
                (!self.stars || self.favorites.contains(&r.id))
                    && (self.filter == 0 || r.kind == self.filter)
                    && (r.label.to_lowercase().contains(&query)
                        || self
                            .groups
                            .get(&r.id)
                            .is_some_and(|v| v.to_lowercase().contains(&query)))
            })
            .map(|(i, _)| i)
            .collect();
        if self.stars {
            result.sort_by_key(|i| self.groups.get(&self.rows[*i].id));
        }
        result
    }
    fn color(&self, index: usize, default: u32) -> COLORREF {
        let [r, g, b] = self.theme.get(index).copied().unwrap_or([
            (default >> 16) as u8,
            (default >> 8) as u8,
            default as u8,
        ]);
        COLORREF(u32::from_le_bytes([r, g, b, 0]))
    }
    fn paint(&self, dc: HDC) {
        let s = self.scale;
        let px = |i: i32| (i as f32 * s).round() as i32;
        let rect = |x, y, w, h| RECT {
            left: px(x),
            top: px(y),
            right: px(x + w),
            bottom: px(y + h),
        };
        let (bg, card, fg, sub, accent, soft) = (
            self.color(0, 0xf7f8fb),
            self.color(1, 0xffffff),
            self.color(7, 0x20212a),
            self.color(9, 0x697280),
            self.color(3, 0x484ee5),
            self.color(5, 0xe9edff),
        );
        let fill = |x, y, w, h, c| unsafe {
            let b = CreateSolidBrush(c);
            let old = SelectObject(dc, b.into());
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let _ = RoundRect(dc, px(x), px(y), px(x + w), px(y + h), px(16), px(16));
            SelectObject(dc, pen);
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        };
        let label = |txt: &str, x, y, w, h, size, c, bold: bool| unsafe {
            if txt.is_empty() {
                return;
            }
            let font = CreateFontW(
                -px(size),
                0,
                0,
                0,
                if bold { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Microsoft YaHei UI"),
            );
            let old = SelectObject(dc, font.into());
            SetTextColor(dc, c);
            SetBkMode(dc, TRANSPARENT);
            DrawTextW(
                dc,
                &mut txt.encode_utf16().collect::<Vec<_>>(),
                &mut rect(x, y, w, h),
                DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | DT_VCENTER,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
        };
        fill(-10, -10, WIDTH + 20, HEIGHT + 20, bg);
        label("剪贴板", 20, 10, 160, 32, 18, fg, true);
        label(
            if self.pinned {
                "取消固定"
            } else {
                "固定"
            },
            268,
            10,
            71,
            30,
            12,
            accent,
            false,
        );
        label("×", 356, 8, 25, 32, 22, sub, false);
        for (x, text, active) in [
            (16, "历史记录", !self.stars),
            (120, "☆   收藏", self.stars),
            (282, "系统设置", false),
        ] {
            if active {
                fill(x, 48, 94, 30, soft);
            }
            label(
                text,
                x + 14,
                48,
                83,
                30,
                13,
                if active { accent } else { sub },
                active,
            );
        }
        fill(
            16,
            81,
            360,
            38,
            if self.rename.is_some() {
                accent
            } else {
                self.color(12, 0xdde1e9)
            },
        );
        fill(17, 82, 358, 36, card);
        label(
            if self.rename.is_some() {
                "组名"
            } else {
                "搜索"
            },
            29,
            87,
            43,
            27,
            13,
            sub,
            false,
        );
        for (i, text) in ["全部", "文本", "图片", "链接", "文件"].iter().enumerate() {
            let x = 16 + i as i32 * 57;
            if self.filter == i {
                fill(x, 125, 52, 27, soft);
            }
            label(
                text,
                x + 12,
                125,
                42,
                27,
                12,
                if self.filter == i { accent } else { sub },
                self.filter == i,
            );
        }
        let indices = self.indices();
        label(
            &format!("{} 条", indices.len()),
            327,
            125,
            54,
            27,
            12,
            sub,
            false,
        );
        if indices.is_empty() {
            label(
                if self.loading {
                    "正在读取…"
                } else {
                    "没有匹配内容"
                },
                144,
                260,
                200,
                40,
                14,
                sub,
                false,
            );
        }
        for (slot, &i) in indices.iter().skip(self.offset).take(5).enumerate() {
            let row = &self.rows[i];
            let y = START + slot as i32 * ROW;
            fill(15, y, 362, 60, card);
            fill(25, y + 10, 40, 40, soft);
            if let Some(pic) = &row.picture
                && pic.pixels.len() == (pic.w * pic.h * 4) as usize
            {
                let mut info = BITMAPINFO::default();
                info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                info.bmiHeader.biWidth = pic.w;
                info.bmiHeader.biHeight = -pic.h;
                info.bmiHeader.biPlanes = 1;
                info.bmiHeader.biBitCount = 32;
                let (w, h) = (40 * pic.w / pic.w.max(pic.h), 40 * pic.h / pic.w.max(pic.h));
                unsafe {
                    StretchDIBits(
                        dc,
                        px(45 - w / 2),
                        px(y + 30 - h / 2),
                        px(w),
                        px(h),
                        0,
                        0,
                        pic.w,
                        pic.h,
                        Some(pic.pixels.as_ptr().cast()),
                        &info,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            } else {
                label(
                    ["", "T", "图", "↗", "文"][row.kind],
                    34,
                    y + 10,
                    32,
                    40,
                    14,
                    accent,
                    true,
                );
            }
            label(&row.label, 77, y + 6, 202, 26, 14, fg, true);
            label(
                &format!(
                    "{}  {}",
                    ["", "文本", "图片", "链接", "文件"][row.kind],
                    self.groups.get(&row.id).map_or("", String::as_str)
                ),
                77,
                y + 32,
                190,
                20,
                11,
                sub,
                false,
            );
            if row.item.is_some() {
                label("复制", 285, y + 10, 43, 40, 12, accent, false);
                let fav = self.favorites.contains(&row.id);
                label(
                    if fav { "★" } else { "☆" },
                    338,
                    y + 10,
                    32,
                    40,
                    20,
                    if fav { COLORREF(0x0099ff) } else { sub },
                    false,
                );
            } else {
                label("当前内容", 296, y + 10, 72, 40, 12, sub, false);
            }
        }
        label(
            if self.confirm {
                "确认清空?"
            } else {
                "清空历史"
            },
            18,
            508,
            82,
            36,
            12,
            self.color(11, 0xbd4545),
            false,
        );
        label(&self.note, 98, 508, 184, 36, 11, sub, false);
        label(
            &format!("上限 {} ▾", self.limit),
            294,
            508,
            94,
            36,
            12,
            accent,
            false,
        );
    }
}
thread_local! {static UI:RefCell<State>=RefCell::new(State::default());}
const CLICK: u32 = WM_APP + 1;
const DISMISS: u32 = WM_APP + 2;
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                UI.with_borrow(|s| s.paint(dc));
                let _ = EndPaint(hwnd, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_CLOSE => {
                let _ = PostMessageW(Some(hwnd), DISMISS, WPARAM(0), LPARAM(0));
            }
            WM_ACTIVATE if wp.0 & 0xffff == 0 => {
                if !UI.with_borrow(|s| s.pinned) {
                    let _ = PostMessageW(Some(hwnd), DISMISS, WPARAM(0), LPARAM(0));
                }
            }
            WM_LBUTTONDOWN
                if UI.with_borrow(|s| {
                    s.pinned
                        && ((lp.0 & 65535) as f32) < s.scale * 250.
                        && ((lp.0 >> 16) as f32) < s.scale * 43.
                }) =>
            {
                return DefWindowProcW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(GetMessagePos() as isize),
                );
            }
            WM_CTLCOLOREDIT => {
                let dc = HDC(wp.0 as *mut _);
                let (fg, bg) = UI.with_borrow(|s| (s.color(7, 0x20212a), s.color(1, 0xffffff)));
                SetTextColor(dc, fg);
                SetBkColor(dc, bg);
                SetDCBrushColor(dc, bg);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            WM_LBUTTONDOWN => {
                let drag = UI.with_borrow(|s| {
                    let y = ((lp.0 >> 16) as f32 / s.scale) as i32;
                    if s.stars
                        && (START..504).contains(&y)
                        && ((lp.0 & 65535) as f32) < s.scale * 280.
                    {
                        s.indices()
                            .get(s.offset + ((y - START) / ROW) as usize)
                            .map(|&i| s.rows[i].id.clone())
                    } else {
                        None
                    }
                });
                if drag.is_some() {
                    UI.with_borrow_mut(|s| s.drag = drag);
                    windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                }
            }
            WM_LBUTTONUP => {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                let _ = PostMessageW(Some(hwnd), CLICK, wp, lp);
            }
            WM_MOUSEWHEEL => {
                UI.with_borrow_mut(|s| {
                    s.offset = s
                        .offset
                        .saturating_add_signed(if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 })
                        .min(s.indices().len().saturating_sub(5));
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_COMMAND if wp.0 >> 16 == EN_CHANGE as usize => {
                let mut buf = [0; 512];
                let n = GetWindowTextW(HWND(lp.0 as *mut _), &mut buf);
                UI.with_borrow_mut(|s| {
                    if s.rename.is_some() {
                        return;
                    }
                    s.query = String::from_utf16_lossy(&buf[..n as usize]);
                    s.offset = 0;
                    s.confirm = false;
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
fn click(hwnd: HWND, lp: LPARAM) {
    let mut settings = false;
    let mut chosen = None;
    let mut clear = false;
    UI.with_borrow_mut(|s| {
        let x = ((lp.0 & 65535) as f32 / s.scale) as i32;
        let y = ((lp.0 >> 16) as f32 / s.scale) as i32;
        let drag = s.drag.take();
        let confirm = std::mem::take(&mut s.confirm);
        match y {
            0..=43 if x > 340 => unsafe {
                let _ = PostMessageW(Some(hwnd), DISMISS, WPARAM(0), LPARAM(0));
            },
            0..=43 if x > 255 => s.pinned = !s.pinned,
            44..=80 if x > 275 => settings = true,
            44..=80 => {
                s.stars = x > 116;
                s.offset = 0;
            }
            121..=156 if (16..301).contains(&x) => {
                s.filter = ((x - 16) / 57) as usize;
                s.offset = 0;
            }
            508.. if x < 97 => {
                if confirm && !s.loading {
                    clear = true;
                } else {
                    s.confirm = true;
                    s.note = "将清空 Windows 历史".into();
                }
            }
            508.. if x > 282 => {
                s.limit = match s.limit {
                    25 => 5,
                    5 => 10,
                    _ => 25,
                };
                s.offset = 0;
            }
            START..=503 => {
                if let Some(&i) = s.indices().get(s.offset + ((y - START) / ROW) as usize) {
                    let row = &s.rows[i];
                    if let Some(from) = drag
                        && from != row.id
                        && s.stars
                    {
                        s.group(from, row.id.clone());
                    } else if s.stars
                        && x < 270
                        && (y - START) % ROW >= 32
                        && s.groups.contains_key(&row.id)
                    {
                        s.rename = s.groups.get(&row.id).cloned();
                    } else if x >= 328 && row.item.is_some() {
                        if !s.favorites.remove(&row.id) {
                            s.favorites.insert(row.id.clone());
                        }
                        s.offset = s.offset.min(s.indices().len().saturating_sub(5));
                    } else {
                        chosen = row.item.clone();
                    }
                }
            }
            _ => {}
        }
    });
    if settings {
        unsafe {
            ShellExecuteW(
                Some(hwnd),
                w!("open"),
                w!("ms-settings:clipboard"),
                None,
                None,
                SW_SHOWNORMAL,
            );
        }
    }
    if let Some(item) = chosen {
        let success = Clipboard::SetHistoryItemAsContent(&item)
            .is_ok_and(|v| v == SetHistoryItemAsContentStatus::Success);
        UI.with_borrow_mut(|s| {
            s.note = if success {
                "已复制"
            } else {
                "此条记录已不可用"
            }
            .into()
        });
    }
    if clear {
        let ok = Clipboard::ClearHistory().unwrap_or(false);
        UI.with_borrow_mut(|s| {
            if ok {
                s.rows.clear();
                s.favorites.clear();
                s.groups.clear();
                s.offset = 0;
                s.note = "已清空历史".into();
            } else {
                s.note = "未能清空系统历史".into();
            }
        });
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}
fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(None)?;
        let class = w!("BupoClipboard");
        let wc = WNDCLASSW {
            hInstance: module.into(),
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (tx, commands) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin()
                .lock()
                .lines()
                .map_while(std::result::Result::ok)
            {
                if let Some(opts) = line.strip_prefix("show ")
                    && tx.send(opts.to_owned()).is_err()
                {
                    break;
                }
            }
        });
        let mut favorites = HashSet::new();
        let mut groups = std::collections::HashMap::new();
        let mut limit = LIMIT;
        while let Ok(options) = commands.recv() {
            let opts: serde_json::Value = serde_json::from_str(&options).unwrap_or_default();
            let [l, t, r, b] =
                serde_json::from_value::<[i32; 4]>(opts["bar"].clone()).unwrap_or([8, 0, 80, 50]);
            let mon = MonitorFromPoint(POINT { x: l, y: t }, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(mon, &mut info).ok()?;
            let work = info.rcWork;
            let (mut dx, mut dy) = (96, 96);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let scale = (dx as f32 / 96. * opts["scale"].as_f64().unwrap_or(1.) as f32)
                .clamp(0.6, 4.)
                .min((work.bottom - work.top) as f32 / HEIGHT as f32)
                .min((work.right - work.left) as f32 / WIDTH as f32);
            let px = |n: i32| (n as f32 * scale).round() as i32;
            let x = if l + r > work.left + work.right {
                r - px(WIDTH)
            } else {
                l
            };
            let y = if b + px(HEIGHT + 6) > work.bottom {
                t - px(HEIGHT + 6)
            } else {
                b + px(6)
            };
            let x = x.max(work.left).min(work.right - px(WIDTH));
            let y = y.max(work.top).min(work.bottom - px(HEIGHT));
            UI.set(State {
                favorites,
                groups,
                limit,
                scale,
                theme: serde_json::from_value(opts["theme"].clone()).unwrap_or_default(),
                loading: true,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class,
                w!("剪贴板"),
                WS_POPUP | WS_CLIPCHILDREN,
                x,
                y,
                px(WIDTH),
                px(HEIGHT),
                None,
                None,
                Some(module.into()),
                None,
            )?;
            let region = CreateRoundRectRgn(0, 0, px(WIDTH) + 1, px(HEIGHT) + 1, px(32), px(32));
            SetWindowRgn(hwnd, Some(region), true);
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                None,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                px(68),
                px(88),
                px(305),
                px(25),
                Some(hwnd),
                None,
                Some(module.into()),
                None,
            )?;
            let font = CreateFontW(
                -px(14),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Microsoft YaHei UI"),
            );
            SendMessageW(
                edit,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            SendMessageW(
                edit,
                windows::Win32::UI::Controls::EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(w!("搜索剪贴板").as_ptr() as isize)),
            );
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(edit));
            let request = || {
                let (send, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                        let data = load().unwrap_or_else(|_| (vec![], "历史不可用".into()));
                        let _ = send.send(Some(if data.0.is_empty() {
                            (current_native().into_iter().collect(), data.1)
                        } else {
                            data
                        }));
                        RoUninitialize();
                    } else {
                        let _ = send.send(Some((
                            current_native().into_iter().collect(),
                            "当前内容".into(),
                        )));
                    }
                });
                rx
            };
            let mut rx = request();
            let mut sequence = windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
            SetTimer(Some(hwnd), 1, 80, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                match msg.message {
                    DISMISS if msg.hwnd == hwnd => break,
                    CLICK if msg.hwnd == hwnd => {
                        click(hwnd, msg.lParam);
                        if let Some(name) = UI.with_borrow(|s| s.rename.clone()) {
                            let _ = SetWindowTextW(edit, &windows::core::HSTRING::from(name));
                            let _ = SetFocus(Some(edit));
                            SendMessageW(
                                edit,
                                windows::Win32::UI::Controls::EM_SETSEL,
                                Some(WPARAM(0)),
                                Some(LPARAM(-1)),
                            );
                        }
                    }
                    WM_KEYDOWN
                        if matches!(msg.wParam.0, 13 | 27)
                            && UI.with_borrow(|s| s.rename.is_some()) =>
                    {
                        let mut buf = [0; 65];
                        let n = GetWindowTextW(edit, &mut buf);
                        let name = String::from_utf16_lossy(&buf[..n as usize]);
                        UI.with_borrow_mut(|s| {
                            if let Some(old) = s.rename.take()
                                && msg.wParam.0 == 13
                                && !name.trim().is_empty()
                            {
                                for v in s.groups.values_mut() {
                                    if v == &old {
                                        *v = name.trim().into();
                                    }
                                }
                            }
                        });
                        let _ = SetWindowTextW(edit, w!(""));
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    WM_TIMER if msg.hwnd == hwnd => {
                        match commands.try_recv() {
                            Err(mpsc::TryRecvError::Disconnected) => break,
                            Ok(_) => {
                                let _ = SetForegroundWindow(hwnd);
                                let _ = SetFocus(Some(edit));
                            }
                            _ => {}
                        }
                        let next =
                            windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
                        if next != sequence && UI.with_borrow(|s| s.pinned && !s.loading) {
                            sequence = next;
                            UI.with_borrow_mut(|s| {
                                s.loading = true;
                                s.confirm = false;
                            });
                            rx = request();
                        }
                        if UI.with_borrow(|s| s.loading)
                            && let Ok(data) = rx.try_recv()
                        {
                            UI.with_borrow_mut(|s| {
                                s.loading = false;
                                (s.rows, s.note) =
                                    data.unwrap_or_else(|| (vec![], "无法读取系统历史".into()));
                                s.offset = s.offset.min(s.indices().len().saturating_sub(5));
                                s.favorites.retain(|id| s.rows.iter().any(|r| &r.id == id));
                            });
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                    WM_KEYDOWN if msg.wParam.0 == 27 => break,
                    _ => {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            let _ = DestroyWindow(hwnd);
            let _ = DeleteObject(font.into());
            let old = UI.take();
            favorites = old.favorites;
            groups = old.groups;
            limit = old.limit;
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let result = run();
    unsafe {
        RoUninitialize();
    }
    result
}
#[test]
fn filter_and_favorites_use_only_fixture_data() {
    let mut state = State {
        limit: 25,
        ..Default::default()
    };
    for label in ["你好", "https://git.example", "http://example.net"] {
        state.rows.push(Row {
            id: label.into(),
            kind: kind(label),
            label: label.into(),
            picture: None,
            item: None,
        });
    }
    state.filter = 3;
    assert_eq!(state.indices(), [1, 2]);
    state.query = "GIT".into();
    assert_eq!(state.indices(), [1]);
    state.stars = true;
    assert!(state.indices().is_empty());
    state.favorites.insert("https://git.example".into());
    assert_eq!(state.indices(), [1]);
}

#[test]
fn native_preview_uses_fixture_only() {
    let mut state = State {
        scale: 1.25,
        limit: 25,
        ..Default::default()
    };
    state.rows.push(Row {
        id: "fixture".into(),
        kind: 2,
        label: "图片 1280 × 720".into(),
        picture: Some(Thumb {
            w: 2,
            h: 1,
            pixels: vec![255; 8],
        }),
        item: None,
    });
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bmp = CreateBitmap(490, 690, 1, 32, None);
        assert!(!dc.is_invalid() && !bmp.is_invalid());
        let old = SelectObject(dc, bmp.into());
        state.paint(dc);
        assert_ne!(GetPixel(dc, 42, 237).0, 0xffffffff);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
    }
}

#[test]
fn favorite_drop_groups_both_rows() {
    let mut state = State {
        stars: true,
        scale: 1.,
        limit: 25,
        ..Default::default()
    };
    for name in ["a", "b"] {
        state.favorites.insert(name.into());
        state.rows.push(Row {
            id: name.into(),
            kind: 1,
            label: name.into(),
            item: None,
            picture: None,
        });
    }
    state.group("a".into(), "b".into());
    let result = state;
    assert_eq!(result.rename.as_deref(), Some("分组 1"));
    assert_eq!(result.groups["a"], result.groups["b"]);
}
