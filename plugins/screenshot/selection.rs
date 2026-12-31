//! One foreground selection window. All editing is done against a frozen image.
use super::*;
use editor::{Bar, Editor, Point, Tool};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmFlush, DwmGetWindowAttribute,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::{Controls::EM_SETLIMITTEXT, Input::Ime::GCS_COMPSTR};

const PIN_EDITOR: PCWSTR = w!("BupoBar.PinnedImageEditor");
struct SelectionWindow {
    mode: Selection,
    area: Area,
    image: Image,
    editor: Editor,
    painter: render::Painter,
    monitors: Vec<(Area, f32)>,
    windows: Vec<Area>,
    last: Option<Area>,
    edit: Option<(HWND, Point)>,
    color_format: Action,
    error: Option<String>,
    busy: bool,
    hide_bar: bool,
    restored: bool,
    pin: Option<HWND>,
}
impl SelectionWindow {
    fn monitor(&self) -> (Area, f32) {
        let at = if self.editor.dragging() {
            self.editor.cursor
        } else {
            self.editor
                .selected
                .map_or(self.editor.cursor, Area::center)
        };
        self.monitor_at(at)
    }

    fn monitor_at(&self, at: Point) -> (Area, f32) {
        let current = self
            .monitors
            .iter()
            .find(|(a, _)| a.contains(at))
            .or_else(|| {
                self.monitors.iter().max_by_key(|(a, _)| {
                    self.editor
                        .selected
                        .and_then(|s| a.intersect(s))
                        .map_or(0, |r| r.width * r.height)
                })
            });
        let (area, dpi) = current.copied().unwrap_or((self.editor.bounds, 1.));
        let scale = (dpi * dialog_theme::current().scale)
            .clamp(0.75, 3.0)
            .min((area.width as f32 / 340.).max(0.5))
            .min((area.height as f32 / 240.).max(0.5));
        (area, scale)
    }
    fn bar(&self) -> Option<Bar> {
        if self.hide_bar {
            return None;
        }
        let (area, scale) = self.monitor();
        Bar::layout(&self.editor, self.mode, area, scale, self.last.is_some())
    }
    fn hovered_window(&self) -> Option<Area> {
        if self.editor.dragging() || self.editor.selected.is_some() || self.mode == Selection::Color
        {
            return None;
        }
        self.window_at(self.editor.cursor)
    }
    fn window_at(&self, point: Point) -> Option<Area> {
        if self.restored {
            return self
                .editor
                .source
                .contains(point)
                .then_some(self.editor.source);
        }
        self.windows
            .iter()
            .find(|a| a.contains(point))
            .copied()
            .or_else(|| {
                self.monitors
                    .iter()
                    .find(|(a, _)| a.contains(point))
                    .map(|m| m.0)
            })
    }
    fn preview(&self, dc: HDC) -> windows::core::Result<()> {
        let (monitor, scale) = self.monitor();
        let mut preview = None;
        if let Some((edit, point)) = self.edit {
            let mut buf = [0; 513];
            let n = unsafe { GetWindowTextW(edit, &mut buf) } as usize;
            let mut text = String::from_utf16_lossy(&buf[..n]);
            text.push('│');
            let mut draft = self.editor.clone();
            draft.add_text(point, &text, scale);
            preview = Some(draft);
        }
        self.painter.preview(
            dc,
            render::Preview {
                editor: preview.as_ref().unwrap_or(&self.editor),
                image: &self.image,
                mode: self.mode,
                monitor,
                scale,
                bar: self.bar().as_ref(),
                hovered_window: self.hovered_window(),
                color_format: self.color_format,
                error: self.error.as_deref(),
            },
        )
    }
}

