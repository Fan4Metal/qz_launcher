//! Win32 helpers shared by the apps of this family: a message box that
//! needs no window, the parent console for the command line modes, the
//! shell's "open" and "show in folder", an HTTPS GET through WinHTTP and
//! SHA-256 through CNG.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// GPUI registers the display name for Windows toasts. Portable copies
/// have no installer to supply IconUri. Keep an installed icon if present.
pub fn portable_notification_icon(dir: &Path) -> windows_registry::Result<()> {
    let icon = dir.join("images").join("icon.png");
    if !icon.is_file() {
        return Ok(());
    }
    let key = windows_registry::CURRENT_USER.create(format!(
        r"Software\Classes\AppUserModelId\{}",
        crate::APP_USER_MODEL_ID
    ))?;
    if !key
        .get_string("IconUri")
        .is_ok_and(|s| Path::new(&s).is_file())
    {
        key.set_string("IconUri", icon.to_string_lossy())?;
    }
    Ok(())
}

/// A NUL-terminated UTF-16 string for the Win32 `W` functions.
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

/// Local wall clock, independent of the user's date and time format.
pub fn local_hms() -> [u16; 3] {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut time = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut time) };
    [time.wHour, time.wMinute, time.wSecond]
}

/// Show `text` in a system message box with an error icon, waiting until
/// it is closed. It needs no window of the app, so it works from any thread
/// and while the app is failing (the panic hook).
pub fn error_box(title: &str, text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    const MB_ICONERROR: u32 = 0x10;
    const MB_SETFOREGROUND: u32 = 0x10000;
    let (text, title) = (wide(text), wide(title));
    unsafe {
        MessageBoxW(
            0,
            text.as_ptr(),
            title.as_ptr(),
            MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// The release build is a GUI-subsystem program with no console of its own,
/// so text printed by the command line modes would be lost when started
/// from cmd or PowerShell. Attach to the parent's console in that case;
/// output already redirected (a pipe or a file) is left untouched.
pub fn attach_parent_console() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    if std::io::stdout().as_raw_handle().is_null() {
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// Runs `call` on a thread of its own with COM started, as the Shell wants
/// it. The Shell's calls take messages off the calling thread's queue while
/// they wait; on the main thread, inside a click, that ran GPUI's own tasks
/// (the caret's blinking) with the app already borrowed, and it panicked.
pub fn on_shell_thread(call: impl FnOnce() + Send + 'static) {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    std::thread::spawn(move || unsafe {
        let started = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        ) >= 0;
        call();
        if started {
            CoUninitialize();
        }
    });
}

/// Open `target` (a file, a folder or a URI) as Explorer would, without
/// waiting for it.
pub fn shell_open(target: impl AsRef<OsStr>) {
    let target = target.as_ref().to_os_string();
    on_shell_thread(move || shell_execute(&target));
}

fn shell_execute(target: &OsStr) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb = wide("open");
    let file = wide(target);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if result as isize <= 32 {
        log::error!(
            "cannot open {}: error {}",
            target.display(),
            result as isize
        );
    }
}

/// An Explorer window on the folder of `path` with `path` selected, without
/// waiting for it. `explorer /select` would leave the window behind the app's.
pub fn show_in_folder(path: &Path) {
    use windows_sys::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let path = path.to_path_buf();
    on_shell_thread(move || {
        let wpath = wide(&path);
        unsafe {
            let item = ILCreateFromPathW(wpath.as_ptr());
            if item.is_null() {
                shell_execute(path.parent().unwrap_or(&path).as_os_str());
                return;
            }
            SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
            ILFree(item);
        }
    });
}

/// Why a request failed.
#[derive(Clone, Debug, PartialEq)]
pub enum HttpError {
    /// WinHTTP's error code.
    WinHttp(u32),
    /// A bad address, or the receiver of the body stopped the transfer.
    Other(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let code = match self {
            HttpError::WinHttp(code) => code,
            HttpError::Other(e) => return f.write_str(e),
        };
        // In words; the system's message table lacks them.
        let words = match code {
            12002 => "the server did not answer in time",
            12007 => "the server name could not be resolved",
            12029 => "the connection to the server failed",
            12030 => "the connection to the server was cut off",
            12152 => "the server's answer is not valid",
            12037 | 12038 | 12045 | 12157 | 12169 | 12170 | 12175 => "the secure connection failed",
            _ => return write!(f, "WinHTTP error {code}"),
        };
        write!(f, "{words} (WinHTTP error {code})")
    }
}

