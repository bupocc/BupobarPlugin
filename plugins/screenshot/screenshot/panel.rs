//! Native plugin surface. Rendering and pointer hit testing share the same physical rectangles.
use super::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};

impl Plugin {
    pub(super) fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> Area {
        let px = |v: i32| (v as f32 * self.scale).round() as i32;
        Area::from_points((px(x), px(y)), (px(x + w), px(y + h)))
    }
    pub(super) fn controls(&self) -> Vec<(Command, Area, &'static str)> {
        use Command::*;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let mut controls = Vec::new();
        if !self.enabled {
            return controls;
        }
        controls.push((New, r(248, 11, 36, 36), "新截图"));
        controls.push((
            Fold,
            r(292, 0, 44, 44),
            if self.fixed {
                "取消固定"
            } else {
                "固定面板"
            },
        ));
        if self.items.is_empty() {
            return controls;
        }
        controls.push((Preview, r(16, 62, 304, 174), ""));
        for index in 0..self.items.len() {
            controls.push((Select(index), r(16 + 38 * index as i32, 280, 36, 35), ""));
        }
        for (i, (cmd, label)) in [
            (Copy, "复制"),
            (Edit, "再编辑"),
            (Pin, "贴图"),
            (Save, "另存为"),
            (Remove, "移除"),
        ]
        .into_iter()
        .enumerate()
        {
            controls.push((cmd, r(22 + i as i32 * 60, 330, 52, 38), label));
        }
        controls.push((
            Clear,
            r(268, 383, 50, 34),
            if self.clear_pending {
                "确认清空"
            } else {
                "清空暂存"
            },
        ));
        controls
    }
    pub(super) fn hit(&self, point: Point) -> Option<Command> {
        self.controls()
            .into_iter()
            .find(|(_, r, _)| r.contains(point))
            .map(|c| c.0)
    }
    pub(super) fn paint(&self, dc: HDC, p: &render::Painter) -> windows::core::Result<()> {
        use Command::*;
        let s = self.scale;
        let r = |x, y, w, h| self.rect(x, y, w, h);
        let pal = dialog_theme::current().palette;
        let text = |t: &str, a: Area, size: f32, c| p.text(t, a, size * s, c, false, false);
        let inner = |a: Area, pad: i32| {
            let u = (pad as f32 * s).round() as i32;
            Area {
                x: a.x + u,
                y: a.y + u,
                width: a.width - 2 * u,
                height: a.height - 2 * u,
            }
        };
        let client = r(0, 0, WIDTH, HEIGHT);
        p.frame(dc, client, || {
            p.fill(client, pal.window_border(pal.surface), 1.);
            let background = pal.surface_card;
            p.rounded(inner(client, 1), 13. * s, background, 1.);
            p.text(
                "截图暂存",
                r(20, 16, 126, 34),
                17. * s,
                pal.on_surface,
                false,
                true,
            )?;
            text(
                &format!("{} / {}", self.items.len(), LIMIT),
                r(102, 14, 62, 32),
                12.,
                pal.on_surface_muted,
            )?;
            let preview = r(16, 62, 304, 174);
            p.rounded(r(16, 62, 304, 208), 14. * s, pal.surface_card_alt, 1.);
            if let Some(entry) = self.current() {
                p.thumbnail(&entry.preview, inner(preview, 7))?;
                text(
                    &format!(
                        "{} × {}    ·    {}",
                        entry.image.width, entry.image.height, entry.time
                    ),
                    r(16, 237, 304, 26),
                    12.,
                    pal.on_surface_muted,
                )?;
                p.fill(r(1, 379, 334, 1), pal.window_border(background), 1.);
                let note = format!("第 {} 张，可拖出 PNG", self.selected + 1);
                let hint = if self.clear_pending {
                    CONFIRM
                } else {
                    self.status.as_deref().unwrap_or(&note)
                };
                p.text(
                    hint,
                    r(20, 391, 242, 28),
                    12. * s,
                    pal.on_surface_muted,
                    false,
                    true,
                )?;
            } else {
                p.text(
                    "\u{e722}",
                    r(140, 93, 56, 52),
                    33. * s,
                    pal.accent,
                    true,
                    false,
                )?;
                text("暂无暂存截图", r(20, 149, 296, 30), 16., pal.on_surface)?;
                text(
                    "点击右上角相机开始截图",
                    r(20, 183, 296, 28),
                    13.,
                    pal.on_surface_muted,
                )?;
                p.fill(r(1, 324, 334, 1), pal.window_border(background), 1.);
                for (y, key, value) in [
                    (
                        284,
                        "自动暂存",
                        if self.automatic {
                            "已开启"
                        } else {
                            "已关闭"
                        },
                    ),
                    (334, "手动暂存", "Ctrl+D"),
                    (381, "保留时间", "本次会话"),
                ] {
                    p.text(
                        key,
                        r(21, y + 6, 136, 26),
                        14. * s,
                        pal.on_surface,
                        false,
                        true,
                    )?;
                    text(value, r(208, y, 108, 34), 13., pal.on_surface_muted)?;
                }
            }
            for (cmd, a, label) in self.controls() {
                let hot = self.hover == Some(cmd);
                match cmd {
                    Fold => {
                        let pos = |x: i32, y: i32| {
                            ((x as f32 * s).round() as i32, (y as f32 * s).round() as i32)
                        };
                        let color = if hot || self.fixed {
                            pal.accent
                        } else {
                            pal.on_surface_muted
                        };
                        for i in 0..23 {
                            p.line(
                                pos(304, 9 + i),
                                pos(304 + i, 9 + i),
                                s * 1.5,
                                if self.fixed {
                                    color
                                } else {
                                    pal.surface_card_alt
                                },
                            );
                        }
                        for (a, b) in [
                            ((304, 9), (304, 32)),
                            ((304, 32), (327, 32)),
                            ((327, 32), (304, 9)),
                        ] {
                            p.line(pos(a.0, a.1), pos(b.0, b.1), 1.4 * s, color);
                        }
                    }
                    Preview => continue,
                    Select(i) => {
                        let active = self.selected == i;
                        let color = if active {
                            pal.accent
                        } else {
                            pal.on_surface_muted
                        };
                        p.rounded(
                            a,
                            6. * s,
                            color,
                            if active {
                                1.
                            } else if hot {
                                0.65
                            } else {
                                0.2
                            },
                        );
                        p.rounded(inner(a, 2), 4. * s, pal.surface_card, 1.);
                        p.thumbnail(&self.items[i].preview, inner(a, 4))?;
                    }
                    _ => {
                        let (bg, fg) = match cmd {
                            Clear if self.clear_pending => (pal.danger_soft, pal.danger),
                            Remove | Clear if hot => (pal.danger_soft, pal.danger),
                            New if !hot => (pal.surface_card_alt, pal.on_surface),
                            _ if hot || cmd == Copy => {
                                (pal.accent_container, pal.on_accent_container)
                            }
                            Clear | Close => (background, pal.on_surface_muted),
                            _ => (pal.surface_card, pal.on_surface),
                        };
                        p.rounded(a, 17. * s, bg, 1.);
                        let glyph = match cmd {
                            New => "\u{e722}",
                            Copy => "\u{e8c8}",
                            Save => "\u{e74e}",
                            Edit => "\u{e70f}",
                            Pin => "\u{e718}",
                            Remove => "\u{e74d}",
                            Clear if self.clear_pending => "\u{e73e}",
                            Clear => "\u{e894}",
                            _ => "",
                        };
                        p.text(glyph, a, 17. * s, fg, true, false)?;
                        if hot && !self.clear_pending {
                            p.rounded(r(16, 381, 245, 40), 8. * s, background, 1.);
                            p.text(
                                label,
                                r(20, 391, 230, 26),
                                13. * s,
                                pal.on_surface,
                                false,
                                true,
                            )?;
                        }
                    }
                }
            }
            Ok(())
        })
    }
}

