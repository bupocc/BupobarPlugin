use super::*;
use windows::Win32::UI::HiDpi::*;
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    right: i32,
    bottom: i32,
}
impl From<RECT> for Bounds {
    fn from(r: RECT) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}
impl Bounds {
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}
pub struct Monitor {
    #[cfg(test)]
    pub primary: bool,
    pub bounds: Bounds,
    pub work: Bounds,
    pub dpi: u32,
}
unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(h, &mut info).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(data.0 as *mut Vec<Monitor>)).push(Monitor {
                #[cfg(test)]
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                bounds: info.rcMonitor.into(),
                work: info.rcWork.into(),
                dpi: x,
            });
        }
        BOOL(1)
    }
}
pub fn all() -> Vec<Monitor> {
    let mut screens = vec![];
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&mut screens as *mut Vec<Monitor>) as isize),
        );
    }
    screens
}
pub fn nearest(screens: &[Monitor], x: i32, y: i32) -> usize {
    screens
        .iter()
        .position(|m| {
            let r = m.bounds;
            x >= r.left && x < r.right && y >= r.top && y < r.bottom
        })
        .unwrap_or(0)
}