pub(super) fn window_area(hwnd: HWND) -> Option<Area> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0
        {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        let mut rect = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
            && GetWindowRect(hwnd, &mut rect).is_err()
        {
            return None;
        }
        let area = Area::from_points((rect.left, rect.top), (rect.right, rect.bottom));
        let mut name = [0; 64];
        let len = GetClassNameW(hwnd, &mut name).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&name[..len]).as_str(),
            "Progman" | "WorkerW"
        ) {
            return None;
        }
        (area.width >= 12 && area.height >= 12).then_some(area)
    }
}
unsafe extern "system" fn window_rects(hwnd: HWND, data: LPARAM) -> BOOL {
    if let Some(area) = window_area(hwnd) {
        unsafe {
            (*(data.0 as *mut Vec<Area>)).push(area);
        }
    }
    BOOL(1)
}

#[cfg(test)]
pub(super) fn open_selection(mode: Selection) -> Result<()> {
    open(mode, None)
}

pub(super) fn open(mode: Selection, saved: Option<screenshot::Entry>) -> Result<()> {
    open_document(mode, saved, None, None)
}
pub(super) fn edit_pin(
    hwnd: HWND,
    entry: screenshot::Entry,
    history: Option<Editor>,
) -> Result<()> {
    open_document(Selection::Screenshot, Some(entry), Some(hwnd), history)
}
fn open_document(
    mode: Selection,
    saved: Option<screenshot::Entry>,
    pin: Option<HWND>,
    history: Option<Editor>,
) -> Result<()> {
    if let Some(hwnd) = TOOLS.with(|slot| slot.borrow().selection) {
        unsafe {
            // A repeated shortcut must not discard edits or start another capture.
            if let Some(p) = live(hwnd)
                && !(*p).busy
            {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        return Ok(());
    }
    register(
        if pin.is_some() {
            PIN_EDITOR
        } else {
            SELECT_CLASS
        },
        Some(selection_proc),
        IDC_CROSS,
    )?;
    let _ = unsafe { DwmFlush() };
    let desktop = capture::desktop_area();
    let area = saved
        .as_ref()
        .map_or(desktop, |entry| entry.workspace(desktop));
    let bounds = area.offset(-area.x, -area.y);
    let mut windows: Vec<Area> = vec![];
    let (image, source) = if let Some(entry) = &saved {
        entry.canvas(area)?
    } else {
        let image = capture::capture(area)?;
        unsafe {
            let _ = EnumWindows(
                Some(window_rects),
                LPARAM((&mut windows as *mut Vec<Area>) as isize),
            );
        }
        (image, bounds)
    };
    let windows = windows
        .into_iter()
        .filter_map(|w| w.intersect(area))
        .map(|w| w.offset(-area.x, -area.y))
        .collect();
    let monitors = crate::displays::all()
        .into_iter()
        .filter_map(|d| {
            let r = d.bounds;
            let a = Area {
                x: r.left,
                y: r.top,
                width: r.width(),
                height: r.height(),
            }
            .intersect(area)?;
            Some((a.offset(-area.x, -area.y), d.dpi.max(96) as f32 / 96.))
        })
        .collect();
    let last = TOOLS
        .with(|slot| slot.borrow().last_area)
        .filter(|a| a.intersect(area) == Some(*a))
        .map(|a| a.offset(-area.x, -area.y));
    let mut pointer = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pointer) };
    let mut editor = Editor::new(
        area.offset(-area.x, -area.y),
        (pointer.x - area.x, pointer.y - area.y),
    );
    if saved.is_some() {
        editor.source = source;
        editor.selected = Some(source);
    }
    if let Some(history) = history {
        editor = history.relocated(bounds, source);
    }
    editor.pinned = pin.is_some();
    let painter = render::Painter::new(&image).map_err(|e| format!("无法准备截图编辑器：{e}"))?;
    show(SelectionWindow {
        mode,
        area,
        image,
        editor,
        painter,
        windows,
        monitors,
        last: if saved.is_some() { None } else { last },
        edit: None,
        color_format: Action::Both,
        error: None,
        busy: false,
        hide_bar: false,
        restored: saved.is_some(),
        pin,
    })?;
    Ok(())
}