pub(in super::super) fn panel() -> Result<()> {
    if let Some(hwnd) = TOOLS.with(|s| {
        let t = s.borrow();
        t.selection.or(t.screenshot.window)
    }) {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
        return Ok(());
    }
    register(CLASS, Some(panel_proc), IDC_ARROW)?;
    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let anchor = serde_json::from_value::<[i32; 4]>(capture::option("bar"))
        .unwrap_or([pt.x, pt.y, pt.x, pt.y]);
    pt.x = anchor[0] + (anchor[2] - anchor[0]) / 2;
    pt.y = anchor[1] + (anchor[3] - anchor[1]) / 2;
    use crate::displays;
    let screens = displays::all();
    let screen = screens
        .get(displays::nearest(&screens, pt.x, pt.y))
        .ok_or("未找到屏幕")?;
    let work = Area {
        x: screen.work.left,
        y: screen.work.top,
        width: screen.work.width(),
        height: screen.work.height(),
    };
    let scale = (screen.dpi.max(96) as f32 / 96. * dialog_theme::current().scale)
        .clamp(0.75, 3.)
        .min(work.width as f32 / WIDTH as f32)
        .min(work.height as f32 / HEIGHT as f32);
    let area = with_plugin(|p| {
        p.scale = scale;
        p.status = None;
        p.clear_pending = false;
        p.hover = None;
        let rect = p.rect(0, 0, WIDTH, HEIGHT);
        let gap = (8. * scale) as i32;
        let right = pt.x > work.center().0;
        let vertical = anchor[3] - anchor[1] > anchor[2] - anchor[0];
        let x = if vertical {
            if right {
                anchor[0] - gap - rect.width
            } else {
                anchor[2] + gap
            }
        } else if right {
            (anchor[2] - rect.width).min(work.right() - rect.width - gap)
        } else {
            anchor[0].max(work.x + gap)
        };
        let y = if anchor[1] < work.center().1 && anchor[3] - anchor[1] <= anchor[2] - anchor[0] {
            (anchor[3] + gap).max(work.y + gap)
        } else {
            work.y + gap
        };
        let area = rect.offset(x, y).fit(work);
        unsafe {
            let mut prev = None;
            let mut fixed = vec![];
            while let Ok(win) = FindWindowExW(None, prev, w!("BupoComponentsMenu"), None) {
                prev = Some(win);
                let mut r = RECT::default();
                if !GetPropW(win, w!("Bupo.Fixed")).is_invalid()
                    && GetWindowRect(win, &mut r).is_ok()
                {
                    fixed.push(Area::from_points((r.left, r.top), (r.right, r.bottom)));
                }
            }
            if fixed.iter().any(|r| r.intersect(area).is_some()) {
                for other in &fixed {
                    for (x, y) in [
                        (other.right() + gap, area.y),
                        (other.x - rect.width - gap, area.y),
                        (area.x, other.bottom() + gap),
                    ] {
                        let candidate = rect.offset(x, y).fit(work);
                        if fixed.iter().all(|r| r.intersect(candidate).is_none()) {
                            return candidate;
                        }
                    }
                }
            }
        }
        area
    });
    let painter = render::Painter::new(&Image {
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 255],
    })
    .map_err(|e| e.to_string())?;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("截图暂存"),
            WS_POPUP,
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
        with_plugin(|p| {
            p.window = Some(hwnd);
            p.painter = Some(Rc::new(painter));
        });
        round_panel(hwnd, area, scale);
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    Ok(())
}

