use windows::Win32::System::SystemInformation::*;
fn progress(year: u16, month: u16, day: u16) -> (u32, u32) {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let total: u32 = months.iter().sum();
    let elapsed = months[..month as usize - 1].iter().sum::<u32>() + u32::from(day);
    (elapsed * 100 / total, total - elapsed)
}
fn main() {
    let t = unsafe { GetLocalTime() };
    let (percent, remaining) = progress(t.wYear, t.wMonth, t.wDay);
    println!("今年 {percent}% · 还剩 {remaining} 天");
}
#[test]
fn leap_boundary() {
    assert_eq!(progress(2000, 2, 29), (16, 306));
    assert_eq!(progress(2100, 1, 1), (0, 364));
    assert_eq!(progress(2026, 12, 31), (100, 0));
}
