//! Live pins retain the cropped source and local edit history. Exports are flattened.
use super::*;
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};

const CLASS: PCWSTR = w!("BupoBarScreenshotPin");
struct Pin {
    image: Rc<Image>,
    layers: Option<(Rc<Image>, editor::Editor)>,
    down: Option<POINT>,
    zoom: i32,
    busy: bool,
}

#[cfg(test)]
pub(super) fn open(area: Area, image: impl Into<Rc<Image>>) -> Result<()> {
    create(area, image.into(), None)
}
pub(super) fn from_editor(
    area: Area,
    image: Rc<Image>,
    original: &Image,
    editor: &editor::Editor,
    existing: Option<HWND>,
) -> Result<()> {
    let crop = editor.selected.ok_or("未选择区域")?;
    let local = crop.offset(-crop.x, -crop.y);
    let source = if editor.marks.is_empty() {
        image.clone()
    } else {
        Rc::new(original.crop(crop)?)
    };
    let layers = Some((source, editor.relocated(local, local)));
    if let Some(hwnd) = existing
        && let Some(ptr) = live(hwnd)
    {
        unsafe {
            (*ptr).image = image;
            (*ptr).layers = layers;
            (*ptr).zoom = 100;
            let _ = SetWindowPos(
                hwnd,
                None,
                area.x - 1,
                area.y - 1,
                area.width + 2,
                area.height + 2,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        return Ok(());
    }
    create(area, image, layers)
}
pub(super) fn edit(hwnd: HWND) -> Result<()> {
    let Some(ptr) = live(hwnd) else { return Ok(()) };
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r).map_err(|e| e.to_string())?;
    }
    let (source, history) = unsafe {
        match &(*ptr).layers {
            Some((source, history)) => (source.clone(), Some(history.clone())),
            None => ((*ptr).image.clone(), None),
        }
    };
    let area = Area {
        x: r.left + 1,
        y: r.top + 1,
        width: source.width,
        height: source.height,
    };
    selection::edit_pin(hwnd, screenshot::Entry::new(area, source), history)
}
pub(super) fn reveal(hwnd: HWND) {
    if live(hwnd).is_some() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}
fn create(area: Area, image: Rc<Image>, layers: Option<(Rc<Image>, editor::Editor)>) -> Result<()> {
    register(CLASS, Some(pin_proc), IDC_SIZEALL)?;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("截图贴图"),
            WS_POPUP,
            area.x - 1,
            area.y - 1,
            image.width + 2,
            image.height + 2,
            None,
            None,
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
        let pin = Pin {
            image,
            layers,
            down: None,
            zoom: 100,
            busy: false,
        };
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(Box::new(pin)) as isize);
        TOOLS.with(|s| s.borrow_mut().screenshot.pins.push(hwnd));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

fn live(hwnd: HWND) -> Option<*mut Pin> {
    if !TOOLS.with(|s| s.borrow().screenshot.pins.contains(&hwnd)) {
        return None;
    }
    let p = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut Pin;
    (!p.is_null()).then_some(p)
}

pub(super) fn output(hwnd: HWND, action: Action) -> Result<()> {
    let Some(p) = live(hwnd) else {
        return Ok(());
    };
    let image = unsafe { (*p).image.clone() };
    let result = match action {
        Action::Copy => capture::copy_image(hwnd, &image),
        Action::Save => capture::save_path(hwnd, false).and_then(|path| match path {
            Some(path) => capture::save_png(&path, &image),
            None => Ok(()),
        }),
        _ => Ok(()),
    };
    if let Some(p) = live(hwnd) {
        unsafe {
            (*p).busy = false;
        }
    }
    result
}

fn request(hwnd: HWND, action: Action) {
    if let Some(p) = live(hwnd)
        && !unsafe { (*p).busy }
    {
        unsafe {
            (*p).busy = true;
        }
        queue(Request::PinOutput(hwnd, action));
    }
}

fn resize(hwnd: HWND, zoom: i32) {
    unsafe {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return;
        }
        let Some(p) = live(hwnd) else {
            return;
        };
        let zoom = zoom.clamp(10, 400);
        let image = &(*p).image;
        let w = (image.width * zoom / 100).max(1) + 2;
        let h = (image.height * zoom / 100).max(1) + 2;
        (*p).zoom = zoom;
        let _ = SetWindowPos(
            hwnd,
            None,
            r.left + (r.right - r.left - w) / 2,
            r.top + (r.bottom - r.top - h) / 2,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe extern "system" fn pin_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Pin;
        if p.is_null() {
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        match message {
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                TOOLS.with(|s| s.borrow_mut().screenshot.pins.retain(|h| *h != hwnd));
                drop(Box::from_raw(p));
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                if GetClientRect(hwnd, &mut r).is_ok()
                    && let Some(p) = live(hwnd)
                {
                    let image = &(*p).image;
                    StretchDIBits(
                        dc,
                        1,
                        1,
                        r.right - 2,
                        r.bottom - 2,
                        0,
                        0,
                        image.width,
                        image.height,
                        Some(image.pixels.as_ptr().cast()),
                        &image.info(),
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    let c = dialog_theme::current().palette.accent;
                    let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([c.r, c.g, c.b, 0])));
                    FrameRect(dc, &r, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(hwnd, &ps);
            }
            WM_LBUTTONDOWN => {
                let mut point = POINT::default();
                let _ = GetCursorPos(&mut point);
                (*p).down = Some(point);
                SetCapture(hwnd);
            }
            WM_MOUSEMOVE if (*p).down.is_some() => {
                let mut point = POINT::default();
                let _ = GetCursorPos(&mut point);
                let start = (*p).down.unwrap();
                if (point.x - start.x).abs().max((point.y - start.y).abs()) >= 4 {
                    (*p).down = None;
                    let _ = ReleaseCapture();
                    return DefWindowProcW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(GetMessagePos() as isize),
                    );
                }
            }
            WM_LBUTTONUP if (*p).down.take().is_some() => {
                let _ = ReleaseCapture();
                queue(Request::EditPin(hwnd));
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => (*p).down = None,
            WM_LBUTTONDBLCLK => resize(hwnd, 100),
            WM_MOUSEWHEEL => resize(
                hwnd,
                (*p).zoom + 10 * ((wparam.0 >> 16) as i16).signum() as i32,
            ),
            WM_CONTEXTMENU | WM_RBUTTONUP => {}
            WM_KEYDOWN if wparam.0 == 27 => {
                let _ = DestroyWindow(hwnd);
            }
            WM_KEYDOWN if GetKeyState(VK_CONTROL.0 as i32) < 0 => match wparam.0 {
                0x43 => request(hwnd, Action::Copy),
                0x53 => request(hwnd, Action::Save),
                _ => {}
            },
            WM_CHAR => {}
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
        LRESULT(0)
    }
}