impl From<String> for HttpError {
    fn from(e: String) -> Self {
        HttpError::Other(e)
    }
}

impl From<HttpError> for String {
    fn from(e: HttpError) -> Self {
        e.to_string()
    }
}

/// HTTPS GET of `url` (see [`https_stream`]), the body kept in memory and
/// refused past `limit` bytes. Returns the status code and the body.
pub fn https_get(url: &str, timeout_ms: i32, limit: usize) -> Result<(u32, Vec<u8>), HttpError> {
    let mut body = Vec::new();
    let status = https_stream(url, timeout_ms, |chunk, _| {
        body.extend_from_slice(chunk);
        if body.len() > limit {
            return Err(format!("the answer is larger than {limit} bytes"));
        }
        Ok(())
    })?;
    Ok((status, body))
}

/// `https://host/path` split into the host and the path.
fn split_url(url: &str) -> Result<(&str, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("not an https address: {url}"))?;
    Ok(match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    })
}

/// The User-Agent of every request.
pub fn agent() -> String {
    format!("QZ_Launcher/{}", env!("CARGO_PKG_VERSION"))
}

/// HTTPS GET of `url` through WinHTTP, which brings the system's TLS
/// (certificates from the Windows store, so HTTPS scanning by an
/// antivirus works), its proxy settings and redirects. Returns the status
/// code; the body, whatever the status, is handed to `body` piece by piece
/// with the length the server announced (0 when unknown), and an error from
/// `body` (a download cancelled) stops the transfer. Blocks, so call it off
/// the UI thread.
pub fn https_stream(
    url: &str,
    timeout_ms: i32,
    mut body: impl FnMut(&[u8], u64) -> Result<(), String>,
) -> Result<u32, HttpError> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    fn handle(h: *mut c_void) -> Result<Handle, HttpError> {
        if h.is_null() {
            Err(winhttp_error())
        } else {
            Ok(Handle(h))
        }
    }
    fn check(ok: windows_sys::core::BOOL) -> Result<(), HttpError> {
        if ok == 0 {
            Err(winhttp_error())
        } else {
            Ok(())
        }
    }

    let (host, path) = split_url(url)?;
    let (agent, host, path) = (wide(agent()), wide(host), wide(path));
    let verb = wide("GET");
    let t = timeout_ms;
    // Declared in this order, the handles close request first.
    unsafe {
        let session = handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, t, t, t, t))?;
        let connection = handle(WinHttpConnect(
            session.0,
            host.as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = handle(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        // Answers compressed, which WinHTTP unpacks itself: an answer sent
        // plain was seen to stall behind HTTPS scanning (metalamp).
        let unpack = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DECOMPRESSION,
            (&raw const unpack).cast(),
            size_of::<u32>() as u32,
        );
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut len,
            null_mut(),
        ))?;
        // The length, when the server gives it (a compressed answer may not).
        let mut length_buf = [0u16; 32];
        let mut length_len = (length_buf.len() * 2) as u32;
        let total = if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            null(),
            length_buf.as_mut_ptr().cast(),
            &mut length_len,
            null_mut(),
        ) != 0
        {
            String::from_utf16_lossy(&length_buf[..(length_len / 2) as usize])
                .trim()
                .parse()
                .unwrap_or(0)
        } else {
            0
        };
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0u32;
            check(WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut read,
            ))?;
            if read == 0 {
                break;
            }
            body(&buf[..read as usize], total)?;
        }
        Ok(status)
    }
}

/// SHA-256 through the system's CNG (bcrypt.dll), fed piece by piece.
pub struct Sha256(windows_sys::Win32::Security::Cryptography::BCRYPT_HASH_HANDLE);

// The hash object is used by one thread at a time.
unsafe impl Send for Sha256 {}

impl Sha256 {
    pub fn new() -> Result<Self, String> {
        use windows_sys::Win32::Security::Cryptography::{
            BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash,
        };
        let mut handle = std::ptr::null_mut();
        // The hash object is allocated by CNG (no buffer given); the
        // pseudo-handle of the algorithm needs no BCryptOpenAlgorithmProvider.
        let status = unsafe {
            BCryptCreateHash(
                BCRYPT_SHA256_ALG_HANDLE,
                &mut handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                0,
                0,
            )
        };
        if status < 0 || handle.is_null() {
            return Err(format!("BCryptCreateHash failed: {status:#x}"));
        }
        Ok(Self(handle))
    }

