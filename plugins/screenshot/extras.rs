use super::*;
use capture::capture;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::Win32::{Media::MediaFoundation::*, System::Com::*, UI::Controls::Dialogs::*};
fn failure(e: windows::core::Error) -> String {
    e.to_string()
}
fn save_path(host: HWND, ext: &str) -> Result<Option<PathBuf>> {
    let mut file = [0u16; 32768];
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let name = format!("BupoBar-{stamp}.{ext}");
    for (out, value) in file.iter_mut().zip(name.encode_utf16()) {
        *out = value;
    }
    let filter: Vec<u16> = format!("{ext}\0*.{ext}\0\0").encode_utf16().collect();
    let extension = HSTRING::from(ext);
    let mut options = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: host,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: windows::core::PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrDefExt: PCWSTR(extension.as_ptr()),
        Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetSaveFileNameW(&mut options) }.as_bool() {
        let code = unsafe { CommDlgExtendedError() }.0;
        return if code == 0 {
            Ok(None)
        } else {
            Err(format!("保存对话框无法打开（{code}）"))
        };
    }
    Ok(Some(PathBuf::from(String::from_utf16_lossy(
        &file[..file.iter().position(|v| *v == 0).unwrap_or(file.len())],
    ))))
}

/// Keep an existing destination intact until encoding and finalization have both succeeded.
fn write_output<T>(
    path: &Path,
    keep_partial: bool,
    write: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let parent = path.parent().ok_or("保存路径缺少父目录")?;
    let name = path.file_stem().ok_or("保存文件名无效")?.to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(
        ".{name}-bupobar-{}-{stamp}.partial.{extension}",
        std::process::id()
    ));
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    drop(file);
    match write(&temporary) {
        Ok(value) => {
            std::fs::rename(&temporary, path)
                .map_err(|error| format!("{error}\n已完成的文件保留在：{}", temporary.display()))?;
            Ok(value)
        }
        Err(error) => {
            if keep_partial
                && std::fs::metadata(&temporary).is_ok_and(|metadata| metadata.len() > 0)
            {
                Err(format!(
                    "{error}\n未完成的录制保留在：{}",
                    temporary.display()
                ))
            } else {
                let _ = std::fs::remove_file(&temporary);
                Err(error)
            }
        }
    }
}

