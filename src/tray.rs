//! The icon in the notification area, with `Prefs::close_to_tray` (the
//! window's close button puts it there instead of ending the program) or
//! `Prefs::tray_only` (no button on the taskbar at all).
//!
//! A window in the tray is minimized, not hidden: the Restart Manager of an
//! installer, a second start (`win::bring_to_front`) and GPUI's `activate`
//! find it as any other. It leaves the taskbar through `ITaskbarList` and
//! Alt+Tab as a tool window.
//!
//! The work is done in the window's procedure, put before GPUI's, on
//! messages posted to it: Windows' calls and the menu may let other messages
//! in, which must not find the app borrowed (`architecture.md`, "GPUI traps").

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NIN_SELECT,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::win::wide;

/// The events of the icon.
const WM_ICON: u32 = WM_APP + 0x51;
/// The settings have changed.
const WM_FOLLOW: u32 = WM_APP + 0x52;
const WM_HIDE: u32 = WM_APP + 0x53;
const WM_SHOW: u32 = WM_APP + 0x54;
/// The user's click on the close button is over.
const WM_CLICKED: u32 = WM_APP + 0x55;
/// The icon chosen with the keyboard (`NIN_SELECT | NINF_KEY`).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

/// Chosen in the icon's menu; to show the window needs nothing of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Play,
    Exit,
}

/// The lines of the menu, from 1: 0 is a menu closed without a choice.
const SHOW: usize = 1;
const PLAY: usize = 2;
const EXIT: usize = 3;

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// GPUI's window procedure.
static NEXT: AtomicIsize = AtomicIsize::new(0);
static COMMANDS: OnceLock<smol::channel::Sender<Command>> = OnceLock::new();
/// `TaskbarCreated`: Explorer has started again, without the icon.
static EXPLORER: AtomicU32 = AtomicU32::new(0);

static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
static TRAY_ONLY: AtomicBool = AtomicBool::new(false);
/// The icon is there. Without it nothing would bring the window back, so
/// the window then stays on the taskbar.
static ICON: AtomicBool = AtomicBool::new(false);
static IN_TRAY: AtomicBool = AtomicBool::new(false);
/// `WM_CLOSE` comes from the user, not from an installer or `taskkill`.
static BY_USER: AtomicBool = AtomicBool::new(false);

/// Begins to listen to the window's messages; the icon comes with
/// [`set_mode`].
pub fn attach(window: &gpui_kit::Window) -> smol::channel::Receiver<Command> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let (tx, rx) = smol::channel::unbounded();
    let handle = HasWindowHandle::window_handle(window).map(|h| h.as_raw());
    let Ok(RawWindowHandle::Win32(handle)) = handle else {
        log::error!("the window has no handle: no tray");
        return rx;
    };
    if COMMANDS.set(tx).is_err() {
        return rx;
    }
    let hwnd = handle.hwnd.get();
    WINDOW.store(hwnd, Relaxed);
    unsafe {
        let created = wide("TaskbarCreated");
        EXPLORER.store(RegisterWindowMessageW(created.as_ptr()), Relaxed);
        NEXT.store(GetWindowLongPtrW(hwnd as HWND, GWLP_WNDPROC), Relaxed);
        SetWindowLongPtrW(
            hwnd as HWND,
            GWLP_WNDPROC,
            window_proc as *const () as isize,
        );
    }
    rx
}

fn post(message: u32) {
    let window = WINDOW.load(Relaxed);
    if window != 0 {
        unsafe { PostMessageW(window as HWND, message, 0, 0) };
    }
}

pub fn set_mode(close_to_tray: bool, tray_only: bool) {
    CLOSE_TO_TRAY.store(close_to_tray, Relaxed);
    TRAY_ONLY.store(tray_only, Relaxed);
    post(WM_FOLLOW);
}

/// Whether the close being asked about is one that goes to the tray.
pub fn takes_close() -> bool {
    BY_USER.load(Relaxed) && CLOSE_TO_TRAY.load(Relaxed) && ICON.load(Relaxed)
}

