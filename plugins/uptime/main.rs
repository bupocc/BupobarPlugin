use windows::Win32::System::SystemInformation::*;
fn main() {
    let minutes = unsafe { GetTickCount64() } / 60000;
    println!("已运行 {} 小时 {} 分", minutes / 60, minutes % 60);
}
