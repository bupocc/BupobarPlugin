//! The live desktop pin owns its cropped source until it is closed.
use super::*;
use std::rc::Rc;
#[derive(Default)]
pub(super) struct Plugin {
    pub(super) pins: Vec<HWND>,
}
pub(super) struct Entry {
    area: Area,
    image: Rc<Image>,
}
impl Entry {
    pub(super) fn new(area: Area, image: Rc<Image>) -> Self {
        Self { area, image }
    }
    pub(super) fn workspace(&self, desktop: Area) -> Area {
        let a = self.area.fit(desktop);
        Area {
            x: a.center().0 - (a.width + 1200) / 2,
            y: a.y - 420,
            width: (a.width + 1200).min(desktop.width),
            height: (a.height + 840).min(desktop.height),
        }
        .fit(desktop)
    }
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
