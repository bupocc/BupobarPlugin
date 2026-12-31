//! Public Windows capture, clipboard and Media Foundation encoding. No external executables.
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::System::{Com::*, DataExchange::*, Memory::*};
use windows::Win32::UI::{Controls::Dialogs::*, WindowsAndMessaging::*};
use windows::core::{HSTRING, PCWSTR};

pub(super) type Result<T> = std::result::Result<T, String>;
fn failure(error: windows::core::Error) -> String {
    error.to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
impl Area {
    pub fn from_points(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            width: (a.0 - b.0).abs(),
            height: (a.1 - b.1).abs(),
        }
    }
    pub fn even(self) -> Self {
        Self {
            width: self.width & !1,
            height: self.height & !1,
            ..self
        }
    }
    pub fn valid(self) -> bool {
        self.width > 0 && self.height > 0 && self.width <= 16384 && self.height <= 16384
    }
}

pub(super) struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}
impl Image {
    pub fn info(&self) -> BITMAPINFO {
        bitmap_info(self.width, self.height)
    }
    pub fn crop(&self, area: Area) -> Result<Self> {
        if !area.valid()
            || area.x < 0
            || area.y < 0
            || area.x + area.width > self.width
            || area.y + area.height > self.height
        {
            return Err("选择区域超出屏幕范围".into());
        }
        let mut pixels = Vec::with_capacity(area.width as usize * area.height as usize * 4);
        for y in area.y..area.y + area.height {
            let start = (y as usize * self.width as usize + area.x as usize) * 4;
            pixels.extend_from_slice(&self.pixels[start..start + area.width as usize * 4]);
        }
        Ok(Self {
            width: area.width,
            height: area.height,
            pixels,
        })
    }
    pub fn color(&self, x: i32, y: i32) -> Option<(u8, u8, u8)> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let at = (y as usize * self.width as usize + x as usize) * 4;
        Some((self.pixels[at + 2], self.pixels[at + 1], self.pixels[at]))
    }
}

