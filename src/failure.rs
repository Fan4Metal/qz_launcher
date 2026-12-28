//! Why a download or an installation failed, told so that the user can act
//! on it: what was being done, the cause in words, what to try, and the
//! technical details (address, file, codes), which stay English.

use std::fmt;
use std::path::Path;

use crate::win::HttpError;

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// What could not be done.
    pub what: String,
    pub cause: String,
    /// What to try.
    pub hint: Option<String>,
    /// `name: value` lines.
    pub details: Vec<String>,
    /// A version was refused only for its signature, which is not by the
    /// keys known here: the user may install it anyway.
    pub distrusted: bool,
}

impl Failure {
    pub fn new(what: impl Into<String>, cause: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            cause: cause.into(),
            hint: None,
            details: Vec::new(),
            distrusted: false,
        }
    }

    /// Adds a hint, after the one already there.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        self.hint = Some(match self.hint {
            Some(before) => format!("{before} {hint}"),
            None => hint,
        });
        self
    }

    pub fn detail(mut self, name: &str, value: impl fmt::Display) -> Self {
        self.details.push(format!("{name}: {value}"));
        self
    }

    /// A file or a folder that could not be read or written.
    pub fn io(what: impl Into<String>, path: &Path, e: &std::io::Error) -> Self {
        // Names from an archive have `/`.
        let file = path.display().to_string().replace('/', "\\");
        let failure = Self::new(what, e.to_string()).detail("file", file);
        match e.raw_os_error().and_then(io_hint) {
            Some(hint) => failure.hint(hint),
            None => failure,
        }
    }

    /// A request that got no answer, or not all of it.
    pub fn http(what: impl Into<String>, url: &str, e: &HttpError) -> Self {
        let failure = Self::new(what, http_cause(e))
            .detail("url", url)
            .detail("error", e);
        match http_hint(e) {
            Some(hint) => failure.hint(hint),
            None => failure,
        }
    }

    /// An answer other than 200.
    pub fn status(what: impl Into<String>, url: &str, status: u32) -> Self {
        let (cause, hint) = match status {
            404 => (
                tr!(
                    "the server does not have this file",
                    "на сервере нет этого файла"
                ),
                tr!(
                    "The version may have been withdrawn or not uploaded yet: choose another one or try later.",
                    "Версию могли отозвать или ещё не выложить: выберите другую или попробуйте позже."
                ),
            ),
            403 | 429 => (
                tr!("the server refused the request", "сервер отклонил запрос"),
                tr!(
                    "There may have been too many requests, or a proxy or VPN is in the way: try later or without it.",
                    "Возможно, запросов было слишком много или мешает прокси либо VPN: попробуйте позже или без них."
                ),
            ),
            500.. => (
                tr!("the server has a failure", "сбой на сервере"),
                tr!("Try again later.", "Попробуйте позже."),
            ),
            _ => (
                tr!(
                    "unexpected answer of the server",
                    "неожиданный ответ сервера"
                ),
                tr!("Try again later.", "Попробуйте позже."),
            ),
        };
        Self::new(what, format!("{cause} (HTTP {status})"))
            .hint(hint)
            .detail("url", url)
    }

    /// The whole of it as text, to be sent to someone.
    pub fn report(&self) -> String {
        let mut lines = vec![format!("{}: {}", self.what, self.cause)];
        lines.extend(self.hint.clone());
        lines.extend(self.details.iter().cloned());
        lines.push(format!("launcher: {}", crate::VERSION));
        lines.join("\n")
    }
}

/// One line, for the log.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.cause)?;
        if !self.details.is_empty() {
            write!(f, " [{}]", self.details.join("; "))?;
        }
        Ok(())
    }
}