struct MediaSession;
impl MediaSession {
    fn start() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(failure)?;
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
            unsafe { CoUninitialize() };
            return Err(failure(error));
        }
        Ok(Self)
    }
}
impl Drop for MediaSession {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn record(area: Area, path: &Path, stop: &AtomicBool, ready: &AtomicBool) -> Result<u64> {
    let _session = MediaSession::start()?;
    write_output(path, false, |temporary| {
        encode(area, temporary, stop, ready)
    })
}
fn encode(area: Area, path: &Path, stop: &AtomicBool, ready: &AtomicBool) -> Result<u64> {
    encode_frames(area, path, stop, ready, || capture(area))
}

fn encode_frames(
    area: Area,
    path: &Path,
    stop: &AtomicBool,
    ready: &AtomicBool,
    mut next_frame: impl FnMut() -> Result<Image>,
) -> Result<u64> {
    unsafe {
        let writer =
            MFCreateSinkWriterFromURL(&HSTRING::from(path.to_string_lossy().as_ref()), None, None)
                .map_err(failure)?;
        let output = MFCreateMediaType().map_err(failure)?;
        output
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(failure)?;
        output
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
            .map_err(failure)?;
        output
            .SetUINT32(&MF_MT_AVG_BITRATE, 6_000_000)
            .map_err(failure)?;
        output
            .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            .map_err(failure)?;
        dimensions(&output, area)?;
        let stream = writer
            .AddStream(&output)
            .map_err(|error| format!("创建 H.264 视频流失败：{error}"))?;
        let input = MFCreateMediaType().map_err(failure)?;
        input
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(failure)?;
        input
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(failure)?;
        input
            .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            .map_err(failure)?;
        input
            .SetUINT32(&MF_MT_DEFAULT_STRIDE, area.width as u32 * 4)
            .map_err(failure)?;
        dimensions(&input, area)?;
        writer
            .SetInputMediaType(stream, &input, None)
            .map_err(|error| format!("配置 RGB32 编码输入失败：{error}"))?;
        writer
            .BeginWriting()
            .map_err(|error| format!("启动视频编码失败：{error}"))?;
        ready.store(true, Ordering::Release);
        let start = Instant::now();
        let mut frames = 0u64;
        let result = (|| -> Result<()> {
            while !stop.load(Ordering::Acquire) && !finished(start, 600)? {
                let frame_start = Instant::now();
                let image = next_frame()?;
                if image.width != area.width
                    || image.height != area.height
                    || image.pixels.len() != area.width as usize * area.height as usize * 4
                {
                    return Err("录制帧尺寸发生变化，已停止以保护文件".into());
                }
                let buffer = MFCreateMemoryBuffer(image.pixels.len() as u32).map_err(failure)?;
                let mut bytes = std::ptr::null_mut();
                buffer.Lock(&mut bytes, None, None).map_err(failure)?;
                // Positive MF_MT_DEFAULT_STRIDE describes top-down rows, matching the DIB.
                std::ptr::copy_nonoverlapping(image.pixels.as_ptr(), bytes, image.pixels.len());
                buffer.Unlock().map_err(failure)?;
                buffer
                    .SetCurrentLength(image.pixels.len() as u32)
                    .map_err(failure)?;
                let sample = MFCreateSample().map_err(failure)?;
                sample.AddBuffer(&buffer).map_err(failure)?;
                sample
                    .SetSampleTime(if frames == 0 {
                        0
                    } else {
                        (frame_start.duration_since(start).as_nanos() / 100).min(i64::MAX as u128)
                            as i64
                    })
                    .map_err(failure)?;
                sample.SetSampleDuration(10_000_000 / 15).map_err(failure)?;
                writer.WriteSample(stream, &sample).map_err(failure)?;
                frames += 1;
                if let Some(remaining) =
                    Duration::from_millis(67).checked_sub(frame_start.elapsed())
                {
                    std::thread::sleep(remaining);
                }
            }
            Ok(())
        })();
        let finalized = writer.Finalize().map_err(failure);
        result?;
        finalized?;
        if frames == 0 {
            return Err("录制已取消，尚未捕获画面".into());
        }
        Ok(frames)
    }
}
fn dimensions(media: &IMFMediaType, area: Area) -> Result<()> {
    unsafe {
        media
            .SetUINT64(
                &MF_MT_FRAME_SIZE,
                ((area.width as u64) << 32) | area.height as u64,
            )
            .map_err(failure)?;
        media
            .SetUINT64(&MF_MT_FRAME_RATE, (15u64 << 32) | 1)
            .map_err(failure)?;
        media
            .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)
            .map_err(failure)
    }
}

