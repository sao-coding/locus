/// `field` of `/proc/<pid>/status`; `None` once the process is gone.
fn proc_status(pid: u32, field: &str) -> Option<String> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find_map(|l| l.strip_prefix(field))?;
    Some(line.trim_start_matches(':').trim().to_string())
}

pub fn working_set_mb(pid: u32) -> f64 {
    let rss = proc_status(pid, "VmRSS").unwrap_or_else(|| panic!("cannot read process {pid}"));
    let kb = rss.trim_end_matches("kB").trim();
    kb.parse::<f64>().expect("VmRSS value") / 1024.0
}

pub fn alive(pid: u32) -> bool {
    // A zombie has ended; its parent has just not read the exit code yet.
    proc_status(pid, "State").is_some_and(|s| !s.starts_with('Z'))
}

pub fn terminate(pid: u32) {
    let ok = std::process::Command::new("kill")
        .args(["-9", &pid.to_string()])
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok, "cannot kill process {pid}");
}
