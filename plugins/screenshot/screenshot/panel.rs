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
        controls.push((New, r(386, 10, 38, 38), "新截图"));
        if self.items.is_empty() {
            return controls;
        }
        controls.push((Preview, r(16, 56, 408, 186), ""));
        for index in 0..self.items.len() {
            controls.push((Select(index), r(16 + 52 * index as i32, 278, 44, 40), ""));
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
            controls.push((cmd, r(24 + i as i32 * 79, 336, 76, 36), label));
        }
        controls.push((
            Clear,
            r(354, 382, 70, 30),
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
                r(18, 16, 120, 34),
                18. * s,
                pal.on_surface,
                false,
                true,
            )?;
            text(
                &format!("{} / {}", self.items.len(), LIMIT),
                r(102, 13, 64, 32),
                13.,
                pal.on_surface_muted,
            )?;
            let preview = r(16, 56, 408, 186);
            p.rounded(r(16, 56, 408, 218), 16. * s, pal.surface_card_alt, 1.);
            if !self.items.is_empty() {
                p.rounded(r(16, 328, 408, 52), 12. * s, pal.surface_card, 1.);
            }
            if let Some(entry) = self.current() {
                p.thumbnail(&entry.preview, inner(preview, 6))?;
                let meta = format!(
                    "{} × {}     ·     {}",
                    entry.image.width, entry.image.height, entry.time
                );
                p.text(
                    &meta,
                    r(28, 244, 246, 24),
                    12. * s,
                    pal.on_surface_muted,
                    false,
                    true,
                )?;
                text("拖出 PNG", r(321, 245, 103, 26), 12., pal.on_surface_muted)?;
                let note = format!("第 {} 张，共 {} 张", self.selected + 1, self.items.len());
                p.text(
                    if self.clear_pending {
                        CONFIRM
                    } else {
                        self.status.as_deref().unwrap_or(&note)
                    },
                    r(18, 389, 334, 24),
                    12. * s,
                    pal.on_surface_muted,
                    false,
                    true,
                )?;
            } else {
                let (title, guide, note) = if !self.enabled {
                    (
                        "截图组件已关闭",
                        "可在「管理组件」重新启用",
                        "关闭组件时会清空暂存",
                    )
                } else if self.automatic {
                    ("暂无暂存截图", "自动暂存已开启", "")
                } else {
                    ("暂无截图", "手动暂存", "自动暂存已关闭")
                };
                text(title, r(24, 107, 392, 34), 18., pal.on_surface)?;
                text(guide, r(24, 146, 392, 26), 13., pal.on_surface_muted)?;
                text(note, r(16, 271, 408, 32), 13., pal.on_surface)?;
                text("仅本次会话", r(16, 304, 408, 28), 12., pal.on_surface_muted)?;
            }
            for (cmd, a, label) in self.controls() {
                let hot = self.hover == Some(cmd);
                match cmd {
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
                        p.rounded(a, 7. * s, bg, 1.);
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
                            p.rounded(r(16, 381, 306, 32), 8. * s, background, 1.);
                            p.text(
                                label,
                                r(20, 387, 300, 26),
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
        rect.offset(
            if pt.x + rect.width + 36 < work.right() {
                pt.x + 32
            } else {
                pt.x - rect.width - 32
            },
            pt.y - 48,
        )
        .fit(work)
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
    let d = (24. * scale).round() as i32;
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
            WM_ACTIVATE if wp.0 & 65535 == 0 && lp.0 == 0 => dismiss(),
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
