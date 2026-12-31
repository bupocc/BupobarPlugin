//! A pin owns only flattened pixels. Moving or zooming it never changes the export.
use super::*;
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};

const CLASS: PCWSTR = w!("BupoBarScreenshotPin");
struct Pin {
    image: Rc<Image>,
    zoom: i32,
    busy: bool,
}

pub(super) fn open(area: Area, image: impl Into<Rc<Image>>) -> Result<()> {
    let image = image.into();
    register(CLASS, Some(pin_proc), IDC_SIZEALL)?;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("截图贴图"),
            WS_POPUP,
            area.x,
            area.y,
            image.width,
            image.height,
            None,
            None,
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
        let pin = Pin {
            image,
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
        let w = (image.width * zoom / 100).max(1);
        let h = (image.height * zoom / 100).max(1);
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

fn menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("复制截图\tCtrl+C"));
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("另存为 PNG…\tCtrl+S"));
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("恢复原始大小\t双击"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 4, w!("关闭贴图\tEsc"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(menu);
        if live(hwnd).is_none() {
            return;
        }
        match id {
            1 => request(hwnd, Action::Copy),
            2 => request(hwnd, Action::Save),
            3 => resize(hwnd, 100),
            4 => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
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
                        0,
                        0,
                        r.right,
                        r.bottom,
                        0,
                        0,
                        image.width,
                        image.height,
                        Some(image.pixels.as_ptr().cast()),
                        &image.info(),
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &ps);
            }
            WM_LBUTTONDOWN => {
                return DefWindowProcW(
                    hwnd,
                    WM_NCLBUTTONDOWN,
                    WPARAM(HTCAPTION as usize),
                    LPARAM(GetMessagePos() as isize),
                );
            }
            WM_LBUTTONDBLCLK => resize(hwnd, 100),
            WM_MOUSEWHEEL => resize(
                hwnd,
                (*p).zoom + 10 * ((wparam.0 >> 16) as i16).signum() as i32,
            ),
            WM_CONTEXTMENU => menu(hwnd),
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
