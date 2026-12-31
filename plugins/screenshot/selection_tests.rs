use super::*;

fn fixture(mode: Selection) -> SelectionWindow {
    let area = Area::from_points((-1280, -240), (960, 720));
    let bounds = area.offset(-area.x, -area.y);
    let image = Image {
        width: bounds.width,
        height: bounds.height,
        pixels: [60, 120, 250, 255].repeat((area.width * area.height) as usize),
    };
    let editor = Editor::new(bounds, (300, 270));
    let painter = render::Painter::new(&image).unwrap();
    SelectionWindow {
        mode,
        area,
        image,
        editor,
        painter,
        monitors: vec![
            (Area::from_points((0, 0), (1280, 960)), 2.),
            (Area::from_points((1280, 240), (2240, 960)), 1.25),
        ],
        windows: vec![
            Area::from_points((100, 70), (721, 501)),
            Area::from_points((10, 5), (1000, 700)),
        ],
        last: None,
        edit: None,
        color_format: Action::Both,
        error: None,
        busy: false,
        hide_bar: false,
        restored: false,
        pin: None,
    }
}

#[test]
fn mixed_dpi_window_hit_toolbar_and_negative_record_origin() {
    let mut ctx = fixture(Selection::Record);
    let front = ctx.windows[0];
    assert_eq!(ctx.hovered_window(), Some(front));
    let point = ctx.editor.cursor;
    ctx.press(point, false);
    ctx.editor.end(point, ctx.window_at(point));
    assert_eq!(ctx.editor.selected, Some(front));
    assert_eq!(ctx.monitor().1, 2.);
    ctx.key(0x25, false, false);
    ctx.key(0x26, false, true);
    ctx.key(0x27, true, false);
    assert!(matches!(ctx.key(0x43, true, false), Effect::None));
    let Effect::Record(area) = ctx.key(13, false, false) else {
        panic!()
    };
    assert_eq!(
        area,
        Area {
            x: -1181,
            y: -180,
            width: 622,
            height: 430
        }
    );
    ctx.editor.selected = Some(Area::from_points((100, 20), (101, 200)));
    assert!(matches!(ctx.key(13, false, false), Effect::None));
    assert!(ctx.error.is_some());
    ctx.activate(Action::Reset);
    ctx.editor.cursor = (1390, 400);
    assert_eq!(ctx.monitor().1, 1.25);
    ctx.activate(Action::Monitor);
    assert_eq!(ctx.editor.selected, Some(ctx.monitors[1].0));
    assert!(
        ctx.bar()
            .unwrap()
            .cells
            .iter()
            .all(|(action, _)| matches!(action, Action::Record | Action::Reset | Action::Cancel))
    );
}

#[test]
fn drag_across_monitors_clamps_and_cancel_restores_then_edits_undo() {
    let mut ctx = fixture(Selection::Screenshot);
    ctx.press((1600, 650), false);
    ctx.editor.end((210, 130), None);
    let crop = Area::from_points((210, 130), (1600, 650));
    assert_eq!(ctx.editor.selected, Some(crop));
    for (p, _) in crop.handles() {
        ctx.press(p, false);
        ctx.editor.motion((-100, -100));
        let next = ctx.editor.selected.unwrap();
        assert!(next.valid() && next.intersect(ctx.editor.bounds) == Some(next));
        ctx.key(27, false, false);
        assert_eq!(ctx.editor.selected, Some(crop));
    }
    ctx.activate(Action::Pick(Tool::Rect));
    for (monitor, scale) in [
        (ctx.monitors[0].0, 2.),
        (ctx.monitors[1].0, 1.25),
        (Area::from_points((0, 0), (720, 1280)), 2.),
    ] {
        let bar = Bar::layout(&ctx.editor, ctx.mode, monitor, scale, false).unwrap();
        for &(action, rect) in &bar.cells {
            assert_eq!(rect.intersect(monitor), Some(rect));
            assert_eq!(bar.hit(rect.center()), Some(action));
        }
    }
    ctx.press((400, 300), false);
    ctx.editor.end((660, 520), None);
    assert_eq!(ctx.editor.marks[0].width, 8);
    ctx.press((1380, 300), false);
    ctx.editor.end((1470, 450), None);
    assert_eq!(ctx.editor.marks[1].width, 5);
    ctx.activate(Action::Undo);
    ctx.activate(Action::Pick(Tool::Text));
    assert!(matches!(ctx.press((450, 300), false), Effect::Input(_)));
    ctx.editor.add_text((450, 300), "测试", 2.);
    ctx.key(0x5a, true, false);
    assert_eq!(ctx.editor.marks.len(), 1);
    ctx.key(0x59, true, false);
    assert_eq!(ctx.editor.marks[1].text, "测试");
    ctx.activate(Action::Undo);
    ctx.activate(Action::Pick(Tool::Step));
    ctx.press((510, 225), false);
    assert!(!ctx.editor.can_redo());
    assert_eq!(ctx.editor.marks[1].text, "1");
    ctx.key(0x27, false, true);
    assert_eq!(ctx.editor.marks[0].start, (400, 300));
    assert!(matches!(ctx.press((400, 300), false), Effect::None));
    ctx.activate(Action::Pick(Tool::Move));
    assert!(matches!(
        ctx.press((400, 300), true),
        Effect::Export(Action::Copy)
    ));
}