fn show(context: SelectionWindow) -> Result<HWND> {
    let area = context.area;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            if context.pin.is_some() {
                PIN_EDITOR
            } else {
                SELECT_CLASS
            },
            w!("选择屏幕区域"),
            WS_POPUP | WS_CLIPCHILDREN,
            area.x,
            area.y,
            area.width,
            area.height,
            None,
            None,
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            Box::into_raw(Box::new(context)) as isize,
        );
        TOOLS.with(|s| s.borrow_mut().selection = Some(hwnd));
        if let Some(pin) = live(hwnd).and_then(|p| (*p).pin) {
            sync_pin_region(hwnd);
            let _ = ShowWindow(pin, SW_HIDE);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        Ok(hwnd)
    }
}
fn live(hwnd: HWND) -> Option<*mut SelectionWindow> {
    if !TOOLS.with(|s| s.borrow().selection == Some(hwnd)) {
        return None;
    }
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SelectionWindow;
    (!p.is_null()).then_some(p)
}

fn format_color((r, g, b): (u8, u8, u8), format: Action) -> String {
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let rgb = format!("RGB({r}, {g}, {b})");
    match format {
        Action::Hex => hex,
        Action::Rgb => rgb,
        _ => format!("{hex}\r\n{rgb}"),
    }
}

fn finish_text(hwnd: HWND, commit: bool) {
    unsafe {
        let Some(p) = live(hwnd) else {
            return;
        };
        let Some((edit, point)) = (*p).edit.take() else {
            return;
        };
        if commit {
            let mut utf16 = [0u16; 513];
            let len = GetWindowTextW(edit, &mut utf16).max(0) as usize;
            if let Some(p) = live(hwnd) {
                let scale = (*p).monitor_at(point).1;
                (*p).editor
                    .add_text(point, &String::from_utf16_lossy(&utf16[..len]), scale);
            }
        }
        (*p).editor.editing = None;
        let _ = DestroyWindow(edit);
        let _ = SetFocus(Some(hwnd));
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn route_text(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !matches!(msg.wParam.0, 13 | 27) {
        return false;
    }
    let Some(hwnd) = TOOLS.with(|s| s.borrow().selection) else {
        return false;
    };
    if let Some(p) = live(hwnd)
        && unsafe { (*p).edit.is_some_and(|(edit, _)| edit == msg.hwnd) }
    {
        if unsafe { crate::composing(msg.hwnd, GCS_COMPSTR) } {
            return false;
        }
        finish_text(hwnd, msg.wParam.0 == 13);
        return true;
    }
    false
}
fn input_text(hwnd: HWND, anchor: Point) -> Result<()> {
    let Some(p) = live(hwnd) else {
        return Ok(());
    };
    let (monitor, scale) = unsafe { (*p).monitor_at(anchor) };
    let field = Area {
        x: anchor.0,
        y: anchor.1,
        width: (272. * scale) as i32,
        height: (34. * scale) as i32,
    }
    .fit(monitor);
    unsafe {
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("EDIT"),
            w!(""),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            -10000,
            -10000,
            field.width,
            field.height,
            Some(hwnd),
            None,
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
        let Some(p) = live(hwnd) else {
            return Ok(());
        };
        (*p).edit = Some((edit, anchor));
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(512)), None);

        if let Some(m) = (*p)
            .editor
            .editing
            .and_then(|i| (*p).editor.marks.as_slice().get(i))
        {
            let v = HSTRING::from(m.text.as_str());
            let _ = SetWindowTextW(edit, &v);
            SendMessageW(
                edit,
                windows::Win32::UI::Controls::EM_SETSEL,
                Some(WPARAM(0)),
                Some(LPARAM(-1)),
            );
        }
        let _ = SetFocus(Some(edit));
    }
    Ok(())
}

