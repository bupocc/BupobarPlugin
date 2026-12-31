//! BupoBar screenshot process. The parent owns the stdin pipe.
mod capture;
mod dialog_theme;
mod displays;
mod editor;
mod pin;
mod render;
mod screenshot;
mod selection;

use capture::{Area, Image};
use editor::Action;

use std::cell::RefCell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId};
use windows::Win32::UI::{
    Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus},
    WindowsAndMessaging::*,
};
use windows::core::{BOOL, HSTRING, PCWSTR, w};

type Result<T> = std::result::Result<T, String>;
const SELECT_CLASS: PCWSTR = w!("BupoBarDesktopSelection");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selection {
    Screenshot,
    Color,
    Record,
}
enum Request {
    Error(String),
    Plugin(screenshot::Command),
    Screenshot(HWND, Action),
    Color(String),
    PinOutput(HWND, Action),
    EditPin(HWND),
    Record(Area),
}
#[derive(Default)]
struct Tools {
    screenshot: screenshot::Plugin,
    selection: Option<HWND>,
    last_area: Option<Area>,
    queue: Vec<Request>,
}
thread_local! {static TOOLS:RefCell<Tools>=RefCell::new(Tools::default());}
fn queue(request: Request) {
    TOOLS.with(|slot| slot.borrow_mut().queue.push(request));
}
fn tick(host: HWND) {
    let requests = TOOLS.with(|slot| std::mem::take(&mut slot.borrow_mut().queue));
    for request in requests {
        let result = match request {
            Request::Error(e) => Err(e),
            Request::Plugin(command) => screenshot::run(command),
            Request::Screenshot(hwnd, action) => selection::output(hwnd, action),
            Request::EditPin(hwnd) => pin::edit(hwnd),
            Request::PinOutput(hwnd, action) => pin::output(hwnd, action),
            Request::Color(text) => capture::copy_text(host, &text),

            Request::Record(area) => Err(format!(
                "请从控制中心录屏（{}×{}）",
                area.width, area.height
            )),
        };
        if let Err(e) = result {
            report_error(&e)
        }
    }
}
fn report_error(e: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(e),
            w!("区域截图"),
            MB_OK | MB_ICONERROR,
        );
    }
}
fn shutdown() {
    screenshot::configure(false, false);
    let window = TOOLS.with(|slot| slot.borrow().screenshot.window);
    if let Some(hwnd) = window {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}
fn route_message(msg: &MSG) -> bool {
    selection::route_text(msg)
}
fn register(class: PCWSTR, procedure: WNDPROC, cursor: PCWSTR) -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: procedure,
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, cursor).map_err(|e| e.to_string())?,
            ..Default::default()
        };
        RegisterClassW(&class);
    }
    Ok(())
}
fn mouse_point(value: LPARAM) -> (i32, i32) {
    (
        (value.0 as u16 as i16) as i32,
        ((value.0 as u32 >> 16) as u16 as i16) as i32,
    )
}

unsafe fn composing(
    hwnd: HWND,
    flag: windows::Win32::UI::Input::Ime::IME_COMPOSITION_STRING,
) -> bool {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let ctx = ImmGetContext(hwnd);
        if ctx.is_invalid() {
            return false;
        }
        let active = ImmGetCompositionStringW(ctx, flag, None, 0) > 0;
        let _ = ImmReleaseContext(hwnd, ctx);
        active
    }
}
fn main() -> windows::core::Result<()> {
    use std::io::BufRead;
    use windows::Win32::{
        System::Ole::{OleInitialize, OleUninitialize},
        UI::HiDpi::*,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        OleInitialize(None)?;
        let tid = GetCurrentThreadId();
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for cmd in std::io::stdin()
                .lock()
                .lines()
                .map_while(std::result::Result::ok)
            {
                if cmd == "quit"
                    || tx.send(cmd).is_err()
                    || PostThreadMessageW(tid, WM_APP, WPARAM(0), LPARAM(0)).is_err()
                {
                    break;
                }
            }
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        });
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.hwnd.is_invalid() && msg.message == WM_APP {
                if let Ok(cmd) = rx.try_recv() {
                    match cmd.as_str() {
                        "capture" => {
                            if let Err(e) = screenshot::start(None) {
                                report_error(&e)
                            }
                        }
                        "panel" => {
                            if let Err(e) = screenshot::panel() {
                                report_error(&e)
                            }
                        }
                        line if line.starts_with("options ") => capture::configure(&line[8..]),
                        "history on" => screenshot::configure(true, true),
                        "history off" => screenshot::configure(true, false),
                        "ping" => println!("screenshot ready"),
                        _ => (),
                    }
                }
            } else if !route_message(&msg) {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            tick(HWND::default());
        }
        shutdown();
        OleUninitialize();
    }
    Ok(())
}