pub(super) fn bitmap_info(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(super) fn desktop_area() -> Area {
    unsafe {
        Area {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

pub(super) fn capture(area: Area) -> Result<Image> {
    if !area.valid() {
        return Err("屏幕区域尺寸无效".into());
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("无法读取屏幕".into());
        }
        let memory = CreateCompatibleDC(Some(screen));
        if memory.is_invalid() {
            ReleaseDC(None, screen);
            return Err("无法分配截图画布".into());
        }
        let mut bits = std::ptr::null_mut();
        let bitmap = match CreateDIBSection(
            Some(screen),
            &bitmap_info(area.width, area.height),
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        ) {
            Ok(bitmap) => bitmap,
            Err(error) => {
                let _ = DeleteDC(memory);
                ReleaseDC(None, screen);
                return Err(failure(error));
            }
        };
        let old = SelectObject(memory, bitmap.into());
        if bits.is_null() || old.is_invalid() {
            SelectObject(memory, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            return Err("截图画布没有可读像素".into());
        }
        let copied = BitBlt(
            memory,
            0,
            0,
            area.width,
            area.height,
            Some(screen),
            area.x,
            area.y,
            SRCCOPY | CAPTUREBLT,
        );
        // GDI drawing to a DIB must complete before the CPU reads its storage.
        let _ = GdiFlush();
        let result = copied.map_err(failure).map(|_| {
            let mut pixels = std::slice::from_raw_parts(
                bits.cast::<u8>(),
                area.width as usize * area.height as usize * 4,
            )
            .to_vec();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            Image {
                width: area.width,
                height: area.height,
                pixels,
            }
        });
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

pub(super) fn copy_text(host: HWND, value: &str) -> Result<()> {
    let value: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2) };
    clipboard(host, 13, bytes)
}
pub(super) fn copy_image(host: HWND, image: &Image) -> Result<()> {
    clipboard(host, 8, &clipboard_dib(image))
}

pub(super) fn clipboard_dib(image: &Image) -> Vec<u8> {
    let header = image.info().bmiHeader;
    let mut bytes = Vec::with_capacity(size_of::<BITMAPINFOHEADER>() + image.pixels.len());
    bytes.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            std::mem::size_of::<BITMAPINFOHEADER>(),
        )
    });
    bytes.extend_from_slice(&image.pixels);
    bytes
}
fn clipboard(host: HWND, format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(failure)?;
        let pointer = GlobalLock(memory);
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("无法分配剪贴板数据".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(memory);
        if let Err(error) = OpenClipboard(Some(host)) {
            let _ = GlobalFree(Some(memory));
            return Err(failure(error));
        }
        let result = EmptyClipboard()
            .and_then(|_| SetClipboardData(format, Some(HANDLE(memory.0))).map(|_| ()));
        let _ = CloseClipboard();
        if result.is_err() {
            let _ = GlobalFree(Some(memory));
        }
        result.map_err(failure)
    }
}

thread_local! {static OPTIONS:std::cell::RefCell<serde_json::Value>=const{std::cell::RefCell::new(serde_json::Value::Null)};}
pub(super) fn option(name: &str) -> serde_json::Value {
    OPTIONS.with(|v| v.borrow()[name].clone())
}
pub(super) fn configure(json: &str) {
    if let Ok(value) = serde_json::from_str(json) {
        OPTIONS.with(|v| *v.borrow_mut() = value);
    }
}
fn quality() -> f32 {
    OPTIONS.with(|v| v.borrow()["quality"].as_u64().unwrap_or(90).clamp(1, 100) as f32 / 100.)
}
pub(super) fn save_path(host: HWND, _video: bool) -> Result<Option<PathBuf>> {
    let settings = OPTIONS.with(|v| v.borrow().clone());
    let jpeg = settings["format"] == "jpg";
    let ext = if jpeg { "jpg" } else { "png" };
    let root = PathBuf::from(settings["directory"].as_str().unwrap_or_default());
    let initial = HSTRING::from(root.as_os_str());
    let mut file = [0u16; 32768];
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let name = format!("BupoBar-{stamp}.{ext}");
    for (out, value) in file.iter_mut().zip(name.encode_utf16()) {
        *out = value
    }
    let filter: Vec<u16> = if jpeg {
        "JPEG 图片\0*.jpg;*.jpeg\0\0"
    } else {
        "PNG 图片\0*.png\0\0"
    }
    .encode_utf16()
    .collect();
    let extension = HSTRING::from(ext);
    let mut options = OPENFILENAMEW {
        lpstrInitialDir: if root.is_dir() {
            PCWSTR(initial.as_ptr())
        } else {
            PCWSTR::null()
        },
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
    let path = PathBuf::from(String::from_utf16_lossy(
        &file[..file.iter().position(|v| *v == 0).unwrap_or(file.len())],
    ));
    let actual = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if actual != ext && !(jpeg && actual == "jpeg") {
        return Err(format!("请使用 .{ext} 文件扩展名"));
    }
    Ok(Some(path))
}

pub(super) fn save_png(path: &Path, image: &Image) -> Result<()> {
    write_output(path, false, |temporary| encode_png(temporary, image))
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

fn encode_png(path: &Path, image: &Image) -> Result<()> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(failure)?;
        let stream = factory.CreateStream().map_err(failure)?;
        stream
            .InitializeFromFilename(
                &HSTRING::from(path.to_string_lossy().as_ref()),
                GENERIC_WRITE.0,
            )
            .map_err(failure)?;
        let jpg = path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("jpg") || s.eq_ignore_ascii_case("jpeg"));
        write_image(&factory, &stream, image, jpg)
    }
}

pub(super) fn png_stream(image: &Image) -> Result<IStream> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(failure)?;
        let stream =
            StructuredStorage::CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(failure)?;
        write_image(&factory, &stream, image, false)?;
        stream.Seek(0, STREAM_SEEK_SET, None).map_err(failure)?;
        Ok(stream)
    }
}

