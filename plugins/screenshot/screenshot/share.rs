//! Offer one virtual PNG file to OLE. No temp file or clipboard mutation.
use super::*;
use std::mem::ManuallyDrop;
use windows::Win32::System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*};
use windows::Win32::UI::Shell::{
    CFSTR_FILECONTENTS, CFSTR_FILEDESCRIPTORW, FD_ATTRIBUTES, FD_FILESIZE, FD_UNICODE,
    FILEDESCRIPTORW, FILEGROUPDESCRIPTORW, SHCreateDataObject, SHDoDragDrop,
};

struct Ole;
impl Ole {
    fn init() -> Result<Self> {
        unsafe { OleInitialize(None) }.map_err(|e| e.to_string())?;
        Ok(Self)
    }
}
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

fn format(id: u16, index: i32, tymed: TYMED) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: index,
        tymed: tymed.0 as u32,
        ..Default::default()
    }
}

fn register_format(name: PCWSTR) -> Result<u16> {
    let id = unsafe { RegisterClipboardFormatW(name) } as u16;
    if id == 0 {
        Err("无法注册拖放格式".into())
    } else {
        Ok(id)
    }
}

fn offer(data: &IDataObject, fmt: FORMATETC, mut medium: STGMEDIUM) -> Result<()> {
    unsafe {
        if let Err(e) = data.SetData(&fmt, &medium, true) {
            ReleaseStgMedium(&mut medium);
            return Err(e.to_string());
        }
    }
    Ok(())
}
fn bytes(data: &IDataObject, id: u16, value: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, value.len()).map_err(|e| e.to_string())?;
        let pointer = GlobalLock(memory);
        if pointer.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err("无法准备拖放数据".into());
        }
        std::ptr::copy_nonoverlapping(value.as_ptr(), pointer.cast::<u8>(), value.len());
        let _ = GlobalUnlock(memory);
        let fmt = format(id, -1, TYMED_HGLOBAL);
        offer(
            data,
            fmt,
            STGMEDIUM {
                tymed: fmt.tymed,
                u: STGMEDIUM_0 { hGlobal: memory },
                ..Default::default()
            },
        )
    }
}
fn data_object(image: &Image) -> Result<IDataObject> {
    let stream = capture::png_stream(image)?;
    let mut stat = STATSTG::default();
    unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }.map_err(|e| e.to_string())?;
    let now = unsafe { GetLocalTime() };
    let name = format!(
        "BupoBar-{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}.png",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    );
    let mut filename = [0; 260];
    for (dst, c) in filename.iter_mut().zip(name.encode_utf16()) {
        *dst = c;
    }
    let desc = FILEGROUPDESCRIPTORW {
        cItems: 1,
        fgd: [FILEDESCRIPTORW {
            dwFlags: (FD_FILESIZE.0 | FD_ATTRIBUTES.0 | FD_UNICODE.0) as u32,
            dwFileAttributes: 0x80,
            nFileSizeLow: stat.cbSize as u32,
            nFileSizeHigh: (stat.cbSize >> 32) as u32,
            cFileName: filename,
            ..Default::default()
        }],
    };
    let data: IDataObject =
        unsafe { SHCreateDataObject(None, None, None) }.map_err(|e| e.to_string())?;
    // FILEGROUPDESCRIPTORW and its embedded descriptor are packed (no padding).
    let descriptor = unsafe {
        std::slice::from_raw_parts(
            (&desc as *const FILEGROUPDESCRIPTORW).cast::<u8>(),
            size_of::<FILEGROUPDESCRIPTORW>(),
        )
    };
    bytes(&data, register_format(CFSTR_FILEDESCRIPTORW)?, descriptor)?;
    let fmt = format(register_format(CFSTR_FILECONTENTS)?, 0, TYMED_ISTREAM);
    offer(
        &data,
        fmt,
        STGMEDIUM {
            tymed: fmt.tymed,
            u: STGMEDIUM_0 {
                pstm: ManuallyDrop::new(Some(stream)),
            },
            ..Default::default()
        },
    )?;
    bytes(&data, CF_DIB.0, &capture::clipboard_dib(image))?;
    Ok(data)
}

pub(super) fn drag(hwnd: HWND, image: &Image) -> Result<()> {
    let _ole = Ole::init()?;
    let data = data_object(image)?;
    unsafe { SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY) }.map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn virtual_drop_provides_png_stream_and_bitmap() {
        let _ole = Ole::init().unwrap();
        let data = data_object(&Image {
            width: 16,
            height: 8,
            pixels: [0, 0, 0, 255].repeat(128),
        })
        .unwrap();
        unsafe {
            for fmt in [
                format(
                    register_format(CFSTR_FILEDESCRIPTORW).unwrap(),
                    -1,
                    TYMED_HGLOBAL,
                ),
                format(CF_DIB.0, -1, TYMED_HGLOBAL),
            ] {
                let mut medium = data.GetData(&fmt).unwrap();
                assert!(!medium.u.hGlobal.is_invalid());
                ReleaseStgMedium(&mut medium);
            }
            let fmt = format(
                register_format(CFSTR_FILECONTENTS).unwrap(),
                0,
                TYMED_ISTREAM,
            );
            let mut medium = data.GetData(&fmt).unwrap();
            let stream = medium.u.pstm.as_ref().unwrap();
            let mut header = [0u8; 24];
            stream
                .Read(header.as_mut_ptr().cast(), 24, None)
                .ok()
                .unwrap();
            assert_eq!(&header[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(&header[16..], &[0, 0, 0, 16, 0, 0, 0, 8]);
            ReleaseStgMedium(&mut medium);
        }
    }

    #[test]
    #[ignore = "asks the local Windows shell folder drop target to copy one synthetic PNG"]
    fn shell_folder_accepts_virtual_file() {
        use windows::Win32::System::SystemServices::MK_LBUTTON;
        use windows::Win32::UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName};
        let _ole = Ole::init().unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join("desktop-tools-tests")
            .join(format!(
                "drop-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&dir).unwrap();
        let data = data_object(&Image {
            width: 24,
            height: 16,
            pixels: [35, 120, 15, 255].repeat(24 * 16),
        })
        .unwrap();
        unsafe {
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(dir.to_string_lossy().as_ref()), None)
                    .unwrap();
            let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
            let mut effect = DROPEFFECT_COPY;
            target
                .DragEnter(&data, MK_LBUTTON, POINTL::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            target
                .Drop(&data, Default::default(), POINTL::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
        }
        let file = std::fs::read_dir(&dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let data = std::fs::read(&file).unwrap();
        assert_eq!(&data[0..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&data[16..24], &[0, 0, 0, 24, 0, 0, 0, 16]);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
