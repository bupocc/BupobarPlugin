//! Coordinates are physical pixels relative to the frozen virtual desktop.
//! A crop just changes the viewport. Marks stay attached to the original pixels.
use super::{Area, Selection};

pub(super) type Point = (i32, i32);
pub(super) const COLORS: [u32; 8] = [
    0xf23b45, 0xff8a1f, 0xffd21e, 0x18b97c, 0x1588ff, 0x995beb, 0xffffff, 0x101216,
];
pub(super) const WIDTHS: [i32; 4] = [2, 4, 7, 11];
const MAX_MARKS: usize = 256;
const MAX_STROKE_POINTS: usize = 8192;

impl Area {
    pub fn right(self) -> i32 {
        self.x + self.width
    }
    pub fn bottom(self) -> i32 {
        self.y + self.height
    }
    pub fn contains(self, (x, y): Point) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }
    pub fn intersect(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = self.right().min(other.right()) - x;
        let height = self.bottom().min(other.bottom()) - y;
        (width > 0 && height > 0).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }
    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
    pub fn fit(self, bounds: Self) -> Self {
        let width = self.width.min(bounds.width);
        let height = self.height.min(bounds.height);
        Self {
            x: self.x.clamp(bounds.x, bounds.right() - width),
            y: self.y.clamp(bounds.y, bounds.bottom() - height),
            width,
            height,
        }
    }
    pub fn center(self) -> Point {
        (self.x + self.width / 2, self.y + self.height / 2)
    }
    pub fn handles(self) -> [(Point, Edges); 8] {
        let (l, t, r, b) = (self.x, self.y, self.right(), self.bottom());
        let (x, y) = self.center();
        [
            ((l, t), (-1, -1)),
            ((r, t), (1, -1)),
            ((l, b), (-1, 1)),
            ((r, b), (1, 1)),
            ((x, t), (0, -1)),
            ((x, b), (0, 1)),
            ((l, y), (-1, 0)),
            ((r, y), (1, 0)),
        ]
    }
    pub fn hit_handle(self, p: Point, radius: i32) -> Option<Edges> {
        self.handles()
            .into_iter()
            .filter(|((x, y), _)| (p.0 - x).abs() <= radius && (p.1 - y).abs() <= radius)
            .min_by_key(|((x, y), _)| (p.0 - x).abs() + (p.1 - y).abs())
            .map(|(_, edges)| edges)
    }
    fn resize(self, edges: Edges, delta: Point, bounds: Self) -> Self {
        let (mut l, mut t, mut r, mut b) = (self.x, self.y, self.right(), self.bottom());
        if edges.0 < 0 {
            l = (l + delta.0).clamp(bounds.x, r - 1);
        }
        if edges.0 > 0 {
            r = (r + delta.0).clamp(l + 1, bounds.right());
        }
        if edges.1 < 0 {
            t = (t + delta.1).clamp(bounds.y, b - 1);
        }
        if edges.1 > 0 {
            b = (b + delta.1).clamp(t + 1, bounds.bottom());
        }
        Self::from_points((l, t), (r, b))
    }
}

pub(super) type Edges = (i32, i32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tool {
    #[default]
    Move,
    Rect,
    Ellipse,
    Triangle,
    Star,
    Line,
    Arrow,
    Pencil,
    Highlight,
    Text,
    Step,
    Mosaic,
    Block,
}
impl Tool {
    pub fn has_color(self) -> bool {
        !matches!(self, Self::Move | Self::Mosaic | Self::Block)
    }
}

#[derive(Clone, Debug)]
pub(super) struct Mark {
    pub style: Style,
    pub tool: Tool,
    pub color: u32,
    pub width: i32,
    pub scale: f32,
    pub start: Point,
    pub end: Point,
    pub points: Vec<Point>,
    pub text: String,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    pub dash: u8,
    pub arrow: u8,
    pub opacity: u8,
    pub brush: u8,
    pub blur: bool,
    pub font: usize,
    pub size: i32,
    pub flags: u8,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            dash: 0,
            arrow: 0,
            opacity: 100,
            brush: 0,
            blur: false,
            font: 0,
            size: 22,
            flags: 0,
        }
    }
}
#[derive(Clone, Debug)]
enum Drag {
    Reposition(usize, Point, Point),
    Select(Point, Option<Area>),
    Adjust(Point, Area, Edges),
    Draw(Mark),
}