fn round_panel(hwnd: HWND, area: Area, scale: f32) {
    let d = (28. * scale).round() as i32;
    unsafe {
        let region = CreateRoundRectRgn(0, 0, area.width + 1, area.height + 1, d, d);
        if !region.is_invalid() && SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

fn invoke(command: Command) {
    if matches!(command, Command::New | Command::Edit | Command::Save) {
        queue(Request::Plugin(command));
    } else if let Err(e) = run(command) {
        with_plugin(|p| p.status = Some(e));
        refresh();
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use Command::*;
    unsafe {
        if with_plugin(|p| p.window) != Some(hwnd) {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        match msg {
            WM_NCDESTROY => {
                with_plugin(|p| {
                    p.window = None;
                    p.fixed = false;
                    p.pressed = None;
                    p.painter = None;
                });
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let snapshot = with_plugin(|p| p.clone());
                let result = snapshot.painter.as_ref().map(|p| snapshot.paint(dc, p));
                let _ = EndPaint(hwnd, &ps);
                if let Some(Err(e)) = result {
                    dismiss();
                    queue(Request::Error(e.to_string()));
                }
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_ACTIVATE if wp.0 & 65535 == 0 && !with_plugin(|p| p.fixed) => {
                let mut pid = 0;
                if lp.0 != 0 {
                    GetWindowThreadProcessId(HWND(lp.0 as *mut _), Some(&mut pid));
                }
                if pid != std::process::id() {
                    dismiss();
                }
            }
            WM_CLOSE | WM_DISPLAYCHANGE => dismiss(),
            WM_DPICHANGED => {
                let suggested = *(lp.0 as *const RECT);
                let scale =
                    ((wp.0 as u16) as f32 / 96. * dialog_theme::current().scale).clamp(0.75, 3.);
                let area = with_plugin(|p| {
                    p.scale = scale;
                    p.rect(0, 0, WIDTH, HEIGHT)
                });
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    area.width,
                    area.height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
                round_panel(hwnd, area, scale);
                refresh();
            }
            WM_SETCURSOR if lp.0 as u16 == HTCLIENT as u16 => {
                let id = match with_plugin(|p| p.hover) {
                    Some(Preview | Select(_)) => IDC_SIZEALL,
                    Some(_) => IDC_HAND,
                    _ => IDC_ARROW,
                };
                if let Ok(cursor) = LoadCursorW(None, id) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let point = mouse_point(lp);
                let cmd = with_plugin(|p| p.hit(point));
                if cmd.is_none()
                    && with_plugin(|p| p.fixed && p.rect(0, 0, 240, 56).contains(point))
                {
                    return DefWindowProcW(
                        hwnd,
                        WM_NCLBUTTONDOWN,
                        WPARAM(HTCAPTION as usize),
                        LPARAM(GetMessagePos() as isize),
                    );
                }
                if let Some(cmd) = cmd {
                    if msg == WM_LBUTTONDBLCLK && matches!(cmd, Remove | Clear) {
                        return LRESULT(0);
                    }
                    if msg == WM_LBUTTONDBLCLK && matches!(cmd, Preview | Select(_)) {
                        invoke(Edit);
                    } else {
                        with_plugin(|p| p.pressed = Some((cmd, point)));
                        SetCapture(hwnd);
                    }
                }
            }
            WM_LBUTTONUP => {
                let action = with_plugin(|p| {
                    p.pressed
                        .take()
                        .map(|v| v.0)
                        .filter(|&cmd| p.hit(mouse_point(lp)) == Some(cmd))
                });
                let _ = ReleaseCapture();
                if let Some(cmd) = action {
                    invoke(cmd);
                }
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => with_plugin(|p| p.pressed = None),
            WM_MOUSEMOVE => {
                let point = mouse_point(lp);
                let (changed, drag) = with_plugin(|p| {
                    let hit = p.hit(point);
                    let changed = hit != p.hover;
                    p.hover = hit;
                    let mut drag = None;
                    if let Some((cmd, (x, y))) = p.pressed
                        && matches!(cmd, Preview | Select(_))
                        && (point.0 - x).abs().max((point.1 - y).abs()) >= (5. * p.scale) as i32
                    {
                        p.pressed = None;
                        if let Select(i) = cmd {
                            p.selected = i;
                        }
                        p.status = None;
                        p.clear_pending = false;
                        drag = p.current().cloned();
                    }
                    (changed, drag)
                });
                if changed {
                    refresh();
                }
                if let Some(entry) = drag {
                    let _ = ReleaseCapture();
                    if let Err(e) = share::drag(hwnd, &entry.image) {
                        with_plugin(|p| p.status = Some(e));
                    }
                    refresh();
                }
            }
            WM_KEYDOWN | WM_MOUSEWHEEL => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let index = with_plugin(|p| p.selected);
                let key = if msg == WM_MOUSEWHEEL {
                    if (wp.0 >> 16) as i16 > 0 { 37 } else { 39 }
                } else {
                    wp.0
                };
                if key == 27 && with_plugin(|p| std::mem::take(&mut p.clear_pending)) {
                    refresh();
                    return LRESULT(0);
                }
                if msg == WM_KEYDOWN && lp.0 & (1 << 30) != 0 && !matches!(key, 37 | 39) {
                    return LRESULT(0);
                }
                let cmd = match key {
                    27 => Close,
                    37 => Select(index.saturating_sub(1)),
                    39 => Select(index + 1),
                    13 => Edit,
                    46 => Remove,
                    0x43 if ctrl => Copy,
                    0x50 if ctrl => Pin,
                    0x53 if ctrl => Save,
                    0x4e if ctrl => New,
                    _ => return DefWindowProcW(hwnd, msg, wp, lp),
                };
                invoke(cmd);
            }
            WM_CHAR => {}
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