/// What to try after a Windows error of a file.
fn io_hint(code: i32) -> Option<&'static str> {
    Some(match code {
        // ERROR_ACCESS_DENIED, ERROR_WRITE_PROTECT
        5 | 19 => tr!(
            "Check that you may write to this folder and that the file is not read-only or held by an antivirus, or choose another folder for the game.",
            "Проверьте, что в эту папку можно писать, а файл не помечен «только для чтения» и не занят антивирусом, или выберите для игры другую папку."
        ),
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
        32 | 33 => tr!(
            "The file is used by another program: close the game and its official launcher and try again.",
            "Файл занят другой программой: закройте игру и её официальный лаунчер и повторите."
        ),
        // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL
        39 | 112 => tr!(
            "The drive is full: free some space or choose a folder on another drive.",
            "На диске кончилось место: освободите его или выберите папку на другом диске."
        ),
        // ERROR_PATH_NOT_FOUND, ERROR_NOT_READY
        3 | 21 => tr!(
            "Check that the drive is connected and the folder exists.",
            "Проверьте, что диск подключён и папка существует."
        ),
        // ERROR_CRC, ERROR_FILE_CORRUPT
        23 | 1392 => tr!(
            "The file or the drive is damaged: check the drive for errors.",
            "Файл или диск повреждён: проверьте диск на ошибки."
        ),
        // ERROR_VIRUS_INFECTED, ERROR_VIRUS_DELETED
        225 | 226 => tr!(
            "The antivirus blocked the file: see its report and, if you trust the game, add its folder to the exclusions.",
            "Файл заблокировал антивирус: посмотрите его отчёт и, если доверяете игре, добавьте её папку в исключения."
        ),
        _ => return None,
    })
}

fn http_cause(e: &HttpError) -> String {
    let HttpError::WinHttp(code) = e else {
        return e.to_string();
    };
    match code {
        12002 => tr!(
            "the server did not answer in time",
            "сервер не ответил вовремя"
        )
        .into(),
        12007 => tr!(
            "the server's address was not found",
            "не удалось найти адрес сервера"
        )
        .into(),
        12029 => tr!(
            "the server could not be reached",
            "не удалось подключиться к серверу"
        )
        .into(),
        12030 | 12152 => tr!("the connection was cut off", "соединение оборвалось").into(),
        12037 | 12038 | 12045 | 12157 | 12169 | 12170 | 12175 => tr!(
            "a secure connection could not be made",
            "не удалось установить защищённое соединение"
        )
        .into(),
        _ => tr!(
            format!("network error {code}"),
            format!("ошибка сети {code}")
        ),
    }
}

fn http_hint(e: &HttpError) -> Option<&'static str> {
    let HttpError::WinHttp(code) = e else {
        return None;
    };
    Some(match code {
        12037 | 12038 | 12045 | 12157 | 12169 | 12170 | 12175 => tr!(
            "Check the date and time of the computer, and whether an antivirus, a proxy or a VPN intercepts HTTPS.",
            "Проверьте дату и время на компьютере и не перехватывает ли HTTPS антивирус, прокси или VPN."
        ),
        _ => tr!(
            "Check the internet connection, and whether a firewall, a proxy or a VPN blocks the launcher, then try again.",
            "Проверьте подключение к интернету и не блокирует ли лаунчер брандмауэр, прокси или VPN, затем повторите."
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_error_names_the_file_and_what_to_try() {
        let e = std::io::Error::from_raw_os_error(112);
        let f = Failure::io("Unpacking", Path::new(r"E:\Games/a.pk3"), &e);
        assert_eq!(f.details, [r"file: E:\Games\a.pk3"]);
        assert!(f.cause.contains("112"), "{}", f.cause);
        assert!(f.hint.is_some());
        let unknown = std::io::Error::from_raw_os_error(87);
        assert_eq!(Failure::io("x", Path::new("a"), &unknown).hint, None);
    }

    #[test]
    fn a_network_error_keeps_its_address_and_code() {
        let url = "https://example.com/files.txt";
        let f = Failure::http("Download", url, &HttpError::WinHttp(12007)).detail("received", 5);
        assert!(f.hint.is_some());
        let report = f.report();
        for part in ["Download: ", url, "12007", "received: 5", "launcher: "] {
            assert!(report.contains(part), "{part} in {report}");
        }
        assert!(
            Failure::status("Download", url, 404)
                .cause
                .contains("HTTP 404")
        );
    }

    #[test]
    fn hints_add_up() {
        let f = Failure::new("a", "b").hint("One.").hint("Two.");
        assert_eq!(f.hint.as_deref(), Some("One. Two."));
        assert_eq!(f.detail("file", "x").to_string(), "a: b [file: x]");
    }
}