pub fn hide() {
    post(WM_HIDE);
}

/// Brings the window to the front, from the tray or the taskbar.
pub fn show() {
    post(WM_SHOW);
}

/// Whether the window is minimized and will be maximized when it is back:
/// GPUI tells a minimized window from a maximized one, but not this.
pub fn returns_maximized() -> bool {
    let window = WINDOW.load(Relaxed) as HWND;
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe {
        !window.is_null()
            && IsIconic(window) != 0
            && GetWindowPlacement(window, &mut placement) != 0
            && placement.flags & WPF_RESTORETOMAXIMIZED != 0
    }
}

/// Takes the icon away as the program ends; left, it would stay until the
/// pointer passes over it.
pub fn remove() {
    let window = WINDOW.swap(0, Relaxed);
    if ICON.swap(false, Relaxed) {
        // Not on this thread, which has the app borrowed.
        let _ = std::thread::spawn(move || notify(window as HWND, NIM_DELETE)).join();
    }
}

fn notify(window: HWND, action: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    };
    if action == NIM_ADD {
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_ICON;
        data.hIcon = icon();
        let tip = wide(crate::FULL_NAME);
        data.szTip[..tip.len()].copy_from_slice(&tip);
    }
    if unsafe { Shell_NotifyIconW(action, &data) } == 0 {
        return false;
    }
    if action == NIM_ADD {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) };
    }
    true
}

/// The exe's icon (resource 1) in the size of the notification area.
fn icon() -> HICON {
    static LOADED: OnceLock<isize> = OnceLock::new();
    *LOADED.get_or_init(|| unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_DEFAULTCOLOR,
        ) as isize
    }) as HICON
}

/// Puts the window's button on the taskbar or takes it off.
fn set_button(window: HWND, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    let set = || unsafe {
        let list: ITaskbarList = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        if on {
            list.AddTab(HWND(window))
        } else {
            list.DeleteTab(HWND(window))
        }
    };
    if let Err(e) = set() {
        log::warn!("the taskbar's button: {e}");
    }
}

/// In Alt+Tab or not.
fn set_switchable(window: HWND, on: bool) {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let (app, tool) = (WS_EX_APPWINDOW as isize, WS_EX_TOOLWINDOW as isize);
        let style = if on {
            (style | app) & !tool
        } else {
            (style | tool) & !app
        };
        SetWindowLongPtrW(window, GWL_EXSTYLE, style);
    }
}

fn tray_only() -> bool {
    TRAY_ONLY.load(Relaxed) && ICON.load(Relaxed)
}

/// Brings the icon and the taskbar's button in line with the settings.
fn follow(window: HWND) {
    let wanted = CLOSE_TO_TRAY.load(Relaxed) || TRAY_ONLY.load(Relaxed);
    if wanted && !ICON.load(Relaxed) {
        let added = notify(window, NIM_ADD);
        if !added {
            log::warn!("the icon could not be put in the notification area");
        }
        ICON.store(added, Relaxed);
    } else if !wanted && ICON.swap(false, Relaxed) {
        notify(window, NIM_DELETE);
    }
    if IN_TRAY.load(Relaxed) && !ICON.load(Relaxed) {
        bring_back(window);
    }
    if !IN_TRAY.load(Relaxed) {
        set_button(window, !tray_only());
    }
}

fn put_away(window: HWND) {
    if !ICON.load(Relaxed) || IN_TRAY.swap(true, Relaxed) {
        return;
    }
    unsafe { ShowWindow(window, SW_MINIMIZE) };
    set_switchable(window, false);
    set_button(window, false);
}

