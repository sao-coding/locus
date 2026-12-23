pub fn working_set_mb(pid: u32) -> f64 {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{ProcessStatus::*, Threading::*},
    };
    // SAFETY: the handle is checked and closed here; `c` is a zeroed out-struct of the size passed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        assert!(!h.is_null(), "cannot open process {pid}");
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(h, &mut c, c.cb);
        CloseHandle(h);
        c.WorkingSetSize as f64 / 1048576.0
    }
}

pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    // SAFETY: the handle is checked before use and closed here.
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let r = WaitForSingleObject(h, 0);
        CloseHandle(h);
        r == WAIT_TIMEOUT
    }
}

pub fn terminate(pid: u32) {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    // SAFETY: the handle is checked before use and closed here.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        assert!(!h.is_null(), "cannot open process {pid} for termination");
        TerminateProcess(h, 1);
        CloseHandle(h);
    }
}