#[test]
fn color_uses_frozen_pixel_and_never_queues_an_image() {
    let mut ctx = fixture(Selection::Color);
    ctx.activate(Action::Hex);
    let Effect::Color(text) = ctx.press((77, 352), false) else {
        panic!()
    };
    assert_eq!(text, "#FA783C");
    ctx.activate(Action::Rgb);
    let Effect::Color(text) = ctx.key(13, false, false) else {
        panic!()
    };
    assert_eq!(text, "RGB(250, 120, 60)");
}

fn send(hwnd: HWND, msg: u32, point: Point) {
    let lp = (point.0 as u16 as u32) | ((point.1 as u16 as u32) << 16);
    unsafe {
        SendMessageW(hwnd, msg, None, Some(LPARAM(lp as isize)));
    }
}
fn click(hwnd: HWND, point: Point) {
    send(hwnd, WM_MOUSEMOVE, point);
    send(hwnd, WM_LBUTTONDOWN, point);
    send(hwnd, WM_LBUTTONUP, point);
}
fn button(hwnd: HWND, action: Action) {
    let bar = unsafe { (*live(hwnd).unwrap()).bar().unwrap() };
    click(
        hwnd,
        bar.cells
            .iter()
            .find(|(a, _)| *a == action)
            .unwrap()
            .1
            .center(),
    );
}

#[test]
#[ignore = "temporarily shows a native selection overlay and synthetic test pin on the interactive desktop"]
fn live_selection_text_pin_and_record() {
    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            shutdown();
        }
    }
    let _cleanup = Cleanup;

    let monitors = crate::displays::all();
    for display in &monitors {
        eprintln!("display {:?} dpi {}", display.bounds, display.dpi);
    }
    let main = monitors.iter().find(|d| d.primary).unwrap().bounds;
    let area = Area {
        x: main.left + main.width() / 2 - 240,
        y: main.top + main.height() / 2 - 150,
        width: 480,
        height: 300,
    };
    pin::open(
        area,
        Image {
            width: 480,
            height: 300,
            pixels: [35, 180, 230, 255].repeat(480 * 300),
        },
    )
    .unwrap();
    let original = TOOLS.with(|s| s.borrow().screenshot.pins[0]);
    unsafe {
        let _ = UpdateWindow(original);
        let _ = DwmFlush();
        let desktop = capture::desktop_area();
        let local = area.offset(-desktop.x, -desktop.y);
        open_selection(Selection::Screenshot).unwrap();
        let hwnd = TOOLS.with(|s| s.borrow().selection.unwrap());
        let _ = UpdateWindow(hwnd);
        let p = live(hwnd).unwrap();
        let (x, y) = local.center();
        assert_eq!((*p).image.color(x, y), Some((230, 180, 35)));
        assert_eq!((*p).window_at((x, y)), Some(local));
        click(hwnd, (x, y));
        assert_eq!((*p).editor.selected, Some(local));
        button(hwnd, Action::Pick(Tool::Text));
        click(hwnd, (x - 80, y - 50));
        let (field, _) = (*p).edit.unwrap();
        SetWindowTextW(field, w!("截图验证")).unwrap();
        assert!(route_message(&MSG {
            hwnd: field,
            message: WM_KEYDOWN,
            wParam: WPARAM(13),
            ..Default::default()
        }));
        assert_eq!((&(*p).editor.marks)[0].text, "截图验证");
        button(hwnd, Action::Undo);
        assert!((*p).editor.marks.is_empty());
        button(hwnd, Action::Redo);
        button(hwnd, Action::Pick(Tool::Block));
        send(hwnd, WM_LBUTTONDOWN, (x - 80, y - 50));
        send(hwnd, WM_MOUSEMOVE, (x + 80, y + 50));
        send(hwnd, WM_LBUTTONUP, (x + 80, y + 50));
        let _ = UpdateWindow(hwnd);
        button(hwnd, Action::Pin);
        tick(original);
        assert!(live(hwnd).is_none());
        let new_pin = TOOLS.with(|s| s.borrow().screenshot.pins[1]);
        let _ = UpdateWindow(new_pin);
        let _ = DwmFlush();
        assert_eq!(
            capture::capture(area).unwrap().color(240, 150),
            Some((0, 0, 0))
        );
        assert_eq!(TOOLS.with(|s| s.borrow().last_area), Some(area));
        send(new_pin, WM_LBUTTONDBLCLK, (100, 100));
        assert_eq!(window_area(new_pin), Some(area));
        close(new_pin);
        assert_eq!(TOOLS.with(|s| s.borrow().screenshot.pins.len()), 1);
        open_selection(Selection::Record).unwrap();
        let hwnd = TOOLS.with(|s| s.borrow().selection.unwrap());
        let _ = UpdateWindow(hwnd);
        button(hwnd, Action::Last);
        assert_eq!((*live(hwnd).unwrap()).editor.selected, Some(local));
        button(hwnd, Action::Reset);
        send(
            hwnd,
            WM_LBUTTONDOWN,
            (local.right() + 1, local.bottom() + 1),
        );
        send(hwnd, WM_MOUSEMOVE, (local.x, local.y));
        send(hwnd, WM_LBUTTONUP, (local.x, local.y));
        button(hwnd, Action::Record);
        assert!(live(hwnd).is_none());
        assert!(
            matches!(TOOLS.with(|s|s.borrow_mut().queue.pop()),Some(Request::Record(a)) if a==area)
        );
    }
}