fn bring_back(window: HWND) {
    unsafe {
        if IsIconic(window) != 0 {
            // Its `WM_SIZE` does the rest.
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

/// The icon's menu at the pointer; it closes by itself only when the
/// window is the foreground one.
fn menu(window: HWND, x: i32, y: i32) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        let add = |id: usize, label: &str| {
            AppendMenuW(menu, MF_STRING, id, wide(label).as_ptr());
        };
        add(SHOW, tr!("Show the launcher", "Показать лаунчер"));
        add(PLAY, tr!("Play", "Играть"));
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add(EXIT, tr!("Exit", "Выход"));
        SetMenuDefaultItem(menu, SHOW as u32, 0);
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
        let chosen = TrackPopupMenuEx(menu, flags, x, y, window, std::ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen as usize
    }
}

fn send(command: Command) {
    if let Some(commands) = COMMANDS.get() {
        let _ = commands.try_send(command);
    }
}

/// The pointer's place in a message's `wparam`, signed: a monitor may lie
/// left of the first one.
fn place(wparam: WPARAM) -> (i32, i32) {
    let part = |shift: u32| (wparam >> shift) as u16 as i16 as i32;
    (part(0), part(16))
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let next = || unsafe {
        let procedure: WNDPROC = std::mem::transmute(NEXT.load(Relaxed));
        CallWindowProcW(procedure, window, message, wparam, lparam)
    };
    match message {
        WM_ICON => match lparam as u32 & 0xFFFF {
            NIN_SELECT | NIN_KEYSELECT => bring_back(window),
            WM_CONTEXTMENU => {
                let (x, y) = place(wparam);
                match menu(window, x, y) {
                    SHOW => bring_back(window),
                    PLAY => send(Command::Play),
                    EXIT => send(Command::Exit),
                    _ => {}
                }
            }
            _ => {}
        },
        WM_FOLLOW => follow(window),
        WM_HIDE => put_away(window),
        WM_SHOW => bring_back(window),
        WM_CLICKED => BY_USER.store(false, Relaxed),
        // Alt+F4, the window's menu, the taskbar: `WM_CLOSE` is sent from
        // within.
        WM_SYSCOMMAND if wparam as u32 & 0xFFF0 == SC_CLOSE => {
            BY_USER.store(true, Relaxed);
            let result = next();
            BY_USER.store(false, Relaxed);
            return result;
        }
        // The close button: GPUI posts `WM_CLOSE`, which so comes before
        // `WM_CLICKED`.
        WM_NCLBUTTONUP if wparam as u32 == HTCLOSE => {
            BY_USER.store(true, Relaxed);
            let result = next();
            post(WM_CLICKED);
            return result;
        }
        WM_SIZE => {
            let result = next();
            if wparam as u32 == SIZE_MINIMIZED {
                // With no button on the taskbar there is nowhere else to go.
                if tray_only() && !IN_TRAY.load(Relaxed) {
                    post(WM_HIDE);
                }
            } else if IN_TRAY.swap(false, Relaxed) {
                set_switchable(window, true);
                // Not from here: the window is not shown yet.
                post(WM_FOLLOW);
            }
            return result;
        }
        // The button comes with the window.
        WM_SHOWWINDOW if wparam != 0 && TRAY_ONLY.load(Relaxed) => {
            let result = next();
            post(WM_FOLLOW);
            return result;
        }
        _ => {
            if message != 0 && message == EXPLORER.load(Relaxed) {
                ICON.store(false, Relaxed);
                follow(window);
                if IN_TRAY.load(Relaxed) {
                    set_button(window, false);
                }
            }
            return next();
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_may_be_left_of_the_first_monitor() {
        assert_eq!(place(0x0438_0780), (1920, 1080));
        assert_eq!(place(0xFFF6_FF00), (-256, -10));
    }

    #[test]
    fn only_the_users_close_goes_to_the_tray() {
        ICON.store(true, Relaxed);
        CLOSE_TO_TRAY.store(true, Relaxed);
        assert!(!takes_close());
        BY_USER.store(true, Relaxed);
        assert!(takes_close());
        // Without an icon to come back by, the window closes.
        ICON.store(false, Relaxed);
        assert!(!takes_close());
        BY_USER.store(false, Relaxed);
        CLOSE_TO_TRAY.store(false, Relaxed);
    }

    #[test]
    fn the_tooltip_fits() {
        assert!(wide(crate::FULL_NAME).len() <= NOTIFYICONDATAW::default().szTip.len());
    }
}
