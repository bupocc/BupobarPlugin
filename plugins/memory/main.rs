#[path = "../processes.rs"]
mod processes;
use windows::Win32::System::SystemInformation::*;
fn main() -> windows::core::Result<()> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        GlobalMemoryStatusEx(&mut m)?;
    }
    if std::env::args().any(|s| s == "--snapshot") {
        let summary = format!(
            "{:.1} GB / {:.1} GB",
            (m.ullTotalPhys - m.ullAvailPhys) as f64 / 1073741824.,
            m.ullTotalPhys as f64 / 1073741824.
        );
        println!(
            "{}",
            serde_json::json!({"summary":summary,"percent":m.dwMemoryLoad,"rows":processes::ranking(None)})
        )
    } else {
        println!("内存占用 {}%", m.dwMemoryLoad)
    }
    Ok(())
}
