use windows::Win32::System::SystemInformation::*;
fn main() -> windows::core::Result<()> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status)? };
    println!("内存占用 {}%", status.dwMemoryLoad);
    Ok(())
}
