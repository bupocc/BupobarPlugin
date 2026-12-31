//! Standalone screenshot plugin. History owns only the opaque, flattened crop.
//! No desktop snapshots, editable layers, file paths or clipboard monitoring.
use super::*;
use editor::Point;
use std::rc::Rc;
use windows::Win32::System::SystemInformation::GetLocalTime;

mod panel;
mod share;
pub(super) use panel::panel;
const CLASS: PCWSTR = w!("BupoBarScreenshotPlugin");
const LIMIT: usize = 8;
const BUDGET: usize = 96 * 1024 * 1024;
const WIDTH: i32 = 336;
const HEIGHT: i32 = 430;

#[derive(Clone)]
pub(super) struct Entry {
    area: Area,
    image: Rc<Image>,
    preview: Rc<Image>,
    time: String,
}

impl Entry {
    pub(super) fn new(area: Area, image: Rc<Image>) -> Self {
        let now = unsafe { GetLocalTime() };
        let time = format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond);
        let factor = (800. / image.width as f32)
            .min(400. / image.height as f32)
            .min(1.);
        let width = ((image.width as f32 * factor) as i32).max(1);
        let height = ((image.height as f32 * factor) as i32).max(1);
        let preview = if factor == 1. {
            image.clone()
        } else {
            let mut pixels = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    let start = ((y * image.height / height) * image.width
                        + x * image.width / width) as usize
                        * 4;
                    pixels.extend_from_slice(&image.pixels[start..start + 4]);
                }
            }
            Rc::new(Image {
                width,
                height,
                pixels,
            })
        };
        Self {
            area,
            image,
            preview,
            time,
        }
    }

    fn bytes(&self) -> usize {
        self.image.pixels.len()
            + if Rc::ptr_eq(&self.preview, &self.image) {
                0
            } else {
                self.preview.pixels.len()
            }
    }

    /// Restore on a neutral canvas without taking a second desktop capture.
    pub(super) fn canvas(&self, desktop: Area) -> Result<(Image, Area)> {
        if !desktop.valid() || self.area.width > desktop.width || self.area.height > desktop.height
        {
            return Err("当前屏幕放不下原图，请另存图片 或恢复原显示器布局".into());
        }
        let source = self.area.fit(desktop).offset(-desktop.x, -desktop.y);
        let mut image = Image {
            width: desktop.width,
            height: desktop.height,
            pixels: [42, 39, 35, 255].repeat((desktop.width * desktop.height) as usize),
        };
        for y in 0..source.height {
            let dst = ((source.y + y) * desktop.width + source.x) as usize * 4;
            let len = source.width as usize * 4;
            let src = y as usize * len;
            image.pixels[dst..dst + len].copy_from_slice(&self.image.pixels[src..src + len]);
        }
        Ok((image, source))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Command {
    New,
    Fold,
    Copy,
    Edit,
    Pin,
    Save,
    Remove,
    Clear,
    Close,
    Select(usize),
    Preview,
}

#[derive(Clone)]
pub(super) struct Plugin {
    pub(super) window: Option<HWND>,
    pub(super) pins: Vec<HWND>,
    painter: Option<Rc<render::Painter>>,
    enabled: bool,
    automatic: bool,
    items: Vec<Entry>,
    selected: usize,
    scale: f32,
    hover: Option<Command>,
    pressed: Option<(Command, Point)>,
    status: Option<String>,
    clear_pending: bool,
    fixed: bool,
}
impl Default for Plugin {
    fn default() -> Self {
        Self {
            window: None,
            pins: vec![],
            painter: None,
            enabled: true,
            automatic: true,
            items: vec![],
            selected: 0,
            scale: 1.,
            hover: None,
            pressed: None,
            status: None,
            clear_pending: false,
            fixed: false,
        }
    }
}

fn with_plugin<T>(f: impl FnOnce(&mut Plugin) -> T) -> T {
    TOOLS.with(|s| f(&mut s.borrow_mut().screenshot))
}

impl Plugin {
    fn append(&mut self, entry: Entry, explicit: bool) -> Result<()> {
        if !self.enabled || (!self.automatic && !explicit) {
            return Ok(());
        }
        if entry.bytes() > BUDGET {
            return if explicit {
                Err("截图超过暂存内存上限，请另存图片".into())
            } else {
                Ok(())
            };
        }
        self.items.insert(0, entry);
        self.pressed = None;
        self.selected = 0;
        self.status = None;
        self.clear_pending = false;
        while self.items.len() > LIMIT
            || self.items.iter().map(Entry::bytes).sum::<usize>() > BUDGET
        {
            self.items.pop();
        }
        Ok(())
    }
    fn clear(&mut self) {
        self.items.clear();
        self.selected = 0;
        self.status = None;
        self.clear_pending = false;
        self.hover = None;
        self.pressed = None;
    }
    fn current(&self) -> Option<&Entry> {
        self.items.get(self.selected)
    }
}

pub(super) fn configure(enabled: bool, automatic: bool) {
    let (close, pins) = TOOLS.with(|s| {
        let mut tools = s.borrow_mut();
        let plugin = &mut tools.screenshot;
        if !enabled || (plugin.automatic && !automatic) {
            plugin.clear();
        }
        plugin.enabled = enabled;
        plugin.automatic = automatic;

        if enabled {
            return (None, vec![]);
        }
        (tools.selection, tools.screenshot.pins.clone())
    });
    for hwnd in close
        .filter(|&hwnd| selection::is_screenshot(hwnd))
        .into_iter()
        .chain(pins)
    {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    refresh();
}

fn dismiss() {
    if let Some(hwnd) = with_plugin(|p| p.window) {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub(super) fn start(saved: Option<Entry>) -> Result<()> {
    if !with_plugin(|p| p.enabled) {
        return Err("请在「管理组件」启用截图组件".into());
    }
    if !with_plugin(|p| p.fixed) {
        dismiss();
    }
    selection::open(Selection::Screenshot, saved)
}

pub(super) fn remember(area: Area, image: Rc<Image>, explicit: bool) -> Result<()> {
    if !with_plugin(|p| p.enabled && (explicit || p.automatic)) {
        return Ok(());
    }
    let entry = Entry::new(area, image);
    with_plugin(|p| p.append(entry, explicit))?;
    refresh();
    Ok(())
}

fn refresh() {
    if let Some(hwnd) = with_plugin(|p| p.window) {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

pub(super) fn run(command: Command) -> Result<()> {
    use Command::*;
    let Some(hwnd) = with_plugin(|p| p.window) else {
        return Ok(());
    };
    if command == Fold {
        let fixed = with_plugin(|p| p.fixed);
        unsafe {
            if !fixed {
                SetPropW(
                    hwnd,
                    w!("Bupo.Fixed"),
                    Some(HANDLE(std::ptr::dangling_mut())),
                )
                .map_err(|e| e.to_string())?;
            } else {
                let _ = RemovePropW(hwnd, w!("Bupo.Fixed"));
            }
        }
        with_plugin(|p| p.fixed = !fixed);
        refresh();
        return Ok(());
    }
    if command == Close {
        dismiss();
        return Ok(());
    }
    if !with_plugin(|p| p.enabled) {
        return Ok(());
    }
    if command == New {
        return start(None);
    }
    let Some(entry) = with_plugin(|p| p.current().cloned()) else {
        return Ok(());
    };
    with_plugin(|p| {
        p.status = None;
        if command != Clear {
            p.clear_pending = false;
        }
    });
    match command {
        Edit => return start(Some(entry)),
        Copy => {
            capture::copy_image(hwnd, &entry.image)?;
            with_plugin(|p| p.status = Some("已复制到剪贴板".into()));
        }
        Pin => {
            let desktop = capture::desktop_area();
            pin::open(entry.area.fit(desktop), entry.image)?;
        }
        Save => {
            if let Some(path) = capture::save_path(hwnd, false)? {
                capture::save_png(&path, &entry.image)?;
                with_plugin(|p| p.status = Some("已保存图片".into()));
            }
        }
        Remove => with_plugin(|p| {
            p.items.remove(p.selected);
            p.selected = p.selected.min(p.items.len().saturating_sub(1));
            p.hover = None;
        }),
        Clear => with_plugin(|p| {
            if p.clear_pending {
                p.clear();
            } else {
                p.clear_pending = true;
            }
        }),
        Select(i) => with_plugin(|p| p.selected = i.min(p.items.len() - 1)),
        _ => {}
    }
    refresh();
    Ok(())
}

const CONFIRM: &str = "将移除全部暂存，按 Esc 取消";

#[cfg(test)]
mod tests {
    use super::*;
    fn image(color: [u8; 4]) -> Rc<Image> {
        Rc::new(Image {
            width: 16,
            height: 8,
            pixels: color.repeat(128),
        })
    }
    #[test]
    fn session_limit_opt_out_and_disable() {
        let area = Area::from_points((-95, 18), (-79, 26));
        for i in 0..12 {
            remember(area, image([i, 20, 40, 255]), false).unwrap();
        }
        with_plugin(|p| {
            assert_eq!(p.items.len(), LIMIT);
            assert_eq!(p.items[0].image.pixels[0], 11);
            assert_eq!(p.items[LIMIT - 1].image.pixels[0], 4);
        });
        configure(true, false);
        remember(area, image([0; 4]), false).unwrap();
        assert!(with_plugin(|p| p.items.is_empty()));
        remember(area, image([10, 30, 40, 255]), true).unwrap();
        let entry = with_plugin(|p| p.items[0].clone());
        let (canvas, source) = entry
            .canvas(Area::from_points((-100, 0), (50, 80)))
            .unwrap();
        assert_eq!(source, area.offset(100, 0));
        assert_eq!(canvas.color(5, 18), Some((40, 30, 10)));
        assert_eq!(canvas.color(0, 0), Some((35, 39, 42)));
        configure(false, false);
        assert!(start(None).is_err());
        assert!(with_plugin(|p| p.items.is_empty()));
        configure(true, true);
    }

    #[test]
    fn plugin_controls_match_pixels_on_common_scales() {
        let mut p = Plugin::default();
        let base = image([40, 55, 78, 255]);
        let painter = render::Painter::new(&base).unwrap();
        for scale in [1., 1.25, 1.5, 2.] {
            p.scale = scale;
            p.clear();
            let area = p.rect(0, 0, WIDTH, HEIGHT);
            let canvas = render::Canvas::new(area).unwrap();
            p.paint(canvas.dc, &painter).unwrap();
            assert_eq!(p.controls().len(), 2);
            for i in 0..LIMIT {
                p.append(
                    Entry::new(
                        Area::from_points((0, 0), (16, 8)),
                        image([30, i as u8, 70, 255]),
                    ),
                    true,
                )
                .unwrap();
            }
            for (cmd, r, _) in p.controls() {
                assert_eq!(r.intersect(area), Some(r));
                assert_eq!(p.hit(r.center()), Some(cmd));
            }
            p.paint(canvas.dc, &painter).unwrap();
            let (x, y) = p.rect(16, 62, 304, 174).center();
            assert_eq!(canvas.pixels().unwrap().color(x, y), Some((70, 7, 30)));
        }
    }

    #[test]
    fn panel_preview_with_sample_images() {
        let Some(path) = std::env::var_os("BUPO_TEST_PREVIEW_PNG") else {
            return;
        };
        use windows::Win32::System::Com::*;
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let mut panel = Plugin {
            scale: 1.5,
            ..Default::default()
        };
        let area = Area::from_points((0, 0), (960, 450));
        for color in [
            [224, 230, 199, 255],
            [231, 218, 255, 255],
            [250, 234, 221, 255],
        ] {
            let img = Image {
                width: 960,
                height: 450,
                pixels: color.repeat(960 * 450),
            };
            let mut ed = editor::Editor::new(area, (0, 0));
            ed.selected = Some(area);
            ed.color = 7;
            ed.thickness = 3;
            ed.add_text((95, 84), "BupoBar   /   截图组件", 1.5);
            ed.thickness = 1;
            ed.add_text((100, 197), "暂存、回看与拖拽分享", 1.5);
            ed.color = 4;
            ed.switch_tool(editor::Tool::Rect);
            ed.begin((70, 68), 1.).unwrap();
            ed.end((690, 274), None);
            ed.switch_tool(editor::Tool::Arrow);
            ed.begin((856, 358), 1.5).unwrap();
            ed.end((690, 274), None);
            let image = render::Painter::new(&img)
                .unwrap()
                .export(&ed, &img)
                .unwrap();
            panel
                .append(Entry::new(area, Rc::new(image)), true)
                .unwrap();
        }
        let painter = render::Painter::new(&image([0; 4])).unwrap();
        let canvas = render::Canvas::new(panel.rect(0, 0, WIDTH, HEIGHT)).unwrap();
        panel.paint(canvas.dc, &painter).unwrap();
        let path = std::path::Path::new(&path).with_file_name("plugin-150.png");
        capture::save_png(&path, &canvas.pixels().unwrap()).unwrap();
        unsafe {
            CoUninitialize();
        }
    }
}
