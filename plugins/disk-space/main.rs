fn main() -> windows::core::Result<()> {
    let mut free = 0;
    unsafe {
        windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            windows::core::w!("C:\\"),
            Some(&mut free),
            None,
            None,
        )?
    };
    println!("C 盘可用 {:.1} GB", free as f64 / 1e9);
    Ok(())
}
