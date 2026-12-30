//! One window per copy of the launcher: a second start brings the window
//! already open forward and exits.
//!
//! The first start owns a named mutex until its process ends. The name comes
//! from the path of the exe, so the installed copy, a portable one and a
//! development build do not take each other's place.

use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// How long a second start waits for the window of the first one, which may
/// be starting too, or for the first one to end: its process outlives its
/// window by a second or two.
const WAIT: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(50);

/// The same for every start of this exe in this session.
fn name() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut hasher = std::hash::DefaultHasher::new();
    exe.to_string_lossy().to_lowercase().hash(&mut hasher);
    format!("Local\\qz_launcher.{:016x}", hasher.finish())
}

/// The mutex `name`, unless another start has it.
fn own(name: &str) -> Option<HANDLE> {
    let name = crate::win::wide(name);
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let error = unsafe { GetLastError() };
    if mutex.is_null() {
        // Refused: it belongs to a copy run as administrator.
        log::warn!("CreateMutexW: error {error}");
        return None;
    }
    if error == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(mutex) };
        return None;
    }
    Some(mutex)
}

/// Whether the launcher already runs from this exe; its window is then in
/// front, and this process has nothing more to do. Otherwise this process is
/// the first one and stays so until it ends.
pub fn runs_already() -> bool {
    let name = name();
    let exe: Vec<_> = std::env::current_exe().into_iter().collect();
    let deadline = Instant::now() + WAIT;
    loop {
        // The handle is left open: Windows closes it with the process.
        if own(&name).is_some() {
            return false;
        }
        if crate::win::bring_to_front(&exe) {
            return true;
        }
        if Instant::now() >= deadline {
            // Better a second window than none.
            log::warn!("the launcher is running, but its window was not found");
            return false;
        }
        std::thread::sleep(STEP);
    }
}

#[cfg(test)]
mod tests {
    use super::{CloseHandle, own};

    #[test]
    fn a_name_has_one_owner_until_it_ends() {
        let name = format!("Local\\qz_launcher.test.{}", std::process::id());
        let first = own(&name).unwrap();
        assert!(own(&name).is_none());
        // The failed try has not taken a share of it.
        unsafe { CloseHandle(first) };
        let next = own(&name).unwrap();
        unsafe { CloseHandle(next) };
    }
}
