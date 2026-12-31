use windows::{
    Win32::{Storage::FileSystem::*, System::Performance::*},
    core::{HSTRING, PCWSTR},
};
fn main() {
    unsafe {
        let drives = GetLogicalDrives();
        let mut query = Default::default();
        let ok = PdhOpenQueryW(PCWSTR::null(), 0, &mut query) == 0;
        let mut disks = vec![];
        for i in 0..26 {
            if drives & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i) as char;
            let root = HSTRING::from(format!("{letter}:\\"));
            if GetDriveTypeW(&root) != 3 {
                continue;
            }
            let (mut available, mut total) = (0, 0);
            if GetDiskFreeSpaceExW(&root, Some(&mut available), Some(&mut total), None).is_err()
                || total == 0
            {
                continue;
            }
            let mut label = [0u16; 256];
            let _ = GetVolumeInformationW(&root, Some(&mut label), None, None, None, None);
            let name = String::from_utf16_lossy(
                &label[..label.iter().position(|c| *c == 0).unwrap_or(256)],
            );
            let name = if name.is_empty() {
                "本地磁盘".into()
            } else {
                name
            };
            let mut counter = Default::default();
            let path = HSTRING::from(format!(r"\LogicalDisk({letter}:)\% Idle Time"));
            let registered = ok && PdhAddEnglishCounterW(query, &path, 0, &mut counter) == 0;
            disks.push((
                format!("{name} ({letter}:)"),
                available,
                total,
                registered.then_some(counter),
            ));
        }
        if ok {
            PdhCollectQueryData(query);
            std::thread::sleep(std::time::Duration::from_millis(450));
            PdhCollectQueryData(query);
        }
        let mut rows = vec![];
        let mut peak = None;
        for (name, free, total, counter) in disks {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            let activity = counter.and_then(|c| {
                if PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, None, &mut value) == 0
                    && value.CStatus <= 1
                {
                    Some((100. - value.Anonymous.doubleValue).clamp(0., 100.).round() as u32)
                } else {
                    None
                }
            });
            peak = peak.max(activity);
            let label = activity.map_or("—".into(), |a| format!("{a}%"));
            rows.push(serde_json::json!([
                name,
                format!("活动 {label} · {:.1} GB 可用", free as f64 / 1073741824.),
                (100. * (1. - free as f64 / total as f64)).round() as u32
            ]));
        }
        if ok {
            PdhCloseQuery(query);
        }
        let summary = peak.map_or("活动率不可用".into(), |n| format!("活动 {n}%"));
        if std::env::args().any(|s| s == "--snapshot") {
            println!(
                "{}",
                serde_json::json!({"percent":peak,"rows":rows,"summary":summary})
            );
        } else {
            println!("磁盘 {summary}");
        }
    }
}