    pub fn update(&mut self, data: &[u8]) -> Result<(), String> {
        use windows_sys::Win32::Security::Cryptography::BCryptHashData;
        // In pieces that fit a u32, however large `data` is.
        for piece in data.chunks(u32::MAX as usize) {
            let status = unsafe { BCryptHashData(self.0, piece.as_ptr(), piece.len() as u32, 0) };
            if status < 0 {
                return Err(format!("BCryptHashData failed: {status:#x}"));
            }
        }
        Ok(())
    }

    pub fn finish(self) -> Result<[u8; 32], String> {
        use windows_sys::Win32::Security::Cryptography::BCryptFinishHash;
        let mut digest = [0u8; 32];
        let status = unsafe { BCryptFinishHash(self.0, digest.as_mut_ptr(), 32, 0) };
        if status < 0 {
            return Err(format!("BCryptFinishHash failed: {status:#x}"));
        }
        Ok(digest)
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Security::Cryptography::BCryptDestroyHash(self.0) };
    }
}

/// The digest in lower-case hex.
pub fn hex(digest: &[u8]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a process runs from `exe` (the game, before its files are
/// replaced). Checked by opening the file for writing: Windows refuses it
/// while the image is mapped. It must be `write`: `append` alone leaves
/// FILE_WRITE_DATA out, and Windows then opens a running program's file.
pub fn exe_in_use(exe: &Path) -> bool {
    exe.is_file()
        && std::fs::OpenOptions::new()
            .write(true)
            .open(exe)
            .is_err_and(|e| e.raw_os_error() == Some(32))
}

/// Shows the window of the program running from one of `exes`, restored if
/// minimized; false when there is none. Call it off the UI thread.
pub fn bring_to_front(exes: &[PathBuf]) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
    };

    fn program(pid: u32) -> Option<PathBuf> {
        let mut path = vec![0u16; 1024];
        let mut len = path.len() as u32;
        let ok = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
            CloseHandle(process);
            ok
        };
        (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..len as usize])))
    }

    struct Search {
        exes: Vec<PathBuf>,
        found: HWND,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> windows_sys::core::BOOL {
        let search = unsafe { &mut *(search as *mut Search) };
        let mut pid = 0;
        unsafe {
            if IsWindowVisible(window) == 0 || !GetWindow(window, GW_OWNER).is_null() {
                return 1;
            }
            GetWindowThreadProcessId(window, &mut pid);
        }
        let ours = program(pid)
            .and_then(|exe| exe.canonicalize().ok())
            .is_some_and(|exe| search.exes.contains(&exe));
        if ours {
            search.found = window;
        }
        // Zero ends the search.
        !ours as i32
    }

    let mut search = Search {
        exes: exes.iter().filter_map(|e| e.canonicalize().ok()).collect(),
        found: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(each), &raw mut search as LPARAM);
        if search.found.is_null() {
            return false;
        }
        if IsIconic(search.found) != 0 {
            ShowWindowAsync(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found);
    }
    true
}

/// The last error of a WinHTTP call.
fn winhttp_error() -> HttpError {
    HttpError::WinHttp(unsafe { windows_sys::Win32::Foundation::GetLastError() })
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha256_of_known_texts() {
        let empty = super::Sha256::new().unwrap().finish().unwrap();
        assert_eq!(
            super::hex(&empty),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // Fed in pieces, as a download is.
        let mut hash = super::Sha256::new().unwrap();
        hash.update(b"a").unwrap();
        hash.update(b"bc").unwrap();
        assert_eq!(
            super::hex(&hash.finish().unwrap()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_running_program_is_in_use() {
        let exe = std::env::current_exe().unwrap();
        assert!(super::exe_in_use(&exe));
        let copy = std::env::temp_dir().join(format!("qz_launcher_use_{}", std::process::id()));
        std::fs::write(&copy, b"not running").unwrap();
        assert!(!super::exe_in_use(&copy));
        assert_eq!(std::fs::read(&copy).unwrap(), b"not running");
        let _ = std::fs::remove_file(&copy);
    }

    #[test]
    fn splits_urls() {
        assert_eq!(
            super::split_url("https://example.com/a/b?c=1").unwrap(),
            ("example.com", "/a/b?c=1")
        );
        assert_eq!(
            super::split_url("https://example.com").unwrap(),
            ("example.com", "/")
        );
        assert!(super::split_url("http://example.com/").is_err());
    }
}
