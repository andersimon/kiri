//! Shared cancellation state for one native agent worker: the active WinHTTP request and the active
//! child process tree. Stopping closes the request handle and terminates the job immediately.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
struct ActiveProcess {
    /// Windows job object handle as an integer, or zero when no job could be created.
    job: usize,
    pid: u32,
}

#[derive(Default)]
pub struct Cancel {
    stopped: AtomicBool,
    request: Mutex<Option<usize>>,
    process: Mutex<Option<ActiveProcess>>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.stopped.store(false, Ordering::SeqCst);
    }

    /// Aborts whatever is in flight right now. Safe to call from any thread and more than once.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let request = self.request.lock().unwrap_or_else(|broken| broken.into_inner()).take();
        if let Some(handle) = request {
            close_winhttp(handle);
        }
        let process = *self.process.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(process) = process {
            terminate_tree(process);
        }
    }

    /// Registers the active WinHTTP request handle. On error the handle is already closed.
    pub fn register_request(&self, handle: usize) -> Result<RequestGuard<'_>, ()> {
        let mut slot = self.request.lock().unwrap_or_else(|broken| broken.into_inner());
        if self.stopped.load(Ordering::SeqCst) {
            drop(slot);
            close_winhttp(handle);
            return Err(());
        }
        *slot = Some(handle);
        Ok(RequestGuard { cancel: self, handle })
    }

    /// Registers the active child process and its job object. On error the caller still owns both.
    pub fn register_process(&self, pid: u32, job: usize) -> Result<ProcessGuard<'_>, ()> {
        let mut slot = self.process.lock().unwrap_or_else(|broken| broken.into_inner());
        if self.stopped.load(Ordering::SeqCst) {
            return Err(());
        }
        *slot = Some(ActiveProcess { job, pid });
        Ok(ProcessGuard { cancel: self, pid, job })
    }

    #[cfg(test)]
    pub fn has_active_request(&self) -> bool {
        self.request.lock().unwrap_or_else(|broken| broken.into_inner()).is_some()
    }

    #[cfg(test)]
    pub fn has_active_process(&self) -> bool {
        self.process.lock().unwrap_or_else(|broken| broken.into_inner()).is_some()
    }
}

pub struct RequestGuard<'a> {
    cancel: &'a Cancel,
    handle: usize,
}

impl Drop for RequestGuard<'_> {
    fn drop(&mut self) {
        let close = {
            let mut slot = self.cancel.request.lock().unwrap_or_else(|broken| broken.into_inner());
            if *slot == Some(self.handle) {
                *slot = None;
                true
            } else {
                false
            }
        };
        if close {
            close_winhttp(self.handle);
        }
    }
}

pub struct ProcessGuard<'a> {
    cancel: &'a Cancel,
    pid: u32,
    job: usize,
}

impl Drop for ProcessGuard<'_> {
    fn drop(&mut self) {
        let close = {
            let mut slot = self.cancel.process.lock().unwrap_or_else(|broken| broken.into_inner());
            if slot.is_some_and(|active| active.pid == self.pid) {
                *slot = None;
                true
            } else {
                false
            }
        };
        if close && self.job != 0 {
            close_handle(self.job);
        }
    }
}

fn close_winhttp(handle: usize) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle;
        // SAFETY: the handle was opened by this request and is closed at most once.
        unsafe { WinHttpCloseHandle(handle as *mut c_void) };
    }
    #[cfg(not(windows))]
    let _ = handle;
}

fn close_handle(handle: usize) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        // SAFETY: the job handle was created by this worker and is closed at most once.
        unsafe { CloseHandle(handle as *mut c_void) };
    }
    #[cfg(not(windows))]
    let _ = handle;
}

fn terminate_tree(process: ActiveProcess) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        let mut handled = false;
        if process.job != 0 {
            // SAFETY: the job handle is valid while the process guard is alive.
            handled = unsafe { TerminateJobObject(process.job as *mut c_void, 1) } != 0;
        }
        if !handled && process.pid != 0 {
            let _ = std::process::Command::new("taskkill")
                .args(["/T", "/F", "/PID", &process.pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("kill").args(["-9", &process.pid.to_string()]).status();
    }
}
