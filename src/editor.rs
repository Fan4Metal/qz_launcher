//! Opening a config in a text editor of the user's, after MetalMD's
//! `editor.rs`.
//!
//! The editors offered are the known ones installed (VS Code and its kin,
//! Zed, Notepad++, Notepad3, Sublime Text), then the programs Windows
//! recommends for `.cfg` and `.txt` files (the "Open with" list), then
//! Notepad; browsers and those the user hid (`Prefs::hidden_editors`) are
//! left out. The one used is the one chosen in the
//! menu beside the button (`Prefs::editor`), else the first of them. Each
//! known editor is told the line its own way.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// An editor offered in the menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Editor {
    pub name: String,
    pub exe: PathBuf,
}

/// The editor to use of those found: the chosen one if it is among them,
/// else the first.
pub fn current<'a>(list: &'a [Editor], chosen: &Path) -> Option<&'a Editor> {
    list.iter()
        .find(|e| same_path(&e.exe, chosen))
        .or_else(|| list.first())
}

/// The editors found without those the user hid. Notepad stays, so that
/// there is always one.
pub fn shown(list: &[Editor], hidden: &[PathBuf]) -> Vec<Editor> {
    list.iter()
        .filter(|e| !can_hide(e) || !is_hidden(e, hidden))
        .cloned()
        .collect()
}

pub fn can_hide(editor: &Editor) -> bool {
    !same_path(&editor.exe, &notepad().exe)
}

pub fn is_hidden(editor: &Editor, hidden: &[PathBuf]) -> bool {
    hidden.iter().any(|h| same_path(h, &editor.exe))
}

/// Hides `exe` from the menu, or shows it again.
pub fn set_hidden(hidden: &mut Vec<PathBuf>, exe: &Path, hide: bool) {
    hidden.retain(|h| !same_path(h, exe));
    if hide {
        hidden.push(exe.to_path_buf());
    }
}

/// The editors found, Notepad last, with `chosen` among them if it is still
/// there. It reads the disk and asks the Shell, so not on the main thread
/// (`win::on_shell_thread`).
pub fn installed(chosen: &Path) -> Vec<Editor> {
    let mut list: Vec<Editor> = known_editors()
        .into_iter()
        .filter(|e| e.exe.is_file())
        .collect();
    list.extend(recommended());
    let mut list = tidy(list);
    add(&mut list, chosen);
    list
}

/// Adds the program the user picked, before Notepad, unless it is listed.
pub fn add(list: &mut Vec<Editor>, exe: &Path) {
    if exe.is_file() && !list.iter().any(|e| same_path(&e.exe, exe)) {
        let at = list.len().saturating_sub(1);
        list.insert(
            at,
            Editor {
                name: stem(exe),
                exe: exe.to_path_buf(),
            },
        );
    }
}

/// Each program once, no browsers, and Notepad last whoever else named it.
fn tidy(found: Vec<Editor>) -> Vec<Editor> {
    let notepad = notepad();
    let mut list: Vec<Editor> = Vec::new();
    for editor in found {
        if !is_excluded(&editor.exe)
            && !same_path(&editor.exe, &notepad.exe)
            && !list.iter().any(|e| same_path(&e.exe, &editor.exe))
        {
            list.push(editor);
        }
    }
    list.push(notepad);
    list
}

/// Starts `exe` on `file` at `line` (from 1).
pub fn open(exe: &Path, file: &Path, line: u32) -> Result<(), String> {
    std::process::Command::new(exe)
        .args(arguments(exe, file, line))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{}: {e}", exe.display()))
}

