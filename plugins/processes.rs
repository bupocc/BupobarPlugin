use serde_json::{Value, json};
use std::collections::HashMap;
use windows::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, ProcessStatus::*, Threading::*},
};
fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
#[allow(dead_code)]
pub fn system() -> windows::core::Result<(u64, u64)> {
    let (mut idle, mut kernel, mut user) = Default::default();
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user))?;
    }
    Ok((ticks(kernel) + ticks(user), ticks(idle)))
}
pub fn processes(cpu: bool) -> HashMap<u32, (String, u64)> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(list, &mut row);
        while next.is_ok() {
            let pid = row.th32ProcessID;
            if pid != std::process::id()
                && let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
            {
                let value = if cpu {
                    let (mut c, mut e, mut k, mut u) = Default::default();
                    GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u)
                        .ok()
                        .map(|_| ticks(k) + ticks(u))
                } else {
                    let mut m = PROCESS_MEMORY_COUNTERS::default();
                    K32GetProcessMemoryInfo(h, &mut m, size_of::<PROCESS_MEMORY_COUNTERS>() as u32)
                        .as_bool()
                        .then_some(m.WorkingSetSize as u64)
                };
                let _ = CloseHandle(h);
                if let Some(value) = value {
                    let name = String::from_utf16_lossy(
                        &row.szExeFile[..row.szExeFile.iter().position(|c| *c == 0).unwrap_or(260)],
                    );
                    out.insert(
                        pid,
                        (
                            name.trim_end_matches(".exe").chars().take(34).collect(),
                            value,
                        ),
                    );
                }
            }
            next = Process32NextW(list, &mut row);
        }
        let _ = CloseHandle(list);
    }
    out
}
type Sample = HashMap<u32, (String, u64)>;
pub fn ranking(cpu: Option<(Sample, u64)>) -> Vec<Value> {
    let mut totals: HashMap<String, (u64, u32)> = HashMap::new();
    for (pid, (name, value)) in processes(cpu.is_some()) {
        let current = if let Some((before, _)) = &cpu {
            let Some((_, prev)) = before.get(&pid) else {
                continue;
            };
            value.saturating_sub(*prev)
        } else {
            value
        };
        let t = totals.entry(name).or_insert((0, pid));
        t.0 += current;
    }
    let mut rows: Vec<_> = totals.into_iter().collect();
    rows.sort_by_key(|(_, (v, _))| std::cmp::Reverse(*v));
    rows.into_iter()
        .take(6)
        .map(|(name, (v, pid))| {
            let value = if let Some((_, total)) = &cpu {
                format!("{:.1}%", 100. * v as f64 / (*total).max(1) as f64)
            } else if v >= 1 << 30 {
                format!("{:.1} GB", v as f64 / 1073741824.)
            } else {
                format!("{} MB", v >> 20)
            };
            json!([name, value, pid])
        })
        .collect()
}