fn write_image(
    factory: &IWICImagingFactory,
    stream: &IStream,
    image: &Image,
    jpeg: bool,
) -> Result<()> {
    unsafe {
        let encoder = factory
            .CreateEncoder(
                if jpeg {
                    &GUID_ContainerFormatJpeg
                } else {
                    &GUID_ContainerFormatPng
                },
                std::ptr::null(),
            )
            .map_err(failure)?;
        encoder
            .Initialize(stream, WICBitmapEncoderNoCache)
            .map_err(failure)?;
        let mut frame = None;
        let mut properties = None;
        encoder
            .CreateNewFrame(&mut frame, &mut properties)
            .map_err(failure)?;
        let frame = frame.ok_or("无法创建图像")?;
        if jpeg {
            use windows::Win32::System::Variant::*;
            let name = HSTRING::from("ImageQuality");
            let prop = StructuredStorage::PROPBAG2 {
                pstrName: windows::core::PWSTR(name.as_ptr().cast_mut()),
                vt: VT_R4,
                ..Default::default()
            };
            let value = VARIANT::from(quality());
            properties
                .as_ref()
                .ok_or("JPEG 编码器无法设置质量")?
                .Write(1, &prop, &value)
                .map_err(failure)?;
        }
        frame.Initialize(properties.as_ref()).map_err(failure)?;
        frame
            .SetSize(image.width as u32, image.height as u32)
            .map_err(failure)?;
        let expected = if jpeg {
            GUID_WICPixelFormat24bppBGR
        } else {
            GUID_WICPixelFormat32bppBGRA
        };
        let mut format = expected;
        frame.SetPixelFormat(&mut format).map_err(failure)?;
        if format != expected {
            return Err("不支持的图片格式".into());
        }
        if jpeg {
            let bgr: Vec<_> = image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|c| c[..3].iter().copied())
                .collect();
            frame
                .WritePixels(image.height as u32, image.width as u32 * 3, &bgr)
                .map_err(failure)?;
        } else {
            frame
                .WritePixels(image.height as u32, image.width as u32 * 4, &image.pixels)
                .map_err(failure)?;
        }
        frame.Commit().map_err(failure)?;
        encoder.Commit().map_err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output_path(name: &str, extension: &str) -> PathBuf {
        let directory =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/desktop-tools-tests");
        std::fs::create_dir_all(&directory).unwrap();
        directory.join(format!(
            "{name}-{}-{}.{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            extension
        ))
    }

    #[test]
    fn clipboard_dib_contains_only_the_top_down_crop() {
        let image = Image {
            width: 3,
            height: 2,
            pixels: (0..24).collect(),
        };
        let crop = image.crop(Area::from_points((1, 0), (3, 2))).unwrap();
        let data = clipboard_dib(&crop);
        let (header, pixels) = data.split_at(size_of::<BITMAPINFOHEADER>());
        let header = unsafe { header.as_ptr().cast::<BITMAPINFOHEADER>().read_unaligned() };
        assert_eq!(
            (header.biWidth, header.biHeight, header.biBitCount),
            (2, -2, 32)
        );
        assert_eq!(
            pixels,
            &[4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23]
        );
    }

    #[test]
    fn failed_encoding_does_not_overwrite_an_existing_destination() {
        let path = output_path("atomic", "png");
        std::fs::write(&path, b"original").unwrap();
        let result = write_output::<()>(&path, false, |temporary| {
            std::fs::write(temporary, b"incomplete").unwrap();
            Err("encoder failure".into())
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"original");
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn reversed_selection_and_odd_video_sizes_are_normalized() {
        let area = Area::from_points((20, 30), (5, 7));
        assert_eq!(
            area,
            Area {
                x: 5,
                y: 7,
                width: 15,
                height: 23
            }
        );
        assert_eq!((area.even().width, area.even().height), (14, 22));
        assert!(!Area::from_points((1, 1), (1, 9)).valid());
    }
    #[test]
    fn crop_retains_pixel_rows_and_rejects_overflow() {
        let image = Image {
            width: 3,
            height: 2,
            pixels: (0..24).collect(),
        };
        let crop = image
            .crop(Area {
                x: 1,
                y: 0,
                width: 2,
                height: 2,
            })
            .unwrap();
        assert_eq!(
            crop.pixels,
            [4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23]
        );
        assert!(
            image
                .crop(Area {
                    x: 2,
                    y: 0,
                    width: 2,
                    height: 1
                })
                .is_err()
        );
        assert_eq!(image.color(1, 0), Some((6, 5, 4)));
        assert_eq!(image.color(-1, 0), None);
    }
}

#[test]
fn jpeg_quality_and_png_signature() {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    let image = Image {
        width: 64,
        height: 64,
        pixels: (0..4096u32)
            .flat_map(|i| [(i * 23) as u8, (i * 127) as u8, (i * 17) as u8, 255])
            .collect(),
    };
    let dir = std::env::temp_dir();
    let mut sizes = Vec::new();
    for (ext, q) in [("jpg", 40), ("jpg", 95), ("png", 95)] {
        configure(&serde_json::json!({"quality":q}).to_string());
        let path = dir.join(format!("bupo-encode-{}-{q}.{ext}", std::process::id()));
        save_png(&path, &image).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(path);
        assert!(bytes.starts_with(if ext == "jpg" {
            &[255, 216]
        } else {
            &[137, 80]
        }));
        sizes.push(bytes.len());
    }
    assert!(sizes[0] < sizes[1]);
    unsafe {
        CoUninitialize();
    }
}