pub fn notepad() -> Editor {
    Editor {
        name: tr!("Notepad", "Блокнот").to_owned(),
        exe: std::env::var_os("SystemRoot")
            .map(|root| PathBuf::from(root).join(r"System32\notepad.exe"))
            .unwrap_or_else(|| PathBuf::from("notepad.exe")),
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn stem(exe: &Path) -> String {
    exe.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// How `exe` is asked to open `file` at `line`.
fn arguments(exe: &Path, file: &Path, line: u32) -> Vec<OsString> {
    let at_line = || {
        let mut arg = file.as_os_str().to_owned();
        arg.push(format!(":{line}"));
        arg
    };
    match stem(exe).to_lowercase().as_str() {
        "code" | "code - insiders" | "cursor" | "codium" | "vscodium" | "windsurf" => {
            vec!["-g".into(), at_line()]
        }
        "notepad++" => vec![format!("-n{line}").into(), file.into()],
        "notepad3" => vec!["/g".into(), line.to_string().into(), file.into()],
        "sublime_text" | "subl" | "zed" => vec![at_line()],
        _ => vec![file.into()],
    }
}

/// Programs that open text but are not editors.
fn is_excluded(exe: &Path) -> bool {
    const NOT_EDITORS: [&str; 9] = [
        "msedge", "chrome", "firefox", "iexplore", "opera", "brave", "vivaldi", "browser",
        "launcher",
    ];
    NOT_EDITORS.contains(&stem(exe).to_lowercase().as_str())
        // A Store app's own exe cannot be started directly.
        || exe.to_string_lossy().to_lowercase().contains(r"\windowsapps\")
}

/// Where the known editors install themselves, in the order they are
/// preferred.
fn known_editors() -> Vec<Editor> {
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let roots: Vec<PathBuf> = [
        env("LOCALAPPDATA").map(|d| d.join("Programs")),
        env("ProgramFiles"),
        env("ProgramFiles(x86)"),
    ]
    .into_iter()
    .flatten()
    .collect();
    [
        ("Visual Studio Code", r"Microsoft VS Code\Code.exe"),
        (
            "Visual Studio Code Insiders",
            r"Microsoft VS Code Insiders\Code - Insiders.exe",
        ),
        ("Cursor", r"cursor\Cursor.exe"),
        ("VSCodium", r"VSCodium\VSCodium.exe"),
        ("Windsurf", r"Windsurf\Windsurf.exe"),
        ("Zed", r"Zed\Zed.exe"),
        ("Notepad++", r"Notepad++\notepad++.exe"),
        ("Notepad3", r"Notepad3\Notepad3.exe"),
        ("Sublime Text", r"Sublime Text\sublime_text.exe"),
        ("Sublime Text 3", r"Sublime Text 3\sublime_text.exe"),
    ]
    .into_iter()
    .flat_map(|(name, relative)| {
        roots.iter().map(move |root| Editor {
            name: name.to_owned(),
            exe: root.join(relative),
        })
    })
    .collect()
}

/// The programs Windows recommends for configs and text files ("Open
/// with"), those that are a program file of their own. COM must be started
/// on the calling thread.
fn recommended() -> Vec<Editor> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{ASSOC_FILTER_RECOMMENDED, IAssocHandler, SHAssocEnumHandlers};
    use windows::core::{HSTRING, PWSTR};

    let take = |text: PWSTR| -> String {
        let out = unsafe { text.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(text.0 as _)) };
        out
    };
    let mut out = Vec::new();
    for extension in [".cfg", ".txt"] {
        let Ok(handlers) =
            (unsafe { SHAssocEnumHandlers(&HSTRING::from(extension), ASSOC_FILTER_RECOMMENDED) })
        else {
            continue;
        };
        loop {
            let mut handler: [Option<IAssocHandler>; 1] = [None];
            let mut fetched = 0;
            if unsafe { handlers.Next(&mut handler, Some(&mut fetched)) }.is_err() || fetched == 0 {
                break;
            }
            let Some(handler) = handler[0].take() else {
                break;
            };
            let Ok(path) = (unsafe { handler.GetName() }).map(take) else {
                continue;
            };
            let exe = PathBuf::from(path);
            if !exe.is_absolute() || !exe.is_file() {
                continue;
            }
            let name = (unsafe { handler.GetUIName() })
                .map(take)
                .ok()
                // Some programs give their file name.
                .filter(|n| !n.trim().is_empty() && !n.to_lowercase().ends_with(".exe"))
                .unwrap_or_else(|| stem(&exe));
            out.push(Editor { name, exe });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(exe: &str) -> Editor {
        Editor {
            name: stem(Path::new(exe)),
            exe: exe.into(),
        }
    }

    #[test]
    fn each_editor_is_told_the_line_its_way() {
        let file = Path::new(r"C:\my game\a b.cfg");
        let args = |exe: &str| -> Vec<String> {
            arguments(Path::new(exe), file, 12)
                .into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(args(r"C:\x\Code.exe"), ["-g", r"C:\my game\a b.cfg:12"]);
        assert_eq!(args(r"C:\x\notepad++.exe"), ["-n12", r"C:\my game\a b.cfg"]);
        assert_eq!(
            args(r"C:\x\Notepad3.exe"),
            ["/g", "12", r"C:\my game\a b.cfg"]
        );
        assert_eq!(args(r"C:\x\sublime_text.exe"), [r"C:\my game\a b.cfg:12"]);
        assert_eq!(args(r"C:\Windows\notepad.exe"), [r"C:\my game\a b.cfg"]);
    }

    #[test]
    fn the_list_has_each_editor_once_and_ends_with_notepad() {
        let notepad = notepad();
        let list = tidy(vec![
            notepad.clone(),
            named(r"C:\x\Code.exe"),
            named(r"c:\X\code.exe"),
            named(r"C:\x\msedge.exe"),
            named(r"C:\Program Files\WindowsApps\y\Edit.exe"),
        ]);
        assert_eq!(list, [named(r"C:\x\Code.exe"), notepad]);
    }

    #[test]
    fn a_chosen_editor_that_is_gone_is_replaced_by_the_first() {
        let mut list = vec![named(r"C:\x\Code.exe"), notepad()];
        let gone = Path::new(r"C:\no\such\editor.exe");
        add(&mut list, gone);
        assert_eq!(list.len(), 2);
        assert_eq!(current(&list, gone), list.first());
        assert_eq!(current(&list, Path::new("")), list.first());
        assert_eq!(current(&list, &notepad().exe), list.last());
    }

    #[test]
    fn hidden_editors_leave_the_menu_and_come_back() {
        let list = vec![named(r"C:\x\Code.exe"), named(r"C:\x\Zed.exe"), notepad()];
        let mut hidden = Vec::new();
        set_hidden(&mut hidden, Path::new(r"c:\X\code.exe"), true);
        set_hidden(&mut hidden, Path::new(r"C:\x\Code.exe"), true);
        set_hidden(&mut hidden, &notepad().exe, true);
        assert_eq!(hidden.len(), 2);
        let left = shown(&list, &hidden);
        assert_eq!(left, list[1..]);
        // The hidden one is not used even if it was the chosen one.
        assert_eq!(current(&left, &list[0].exe), Some(&list[1]));
        set_hidden(&mut hidden, &list[0].exe, false);
        assert_eq!(shown(&list, &hidden), list);
    }

    #[test]
    fn a_picked_program_goes_before_notepad_once() {
        let picked = std::env::current_exe().unwrap();
        let mut list = vec![named(r"C:\x\Code.exe"), notepad()];
        add(&mut list, &picked);
        add(&mut list, &picked);
        assert_eq!(list.len(), 3);
        assert_eq!(list[1].exe, picked);
    }

    /// Prints the editors found here:
    /// `cargo test print_editors -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_editors() {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::win::on_shell_thread(move || tx.send(installed(Path::new(""))).unwrap());
        for e in rx.recv().unwrap() {
            println!("{}: {}", e.name, e.exe.display());
        }
    }
}
