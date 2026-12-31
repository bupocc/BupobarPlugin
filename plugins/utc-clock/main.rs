use windows::Win32::System::SystemInformation::*;
fn main() {
    let t = unsafe { GetSystemTime() };
    println!("UTC {:02}:{:02}", t.wHour, t.wMinute);
}
