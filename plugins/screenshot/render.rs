//! A single frozen desktop bitmap feeds both the selection preview and export.
//! Only the preview draws controls, handles and the dimmed area outside the crop.
use super::editor::{Action, Bar, COLORS, Editor, Mark, Point, Tool, WIDTHS};
use super::{Area, Image, Selection, dialog_theme};
use crate::dialog_theme::Color;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    Gdi::*,
};
use windows::core::{HSTRING, Result, w};
use windows_numerics::Vector2;

pub(super) struct Painter {
    target: ID2D1DCRenderTarget,
    picture: ID2D1Bitmap,
    ink: ID2D1SolidColorBrush,
    fonts: IDWriteFactory,
}
fn rgb(c: Color, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r as f32 / 255.,
        g: c.g as f32 / 255.,
        b: c.b as f32 / 255.,
        a: alpha,
    }
}
fn rect(a: Area) -> D2D_RECT_F {
    D2D_RECT_F {
        left: a.x as f32,
        top: a.y as f32,
        right: a.right() as f32,
        bottom: a.bottom() as f32,
    }
}
fn pos(p: Point) -> Vector2 {
    Vector2 {
        X: p.0 as f32,
        Y: p.1 as f32,
    }
}
fn bounds(x: i32, y: i32, width: i32, height: i32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}
const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

