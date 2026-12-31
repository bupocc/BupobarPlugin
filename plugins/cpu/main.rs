#[path = "../processes.rs"]
mod processes;
use processes::*;
fn main() -> windows::core::Result<()> {
    let detail = std::env::args().any(|s| s == "--snapshot");
    let before = detail.then(|| processes(true));
    let (total, idle) = system()?;
    std::thread::sleep(std::time::Duration::from_millis(450));
    let (t, i) = system()?;
    let delta = t.saturating_sub(total).max(1);
    let percent = 100 * delta.saturating_sub(i.saturating_sub(idle)) / delta;
    if let Some(before) = before {
        let hours =
            unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 3600000;
        println!(
            "{}",
            serde_json::json!({"percent":percent,"summary":format!("正常运行时间 {}天 {}小时",hours/24,hours%24),"rows":ranking(Some((before,delta)))})
        );
    } else {
        println!("CPU {percent}%");
    }
    Ok(())
}
