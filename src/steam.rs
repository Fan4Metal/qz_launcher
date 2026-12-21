//! The internet's Quake Live servers, as the Steam client lists them
//! (Quake Zero plays on Quake Live's servers, app 282440).
//!
//! Valve's UDP master server is gone, and the Web API wants a key, so the
//! list comes from the running Steam client, as the official launcher gets
//! it: `steamclient64.dll` from Steam's folder, `CreateInterface` →
//! `ISteamClient017` → a pipe and the logged-on user →
//! `ISteamMatchmakingServers002::RequestInternetServerList`. Steam pings the
//! servers itself and calls a response object back for each one; the calls
//! are dispatched while the pipe's callbacks are pumped
//! (`Steam_BGetCallback`/`Steam_FreeLastCallback`). Everything runs on one
//! thread of its own, started for each refresh.
//!
//! The interfaces are C++ classes: their methods are called through the
//! vtable by index (the order of the Steamworks SDK headers of these
//! versions); on x64 Windows `this` is simply the first argument. The
//! response object is a struct whose first field is a vtable of our own.

use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::servers::{Server, Source};

/// Quake Live's app id.
pub const APP_ID: u32 = 282440;
/// How long a refresh may take; Steam usually completes in 5-15 s.
const TIMEOUT: Duration = Duration::from_secs(40);

/// Open Quake Live from the game card or join a server from its card.
pub fn launch_uri(server: Option<std::net::SocketAddrV4>) -> String {
    match server {
        Some(addr) => format!("steam://connect/{addr}"),
        None => format!("steam://rungameid/{APP_ID}"),
    }
}

/// What a refresh reports, in this order: servers as they answer, then the end.
pub enum Event {
    Server(Server),
    Done { count: usize },
    Failed(String),
}

/// `servernetadr_t` and `gameserveritem_t` of the Steamworks SDK.
#[repr(C)]
#[derive(Clone, Copy)]
struct NetAdr {
    connection_port: u16,
    query_port: u16,
    ip: u32,
}

#[repr(C)]
struct GameServerItem {
    net_adr: NetAdr,
    ping: i32,
    had_successful_response: bool,
    do_not_refresh: bool,
    game_dir: [c_char; 32],
    map: [c_char; 32],
    game_description: [c_char; 64],
    app_id: u32,
    players: i32,
    max_players: i32,
    bot_players: i32,
    password: bool,
    secure: bool,
    time_last_played: u32,
    server_version: i32,
    server_name: [c_char; 64],
    game_tags: [c_char; 128],
    steam_id: u64,
}

fn text(chars: &[c_char]) -> String {
    let bytes: Vec<u8> = chars
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

impl GameServerItem {
    fn to_server(&self) -> Server {
        let ip = std::net::Ipv4Addr::from(self.net_adr.ip);
        let mut server = Server::new(
            std::net::SocketAddrV4::new(ip, self.net_adr.connection_port),
            Source::Steam,
        );
        server.query_port = self.net_adr.query_port;
        server.name = text(&self.server_name);
        server.map = text(&self.map).to_ascii_lowercase();
        server.game = text(&self.game_description);
        server.tags = text(&self.game_tags);
        server.players = self.players.max(0) as u32;
        server.max_players = self.max_players.max(0) as u32;
        server.bots = self.bot_players.max(0) as u32;
        server.password = self.password;
        server.ping = (self.had_successful_response && self.ping >= 0).then_some(self.ping as u32);
        server
    }
}

type CreateInterfaceFn = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
type BGetCallbackFn = unsafe extern "C" fn(i32, *mut CallbackMsg) -> bool;
type FreeLastCallbackFn = unsafe extern "C" fn(i32) -> bool;

#[repr(C)]
struct CallbackMsg {
    user: i32,
    callback: i32,
    param: *mut u8,
    param_size: i32,
}

/// The method `index` of the interface `this`, as a function of type `F`.
///
/// # Safety
/// `this` must be a live interface whose vtable has that many entries, and
/// `F` the method's signature with `this` first.
unsafe fn method<F: Copy>(this: *mut c_void, index: usize) -> F {
    unsafe {
        let vtable = *(this as *const *const *const c_void);
        let f = *vtable.add(index);
        std::mem::transmute_copy::<*const c_void, F>(&f)
    }
}

/// `ISteamMatchmakingServerListResponse`: three methods called back by Steam.
#[repr(C)]
struct ListVtbl {
    server_responded: unsafe extern "C" fn(*mut Response, *mut c_void, i32),
    server_failed: unsafe extern "C" fn(*mut Response, *mut c_void, i32),
    refresh_complete: unsafe extern "C" fn(*mut Response, *mut c_void, i32),
}

/// The response object Steam calls; `vtbl` must stay the first field.
#[repr(C)]
struct Response {
    vtbl: *const ListVtbl,
    servers: *mut c_void,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    found: Vec<Server>,
    responded: usize,
    complete: bool,
}

static LIST_VTBL: ListVtbl = ListVtbl {
    server_responded,
    server_failed,
    refresh_complete,
};

// ISteamMatchmakingServers002, by index.
const MMS_REQUEST_INTERNET: usize = 0;
const MMS_REQUEST_FAVORITES: usize = 3;
const MMS_RELEASE_REQUEST: usize = 6;
const MMS_GET_SERVER_DETAILS: usize = 7;
const MMS_CANCEL_QUERY: usize = 8;
const MMS_GET_SERVER_COUNT: usize = 11;

unsafe extern "C" fn server_responded(this: *mut Response, request: *mut c_void, index: i32) {
    unsafe {
        let this = &*this;
        let details: unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> *const GameServerItem =
            method(this.servers, MMS_GET_SERVER_DETAILS);
        let item = details(this.servers, request, index);
        if item.is_null() {
            return;
        }
        let server = (*item).to_server();
        if let Ok(mut state) = this.state.lock() {
            state.responded += 1;
            state.found.push(server);
        }
    }
}

unsafe extern "C" fn server_failed(_: *mut Response, _: *mut c_void, _: i32) {}

unsafe extern "C" fn refresh_complete(this: *mut Response, _: *mut c_void, _: i32) {
    unsafe {
        if let Ok(mut state) = (*this).state.lock() {
            state.complete = true;
        }
    }
}

/// Which of Steam's lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    Internet,
    Favorites,
}

