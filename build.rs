//! The app icon (drawn by `src/icon.rs`): a PNG for the interface and an
//! .ico embedded into the exe, where GPUI takes the window's icon from
//! (resource 1); and the version shown.

#[path = "src/icon.rs"]
mod icon;

fn main() {
    println!("cargo:rerun-if-changed=src/icon.rs");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-env=APP_VERSION={}", version());
    watch_git();

    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let size = 128u32;
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer
            .write_image_data(&icon::rgba(size))
            .expect("png data");
    }
    std::fs::write(out_dir.join("app_icon_128.png"), png_bytes).expect("write the icon");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico_path = out_dir.join("app.ico");
    std::fs::write(&ico_path, icon::ico(&icon::ICO_SIZES)).expect("write app.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico_path.to_str().unwrap())
            .set("FileDescription", "QZ Launcher")
            .set("ProductName", "QZ Launcher")
            .set("LegalCopyright", "Copyright (c) 2026 Fan4_Metal");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}

/// Cargo's version, and the commit for a development one.
fn version() -> String {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    if !version.contains('-') {
        return version;
    }
    match git(&["describe", "--tags", "--always"]) {
        Some(describe) => format!("{version} ({describe})"),
        None => version,
    }
}

/// Reruns this script when a commit is made, the branch is switched or a tag
/// is added: HEAD, the branch it points to, packed refs and the tags.
fn watch_git() {
    let Some(dirs) = git(&["rev-parse", "--git-dir", "--git-common-dir"]) else {
        return;
    };
    let mut dirs = dirs.lines().map(std::path::PathBuf::from);
    let (Some(git_dir), Some(common)) = (dirs.next(), dirs.next()) else {
        return;
    };
    let head = git_dir.join("HEAD");
    let mut paths = vec![
        head.clone(),
        common.join("packed-refs"),
        common.join("refs").join("tags"),
    ];
    if let Some(branch) = std::fs::read_to_string(&head)
        .ok()
        .and_then(|h| h.strip_prefix("ref: ").map(|r| r.trim().to_owned()))
    {
        paths.push(common.join(branch));
    }
    // A path that does not exist would make Cargo rerun the script every time.
    for path in paths.iter().filter(|p| p.exists()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// Output of a git command, trimmed; `None` when git is missing or fails.
fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}
