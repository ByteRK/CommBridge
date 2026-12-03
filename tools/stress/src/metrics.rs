//! Process-level sampling for the stress runs (Windows only; the harness is a
//! desktop load generator, not a product component).

#[derive(Debug, Clone, Copy)]
pub struct ProcessSample {
    pub working_set_mb: f64,
    pub private_mb: f64,
    pub handles: u32,
}

impl ProcessSample {
    pub fn csv_header() -> &'static str {
        "mem_mb,private_mb,handles"
    }

    pub fn csv_row(&self) -> String {
        format!(
            "{:.1},{:.1},{}",
            self.working_set_mb, self.private_mb, self.handles
        )
    }
}

#[cfg(windows)]
pub fn sample(pid: u32) -> Option<ProcessSample> {
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessHandleCount, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut counters: PROCESS_MEMORY_COUNTERS = zeroed();
        let counters_ok = GetProcessMemoryInfo(
            handle,
            &mut counters,
            size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ) != 0;
        let mut handles = 0_u32;
        let handles_ok = GetProcessHandleCount(handle, &mut handles) != 0;
        CloseHandle(handle);
        if !counters_ok || !handles_ok {
            return None;
        }
        Some(ProcessSample {
            working_set_mb: counters.WorkingSetSize as f64 / 1_048_576.0,
            private_mb: counters.PagefileUsage as f64 / 1_048_576.0,
            handles,
        })
    }
}

#[cfg(not(windows))]
pub fn sample(_pid: u32) -> Option<ProcessSample> {
    None
}
