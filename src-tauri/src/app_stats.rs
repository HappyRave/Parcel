use std::collections::{HashMap, HashSet};
use std::time::Instant;

use serde::Serialize;
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation,
};
use windows_sys::Win32::Foundation::{STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING};

/// Parcel's CPU and memory across the desktop app, WebView2, and `parcel-service`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStats {
    /// Share of the whole machine, 0–100 (100 = every core busy).
    pub cpu: f32,
    /// Working set of Parcel's own process and non-WebView2/non-service children.
    pub app_bytes: u64,
    /// Working set of the WebView2 processes drawing the windows.
    pub view_bytes: u64,
    /// Working set of `parcel-service.exe` and its descendants.
    pub service_bytes: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Proc {
    pub(crate) pid: u32,
    pub(crate) parent: Option<u32>,
    pub(crate) create_time: i64,
    pub(crate) name: String,
    pub(crate) cpu_100ns: u64,
    pub(crate) bytes: u64,
}

#[repr(C)]
struct SystemProcessInformationHeader {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UNICODE_STRING,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
}

/// Samples [`AppStats`] from a single `NtQuerySystemInformation` snapshot so `LocalSystem`
/// services (`parcel-service.exe`) are visible without elevation.
pub struct ProcessMonitor {
    root: u32,
    cores: f32,
    buf: Vec<u64>,
    prev_at: Option<Instant>,
    prev_cpu: HashMap<(u32, i64), u64>,
}

impl ProcessMonitor {
    /// Creates a monitor rooted at `root` (the Tauri process PID).
    #[must_use]
    pub fn new(root: u32) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        #[allow(clippy::cast_precision_loss)]
        let cores = cores as f32;
        Self {
            root,
            cores,
            buf: vec![0; 32_768],
            prev_at: None,
            prev_cpu: HashMap::new(),
        }
    }

    /// Snapshots Windows processes and computes CPU % since the prior call (0 on first call).
    ///
    /// # Errors
    /// When `NtQuerySystemInformation` fails.
    pub fn sample(&mut self) -> Result<AppStats, String> {
        let procs = snapshot(&mut self.buf)?;
        let now = Instant::now();
        #[allow(clippy::cast_precision_loss)]
        let dt_100ns = self.prev_at.map_or(0.0, |t| {
            now.saturating_duration_since(t).as_nanos() as f64 / 100.0
        });
        let (stats, next_cpu) = summarize(&procs, self.root, &self.prev_cpu, dt_100ns, self.cores);
        self.prev_at = Some(now);
        self.prev_cpu = next_cpu;
        Ok(stats)
    }
}

fn snapshot(buf: &mut Vec<u64>) -> Result<Vec<Proc>, String> {
    if buf.is_empty() {
        buf.resize(32_768, 0);
    }
    let mut used = 0usize;
    for _ in 0..8 {
        let byte_len = u32::try_from(buf.len() * size_of::<u64>()).unwrap_or(u32::MAX);
        let mut returned = 0u32;
        // SAFETY: `buf` is 8-byte aligned and writable for `byte_len` bytes; `returned` is a valid out-pointer.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                buf.as_mut_ptr().cast(),
                byte_len,
                &raw mut returned,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            let needed_bytes = (returned as usize)
                .max(buf.len().saturating_mul(size_of::<u64>() * 2))
                .saturating_add(65_536);
            buf.resize(needed_bytes.div_ceil(size_of::<u64>()), 0);
            continue;
        }
        if status < 0 {
            return Err(format!(
                "cannot read processes: 0x{:08x}",
                status.cast_unsigned()
            ));
        }
        used = (returned as usize).min(buf.len() * size_of::<u64>());
        break;
    }
    if used == 0 {
        return Err("cannot read processes: buffer too small".to_owned());
    }

    let base = buf.as_ptr().cast::<u8>();
    let base_addr = base as usize;
    let end_addr = base_addr + used;
    let mut offset = 0usize;
    let mut procs = Vec::with_capacity(256);

    while offset.saturating_add(size_of::<SystemProcessInformationHeader>()) <= used {
        // SAFETY: Checked above that `[offset .. offset + size_of::<SystemProcessInformationHeader>()]` is inside `buf[..used]`.
        let info = unsafe {
            base.add(offset)
                .cast::<SystemProcessInformationHeader>()
                .read_unaligned()
        };
        if let Ok(pid) = u32::try_from(info.unique_process_id) {
            let parent = u32::try_from(info.inherited_from_unique_process_id)
                .ok()
                .filter(|&ppid| ppid != 0);
            let name = read_unicode_name(&info.image_name, base_addr, end_addr);
            let cpu_100ns = info
                .user_time
                .max(0)
                .cast_unsigned()
                .saturating_add(info.kernel_time.max(0).cast_unsigned());
            procs.push(Proc {
                pid,
                parent,
                create_time: info.create_time,
                name,
                cpu_100ns,
                bytes: info.working_set_size as u64,
            });
        }
        if info.next_entry_offset == 0 {
            break;
        }
        let step = info.next_entry_offset as usize;
        if offset.saturating_add(step) >= used {
            break;
        }
        offset += step;
    }

    Ok(procs)
}