#[derive(Clone, Debug)]
pub(super) struct Editor {
    pub bounds: Area,
    pub source: Area,
    pub selected: Option<Area>,
    pub tool: Tool,
    pub color: usize,
    pub thickness: usize,
    pub marks: Vec<Mark>,
    pub style: Style,
    pub palette: bool,
    pub pinned: bool,
    pub next: u16,
    pub editing: Option<usize>,
    pub focus: Option<usize>,
    redo: Vec<Mark>,
    drag: Option<Drag>,
    pub cursor: Point,
}

impl Editor {
    pub fn new(bounds: Area, cursor: Point) -> Self {
        Self {
            bounds,
            source: bounds,
            selected: None,
            tool: Tool::Move,
            color: 0,
            thickness: 1,
            marks: vec![],
            style: Style::default(),
            palette: false,
            pinned: false,
            next: 1,
            editing: None,
            focus: None,
            redo: vec![],
            drag: None,
            cursor,
        }
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn drawing(&self) -> Option<&Mark> {
        match &self.drag {
            Some(Drag::Draw(mark)) => Some(mark),
            _ => None,
        }
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn switch_tool(&mut self, tool: Tool) {
        if tool == Tool::Highlight && self.tool != tool {
            self.color = 2;
        }
        if self.tool == Tool::Highlight && tool != self.tool && self.color == 2 {
            self.color = 0;
        }
        self.palette = false;
        self.focus = None;
        self.tool = tool;
    }
    // Keep coordinates local to the pinned crop, including redo and freehand samples.
    pub fn relocated(&self, bounds: Area, source: Area) -> Self {
        let mut copy = self.clone();
        let old = self.selected.unwrap_or(self.source);
        let offset = |p: &mut Point| {
            p.0 += source.x - old.x;
            p.1 += source.y - old.y;
        };
        for mark in copy.marks.iter_mut().chain(&mut copy.redo) {
            offset(&mut mark.start);
            offset(&mut mark.end);
            for point in &mut mark.points {
                offset(point)
            }
        }
        copy.drag = None;
        copy.cursor = source.center();
        copy.bounds = bounds;
        copy.source = source;
        copy.selected = Some(source);
        copy
    }
    pub fn undo(&mut self) {
        if let Some(mark) = self.marks.pop() {
            self.redo.push(mark);
        }
    }
    pub fn redo(&mut self) {
        if let Some(mark) = self.redo.pop() {
            self.marks.push(mark);
        }
    }
    pub fn reset(&mut self) {
        self.selected = None;
        self.drag = None;
        self.marks.clear();
        self.redo.clear();
        self.switch_tool(Tool::Move);
    }
    pub fn adjust(&mut self, delta: Point, resize: bool) {
        if let Some(area) = self.selected {
            self.selected = Some(if resize {
                area.resize((1, 1), delta, self.source)
            } else {
                area.offset(delta.0, delta.1).fit(self.source)
            });
        }
    }
    fn mark(&self, point: Point, scale: f32) -> Mark {
        Mark {
            style: self.style,
            tool: self.tool,
            color: COLORS[self.color],
            scale,
            width: ((WIDTHS[self.thickness] as f32 * scale).round() as i32).max(1),
            start: point,
            end: point,
            points: vec![],
            text: String::new(),
        }
    }
    fn commit(&mut self, mark: Mark) {
        self.redo.clear();
        self.marks.push(mark);
    }
    pub fn add_text(&mut self, point: Point, text: &str, scale: f32) {
        if !text.trim().is_empty() && self.marks.len() < MAX_MARKS {
            let mut mark = self.mark(point, scale);
            mark.tool = Tool::Text;
            mark.text = text.trim().to_owned();
            if let Some(i) = self.editing.take().filter(|&i| i < self.marks.len()) {
                self.marks[i] = mark;
                self.redo.clear();
                self.focus = Some(i);
            } else {
                self.commit(mark);
                self.focus = Some(self.marks.len() - 1);
            }
        }
    }
    pub fn edit_target(&mut self, point: Point) -> Option<Point> {
        if let Some(Drag::Reposition(i, down, _)) = self.drag.as_ref()
            && *down == point
            && self.marks[*i].tool == Tool::Text
        {
            self.editing = Some(*i);
            return Some(self.marks[*i].start);
        }
        None
    }
    pub fn restyle(&mut self) {
        if let Some(mark) = self.focus.and_then(|i| self.marks.get_mut(i))
            && matches!(mark.tool, Tool::Text | Tool::Step)
        {
            mark.style = self.style;
            mark.color = COLORS[self.color];
        }
    }
    /// Returns the anchor for a real IME-capable text field when needed.
    pub fn begin(&mut self, point: Point, scale: f32) -> Result<Option<Point>, String> {
        self.cursor = point;
        if let Some(area) = self.selected {
            if let Some(edges) = area.hit_handle(point, (5.0 * scale).round() as i32) {
                self.drag = Some(Drag::Adjust(point, area, edges));
                return Ok(None);
            }
            if area.contains(point) {
                self.focus = None;
                if matches!(self.tool, Tool::Text | Tool::Step | Tool::Move)
                    && let Some((i, m)) = self.marks.iter().enumerate().rev().find(|(_, m)| {
                        let (dx, dy) = (point.0 - m.start.0, point.1 - m.start.1);
                        let size = (m.style.size as f32 * m.scale) as i32;
                        (self.tool == Tool::Move || self.tool == m.tool)
                            && match m.tool {
                                Tool::Step => {
                                    dx.abs().max(dy.abs()) <= m.width + (12. * m.scale) as i32
                                }
                                Tool::Text => {
                                    dx >= 0
                                        && dy >= 0
                                        && dy < size * 3 / 2
                                        && dx
                                            < (m.text
                                                .chars()
                                                .map(|c| if c.is_ascii() { 0.62 } else { 1. })
                                                .sum::<f32>()
                                                * size as f32)
                                                as i32
                                }
                                _ => false,
                            }
                    })
                {
                    self.drag = Some(Drag::Reposition(i, point, m.start));
                    self.style = m.style;
                    self.color = COLORS
                        .iter()
                        .position(|v| *v == m.color)
                        .unwrap_or_default();
                    self.focus = Some(i);
                    return Ok(None);
                }
                if self.tool == Tool::Move {
                    self.drag = Some(Drag::Adjust(point, area, (0, 0)));
                    return Ok(None);
                }
                if self.marks.len() >= MAX_MARKS {
                    return Err("标注已达上限，请撤销部分标注后重试".into());
                }
                let mut mark = self.mark(point, scale);
                match self.tool {
                    Tool::Step => {
                        mark.text = self.next.to_string();
                        self.next = self.next.saturating_add(1).min(999);
                        self.commit(mark);
                    }
                    Tool::Text => return Ok(Some(point)),
                    _ => {
                        if self.tool == Tool::Pencil {
                            mark.points.push(point);
                        }
                        self.drag = Some(Drag::Draw(mark));
                    }
                }
                return Ok(None);
            }
        }
        if !self.source.contains(point) {
            return Ok(None);
        }
        self.drag = Some(Drag::Select(point, self.selected.take()));
        Ok(None)
    }
    pub fn motion(&mut self, point: Point) {
        self.cursor = point;
        let Some(drag) = &mut self.drag else { return };
        let end = (
            point.0.clamp(self.source.x, self.source.right()),
            point.1.clamp(self.source.y, self.source.bottom()),
        );
        match drag {
            Drag::Reposition(i, down, origin) => {
                let a = self.selected.unwrap_or(self.source);
                let m = &mut self.marks[*i];
                m.start = (
                    (origin.0 + end.0 - down.0).clamp(a.x, a.right() - 1),
                    (origin.1 + end.1 - down.1).clamp(a.y, a.bottom() - 1),
                );
                m.end = m.start;
            }
            Drag::Select(start, _) => {
                let area = Area::from_points(*start, end);
                self.selected = area.valid().then_some(area);
            }
            Drag::Adjust(start, area, edges) => {
                let delta = (end.0 - start.0, end.1 - start.1);
                self.selected = Some(if *edges == (0, 0) {
                    area.offset(delta.0, delta.1).fit(self.source)
                } else {
                    area.resize(*edges, delta, self.source)
                });
            }
            Drag::Draw(mark) => {
                let area = self.selected.unwrap_or(self.source);
                let point = (
                    end.0.clamp(area.x, area.right()),
                    end.1.clamp(area.y, area.bottom()),
                );
                if mark.tool == Tool::Pencil
                    && mark.points.last() != Some(&point)
                    && mark.points.len() < MAX_STROKE_POINTS
                {
                    mark.points.push(point);
                }
                mark.end = point;
            }
        }
    }
    pub fn end(&mut self, point: Point, window: Option<Area>) {
        self.motion(point);
        match self.drag.take() {
            Some(Drag::Select(start, previous)) if self.selected.is_none() => {
                self.selected = if point == start {
                    window.or(previous)
                } else {
                    previous
                };
            }
            Some(Drag::Draw(mark)) => {
                let area = Area::from_points(mark.start, mark.end);
                if area.valid()
                    || mark.tool == Tool::Pencil
                    || (matches!(mark.tool, Tool::Arrow | Tool::Line) && mark.start != mark.end)
                {
                    self.commit(mark);
                }
            }
            _ => {}
        }
    }
    pub fn cancel_drag(&mut self) {
        match self.drag.take() {
            Some(Drag::Reposition(i, _, old)) => {
                self.marks[i].start = old;
                self.marks[i].end = old;
            }
            Some(Drag::Select(_, previous)) => self.selected = previous,
            Some(Drag::Adjust(_, previous, _)) => self.selected = Some(previous),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Pick(Tool),
    Palette,
    Dash(u8),
    ArrowKind(u8),
    Brush(u8),
    Opacity,
    Font,
    Size(i32),
    Flag(u8),
    Number(i16),
    Blur,
    ClosePin,
    Long,
    Gif,
    Ocr,
    Translate,
    Swatch(usize),
    Thickness(usize),
    Undo,
    Redo,
    Reset,
    Monitor,
    All,
    Last,
    Pin,
    Save,
    Copy,
    Cancel,
    Record,
    Hex,
    Rgb,
    Both,
}
impl Action {
    pub fn available(self, editor: &Editor) -> bool {
        match self {
            Self::Undo => !editor.marks.is_empty(),
            Self::Redo => editor.can_redo(),
            _ => true,
        }
    }
}

impl Action {
    pub fn active(self, editor: &Editor) -> bool {
        match self {
            Self::Pick(tool) => tool == editor.tool && !(tool == Tool::Mosaic && editor.style.blur),
            Self::Palette => editor.palette,
            Self::Dash(i) => editor.style.dash == i,
            Self::Brush(i) => editor.tool == Tool::Pencil && editor.style.brush == i,
            Self::ArrowKind(i) => editor.style.arrow == i,
            Self::Flag(bit) => editor.style.flags & bit != 0,
            Self::Blur => editor.style.blur && editor.tool == Tool::Mosaic,
            Self::Swatch(index) => index == editor.color,
            Self::Thickness(index) => index == editor.thickness,
            _ => false,
        }
    }
    // Windows Segoe MDL2 Assets.
    pub fn label(self) -> (&'static str, &'static str) {
        use Action::*;
        match self {
            Pick(Tool::Triangle) => ("△", "三角形"),
            Pick(Tool::Star) => ("☆", "星形"),
            Pick(Tool::Line) => ("╱", "直线"),
            Palette => ("●", "颜色"),
            Dash(0) => ("━", "实线"),
            Dash(1) => ("┄", "虚线"),
            Dash(_) => ("…", "点线"),
            ArrowKind(0) => ("→", "单向箭头"),
            ArrowKind(1) => ("↔", "双向箭头"),
            ArrowKind(_) => ("➜", "实心箭头"),
            Brush(0) => ("笔", "圆笔"),
            Brush(_) => ("粗", "宽头笔"),
            Opacity => ("%", "透明度"),
            Font => ("字", "切换字体"),
            Size(-1) => ("A−", "减小字号"),
            Size(_) => ("A+", "增大字号"),
            Flag(1) => ("B", "粗体"),
            Flag(2) => ("I", "斜体"),
            Flag(_) => ("U", "下划线"),
            Number(-1) => ("−", "起始序号减一"),
            Number(0) => ("#", "下一序号"),
            Number(_) => ("+", "起始序号加一"),
            Blur => ("柔", "柔化马赛克"),
            ClosePin => ("\u{e711}", "关闭贴图"),
            Long => ("\u{e74b}", "滚动长截图"),
            Gif => ("GIF", "录制 GIF"),
            Ocr => ("OCR", "识别文字"),
            Translate => ("译", "识别并翻译"),
            Pick(Tool::Move) => ("\u{e7c2}", "调整选区"),
            Pick(Tool::Rect) => ("\u{e739}", "矩形"),
            Pick(Tool::Ellipse) => ("\u{ea3a}", "椭圆"),
            Pick(Tool::Arrow) => ("\u{e74a}", "箭头"),
            Pick(Tool::Pencil) => ("\u{e70f}", "画笔"),
            Pick(Tool::Highlight) => ("\u{e7e6}", "高亮"),
            Pick(Tool::Text) => ("\u{e8d2}", "文字"),
            Pick(Tool::Step) => ("\u{e8fd}", "序号"),
            Pick(Tool::Mosaic) => ("\u{e80a}", "马赛克"),
            Pick(Tool::Block) => ("\u{e91f}", "实色遮挡"),
            Undo => ("\u{e7a7}", "撤销"),
            Redo => ("\u{e7a6}", "重做"),
            Reset => ("\u{e72c}", "重新选区"),
            Pin => ("\u{e718}", "贴到屏幕"),
            Save => ("\u{e74e}", "保存图片"),
            Copy => ("\u{e73e}", "复制截图"),
            Cancel => ("\u{e711}", "取消"),
            All => ("\u{e7f4}", "全部屏幕"),
            Monitor => ("\u{e7f8}", "当前屏幕"),
            Last => ("\u{e81c}", "上次选区"),
            Record => ("\u{e714}", "录制选区"),
            Hex => ("HEX", "十六进制"),
            Rgb => ("RGB", "RGB 色值"),
            Both => ("全部", "两种格式"),
            Swatch(_) => ("", "颜色"),
            Thickness(_) => ("", "粗细"),
        }
    }
}

pub(super) struct Bar {
    pub rect: Area,
    pub primary: Area,
    pub detail: Option<Area>,
    pub colors: Option<Area>,
    pub cells: Vec<(Action, Area)>,
}
impl Bar {
    pub fn hit(&self, p: Point) -> Option<Action> {
        self.cells
            .iter()
            .find(|(_, r)| r.contains(p))
            .map(|(a, _)| *a)
    }
    pub fn layout(
        editor: &Editor,
        mode: Selection,
        monitor: Area,
        scale: f32,
        last: bool,
    ) -> Option<Self> {
        if editor.dragging() {
            return None;
        }
        use Action::*;
        let mut items = Vec::new();
        let mut options = Vec::new();
        let mut cell = 32;
        if mode == Selection::Color {
            items.extend([Hex, Rgb, Both, Cancel]);
            cell = 50;
        } else if editor.selected.is_none() {
            items.extend([Monitor, All]);
            if last {
                items.push(Last);
            }
            items.push(Cancel);
        } else if mode == Selection::Record {
            items.extend([Reset, Cancel, Record]);
        } else {
            items.extend(
                [
                    Tool::Move,
                    match editor.tool {
                        Tool::Triangle | Tool::Star | Tool::Line | Tool::Ellipse => editor.tool,
                        _ => Tool::Rect,
                    },
                    Tool::Arrow,
                    Tool::Pencil,
                    Tool::Text,
                    Tool::Step,
                    Tool::Mosaic,
                ]
                .map(Pick),
            );
            items.extend([Undo, Redo, Reset, Pin, Save]);
            if !editor.pinned {
                items.extend([Long, Gif, Record]);
            }
            items.extend([
                Ocr,
                Translate,
                if editor.pinned { ClosePin } else { Cancel },
                Copy,
            ]);
            match editor.tool {
                Tool::Rect | Tool::Ellipse | Tool::Triangle | Tool::Star | Tool::Line => {
                    options.extend(
                        [
                            Tool::Rect,
                            Tool::Ellipse,
                            Tool::Triangle,
                            Tool::Star,
                            Tool::Line,
                        ]
                        .map(Pick),
                    );
                    options.extend((0..3).map(Dash));
                }
                Tool::Arrow => {
                    options.extend((0..3).map(ArrowKind));
                    options.extend((0..3).map(Dash));
                }
                Tool::Highlight | Tool::Pencil => {
                    options.extend([Brush(0), Brush(1), Pick(Tool::Highlight), Opacity])
                }
                Tool::Text => options.extend([Font, Size(-1), Size(1), Flag(1), Flag(2), Flag(4)]),
                Tool::Step => options.extend([Number(-1), Number(0), Number(1)]),
                Tool::Mosaic | Tool::Block => {
                    options.extend([Pick(Tool::Mosaic), Blur, Pick(Tool::Block)])
                }
                Tool::Move => {}
            }
            if !matches!(editor.tool, Tool::Move | Tool::Block | Tool::Text) {
                options.extend((0..WIDTHS.len()).map(Thickness));
            }
            if editor.tool.has_color() {
                options.push(Palette);
            }
        }
        let colors = if editor.palette && editor.tool.has_color() {
            (0..COLORS.len()).map(Swatch).collect::<Vec<_>>()
        } else {
            vec![]
        };
        let px = |v: i32| (v as f32 * scale).round() as i32;
        let pad = px(5).max(1);
        let gap = px(12);
        let available = (monitor.width - 2 * pad - gap).max(1);
        let cell = px(cell).clamp(1, available);
        let columns = (available / cell).clamp(1, items.len() as i32);
        let rows = (items.len() as i32 + columns - 1) / columns;
        let option_cell = px(
            if matches!(editor.tool, Tool::Pencil | Tool::Highlight | Tool::Text) {
                36
            } else {
                28
            },
        )
        .min(available)
        .max(1);
        let option_cols = (available / option_cell)
            .max(1)
            .min((options.len() as i32).max(1));
        let option_rows = (options.len() as i32 + option_cols - 1) / option_cols;
        let width = (columns * cell).max(if options.is_empty() {
            0
        } else {
            option_cols * option_cell
        }) + pad * 2;
        let main_h = rows * cell + pad * 2;
        let sub_h = if options.is_empty() {
            0
        } else {
            option_rows * option_cell + pad * 2 + px(6)
        };
        let color_h = if colors.is_empty() {
            0
        } else {
            option_cell + pad * 2 + px(6)
        };
        let width = width.max(colors.len() as i32 * option_cell + pad * 2);
        let height = main_h + sub_h + color_h;
        let (x, y) = if let Some(area) = editor.selected {
            let y = if area.bottom() + gap + height <= monitor.bottom() {
                area.bottom() + gap
            } else if area.y - gap - height >= monitor.y {
                area.y - gap - height
            } else {
                monitor.bottom() - height - gap
            };
            (area.center().0 - width / 2, y)
        } else {
            (monitor.center().0 - width / 2, monitor.y + px(18))
        };
        let rect = Area {
            x,
            y,
            width,
            height,
        }
        .fit(monitor);
        let mut cells = vec![];
        for (actions, count, size, top) in [
            (items, columns, cell, pad),
            (options, option_cols, option_cell, main_h + px(6) + pad),
            (
                colors,
                COLORS.len() as i32,
                option_cell,
                main_h + sub_h + px(6) + pad,
            ),
        ] {
            let left = rect.x + (width - count * size) / 2;
            for (i, action) in actions.into_iter().enumerate() {
                let x = left + i as i32 % count * size;
                let y = rect.y + top + i as i32 / count * size;
                cells.push((
                    action,
                    Area {
                        x,
                        y,
                        width: size,
                        height: size,
                    },
                ));
            }
        }
        let primary = Area {
            height: main_h,
            ..rect
        };
        let w = option_cols * option_cell + pad * 2;
        let detail = (sub_h > 0).then_some(Area {
            x: rect.x + (width - w) / 2,
            y: rect.y + main_h + px(6),
            width: w,
            height: sub_h - px(6),
        });
        let cw = COLORS.len() as i32 * option_cell + pad * 2;
        Some(Self {
            colors: (color_h > 0).then_some(Area {
                x: rect.center().0 - cw / 2,
                y: rect.y + main_h + sub_h + px(6),
                width: cw,
                height: color_h - px(6),
            }),
            rect,
            primary,
            detail,
            cells,
        })
    }
}