fn finished(start: Instant, limit: u64) -> Result<bool> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        if GetAsyncKeyState(VK_ESCAPE.0.into()) < 0 {
            return Err("已取消".into());
        }
        Ok(start.elapsed().as_secs() >= limit || GetAsyncKeyState(VK_F8.0.into()) < 0)
    }
}
pub(super) fn screen(action: Action, area: Area) -> Result<()> {
    let title = match action {
        Action::Gif => "GIF 录制",
        Action::Long => "长截图",
        _ => "视频录制",
    };
    if !area.valid() {
        return Err("选区太小".into());
    }
    let desc = if action == Action::Long {
        "缓慢向下滚动，F8 拼接并保存，Esc 取消。仅选取可滚动的内容。"
    } else {
        "录制所选桌面区域，F8 停止并保存，Esc 取消。GIF 最长 30 秒，视频最长 10 分钟。"
    };
    if unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(desc),
            &HSTRING::from(title),
            MB_OKCANCEL | MB_TOPMOST,
        )
    } != IDOK
    {
        return Ok(());
    }
    let Some(path) = save_path(
        HWND::default(),
        match action {
            Action::Gif => "gif",
            Action::Long => "png",
            _ => "mp4",
        },
    )?
    else {
        return Ok(());
    };
    std::thread::sleep(Duration::from_millis(450));
    if action == Action::Long {
        let image = scroll(area)?;
        capture::save_png(&path, &image)?;
        return Ok(());
    }
    if action == Action::Gif {
        return write_output(&path, false, |p| gif(area, p));
    }
    let result = std::thread::spawn(move || {
        record(
            area.even(),
            &path,
            &AtomicBool::new(false),
            &AtomicBool::new(false),
        )
    })
    .join()
    .map_err(|_| "视频编码器退出")?;
    result.map(|_| ())
}
fn shift(old: &Image, new: &Image) -> Option<usize> {
    let (w, h) = (old.width as usize, old.height as usize);
    if h < 32 || w < 8 {
        return None;
    }
    let sample = |v: &Image, x: usize, y: usize| {
        let i = 4 * (y * w + x);
        [v.pixels[i], v.pixels[i + 1], v.pixels[i + 2]]
    };
    let mut best = (usize::MAX, 0);
    for dy in 0..h * 4 / 5 {
        let mut misses = 0;
        for j in 1..16 {
            for k in 1..12 {
                let x = k * w / 12;
                let y = j * (h - dy) / 16;
                if sample(old, x, y + dy) != sample(new, x, y) {
                    misses += 1;
                }
            }
        }
        if misses < best.0 {
            best = (misses, dy);
        }
        if misses == 0 {
            break;
        }
    }
    (best.0 < 25 && best.1 > 1).then_some(best.1)
}
fn scroll(area: Area) -> Result<Image> {
    let start = Instant::now();
    let mut old = capture(area)?;
    let mut pixels = old.pixels.clone();
    while !finished(start, 90)? {
        std::thread::sleep(Duration::from_millis(120));
        let new = capture(area)?;
        if let Some(n) = shift(&old, &new) {
            let size = n * area.width as usize * 4;
            if pixels.len() + size > 256 * 1024 * 1024 {
                break;
            }
            pixels.extend_from_slice(&new.pixels[new.pixels.len() - size..]);
            old = new;
        }
    }
    let height = (pixels.len() / (area.width as usize * 4)) as i32;
    if height == area.height {
        return Err("未匹配到重叠区域，请减慢滚动并避开固定栏".into());
    }
    Ok(Image {
        width: area.width,
        height,
        pixels,
    })
}
fn gif(area: Area, path: &Path) -> Result<()> {
    use std::io::Write;
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    let start = Instant::now();
    let mut frames = 0;
    while !finished(start, 30)? {
        let image = capture(area)?;
        gif_frame(&mut f, &image, frames == 0).map_err(|e| e.to_string())?;
        frames += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
    if frames == 0 {
        return Err("没有录制画面".into());
    }
    f.write_all(&[0x3b])
        .and_then(|_| f.flush())
        .map_err(|e| e.to_string())
}
fn gif_frame(f: &mut impl std::io::Write, image: &Image, first: bool) -> std::io::Result<()> {
    let w = (image.width as u16).to_le_bytes();
    let h = (image.height as u16).to_le_bytes();
    if first {
        f.write_all(b"GIF89a")?;
        f.write_all(&w)?;
        f.write_all(&h)?;
        f.write_all(&[247, 0, 0])?;
        for i in 0u16..256 {
            f.write_all(&[
                ((i >> 5) * 255 / 7) as u8,
                (((i >> 2) & 7) * 255 / 7) as u8,
                ((i & 3) * 85) as u8,
            ])?;
        }
        f.write_all(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00")?;
    }
    f.write_all(&[33, 249, 4, 4, 10, 0, 0, 0, 44, 0, 0, 0, 0])?;
    f.write_all(&w)?;
    f.write_all(&h)?;
    f.write_all(&[0, 8])?;
    // Keep the GIF LZW stream at 9 bits by clearing the dictionary before code 512.
    let mut out = Vec::new();
    let mut bits = 0;
    let mut hold = 0u32;
    let mut emit = |code: u32| {
        hold |= code << bits;
        bits += 9;
        while bits >= 8 {
            out.push(hold as u8);
            hold >>= 8;
            bits -= 8;
        }
    };
    for chunk in image.pixels.chunks(250 * 4) {
        emit(256);
        for p in chunk.as_chunks::<4>().0 {
            emit(((p[2] & 224) | ((p[1] & 224) >> 3) | (p[0] >> 6)) as u32);
        }
    }
    emit(257);
    if bits > 0 {
        out.push(hold as u8);
    }
    for block in out.chunks(255) {
        f.write_all(&[block.len() as u8])?;
        f.write_all(block)?;
    }
    f.write_all(&[0])
}

fn recognize_pixels(image: &Image) -> windows::core::Result<String> {
    use windows::{Graphics::Imaging::*, Media::Ocr::OcrEngine, Storage::Streams::DataWriter};
    let writer = DataWriter::new()?;
    writer.WriteBytes(&image.pixels)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        image.width,
        image.height,
    )?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    Ok(engine.RecognizeAsync(&bitmap)?.join()?.Text()?.to_string())
}
pub(super) fn recognize(hwnd: HWND, image: &Image, translate: bool) -> Result<()> {
    let text = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                use windows::Win32::System::WinRT::*;
                unsafe {
                    RoInitialize(RO_INIT_MULTITHREADED)?;
                }
                let result = recognize_pixels(image);
                unsafe {
                    RoUninitialize();
                }
                result
            })
            .join()
    })
    .map_err(|_| "文字识别线程退出")?
    .map_err(|e| format!("请检查 Windows OCR 语言包，{e}"))?;
    if text.trim().is_empty() {
        return Err("未识别到文字".into());
    }
    let tip = if translate {
        "将以下文字发送至 Google 翻译并在浏览器打开？"
    } else {
        "复制识别结果到剪贴板？"
    };
    unsafe {
        if MessageBoxW(
            Some(hwnd),
            &HSTRING::from(format!("{tip}\n\n{text}")),
            w!("文字识别"),
            MB_OKCANCEL,
        ) != IDOK
        {
            return Ok(());
        }
        if translate {
            let encoded = text
                .bytes()
                .map(|c| format!("%{c:02X}"))
                .collect::<String>();
            let target = if text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
                "en"
            } else {
                "zh-CN"
            };
            let url = HSTRING::from(format!(
                "https://translate.google.com/?sl=auto&tl={target}&text={encoded}&op=translate"
            ));
            if windows::Win32::UI::Shell::ShellExecuteW(
                Some(hwnd),
                w!("open"),
                &url,
                None,
                None,
                SW_SHOWNORMAL,
            )
            .0 as usize
                <= 32
            {
                return Err("无法打开浏览器".into());
            }
        } else {
            capture::copy_text(hwnd, &text)?;
        }
    }
    Ok(())
}
#[test]
fn stitched_and_gif_frames() {
    let frame = |start: u8| Image {
        width: 80,
        height: 120,
        pixels: (start..start + 120)
            .flat_map(|i| [i, 10, 200, 255].repeat(80))
            .collect(),
    };
    let a = frame(0);
    let b = frame(48);
    assert_eq!(shift(&a, &b), Some(48));
    assert_eq!(shift(&a, &a), None);
    let mut buf = vec![];
    gif_frame(&mut buf, &a, true).unwrap();
    gif_frame(&mut buf, &b, false).unwrap();
    buf.push(59);
    assert!(buf.starts_with(b"GIF89a"));
    if let Ok(p) = std::env::var("BUPO_TEST_GIF") {
        std::fs::write(p, buf).unwrap();
    }
}