impl Painter {
    pub fn new(image: &Image) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let format = D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            };
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: format,
                dpiX: 96.,
                dpiY: 96.,
                usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
            let picture = target.CreateBitmap(
                D2D_SIZE_U {
                    width: image.width as u32,
                    height: image.height as u32,
                },
                Some(image.pixels.as_ptr().cast()),
                image.width as u32 * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: format,
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )?;
            let ink = target.CreateSolidColorBrush(&rgb(WHITE, 1.), None)?;
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Self {
                target,
                picture,
                ink,
                fonts: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
            })
        }
    }
    pub(super) fn frame(
        &self,
        dc: HDC,
        area: Area,
        paint: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        unsafe {
            self.target.BindDC(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: area.width,
                    bottom: area.height,
                },
            )?;
            self.target.BeginDraw();
            self.target.Clear(Some(&rgb(BLACK, 1.)));
            let result = paint();
            let end = self.target.EndDraw(None, None);
            result.and(end)
        }
    }
    fn bitmap(&self, src: Area, dst: Area) {
        unsafe {
            self.target.DrawBitmap(
                &self.picture,
                Some(&rect(dst)),
                1.,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                Some(&rect(src)),
            );
        }
    }
    fn ink(&self, c: Color, opacity: f32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.ink.SetColor(&rgb(c, opacity));
        }
        &self.ink
    }
    pub(super) fn fill(&self, a: Area, c: Color, opacity: f32) {
        unsafe {
            self.target.FillRectangle(&rect(a), self.ink(c, opacity));
        }
    }
    fn outline(&self, a: Area, width: f32, c: Color) {
        unsafe {
            self.target
                .DrawRectangle(&rect(a), self.ink(c, 1.), width, None);
        }
    }
    pub(super) fn rounded(&self, a: Area, radius: f32, c: Color, opacity: f32) {
        let shape = D2D1_ROUNDED_RECT {
            rect: rect(a),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .FillRoundedRectangle(&shape, self.ink(c, opacity));
        }
    }
    fn dot(&self, p: Point, radius: f32, c: Color) {
        let shape = D2D1_ELLIPSE {
            point: pos(p),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target.FillEllipse(&shape, self.ink(c, 1.));
        }
    }
    pub(super) fn line(&self, a: Point, b: Point, width: f32, c: Color) {
        unsafe {
            self.target
                .DrawLine(pos(a), pos(b), self.ink(c, 1.), width, None);
        }
    }
    pub(super) fn text(
        &self,
        s: &str,
        area: Area,
        size: f32,
        ink: Color,
        icon: bool,
        left: bool,
    ) -> Result<()> {
        let family = if icon {
            "Segoe MDL2 Assets"
        } else {
            "Microsoft YaHei UI"
        };
        unsafe {
            let format = self.fonts.CreateTextFormat(
                &HSTRING::from(family),
                None,
                if left {
                    DWRITE_FONT_WEIGHT_SEMI_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("zh-CN"),
            )?;
            format.SetTextAlignment(if left {
                DWRITE_TEXT_ALIGNMENT_LEADING
            } else {
                DWRITE_TEXT_ALIGNMENT_CENTER
            })?;
            format.SetParagraphAlignment(if left {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            })?;
            format.SetWordWrapping(if left {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            self.target.DrawText(
                &s.encode_utf16().collect::<Vec<_>>(),
                &format,
                &rect(area),
                self.ink(ink, 1.),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }
}

impl Painter {
    fn stroke(&self, a: Point, b: Point, w: f32, c: Color, dash: u8) {
        if dash == 0 {
            self.line(a, b, w, c);
            return;
        }
        let (dx, dy) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
        let length = dx.hypot(dy).max(1.);
        let point = |t: f32| {
            (
                a.0 + (dx * t / length).round() as i32,
                a.1 + (dy * t / length).round() as i32,
            )
        };
        let mut t = 0.;
        while t < length {
            if dash == 1 {
                self.line(point(t), point((t + w * 3.).min(length)), w, c);
                t += w * 5.;
            } else {
                self.dot(point(t), w / 2., c);
                t += w * 2.5;
            }
        }
    }
    fn annotations(&self, editor: &Editor, image: &Image, crop: Area, offset: Point) -> Result<()> {
        let marks = || editor.marks.iter().chain(editor.drawing());
        let blocks: Vec<_> = marks()
            .filter(|m| m.tool == Tool::Block)
            .map(|m| Area::from_points(m.start, m.end))
            .collect();
        let translate = |(x, y): Point| (x + offset.0, y + offset.1);
        let clip = crop.offset(offset.0, offset.1);
        unsafe {
            self.target
                .PushAxisAlignedClip(&rect(clip), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let result = (|| {
            for m in marks().filter(|mark| mark.tool != Tool::Block) {
                let a = translate(m.start);
                let b = translate(m.end);
                let shape = Area::from_points(a, b);
                let c = Color::rgb(m.color);
                let w = m.width as f32;
                match m.tool {
                    Tool::Rect | Tool::Ellipse | Tool::Triangle | Tool::Star | Tool::Line => {
                        let (x, y, r, d) = (shape.x, shape.y, shape.right(), shape.bottom());
                        let points = match m.tool {
                            Tool::Line => vec![a, b],
                            Tool::Rect => vec![(x, y), (r, y), (r, d), (x, d), (x, y)],
                            Tool::Triangle => {
                                vec![((x + r) / 2, y), (r, d), (x, d), ((x + r) / 2, y)]
                            }
                            _ => {
                                let n = if m.tool == Tool::Star { 10 } else { 96 };
                                (0..=n)
                                    .map(|i| {
                                        let angle = std::f32::consts::TAU * i as f32 / n as f32;
                                        let k = if n == 10 && i % 2 == 1 { 0.225 } else { 0.5 };
                                        (
                                            (x + r) / 2
                                                + (shape.width as f32 * k * angle.sin()) as i32,
                                            (y + d) / 2
                                                - (shape.height as f32 * k * angle.cos()) as i32,
                                        )
                                    })
                                    .collect()
                            }
                        };
                        for (i, pair) in points.windows(2).enumerate() {
                            if m.tool == Tool::Ellipse && m.style.dash != 0 {
                                if i % 6 < if m.style.dash == 1 { 4 } else { 1 } {
                                    self.line(pair[0], pair[1], w, c);
                                }
                            } else {
                                self.stroke(pair[0], pair[1], w, c, m.style.dash);
                            }
                        }
                    }
                    Tool::Pencil => {
                        let width = if m.style.brush == 0 { w } else { w * 3. };
                        let alpha = m.style.opacity as f32 / 100.;
                        if m.points.len() == 1 {
                            self.fill(bounds(a.0, a.1, width as i32, width as i32), c, alpha);
                        }
                        for pair in m.points.windows(2) {
                            unsafe {
                                self.target.DrawLine(
                                    pos(translate(pair[0])),
                                    pos(translate(pair[1])),
                                    self.ink(c, alpha),
                                    width,
                                    None,
                                );
                            }
                            if alpha >= 1. {
                                self.dot(translate(pair[1]), width / 2., c);
                            }
                        }
                    }
                    Tool::Arrow => {
                        self.stroke(a, b, w, c, m.style.dash);
                        let head = |a: Point, b: Point| {
                            let (dx, dy) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
                            let length = dx.hypot(dy).max(1.);
                            let factor = (4.5 * w).max(12.).min(length * 0.55) / length;
                            let n = if m.style.arrow == 2 { 40 } else { 1 };
                            for i in 0..=n {
                                let side = i as f32 / n as f32 - 0.5;
                                let wing = (
                                    (b.0 as f32 - (dx - dy * side) * factor).round() as i32,
                                    (b.1 as f32 - (dy + dx * side) * factor).round() as i32,
                                );
                                self.line(wing, b, w, c);
                            }
                        };
                        head(a, b);
                        if m.style.arrow == 1 {
                            head(b, a);
                        }
                    }
                    Tool::Highlight => self.fill(shape, c, m.style.opacity as f32 / 100.),
                    Tool::Mosaic => self.mosaic(m, crop, image, offset, &blocks)?,
                    Tool::Step => {
                        let radius = (w + 10. * m.scale).max(13. * m.scale).round() as i32;
                        self.dot(a, radius as f32 + 1.5, WHITE);
                        self.dot(a, radius as f32, c);
                        let text_color = if dialog_theme::luminance(c) > 0.38 {
                            BLACK
                        } else {
                            WHITE
                        };
                        let size = if m.text.len() > 2 { 0.84 } else { 1.1 };
                        self.text(
                            &m.text,
                            bounds(a.0 - radius, a.1 - radius, 2 * radius, 2 * radius),
                            radius as f32 * size,
                            text_color,
                            false,
                            false,
                        )?;
                    }
                    Tool::Text => {
                        let area = bounds(
                            a.0,
                            a.1,
                            (crop.right() - m.start.0).max(1),
                            (crop.bottom() - m.start.1).max(1),
                        );
                        unsafe {
                            let style = m.style;
                            let font = self.fonts.CreateTextFormat(
                                &HSTRING::from(
                                    ["Microsoft YaHei UI", "SimSun", "SimHei", "Consolas"]
                                        [style.font],
                                ),
                                None,
                                if style.flags & 1 != 0 {
                                    DWRITE_FONT_WEIGHT_BOLD
                                } else {
                                    DWRITE_FONT_WEIGHT_NORMAL
                                },
                                if style.flags & 2 != 0 {
                                    DWRITE_FONT_STYLE_ITALIC
                                } else {
                                    DWRITE_FONT_STYLE_NORMAL
                                },
                                DWRITE_FONT_STRETCH_NORMAL,
                                style.size as f32 * m.scale,
                                w!("zh-CN"),
                            )?;
                            let text = m.text.encode_utf16().collect::<Vec<_>>();
                            if !text.is_empty() {
                                let layout = self.fonts.CreateTextLayout(
                                    &text,
                                    &font,
                                    area.width as f32,
                                    area.height as f32,
                                )?;
                                if style.flags & 4 != 0 {
                                    layout.SetUnderline(
                                        true,
                                        DWRITE_TEXT_RANGE {
                                            startPosition: 0,
                                            length: text.len() as u32,
                                        },
                                    )?;
                                }
                                self.target.DrawTextLayout(
                                    pos(a),
                                    &layout,
                                    self.ink(c, 1.),
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
            // A later effect must never reveal the original under a solid redaction.
            for block in blocks {
                self.fill(block.offset(offset.0, offset.1), BLACK, 1.);
            }
            Ok(())
        })();
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result
    }

    fn mosaic(
        &self,
        m: &Mark,
        crop: Area,
        image: &Image,
        offset: Point,
        blocks: &[Area],
    ) -> Result<()> {
        let Some(a) = Area::from_points(m.start, m.end).intersect(crop) else {
            return Ok(());
        };
        let block = (m.width * 3).max(8);
        let cols = (a.width + block - 1) / block;
        let rows = (a.height + block - 1) / block;
        let mut pixels = Vec::with_capacity((cols * rows * 4) as usize);
        for y in (a.y..a.bottom()).step_by(block as usize) {
            for x in (a.x..a.right()).step_by(block as usize) {
                let w = (a.right() - x).min(block);
                let h = (a.bottom() - y).min(block);
                let mut sum = [0u32; 3];
                for sy in [h / 4, 3 * h / 4] {
                    for sx in [w / 4, 3 * w / 4] {
                        // A mosaic tile may straddle a redaction. Never carry its
                        // original colors into neighboring unmasked pixels.
                        if blocks.iter().any(|b| b.contains((x + sx, y + sy))) {
                            continue;
                        }
                        let at = ((y + sy) * image.width + x + sx) as usize * 4;
                        for (i, v) in sum.iter_mut().enumerate() {
                            *v += u32::from(image.pixels[at + i]);
                        }
                    }
                }
                pixels.extend(sum.map(|v| (v / 4) as u8));
                pixels.push(255);
            }
        }
        let dest = bounds(a.x + offset.0, a.y + offset.1, cols * block, rows * block);
        unsafe {
            let bitmap = self.target.CreateBitmap(
                D2D_SIZE_U {
                    width: cols as u32,
                    height: rows as u32,
                },
                Some(pixels.as_ptr().cast()),
                cols as u32 * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: self.target.GetPixelFormat(),
                    dpiX: 96.,
                    dpiY: 96.,
                },
            )?;
            self.target.PushAxisAlignedClip(
                &rect(a.offset(offset.0, offset.1)),
                D2D1_ANTIALIAS_MODE_ALIASED,
            );
            self.target.DrawBitmap(
                &bitmap,
                Some(&rect(dest)),
                1.,
                if m.style.blur {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                },
                None,
            );
            self.target.PopAxisAlignedClip();
        }
        Ok(())
    }
}

pub(super) struct Canvas {
    pub(super) dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut std::ffi::c_void,
    width: i32,
    height: i32,
}
impl Canvas {
    pub(super) fn new(area: Area) -> super::Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("无法创建截图画布".into());
            }
            let mut bits = std::ptr::null_mut();
            let info = super::capture::bitmap_info(area.width, area.height);
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.to_string());
                }
            };
            let old = SelectObject(dc, bitmap.into());
            let surface = Self {
                dc,
                bitmap,
                old,
                bits,
                width: area.width,
                height: area.height,
            };
            if old.is_invalid() || bits.is_null() {
                return Err("截图画布不可用".into());
            }
            Ok(surface)
        }
    }
    pub(super) fn pixels(&self) -> super::Result<Image> {
        unsafe {
            if !GdiFlush().as_bool() {
                return Err("截图绘制未完成".into());
            }
            let mut pixels = std::slice::from_raw_parts(
                self.bits.cast::<u8>(),
                (self.width * self.height * 4) as usize,
            )
            .to_vec();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            Ok(Image {
                width: self.width,
                height: self.height,
                pixels,
            })
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

pub(super) struct Preview<'a> {
    pub editor: &'a Editor,
    pub image: &'a Image,
    pub mode: Selection,
    pub monitor: Area,
    pub scale: f32,
    pub bar: Option<&'a Bar>,
    pub hovered_window: Option<Area>,
    pub color_format: Action,
    pub error: Option<&'a str>,
}

impl Painter {
    pub fn export(&self, editor: &Editor, image: &Image) -> super::Result<Image> {
        let area = editor.selected.ok_or("未选择截图区域")?;
        if editor.marks.is_empty() {
            return image.crop(area);
        }
        let canvas = Canvas::new(area)?;
        self.frame(canvas.dc, area, || {
            self.bitmap(area, bounds(0, 0, area.width, area.height));
            self.annotations(editor, image, area, (-area.x, -area.y))
        })
        .map_err(|e| e.to_string())?;
        canvas.pixels()
    }

    fn chip(&self, area: Area, text: &str, scale: f32) -> Result<()> {
        self.rounded(area, 5. * scale, Color::rgb(0x151a23), 0.96);
        self.text(text, area, 12. * scale, WHITE, false, false)
    }

    fn magnifier(&self, info: &Preview<'_>) -> Result<()> {
        let (x, y) = info.editor.cursor;
        let Some((r, g, b)) = info.image.color(x, y) else {
            return Ok(());
        };
        let s = info.scale;
        let monitor = info.monitor;
        let px = |v: i32| (v as f32 * s).round() as i32;
        let block = px(9).max(3);
        let size = block * 15;
        let width = size + px(8);
        let height = size + px(54);
        let left = if x + width + px(24) < monitor.right() {
            x + px(18)
        } else {
            x - px(18) - width
        };
        let top = if y + height + px(24) < monitor.bottom() {
            y + px(20)
        } else {
            y - px(20) - height
        };
        let card = bounds(left, top, width, height).fit(monitor);
        self.rounded(card, px(7) as f32, Color::rgb(0x141822), 0.98);
        let panel = bounds(card.x + px(4), card.y + px(4), size, size);
        let src = bounds(x - 7, y - 7, 15, 15);
        if let Some(visible) = src.intersect(info.editor.bounds) {
            self.bitmap(
                visible,
                bounds(
                    panel.x + (visible.x - src.x) * block,
                    panel.y + (visible.y - src.y) * block,
                    visible.width * block,
                    visible.height * block,
                ),
            );
        }
        for i in 1..15 {
            self.fill(bounds(panel.x + i * block, panel.y, 1, size), BLACK, 0.11);
            self.fill(bounds(panel.x, panel.y + i * block, size, 1), BLACK, 0.11);
        }
        let sample = bounds(panel.x + 7 * block, panel.y + 7 * block, block, block);
        self.outline(sample, 4., BLACK);
        self.outline(sample, 2., WHITE);
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        self.rounded(
            bounds(card.x + px(10), panel.bottom() + px(8), px(15), px(15)),
            3. * s,
            Color { r, g, b },
            1.,
        );
        self.text(
            &hex,
            bounds(
                card.x + px(20),
                panel.bottom() + px(3),
                width - px(20),
                px(22),
            ),
            14. * s,
            WHITE,
            false,
            false,
        )?;
        self.text(
            &format!("RGB  {r}  {g}  {b}"),
            bounds(card.x, panel.bottom() + px(24), width, px(20)),
            11. * s,
            Color::rgb(0xcad2e0),
            false,
            false,
        )
    }
}

impl Painter {
    fn toolbar(&self, bar: &Bar, info: &Preview<'_>) -> Result<()> {
        let s = info.scale;
        let px = |v: i32| (v as f32 * s).round() as i32;
        let card = dialog_theme::tone(1, 0xffffff);
        let shrink = |a: Area, p: i32| bounds(a.x + p, a.y + p, a.width - 2 * p, a.height - 2 * p);
        for box_area in std::iter::once(bar.primary)
            .chain(bar.detail)
            .chain(bar.colors)
        {
            self.rounded(
                shrink(box_area.offset(0, px(2)), -px(1)),
                9. * s,
                BLACK,
                0.16,
            );
            self.rounded(box_area, 8. * s, card, 1.);
        }
        let mut hover = None;
        for &(action, a) in &bar.cells {
            let enabled = action.available(info.editor);
            let hot = a.contains(info.editor.cursor);
            let active = action.active(info.editor) || action == info.color_format;
            if matches!(action, Action::Undo | Action::Pin | Action::Cancel) {
                self.line(
                    (a.x, a.y + px(8)),
                    (a.x, a.bottom() - px(8)),
                    s,
                    Color::rgb(0xe6e8ea),
                );
            }
            let primary = matches!(action, Action::Copy)
                || (action == Action::Record && info.mode == Selection::Record);
            let c = if primary {
                self.rounded(
                    shrink(a, px(1)),
                    6. * s,
                    dialog_theme::current().palette.accent,
                    1.,
                );
                dialog_theme::tone(4, 0xffffff)
            } else if !enabled {
                Color::rgb(0xc4c9cb)
            } else if active || hot {
                self.rounded(
                    shrink(a, px(1)),
                    6. * s,
                    dialog_theme::tone(5, 0xe1f7ed),
                    1.,
                );
                dialog_theme::tone(6, 0x009857)
            } else {
                dialog_theme::tone(7, 0x263238)
            };
            let (glyph, _) = action.label();
            if hot && !glyph.is_empty() {
                let hint = hint_label(action);
                hover = Some((a, hint));
            }
            match action {
                Action::Pick(Tool::Move) => {
                    let (x, y) = a.center();
                    for (dx, dy) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
                        let tip = (x + dx * px(8), y + dy * px(8));
                        self.line((x, y), tip, 1.35 * s, c);
                        for sign in [-1, 1] {
                            self.line(
                                tip,
                                (
                                    x + px(dx * 5 + dy * sign * 3),
                                    y + px(dy * 5 + dx * sign * 3),
                                ),
                                1.25 * s,
                                c,
                            );
                        }
                    }
                }
                Action::Palette => {
                    self.dot(a.center(), 8. * s, Color::rgb(COLORS[info.editor.color]))
                }
                Action::Swatch(i) => {
                    self.dot(
                        a.center(),
                        10. * s,
                        if active {
                            dialog_theme::current().palette.accent
                        } else {
                            Color::rgb(0xdce0e3)
                        },
                    );
                    self.dot(a.center(), 9. * s, card);
                    self.dot(a.center(), 8. * s, Color::rgb(COLORS[i]));
                }
                Action::Thickness(i) => self.dot(a.center(), (WIDTHS[i] as f32 / 2. + 0.75) * s, c),
                _ => {
                    let symbol =
                        glyph.starts_with(|c: char| ('\u{e000}'..='\u{f8ff}').contains(&c));
                    let custom = match action {
                        Action::Number(0) => Some(info.editor.next.to_string()),
                        Action::Opacity => Some(format!("{}%", info.editor.style.opacity)),
                        Action::Font => {
                            Some(["雅黑", "宋体", "黑体", "等宽"][info.editor.style.font].into())
                        }
                        _ => None,
                    };
                    let glyph = custom.as_deref().unwrap_or(glyph);
                    self.text(
                        glyph,
                        a,
                        if symbol {
                            16. * s
                        } else if action == Action::Opacity {
                            10. * s
                        } else {
                            12. * s
                        },
                        c,
                        symbol,
                        false,
                    )?;
                }
            }
        }
        if let Some((a, label)) = hover {
            let w = px(26 + label.chars().count() as i32 * 13);
            let h = px(28);
            let y = if bar.rect.y - h - px(6) > info.monitor.y {
                bar.rect.y - h - px(6)
            } else {
                bar.rect.bottom() + px(6)
            };
            self.chip(
                bounds(a.center().0 - w / 2, y, w, h).fit(info.monitor),
                label,
                s,
            )?;
        }
        Ok(())
    }
    pub fn preview(&self, dc: HDC, info: Preview<'_>) -> Result<()> {
        let ed = info.editor;
        let s = info.scale;
        let px = |v: i32| (v as f32 * s).round() as i32;
        self.frame(dc, ed.bounds, || {
            self.bitmap(ed.bounds, ed.bounds);
            if info.mode != Selection::Color {
                self.fill(ed.bounds, BLACK, 0.44);
                // Cropping away from a redaction should not reveal its pixels
                // in the dimmed area outside the selection.
                for mark in ed.marks.iter().filter(|m| m.tool == Tool::Block) {
                    self.fill(Area::from_points(mark.start, mark.end), BLACK, 1.);
                }
                if let Some(area) = ed.selected.or(info.hovered_window) {
                    self.bitmap(area, area);
                    if ed.selected.is_some() {
                        self.annotations(ed, info.image, area, (0, 0))?;
                    }
                    self.outline(area, 2. * s, dialog_theme::current().palette.accent);
                    if ed.selected.is_some() && ed.drawing().is_none() {
                        for (p, _) in area.handles() {
                            self.dot(p, 4.5 * s, WHITE);
                            self.dot(p, 3. * s, dialog_theme::current().palette.accent);
                        }
                    }
                    let size = if info.mode == Selection::Record && area.even().valid() {
                        format!("{} × {}", area.even().width, area.even().height)
                    } else {
                        format!(
                            "X {}   Y {}     {} × {}",
                            area.x, area.y, area.width, area.height
                        )
                    };
                    let top = if area.y >= info.monitor.y + px(35) {
                        area.y - px(34)
                    } else {
                        area.y + px(9)
                    };
                    self.chip(
                        bounds(area.x, top, px(234), px(26)).fit(info.monitor),
                        &size,
                        s,
                    )?;
                }
            }
            // The magnifier reads the original image, including masked pixels.
            if !ed.marks.iter().any(|m| m.tool == Tool::Block)
                && (info.mode == Selection::Color
                    || ed.selected.is_none()
                    || ed.dragging() && ed.drawing().is_none())
                && !info.bar.is_some_and(|b| b.rect.contains(ed.cursor))
            {
                self.magnifier(&info)?;
            }
            if let Some(bar) = info.bar {
                self.toolbar(bar, &info)?;
                if ed.selected.is_none() && !bar.rect.contains(ed.cursor) && info.error.is_none() {
                    let hint = match info.mode {
                        Selection::Color => "点击复制色值 · Tab 隐藏工具栏 · Esc 取消",
                        Selection::Record => "单击窗口或拖选区域 · Enter 录制 · Esc 取消",
                        Selection::Screenshot => "单击窗口或拖选区域 · 双击复制 · Esc 取消",
                    };
                    let w = px(300);
                    let chip = bounds(
                        info.monitor.center().0 - w / 2,
                        bar.rect.bottom() + px(8),
                        w,
                        px(28),
                    )
                    .fit(info.monitor);
                    if !chip.contains(ed.cursor) {
                        self.chip(chip, hint, s)?;
                    }
                }
            }
            if let Some(msg) = info.error {
                let w = px(420).min(info.monitor.width);
                self.chip(
                    bounds(
                        info.monitor.center().0 - w / 2,
                        info.monitor.y + px(64),
                        w,
                        px(34),
                    ),
                    msg,
                    s,
                )?;
            }
            Ok(())
        })
    }
}

fn hint_label(action: Action) -> &'static str {
    match action {
        Action::Undo => "撤销  Ctrl+Z",
        Action::Redo => "重做  Ctrl+Y",
        Action::Copy => "复制截图  Enter",
        Action::Save => "保存图片  Ctrl+S",
        Action::Pin => "贴到屏幕  Ctrl+P",
        Action::Cancel => "取消  Esc",
        Action::Monitor => "当前屏幕  Ctrl+M",
        Action::All => "全部屏幕  Ctrl+A",
        Action::Last => "上次选区  Ctrl+L",
        Action::Pick(Tool::Move) => "方向键移动 · Ctrl + 方向键调整大小",
        Action::Pick(Tool::Mosaic) => "马赛克 · 敏感信息请用实色遮挡",
        Action::Record => "录制选区  Enter",
        _ => action.label().1,
    }
}
pub(super) fn hint_len(action: Action) -> i32 {
    hint_label(action).chars().count() as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{Foundation::GENERIC_READ, Graphics::Imaging::*, System::Com::*};

    fn annotate(ed: &mut Editor, tool: Tool, start: Point, end: Point) {
        ed.switch_tool(tool);
        ed.begin(start, 1.).unwrap();
        ed.end(end, None);
    }

    #[test]
    fn png_is_flattened_and_mosaics_cannot_leak_redacted_samples() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let bounds = bounds(0, 0, 160, 120);
        let mut ed = Editor::new(bounds, (0, 0));
        ed.selected = Some(Area::from_points((11, 9), (150, 110)));
        let mut image = Image {
            width: 160,
            height: 120,
            pixels: [50, 140, 210, 255].repeat(160 * 120),
        };
        annotate(&mut ed, Tool::Block, (41, 37), (66, 67));
        annotate(&mut ed, Tool::Mosaic, (33, 29), (84, 93));
        annotate(&mut ed, Tool::Highlight, (25, 26), (62, 69));
        annotate(&mut ed, Tool::Arrow, (24, 30), (94, 90));
        ed.add_text((85, 30), "隐私", 1.);
        let render = |image: &Image| Painter::new(image).unwrap().export(&ed, image).unwrap();
        let output = render(&image);
        assert_eq!((output.width, output.height), (139, 101));
        assert_eq!(output.color(0, 0), Some((210, 140, 50)));
        for y in 37..67 {
            for x in 41..66 {
                assert_eq!(output.color(x - 11, y - 9), Some((0, 0, 0)));
                let i = ((y * 160 + x) * 4) as usize;
                image.pixels[i..i + 4].copy_from_slice(&[0, 255, 0, 255]);
            }
        }
        assert!(
            output.pixels == render(&image).pixels,
            "masked content affected the export"
        );
        assert!(output.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/desktop-tools-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("bupobar-redaction-{}.png", std::process::id()));
        super::super::capture::save_png(&path, &output).unwrap();
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let decoder = factory
                .CreateDecoderFromFilename(
                    &HSTRING::from(path.to_string_lossy().as_ref()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnLoad,
                )
                .unwrap();
            let frame = decoder.GetFrame(0).unwrap();
            let mut pixels = vec![0; output.pixels.len()];
            frame
                .CopyPixels(std::ptr::null(), output.width as u32 * 4, &mut pixels)
                .unwrap();
            assert!(
                pixels == output.pixels,
                "PNG pixels differ from flattened image"
            );
        }
        std::fs::remove_file(path).unwrap();
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    fn high_dpi_preview_and_export_share_annotations_without_controls() {
        let monitor = bounds(0, 0, 1280, 800);
        let image = Image {
            width: 1280,
            height: 800,
            pixels: [246, 238, 225, 255].repeat(1280 * 800),
        };
        let mut ed = Editor::new(monitor, (0, 0));
        ed.selected = Some(bounds(130, 126, 1020, 460));
        let scale = 1.5;
        ed.add_text((216, 189), "截图编辑器  ·  150%", scale);
        annotate(&mut ed, Tool::Rect, (199, 179), (542, 249));
        annotate(&mut ed, Tool::Ellipse, (588, 186), (807, 315));
        annotate(&mut ed, Tool::Arrow, (358, 385), (582, 280));
        annotate(&mut ed, Tool::Step, (330, 399), (330, 399));
        annotate(&mut ed, Tool::Pencil, (521, 431), (771, 386));
        annotate(&mut ed, Tool::Block, (823, 418), (1050, 467));
        annotate(&mut ed, Tool::Highlight, (223, 288), (414, 326));
        let bar = Bar::layout(&ed, Selection::Screenshot, monitor, scale, false).unwrap();
        ed.cursor = bar
            .cells
            .iter()
            .find(|(a, _)| *a == Action::Pick(Tool::Mosaic))
            .unwrap()
            .1
            .center();
        let painter = Painter::new(&image).unwrap();
        let canvas = Canvas::new(monitor).unwrap();
        painter
            .preview(
                canvas.dc,
                Preview {
                    editor: &ed,
                    image: &image,
                    mode: Selection::Screenshot,
                    monitor,
                    scale,
                    bar: Some(&bar),
                    hovered_window: None,
                    color_format: Action::Both,
                    error: None,
                },
            )
            .unwrap();
        let preview = canvas.pixels().unwrap();
        let output = painter.export(&ed, &image).unwrap();
        assert_eq!(output.color(0, 0), image.color(130, 126));
        assert_ne!(preview.color(130, 126), output.color(0, 0));
        for (x, y) in [(375, 300), (831, 429), (330, 399), (210, 179)] {
            assert_eq!(preview.color(x, y), output.color(x - 130, y - 126));
            assert_ne!(preview.color(x, y), image.color(x, y));
        }
        ed.selected = Some(bounds(130, 126, 620, 460));
        painter
            .preview(
                canvas.dc,
                Preview {
                    editor: &ed,
                    image: &image,
                    mode: Selection::Screenshot,
                    monitor,
                    scale,
                    bar: None,
                    hovered_window: None,
                    color_format: Action::Both,
                    error: None,
                },
            )
            .unwrap();
        assert_eq!(canvas.pixels().unwrap().color(831, 429), Some((0, 0, 0)));
        if let Some(path) = std::env::var_os("BUPO_TEST_PREVIEW_PNG") {
            unsafe {
                CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            }
            super::super::capture::save_png(std::path::Path::new(&path), &preview).unwrap();
            unsafe {
                CoUninitialize();
            }
        }
    }
}