fn read_unicode_name(name: &UNICODE_STRING, base_addr: usize, end_addr: usize) -> String {
    let char_count = usize::from(name.Length) / 2;
    let ptr_addr = name.Buffer as usize;
    if name.Buffer.is_null()
        || char_count == 0
        || !ptr_addr.is_multiple_of(align_of::<u16>())
        || ptr_addr < base_addr
        || ptr_addr.saturating_add(char_count * 2) > end_addr
    {
        return String::new();
    }
    // SAFETY: Verified non-null, aligned to `u16`, and strictly inside the populated `buf[..used]` snapshot.
    let slice = unsafe { std::slice::from_raw_parts(name.Buffer.cast_const(), char_count) };
    String::from_utf16_lossy(slice)
}

pub(crate) fn summarize(
    procs: &[Proc],
    root: u32,
    prev_cpu: &HashMap<(u32, i64), u64>,
    dt_100ns: f64,
    cores: f32,
) -> (AppStats, HashMap<(u32, i64), u64>) {
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in procs {
        if let Some(parent) = p.parent.filter(|&parent| parent != 0 && parent != p.pid) {
            children.entry(parent).or_default().push(p);
        }
    }

    let mut stats = AppStats::default();
    let mut seen = HashSet::new();
    let mut visited: Vec<&Proc> = Vec::new();
    let mut todo: Vec<&Proc> = procs.iter().filter(|p| p.pid == root).collect();

    while let Some(p) = todo.pop() {
        if !seen.insert(p.pid) {
            continue;
        }
        visited.push(p);
        if p.pid == root {
            stats.app_bytes += p.bytes;
        } else if p.name.eq_ignore_ascii_case("msedgewebview2.exe") {
            stats.view_bytes += p.bytes;
        } else if p.name.eq_ignore_ascii_case("parcel-service.exe") {
            stats.service_bytes += p.bytes;
        } else {
            stats.app_bytes += p.bytes;
        }
        if let Some(kids) = children.get(&p.pid) {
            for &kid in kids {
                if kid.create_time >= p.create_time {
                    todo.push(kid);
                }
            }
        }
    }

    for start in procs {
        if start.name.eq_ignore_ascii_case("parcel-service.exe") && !seen.contains(&start.pid) {
            todo.push(start);
            while let Some(p) = todo.pop() {
                if !seen.insert(p.pid) {
                    continue;
                }
                visited.push(p);
                stats.service_bytes += p.bytes;
                if let Some(kids) = children.get(&p.pid) {
                    for &kid in kids {
                        if kid.create_time >= p.create_time {
                            todo.push(kid);
                        }
                    }
                }
            }
        }
    }

    let mut next_cpu = HashMap::with_capacity(visited.len());
    let mut delta_100ns = 0u64;
    for p in visited {
        let key = (p.pid, p.create_time);
        next_cpu.insert(key, p.cpu_100ns);
        if dt_100ns > 0.0
            && let Some(&prev) = prev_cpu.get(&key)
        {
            delta_100ns = delta_100ns.saturating_add(p.cpu_100ns.saturating_sub(prev));
        }
    }
    if dt_100ns > 0.0 {
        #[allow(clippy::cast_precision_loss)]
        let pct = (delta_100ns as f64 / (dt_100ns * f64::from(cores.max(1.0)))) * 100.0;
        #[allow(clippy::cast_possible_truncation)]
        {
            stats.cpu = pct.clamp(0.0, 100.0) as f32;
        }
    }

    (stats, next_cpu)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(
        pid: u32,
        parent: Option<u32>,
        create_time: i64,
        name: &str,
        cpu_100ns: u64,
        bytes: u64,
    ) -> Proc {
        Proc {
            pid,
            parent,
            create_time,
            name: name.into(),
            cpu_100ns,
            bytes,
        }
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn system_process_information_offsets_match_windows_abi() {
        use std::mem::offset_of;
        assert_eq!(offset_of!(SystemProcessInformationHeader, create_time), 32);
        assert_eq!(offset_of!(SystemProcessInformationHeader, user_time), 40);
        assert_eq!(offset_of!(SystemProcessInformationHeader, kernel_time), 48);
        assert_eq!(offset_of!(SystemProcessInformationHeader, image_name), 56);
        assert_eq!(
            offset_of!(SystemProcessInformationHeader, unique_process_id),
            80
        );
        assert_eq!(
            offset_of!(
                SystemProcessInformationHeader,
                inherited_from_unique_process_id
            ),
            88
        );
        assert_eq!(
            offset_of!(SystemProcessInformationHeader, working_set_size),
            144
        );
    }

    #[test]
    fn sums_app_view_and_service_trees() {
        let procs = [
            p(1, None, 10, "explorer.exe", 500, 9_000),
            p(10, Some(1), 100, "parcel.exe", 100, 100),
            p(11, Some(10), 110, "msedgewebview2.exe", 200, 200),
            p(12, Some(11), 120, "msedgewebview2.exe", 50, 50),
            p(20, Some(1), 10, "msedgewebview2.exe", 9_999, 9_999),
            p(30, Some(4), 50, "parcel-service.exe", 300, 400),
            p(31, Some(30), 60, "conhost.exe", 20, 40),
        ];
        let (stats, _) = summarize(&procs, 10, &HashMap::new(), 0.0, 4.0);
        assert_eq!(stats.cpu, 0.0);
        assert_eq!(
            (stats.app_bytes, stats.view_bytes, stats.service_bytes),
            (100, 250, 440)
        );
    }

    #[test]
    fn computes_cpu_share_from_deltas_and_ignores_new_or_reused_pids() {
        let dt = 10_000_000.0; // 1 s in 100 ns units
        let prev_procs = [
            p(10, Some(1), 100, "parcel.exe", 1_000_000, 100),
            p(11, Some(10), 110, "msedgewebview2.exe", 2_000_000, 200),
            p(30, Some(4), 50, "parcel-service.exe", 3_000_000, 400),
        ];
        let (first, prev_cpu) = summarize(&prev_procs, 10, &HashMap::new(), 0.0, 4.0);
        assert_eq!(first.cpu, 0.0);

        let next_procs = [
            p(10, Some(1), 100, "parcel.exe", 3_000_000, 100), // +2_000_000
            p(11, Some(10), 200, "msedgewebview2.exe", 9_000_000, 200), // reused pid: ignored
            p(12, Some(10), 210, "msedgewebview2.exe", 5_000_000, 50), // brand new: ignored
            p(30, Some(4), 50, "parcel-service.exe", 9_000_000, 400), // +6_000_000
        ];
        // Total valid delta = 8_000_000 across 4 cores over 10_000_000 -> 20%.
        let (second, _) = summarize(&next_procs, 10, &prev_cpu, dt, 4.0);
        assert!((second.cpu - 20.0).abs() < 1e-4, "{}", second.cpu);
    }

    #[test]
    fn survives_pid_loops_self_parent_missing_root_and_clamps_cpu() {
        let prev = HashMap::from([((5, 10), 0)]);
        let procs = [
            p(5, Some(5), 10, "parcel.exe", 900_000_000, 1),
            p(9, Some(5), 10, "helper.exe", 10, 2),
        ];
        let (clamped, _) = summarize(&procs, 5, &prev, 1_000_000.0, 8.0);
        assert_eq!(clamped.cpu, 100.0);
        assert_eq!(clamped.app_bytes, 3);

        // A child created earlier than its nominal parent comes from a reused PID and is skipped.
        let reused = [
            p(5, Some(9), 100, "parcel.exe", 10, 10),
            p(9, Some(5), 50, "unrelated.exe", 10, 99),
        ];
        let (s, _) = summarize(&reused, 5, &HashMap::new(), 0.0, 1.0);
        assert_eq!(s.app_bytes, 10);

        let (missing, _) = summarize(&reused, 999, &HashMap::new(), 0.0, 8.0);
        assert_eq!(missing, AppStats::default());
    }

    #[test]
    fn samples_this_process_and_a_child() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = std::process::id();
        let child_pid = child.id();

        let mut buf = Vec::new();
        let procs = snapshot(&mut buf).unwrap();
        let child_proc = procs
            .iter()
            .find(|p| p.pid == child_pid)
            .expect("child in snapshot");
        assert_eq!(child_proc.parent, Some(pid));
        assert!(child_proc.bytes > 0);

        let mut monitor = ProcessMonitor::new(pid);
        let first = monitor.sample().unwrap();
        assert!(first.app_bytes > 0, "{first:?}");
        assert_eq!(first.cpu, 0.0);

        std::thread::sleep(std::time::Duration::from_millis(200));
        let second = monitor.sample().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();

        assert!(second.app_bytes > 0, "{second:?}");
        assert!((0.0..=100.0).contains(&second.cpu), "{second:?}");
    }
}