#[test]
fn pin_relocation_retains_undo_and_redo() {
    let mut ctx = fixture(Selection::Screenshot);
    let a = Area::from_points((120, 120), (500, 400));
    ctx.editor.selected = Some(a);
    ctx.editor.add_text((155, 170), "test", 1.);
    let local = a.offset(-120, -120);
    let mut copy = ctx.editor.relocated(local, local);
    assert_eq!(copy.marks[0].start, (35, 50));
    copy.undo();
    assert!(copy.can_redo());
    let mut moved = copy.relocated(ctx.editor.bounds, a.offset(14, 17));
    moved.redo();
    assert_eq!(moved.marks[0].start, (169, 187));
}

#[test]
fn live_pin_toolbar_and_undo_with_synthetic_crop() {
    let mut ctx = fixture(Selection::Screenshot);
    let area = Area::from_points((60, 90), (440, 360));
    ctx.editor.selected = Some(area);
    ctx.editor.add_text((100, 140), "标注", 1.);
    let image = std::rc::Rc::new(ctx.painter.export(&ctx.editor, &ctx.image).unwrap());
    pin::from_editor(area, image, &ctx.image, &ctx.editor, None).unwrap();
    let hwnd = TOOLS.with(|s| s.borrow().screenshot.pins[0]);
    pin::edit(hwnd).unwrap();
    let selection = TOOLS.with(|s| s.borrow().selection.unwrap());
    unsafe {
        let ptr = live(selection).unwrap();
        assert_eq!((*ptr).pin, Some(hwnd));
        assert!(!IsWindowVisible(hwnd).as_bool());
        let bar = (*ptr).bar().unwrap();
        let region = CreateRectRgn(0, 0, 0, 0);
        GetWindowRgn(selection, region);
        let (x, y) = bar.rect.center();
        assert!(PtInRegion(region, x, y).as_bool());
        let _ = DeleteObject(region.into());
        assert_eq!((*ptr).editor.marks.len(), 1);
        (*ptr).activate(Action::Undo);
        assert!((*ptr).editor.marks.is_empty());
        (*ptr).activate(Action::Pin);
        output(selection, Action::Pin).unwrap();
        assert!(IsWindowVisible(hwnd).as_bool());
        pin::edit(hwnd).unwrap();
        let again = TOOLS.with(|s| s.borrow().selection.unwrap());
        assert!((*live(again).unwrap()).editor.can_redo());
        close(again);
        let _ = DestroyWindow(hwnd);
    }
}

#[test]
fn editing_and_moving_existing_annotations() {
    let mut ctx = fixture(Selection::Screenshot);
    ctx.editor.selected = Some(Area::from_points((100, 100), (900, 500)));
    ctx.activate(Action::Pick(Tool::Text));
    assert!(ctx.bar().unwrap().colors.is_none());
    ctx.activate(Action::Palette);
    assert!(ctx.bar().unwrap().colors.is_some());
    ctx.activate(Action::Swatch(3));
    ctx.editor.add_text((200, 220), "原文", 1.);
    ctx.editor.begin((202, 222), 1.).unwrap();
    assert_eq!(ctx.editor.edit_target((202, 222)), Some((200, 220)));
    ctx.editor.end((202, 222), None);
    ctx.editor.add_text((200, 220), "新文字", 1.);
    ctx.activate(Action::Flag(1));
    assert_eq!(ctx.editor.marks.len(), 1);
    assert_eq!(ctx.editor.marks[0].style.flags, 1);
    ctx.editor.begin((203, 223), 1.).unwrap();
    ctx.editor.end((250, 260), None);
    assert_eq!(ctx.editor.marks[0].start, (247, 257));
    ctx.activate(Action::Pick(Tool::Step));
    ctx.activate(Action::Number(4));
    ctx.editor.begin((400, 220), 1.).unwrap();
    ctx.editor.begin((400, 220), 1.).unwrap();
    ctx.editor.end((470, 273), None);
    assert_eq!(ctx.editor.marks[1].text, "5");
    assert_eq!(ctx.editor.marks[1].start, (470, 273));
}