/// Asks Steam for a list and reports each server to `sink` as it answers,
/// then `Done` (or `Failed`). Blocks until the list is complete: run it on
/// a thread of its own.
pub fn query(list: List, sink: impl Fn(Event)) {
    match unsafe { run(list, &sink) } {
        Ok(count) => sink(Event::Done { count }),
        Err(e) => {
            log::warn!("steam: {e}");
            sink(Event::Failed(e));
        }
    }
}

/// Steam's folder from the registry (HKCU\Software\Valve\Steam\SteamPath).
pub fn steam_dir() -> Option<std::path::PathBuf> {
    let out = std::process::Command::new("reg")
        .args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])
        .creation_flags_no_window()
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().find(|l| l.contains("SteamPath"))?;
    let value = line.split("REG_SZ").nth(1)?.trim();
    (!value.is_empty()).then(|| std::path::PathBuf::from(value.replace('/', "\\")))
}

/// `Command` without the console window a GUI program's child would flash.
trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        self.creation_flags(CREATE_NO_WINDOW)
    }
}

unsafe fn run(list: List, sink: &dyn Fn(Event)) -> Result<usize, String> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    };

    let dir = steam_dir().ok_or("Steam is not installed")?;
    let dll = dir.join("steamclient64.dll");
    if !dll.is_file() {
        return Err(format!("{} not found", dll.display()));
    }
    unsafe {
        // Loaded once and kept: unloading steamclient while its threads run
        // would crash, and a second load returns the same module. Its own
        // DLLs (tier0_s64, vstdlib_s64) lie beside it, hence the search
        // from its folder.
        let module = LoadLibraryExW(
            crate::win::wide(&dll).as_ptr(),
            std::ptr::null_mut(),
            LOAD_WITH_ALTERED_SEARCH_PATH,
        );
        if module.is_null() {
            return Err(format!("{} could not be loaded", dll.display()));
        }
        let proc = |name: &[u8]| GetProcAddress(module, name.as_ptr());
        let create_interface: CreateInterfaceFn =
            std::mem::transmute(proc(b"CreateInterface\0").ok_or("no CreateInterface")?);
        let get_callback: BGetCallbackFn =
            std::mem::transmute(proc(b"Steam_BGetCallback\0").ok_or("no Steam_BGetCallback")?);
        let free_callback: FreeLastCallbackFn = std::mem::transmute(
            proc(b"Steam_FreeLastCallback\0").ok_or("no Steam_FreeLastCallback")?,
        );

        let client = create_interface(c"SteamClient017".as_ptr(), std::ptr::null_mut());
        if client.is_null() {
            return Err("SteamClient017 is not available".into());
        }
        let create_pipe: unsafe extern "C" fn(*mut c_void) -> i32 = method(client, 0);
        let release_pipe: unsafe extern "C" fn(*mut c_void, i32) -> bool = method(client, 1);
        let connect_user: unsafe extern "C" fn(*mut c_void, i32) -> i32 = method(client, 2);
        let release_user: unsafe extern "C" fn(*mut c_void, i32, i32) = method(client, 4);
        let get_servers: unsafe extern "C" fn(*mut c_void, i32, i32, *const c_char) -> *mut c_void =
            method(client, 11);

        let pipe = create_pipe(client);
        if pipe == 0 {
            return Err("Steam is not running".into());
        }
        let user = connect_user(client, pipe);
        if user == 0 {
            release_pipe(client, pipe);
            return Err("no user is logged on to Steam".into());
        }
        let servers = get_servers(client, user, pipe, c"SteamMatchMakingServers002".as_ptr());
        if servers.is_null() {
            release_user(client, pipe, user);
            release_pipe(client, pipe);
            return Err("SteamMatchMakingServers002 is not available".into());
        }

        let response = Box::new(Response {
            vtbl: &LIST_VTBL,
            servers,
            state: Mutex::new(State::default()),
        });
        let response_ptr = Box::into_raw(response);
        // No filters: the app id alone selects Quake Live's servers. Steam
        // reads the array of pointers even when the count is 0.
        let filters: [*mut c_void; 1] = [std::ptr::null_mut()];
        let request: *mut c_void = match list {
            List::Internet => {
                let f: unsafe extern "C" fn(
                    *mut c_void,
                    u32,
                    *const *mut c_void,
                    u32,
                    *mut Response,
                ) -> *mut c_void = method(servers, MMS_REQUEST_INTERNET);
                f(servers, APP_ID, filters.as_ptr(), 0, response_ptr)
            }
            List::Favorites => {
                let f: unsafe extern "C" fn(
                    *mut c_void,
                    u32,
                    *const *mut c_void,
                    u32,
                    *mut Response,
                ) -> *mut c_void = method(servers, MMS_REQUEST_FAVORITES);
                f(servers, APP_ID, filters.as_ptr(), 0, response_ptr)
            }
        };

        log::debug!("steam: pipe {pipe}, user {user}, request {request:?}");
        let run_frame: unsafe extern "C" fn(*mut c_void) = method(client, 19);
        let server_count: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32 =
            method(servers, MMS_GET_SERVER_COUNT);
        let mut callbacks = 0usize;
        let mut last_log = Instant::now();
        let started = Instant::now();
        let mut reported = 0usize;
        let mut msg = CallbackMsg {
            user: 0,
            callback: 0,
            param: std::ptr::null_mut(),
            param_size: 0,
        };
        let complete = loop {
            run_frame(client);
            while get_callback(pipe, &mut msg) {
                callbacks += 1;
                log::trace!("steam: callback {}", msg.callback);
                free_callback(pipe);
            }
            if last_log.elapsed() > Duration::from_secs(2) {
                last_log = Instant::now();
                log::debug!(
                    "steam: {callbacks} callbacks, {} servers counted, {reported} reported",
                    if request.is_null() {
                        -1
                    } else {
                        server_count(servers, request)
                    }
                );
            }
            let (batch, complete) = {
                let mut state = (*response_ptr).state.lock().map_err(|_| "poisoned")?;
                (std::mem::take(&mut state.found), state.complete)
            };
            reported += batch.len();
            for server in batch {
                sink(Event::Server(server));
            }
            if complete {
                break true;
            }
            if started.elapsed() > TIMEOUT {
                break false;
            }
            std::thread::sleep(Duration::from_millis(15));
        };

        if !request.is_null() {
            let cancel: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                method(servers, MMS_CANCEL_QUERY);
            let release: unsafe extern "C" fn(*mut c_void, *mut c_void) =
                method(servers, MMS_RELEASE_REQUEST);
            if !complete {
                cancel(servers, request);
            }
            release(servers, request);
        }
        // Released: Steam calls the object no more.
        drop(Box::from_raw(response_ptr));
        release_user(client, pipe, user);
        release_pipe(client, pipe);
        if !complete && reported == 0 {
            return Err("Steam did not answer in time".into());
        }
        Ok(reported)
    }
}

/// The text of a C string, for the logs.
#[allow(dead_code)]
fn c_text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_and_server_cards_open_distinct_steam_targets() {
        assert_eq!(launch_uri(None), "steam://rungameid/282440");
        let server = "127.0.0.1:27961".parse().unwrap();
        assert_eq!(launch_uri(Some(server)), "steam://connect/127.0.0.1:27961");
    }

    #[test]
    fn server_item_has_the_sdk_layout() {
        assert_eq!(std::mem::size_of::<NetAdr>(), 8);
        assert_eq!(std::mem::offset_of!(GameServerItem, app_id), 144);
        assert_eq!(std::mem::offset_of!(GameServerItem, server_name), 172);
        assert_eq!(std::mem::offset_of!(GameServerItem, steam_id), 368);
        assert_eq!(std::mem::size_of::<GameServerItem>(), 376);
        assert_eq!(std::mem::size_of::<CallbackMsg>(), 24);
    }
}
