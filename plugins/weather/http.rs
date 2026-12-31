//! 直接用系统 WinHTTP：`windows` crate 的 WinHTTP 绑定版本间签名有差异，
//! 这里自己声明外部函数，行为固定、也少一层 Result 包装。

use std::ffi::c_void;

use std::ptr;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpConnect(
        session: *mut c_void,
        server: *const u16,
        port: u16,
        reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        connect: *mut c_void,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept_types: *const *const u16,
        flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetTimeouts(
        request: *mut c_void,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpSendRequest(
        request: *mut c_void,
        headers: *const u16,
        headers_len: u32,
        optional: *mut c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: *mut c_void,
        level: u32,
        name: *const u16,
        buffer: *mut c_void,
        length: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(request: *mut c_void, available: *mut u32) -> i32;
    fn WinHttpReadData(
        request: *mut c_void,
        buffer: *mut c_void,
        bytes: u32,
        read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
}

/// 自动代理：优先用系统设置（`WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY`）。
const ACCESS_AUTOMATIC_PROXY: u32 = 4;
/// `WINHTTP_FLAG_SECURE`：走 TLS。
const FLAG_SECURE: u32 = 0x0080_0000;
const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
const WIDE_NUL: [u16; 1] = [0];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 打开请求句柄；关闭句柄用 [`Handle`] 的 `Drop` 兜底。
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub(crate) fn get(url: &str) -> Result<String, String> {
    let (host, path) = split_url(url)?;
    let agent = wide("BupoBar/0.1 (+https://github.com/bupocc/bupobar)");
    let verb = wide("GET");
    let target = wide(&path);
    let host_wide = wide(&host);
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            ACCESS_AUTOMATIC_PROXY,
            WIDE_NUL.as_ptr(),
            WIDE_NUL.as_ptr(),
            0,
        ));
        if session.0.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let connect = Handle(WinHttpConnect(
            session.0,
            host_wide.as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ));
        if connect.0.is_null() {
            return Err(format!("WinHttpConnect failed for {host}"));
        }
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        // 5 / 8 / 8 / 12 秒：够慢网，又不至于让后台线程挂太久。
        let _ = WinHttpSetTimeouts(request.0, 5_000, 8_000, 8_000, 12_000);
        if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) == 0 {
            return Err(format!("WinHttpSendRequest failed for {host}"));
        }
        if WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0 {
            return Err(format!("WinHttpReceiveResponse failed for {host}"));
        }
        let mut status = 0u32;
        let mut length = 4u32;
        if WinHttpQueryHeaders(
            request.0,
            19 | 0x2000_0000,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            ptr::null_mut(),
        ) == 0
            || !(200..300).contains(&status)
        {
            return Err(format!("HTTP {status}"));
        }
        let mut body: Vec<u8> = Vec::new();
        loop {
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return Err("WinHttpQueryDataAvailable failed".to_string());
            }
            if available == 0 {
                break;
            }
            if available as usize > 1_048_576usize.saturating_sub(body.len()) {
                return Err("response too large".to_string());
            }
            let mut chunk = vec![0u8; available as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast::<c_void>(),
                available,
                &mut read,
            ) == 0
            {
                return Err("WinHttpReadData failed".to_string());
            }
            if read == 0 {
                break;
            }
            chunk.truncate(read as usize);
            body.extend_from_slice(&chunk);
            if body.len() > 1_048_576 {
                return Err("response too large".to_string());
            }
        }
        String::from_utf8(body).map_err(|err| format!("response not utf-8: {err}"))
    }
}

/// 只接受 `https://host/path?query` 形式；其余交给调用方报错。
fn split_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("unsupported url: {url}"))?;
    let (host, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if host.is_empty() {
        return Err(format!("missing host in {url}"));
    }
    Ok((host.to_string(), path.to_string()))
}