fn sync_pin_region(hwnd: HWND) {
    let Some(ptr) = live(hwnd) else { return };
    let ctx = unsafe { &*ptr };
    if ctx.pin.is_none() {
        return;
    }
    let a = ctx.editor.source;
    let (monitor, scale) = ctx.monitor();
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let bar = ctx.bar();
    let hint = bar.as_ref().and_then(|b| {
        let (_, cell) = b
            .cells
            .iter()
            .find(|(_, r)| r.contains(ctx.editor.cursor))?;
        let h = px(28);
        let y = if b.rect.y - h - px(6) > monitor.y {
            b.rect.y - h - px(6)
        } else {
            b.rect.bottom() + px(6)
        };
        let w = px(26 + render::hint_len(b.hit(cell.center())?) * 13);
        Some(
            Area {
                x: cell.center().0 - w / 2,
                y,
                width: w,
                height: h,
            }
            .fit(monitor),
        )
    });
    unsafe {
        let combined = CreateRectRgn(a.x - 1, a.y - 1, a.right() + 1, a.bottom() + 1);
        for rect in bar
            .iter()
            .flat_map(|b| std::iter::once(b.primary).chain(b.detail).chain(b.colors))
            .chain(hint)
        {
            let part =
                CreateRoundRectRgn(rect.x, rect.y, rect.right() + 1, rect.bottom() + 1, 12, 12);
            CombineRgn(Some(combined), Some(combined), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd, Some(combined), true) == 0 {
            let _ = DeleteObject(combined.into());
        }
    }
}
fn invalidate(hwnd: HWND) {
    sync_pin_region(hwnd);
    let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
}

fn close(hwnd: HWND) {
    let _ = unsafe { DestroyWindow(hwnd) };
}

fn report(hwnd: HWND, error: String) {
    if let Some(p) = live(hwnd) {
        unsafe {
            (*p).error = Some(error);
        }
        invalidate(hwnd);
    }
}

// Win32 can dispatch new messages while opening a dialog or changing focus.
// Only hold the editor borrow while calculating the next operation.
enum Effect {
    None,
    Input(Point),
    Capture,
    Close,
    ClosePin,
    Screen(Action, Area),
    Color(String),
    Record(Area),
    Export(Action),
}

impl SelectionWindow {
    fn activate(&mut self, action: Action) -> Effect {
        use Action::*;
        if !action.available(&self.editor) {
            return Effect::None;
        }
        self.error = None;
        match action {
            Cancel => return Effect::Close,
            Hex | Rgb | Both => self.color_format = action,
            Pick(tool) => {
                self.editor.switch_tool(tool);
                if tool == Tool::Mosaic {
                    self.editor.style.blur = false;
                } else if tool == Tool::Highlight {
                    self.editor.style.opacity = 40;
                }
            }
            ClosePin => return Effect::ClosePin,
            Long | Gif | Record if self.mode == Selection::Screenshot => {
                if let Some(a) = self.editor.selected {
                    return Effect::Screen(action, a.offset(self.area.x, self.area.y));
                }
            }
            Long | Gif => {}
            Palette => self.editor.palette = !self.editor.palette,
            Dash(i) => self.editor.style.dash = i,
            ArrowKind(i) => self.editor.style.arrow = i,
            Brush(i) => {
                self.editor.switch_tool(Tool::Pencil);
                self.editor.style.brush = i;
            }
            Opacity => {
                let o = &mut self.editor.style.opacity;
                *o = if *o <= 20 { 100 } else { *o - 20 };
            }
            Font => self.editor.style.font = (self.editor.style.font + 1) % 4,
            Size(d) => self.editor.style.size = (self.editor.style.size + d * 2).clamp(8, 120),
            Flag(bit) => self.editor.style.flags ^= bit,
            Number(d) => self.editor.next = self.editor.next.saturating_add_signed(d).clamp(1, 999),
            Blur => {
                self.editor.switch_tool(Tool::Mosaic);
                self.editor.style.blur = true;
            }
            Swatch(i) => {
                self.editor.color = i;
                self.editor.palette = false;
            }
            Thickness(i) => self.editor.thickness = i,
            Undo => self.editor.undo(),
            Redo => self.editor.redo(),
            Reset => {
                self.editor.reset();
                if self.restored {
                    self.editor.selected = Some(self.editor.source);
                }
            }
            Monitor | All | Last => {
                let area = match action {
                    Monitor => Some(self.monitor_at(self.editor.cursor).0),
                    Last => self.last,
                    _ => Some(self.editor.bounds),
                };
                if let Some(area) = area.and_then(|a| a.intersect(self.editor.source)) {
                    self.editor.selected = Some(area);
                }
            }
            Record | Copy | Save | Pin | Ocr | Translate => {
                if self.mode == Selection::Color {
                    let (x, y) = self.editor.cursor;
                    if let Some(color) = self.image.color(x, y) {
                        return Effect::Color(format_color(color, self.color_format));
                    }
                    return Effect::None;
                }
                if self.editor.selected.is_none() {
                    self.editor.selected = self.hovered_window();
                }
                let Some(area) = self.editor.selected else {
                    return Effect::None;
                };
                if self.mode == Selection::Record {
                    if action != Record {
                        return Effect::None;
                    }
                    let area = area.even();
                    if !area.valid() {
                        self.error = Some("录制区域至少需要 2 × 2 像素".into());
                        return Effect::None;
                    }
                    return Effect::Record(area.offset(self.area.x, self.area.y));
                }
                self.busy = true;
                return Effect::Export(action);
            }
        }
        if matches!(action, Swatch(_) | Font | Size(_) | Flag(_)) {
            self.editor.restyle();
        }
        Effect::None
    }

    fn press(&mut self, point: Point, double: bool) -> Effect {
        self.editor.cursor = point;
        if let Some(bar) = self.bar()
            && bar.rect.contains(point)
        {
            return bar
                .hit(point)
                .map_or(Effect::None, |action| self.activate(action));
        }
        if self.mode == Selection::Color
            || (double
                && self.editor.tool == Tool::Move
                && self
                    .editor
                    .selected
                    .is_some_and(|area| area.contains(point)))
        {
            return self.activate(if self.mode == Selection::Record {
                Action::Record
            } else {
                Action::Copy
            });
        }
        self.error = None;
        let scale = if self.editor.tool == Tool::Move {
            self.monitor().1
        } else {
            self.monitor_at(point).1
        };
        match self.editor.begin(point, scale) {
            Ok(Some(anchor)) => Effect::Input(anchor),
            Ok(None) if self.editor.dragging() => Effect::Capture,
            Ok(None) => Effect::None,
            Err(e) => {
                self.error = Some(e);
                Effect::None
            }
        }
    }

    fn key(&mut self, key: usize, ctrl: bool, shift: bool) -> Effect {
        use Action::*;
        if self.editor.dragging() {
            if key == 27 {
                self.editor.cancel_drag();
            }
            return Effect::None;
        }
        let action = match key {
            27 => Cancel,
            9 => {
                self.hide_bar = !self.hide_bar;
                return Effect::None;
            }
            13 if self.mode == Selection::Record => Record,
            13 => Copy,
            0x43 if ctrl && self.mode != Selection::Record => Copy,
            0x25..=0x28 if self.editor.selected.is_some() => {
                let step = if shift { 10 } else { 1 };
                let delta = match key {
                    0x25 => (-step, 0),
                    0x26 => (0, -step),
                    0x27 => (step, 0),
                    _ => (0, step),
                };
                self.editor.adjust(delta, ctrl);
                return Effect::None;
            }
            _ if self.mode == Selection::Color => return Effect::None,
            0x41 if ctrl => All,
            0x4d if ctrl => Monitor,
            0x4c if ctrl => Last,
            _ if self.mode == Selection::Record => return Effect::None,
            0x53 if ctrl => Save,
            0x50 if ctrl => Pin,
            0x5a if ctrl && shift => Redo,
            0x5a if ctrl => Undo,
            0x59 if ctrl => Redo,
            _ => return Effect::None,
        };
        self.activate(action)
    }

    fn cursor(&self) -> PCWSTR {
        let point = self.editor.cursor;
        if self.bar().is_some_and(|bar| bar.hit(point).is_some()) {
            return IDC_HAND;
        }
        if let Some(area) = self.editor.selected {
            if let Some(edges) = area.hit_handle(point, (5. * self.monitor().1).round() as i32) {
                return match edges {
                    (0, _) => IDC_SIZENS,
                    (_, 0) => IDC_SIZEWE,
                    (x, y) if x == y => IDC_SIZENWSE,
                    _ => IDC_SIZENESW,
                };
            }
            if area.contains(point) {
                match self.editor.tool {
                    Tool::Move => return IDC_SIZEALL,
                    Tool::Text => return IDC_IBEAM,
                    _ => {}
                }
            }
        }
        IDC_CROSS
    }
}

fn apply(hwnd: HWND, effect: Effect) {
    match effect {
        Effect::None => {}
        Effect::Input(point) => {
            if let Err(e) = input_text(hwnd, point) {
                report(hwnd, e);
            }
        }
        Effect::Capture => unsafe {
            SetCapture(hwnd);
        },
        Effect::Export(action) => queue(Request::Screenshot(hwnd, action)),
        Effect::Color(text) => {
            queue(Request::Color(text));
            close(hwnd);
            return;
        }
        Effect::Record(area) => {
            TOOLS.with(|s| s.borrow_mut().last_area = Some(area));
            close(hwnd);
            queue(Request::Record(area));
            return;
        }
        Effect::ClosePin => {
            if let Some(p) = live(hwnd)
                && let Some(pin) = unsafe { (*p).pin.take() }
            {
                close(pin);
            }
            close(hwnd);
            return;
        }
        Effect::Screen(action, area) => {
            close(hwnd);
            queue(Request::Screen(action, area));
            return;
        }
        Effect::Close => {
            close(hwnd);
            return;
        }
    }
    invalidate(hwnd);
}

pub(super) fn output(hwnd: HWND, action: Action) -> Result<()> {
    let Some(p) = live(hwnd) else {
        return Ok(());
    };
    let ctx = unsafe { &*p };
    if !ctx.busy {
        return Ok(());
    }
    let Some(crop) = ctx.editor.selected else {
        return Ok(());
    };
    let area = crop.offset(ctx.area.x, ctx.area.y);
    let restored = ctx.restored;
    let result = ctx
        .painter
        .export(&ctx.editor, &ctx.image)
        .and_then(|image| {
            let image = std::rc::Rc::new(image);
            match action {
                Action::Ocr | Action::Translate => {
                    extras::recognize(hwnd, &image, action == Action::Translate)?;
                    return Ok(false);
                }
                Action::Copy => capture::copy_image(hwnd, &image)?,
                Action::Save => {
                    let Some(path) = capture::save_path(hwnd, false)? else {
                        return Ok(false);
                    };
                    capture::save_png(&path, &image)?;
                }
                Action::Pin => {
                    pin::from_editor(area, image.clone(), &ctx.image, &ctx.editor, ctx.pin)?
                }
                _ => return Err("无效的截图操作".into()),
            }
            #[cfg(not(test))]
            if matches!(action, Action::Save | Action::Pin)
                && let Err(e) = capture::copy_image(hwnd, &image)
            {
                queue(Request::Error(format!("图片已输出，复制失败：{e}")));
            }
            if ctx.pin.is_some() && action != Action::Pin {
                pin::from_editor(area, image.clone(), &ctx.image, &ctx.editor, ctx.pin)?;
            }
            Ok(true)
        });
    if let Some(p) = live(hwnd) {
        unsafe {
            (*p).busy = false;
        }
        match result {
            Ok(true) => {
                if !restored {
                    TOOLS.with(|s| s.borrow_mut().last_area = Some(area));
                }
                close(hwnd);
            }
            Ok(false) => invalidate(hwnd),
            Err(e) => report(hwnd, format!("输出失败，请重试：{e}")),
        }
    }
    Ok(())
}

unsafe extern "system" fn selection_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SelectionWindow;
        if p.is_null() {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        match message {
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                TOOLS.with(|s| {
                    let mut tools = s.borrow_mut();
                    if tools.selection == Some(hwnd) {
                        tools.selection = None;
                    }
                });
                if let Some(pin) = (*p).pin {
                    pin::reveal(pin);
                }
                drop(Box::from_raw(p));
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            WM_COMMAND if (wparam.0 >> 16) == EN_CHANGE as usize => invalidate(hwnd),
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let result = live(hwnd).map(|p| (*p).preview(dc));
                let _ = EndPaint(hwnd, &ps);
                if let Some(Err(error)) = result {
                    close(hwnd);
                    queue(Request::Error(format!("截图预览失败：{error}")));
                }
            }
            WM_ACTIVATE
                if wparam.0 & 65535 == 0
                    && (*p).pin.is_some()
                    && !(*p).busy
                    && (*p).edit.is_none() =>
            {
                let _ = PostMessageW(Some(hwnd), WM_APP + 4, WPARAM(0), LPARAM(0));
            }
            m if m == WM_APP + 4
                && (*p).pin.is_some()
                && !(*p).busy
                && GetForegroundWindow() != hwnd =>
            {
                (*p).editor.cancel_drag();
                let ctx = &*p;
                if let Some(area) = ctx.editor.selected
                    && let Ok(image) = ctx.painter.export(&ctx.editor, &ctx.image)
                {
                    let _ = pin::from_editor(
                        area.offset(ctx.area.x, ctx.area.y),
                        std::rc::Rc::new(image),
                        &ctx.image,
                        &ctx.editor,
                        ctx.pin,
                    );
                }
                close(hwnd);
            }
            WM_CONTEXTMENU | WM_RBUTTONDOWN | WM_RBUTTONUP if (*p).pin.is_some() => {}
            WM_DISPLAYCHANGE => {
                close(hwnd);
                queue(Request::Error("屏幕布局已改变，请重新选择区域".into()));
            }
            WM_CLOSE if !(*p).busy => close(hwnd),
            WM_SETCURSOR if lparam.0 as u16 == HTCLIENT as u16 && wparam.0 == hwnd.0 as usize => {
                let id = if (*p).busy { IDC_WAIT } else { (*p).cursor() };
                if let Ok(cursor) = LoadCursorW(None, id) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            WM_MOUSEMOVE if !(*p).busy => {
                (*p).editor.motion(mouse_point(lparam));
                invalidate(hwnd);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if !(*p).busy && !(*p).editor.dragging() => {
                finish_text(hwnd, true);
                if let Some(p) = live(hwnd) {
                    let effect = (*p).press(mouse_point(lparam), message == WM_LBUTTONDBLCLK);
                    apply(hwnd, effect);
                }
            }
            WM_LBUTTONUP if (*p).editor.dragging() => {
                let point = mouse_point(lparam);
                let window = (*p).window_at(point);
                let edit = (*p).editor.edit_target(point);
                (*p).editor.end(point, window);
                let _ = ReleaseCapture();
                if let Some(anchor) = edit {
                    apply(hwnd, Effect::Input(anchor));
                }
                invalidate(hwnd);
            }
            WM_CAPTURECHANGED | WM_CANCELMODE if (*p).editor.dragging() => {
                (*p).editor.cancel_drag();
                if message == WM_CANCELMODE {
                    let _ = ReleaseCapture();
                }
                invalidate(hwnd);
            }
            // Holding Enter to commit text must not also export the screenshot.
            WM_KEYDOWN if wparam.0 == 13 && lparam.0 & (1 << 30) != 0 => {}
            WM_KEYDOWN | WM_RBUTTONDOWN if !(*p).busy => {
                let key = if message == WM_RBUTTONDOWN {
                    27
                } else {
                    wparam.0
                };
                if key == 27 && (*p).edit.is_some() {
                    finish_text(hwnd, false);
                } else {
                    let dragging = (*p).editor.dragging();
                    let effect = (*p).key(
                        key,
                        GetKeyState(VK_CONTROL.0 as i32) < 0,
                        GetKeyState(VK_SHIFT.0 as i32) < 0,
                    );
                    if dragging && !(*p).editor.dragging() {
                        let _ = ReleaseCapture();
                    }
                    apply(hwnd, effect);
                }
            }
            WM_CLOSE | WM_CHAR => {}
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
