// md-medir-carga -- the formula of /proc/loadavg, measured on this machine.
//
// WHY: the load average of Linux is NOT 'the CPU usage': it is the average of
// (TASK_RUNNING + TASK_UNINTERRUPTIBLE) over 1, 5 and 15 minutes, divided by
// the number of CPUs.  A revision of the mobile claimed a number that did not
// match; this tool measures it instead of arguing about it.
//
// MEASURED (2026-12-06, the revision #2 of the mobile): the field 4 of
// /proc/loadavg IS the number of runnable entities, so the formula can be
// checked against the states of /proc/<pid>/stat without guessing.
//
// It reads /proc ONCE per sample and WITHOUT forking (a 'tr' per PID is what
// choked the phone: measured 2026-11-30).
//
// USE: md-medir-carga [samples] [seconds]      (default: 3 samples, 2 s)
//
// EXIT: always 0.  It is a meter, not a gate.

use std::fs;
use std::thread::sleep;
use std::time::Duration;

/// The states of the processes: (running, uninterruptible, the rest).
fn states() -> (u64, u64, u64) {
    let mut running = 0u64;
    let mut uninterruptible = 0u64;
    let mut others = 0u64;
    let Ok(entries) = fs::read_dir("/proc") else {
        return (0, 0, 0);
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(format!("/proc/{name}/stat")) else {
            continue;
        };
        // The name of the process is in parentheses and MAY carry spaces and
        // parentheses: the state is the first character after the LAST ')'.
        let Some(end) = text.rfind(')') else {
            continue;
        };
        match text[end + 1..].trim_start().chars().next() {
            Some('R') => running += 1,
            Some('D') => uninterruptible += 1,
            Some(_) => others += 1,
            None => {}
        }
    }
    (running, uninterruptible, others)
}

/// The number of CPUs that the KERNEL counts (the load average is divided by
/// this one, not by the affinity mask of the process): the online CPUs.
///
/// MEASURED (2026-12-13): std::thread::available_parallelism() respects the
/// cgroup and the affinity, so inside a container it said 1 where the kernel
/// was using 2, and the formula came out doubled.
fn nproc() -> u64 {
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        let n = text
            .lines()
            .filter(|l| l.starts_with("processor"))
            .count() as u64;
        if n > 0 {
            return n;
        }
    }
    std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let samples: u32 = args.first().and_then(|s| s.parse().ok()).unwrap_or(3);
    let seconds: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(2);
    let nproc = nproc();
    println!("nproc            : {nproc}");
    for i in 0..samples {
        let loadavg = fs::read_to_string("/proc/loadavg").unwrap_or_default();
        let fields: Vec<&str> = loadavg.split_whitespace().collect();
        let (r, d, otros) = states();
        let formula = (r + d) as f64 / nproc as f64;
        println!(
            "loadavg         : {}  field 4 (runnable): {}",
            fields.first().copied().unwrap_or("-"),
            fields.get(3).copied().unwrap_or("-")
        );
        println!("measured R={r}  D={d}  other={otros}  ->  (R+D)/nproc = {formula:.2}");
        println!(
            "   D as a share of (R+D): {:.1}%",
            100.0 * d as f64 / (r + d).max(1) as f64
        );
        if i + 1 < samples {
            println!();
            sleep(Duration::from_secs(seconds));
        }
    }
}
