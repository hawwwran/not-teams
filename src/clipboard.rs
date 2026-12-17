//! Pasting pictures and files into the message box, and copying text.
//!
//! egui only pastes text: when the clipboard holds a picture, Ctrl+V reaches the app as
//! nothing at all (egui-winit swallows the shortcut when there's no text). So we notice
//! Ctrl+V ourselves by asking the X server whether V is down while Ctrl is held (the app runs
//! on X11/XWayland, see main.rs), then read the picture with arboard and attach it as a PNG.
//! Files copied in a file manager arrive as text ("file:///..." lines); those are turned into
//! attachments before the text box can paste them as text.
//!
//! Copying: on X11 the copied text stays in the app, and a thread inside arboard answers every
//! paste request elsewhere. One error on that thread's display connection ends it for good,
//! and every copy after that fails without a word (it happened: copying "died" until a
//! restart). egui can't bring it back while it holds its clipboard, so all copies, the app's
//! own and Ctrl+C in text, go through [`CopyKeeper`], which hands the text to a helper copy of
//! this program (`--hold-clipboard`) when the thread is gone. A copy also got lost with no
//! error at all, so each one is read back from another process (`--read-clipboard`), the way
//! other apps paste, and the helper takes over when the app doesn't answer. clipboard.log in
//! the cache folder records how each checked copy went (lengths only, never the text).

use std::path::PathBuf;

/// Puts `text` on the clipboard. On macOS egui's copy didn't reach the clipboard (the
/// sign-in code), so the system's own `pbcopy` gets it too.
pub fn copy_text(ctx: &eframe::egui::Context, text: &str) {
    ctx.copy_text(text.to_string());
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        let child = std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
}

/// Routes egui's copies through [`CopyKeeper`]. Call once, at start, and call
/// [`CopyRelease::release`] on quit. Only on X11: arboard here has no Wayland support, so on
/// native Wayland egui's own clipboard keeps the copies.
pub fn install(ctx: &eframe::egui::Context) -> CopyRelease {
    let release = CopyRelease::default();
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some() {
        ctx.add_plugin(CopyKeeper {
            clipboard: release.0.clone(),
            failed: Default::default(),
            latest: Default::default(),
            helpers: Default::default(),
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = ctx;
    release
}

/// CopyKeeper's clipboard, shared so the app can close it on quit: arboard hands the copied
/// text to a clipboard manager only when the process's last clipboard closes, and the plugin
/// lives in egui's context, which outlives the window.
#[derive(Default)]
pub struct CopyRelease(std::sync::Arc<std::sync::Mutex<Option<arboard::Clipboard>>>);

impl CopyRelease {
    pub fn release(&self) {
        if let Ok(mut clipboard) = self.0.lock() {
            *clipboard = None;
        }
    }
}

/// Takes every text copy out of egui's output just before egui-winit would hand it to its
/// own clipboard, and puts it on the clipboard itself, falling back to a helper process.
#[cfg(target_os = "linux")]
struct CopyKeeper {
    clipboard: std::sync::Arc<std::sync::Mutex<Option<arboard::Clipboard>>>,
    /// Set once a copy in the app didn't reach the clipboard; every copy goes to a helper then.
    failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Counts copies, so a check that finishes late leaves a newer copy alone.
    latest: std::sync::Arc<std::sync::atomic::AtomicU64>,
    helpers: Helpers,
}

#[cfg(target_os = "linux")]
type Helpers = std::sync::Arc<std::sync::Mutex<Vec<std::process::Child>>>;

#[cfg(target_os = "linux")]
impl eframe::egui::Plugin for CopyKeeper {
    fn debug_name(&self) -> &'static str {
        "CopyKeeper"
    }

    fn output_hook(&mut self, output: &mut eframe::egui::FullOutput) {
        use eframe::egui::OutputCommand;
        let mut copies = Vec::new();
        output.platform_output.commands.retain(|c| match c {
            OutputCommand::CopyText(text) => {
                copies.push(text.clone());
                false
            }
            _ => true,
        });
        // Only the last one counts, as with several copies in a row.
        if let Some(text) = copies.pop() {
            self.copy(text);
        }
    }
}

#[cfg(target_os = "linux")]
impl CopyKeeper {
    fn copy(&mut self, text: String) {
        use std::sync::atomic::Ordering;
        // Held while copying, so a check's late fallback can't start its helper between this
        // copy and its number. (Two helpers started a few ms apart can still race.)
        let Ok(mut helpers) = self.helpers.lock() else {
            return;
        };
        let number = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        let by_helper = self.failed.load(Ordering::SeqCst) || !self.copy_in_app(&text);
        if by_helper && !self.failed.swap(true, Ordering::SeqCst) {
            note("a helper holds copied text from now on");
        }
        if by_helper {
            hold(&mut helpers, &text);
        }
        drop(helpers);
        let owner = clipboard_owner();
        self.check_later(number, text, by_helper, owner);
    }

    fn copy_in_app(&self, text: &str) -> bool {
        let Ok(mut clipboard) = self.clipboard.lock() else {
            note("copying in the app failed (its clipboard lock is poisoned)");
            return false;
        };
        if clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => *clipboard = Some(cb),
                Err(e) => note(&format!("couldn't open the clipboard: {e}")),
            }
        }
        // Once arboard's thread has ended, this fails at once.
        match clipboard.as_mut().map(|cb| cb.set_text(text)) {
            Some(Ok(())) => true,
            Some(Err(e)) => {
                note(&format!("copying in the app failed ({e})"));
                false
            }
            None => false,
        }
    }

    /// Reads the clipboard back from another process, the way other apps paste. A copy can
    /// fail with no error in the app (its arboard thread alive but not answering), so this is
    /// how such a copy is noticed; the helper then holds it, unless the clipboard has changed
    /// hands since `owner` (another app copied meanwhile, and that copy stays).
    fn check_later(&self, number: u64, text: String, by_helper: bool, owner: Option<u64>) {
        use std::sync::atomic::Ordering;
        let (failed, latest, helpers) = (
            self.failed.clone(),
            self.latest.clone(),
            self.helpers.clone(),
        );
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            if latest.load(Ordering::SeqCst) != number {
                return;
            }
            let started = std::time::Instant::now();
            let seen = read_from_outside();
            if latest.load(Ordering::SeqCst) != number {
                return;
            }
            let how = if by_helper {
                "by the helper"
            } else {
                "in the app"
            };
            let took = started.elapsed().as_millis();
            let length = text.chars().count();
            // Other text or no text is another app's copy made since, which stays.
            let no_answer = matches!(seen, Readback::NoAnswer);
            let why = match seen {
                Readback::Text(seen) if seen == text => {
                    note(&format!(
                        "copied {length} characters {how}; read back in {took} ms"
                    ));
                    return;
                }
                Readback::Text(_) => "the clipboard holds other text".to_string(),
                Readback::Failed(e) => e,
                Readback::NoAnswer => "no answer".to_string(),
            };
            note(&format!(
                "copied {length} characters {how}, then read back after {took} ms: {why}"
            ));
            if by_helper || !no_answer || owner.is_none() || clipboard_owner() != owner {
                return;
            }
            let Ok(mut helpers) = helpers.lock() else {
                return;
            };
            if latest.load(Ordering::SeqCst) == number {
                failed.store(true, Ordering::SeqCst);
                note("a helper holds copied text from now on");
                hold(&mut helpers, &text);
            }
        });
    }
}

#[cfg(target_os = "linux")]
fn hold(helpers: &mut Vec<std::process::Child>, text: &str) {
    helpers.retain_mut(|h| matches!(h.try_wait(), Ok(None)));
    match spawn_holder(text) {
        Ok(child) => helpers.push(child),
        Err(e) => note(&format!("the clipboard helper didn't start: {e}")),
    }
}

/// The X window that owns the clipboard now, on a connection of its own.
#[cfg(target_os = "linux")]
fn clipboard_owner() -> Option<u64> {
    let lib = xlib::Xlib::open().ok()?;
    // SAFETY: plain Xlib calls on a connection opened and closed here; null means the default
    // display.
    unsafe {
        let display = (lib.XOpenDisplay)(std::ptr::null());
        if display.is_null() {
            return None;
        }
        let atom = (lib.XInternAtom)(display, c"CLIPBOARD".as_ptr(), xlib::False);
        let owner = (lib.XGetSelectionOwner)(display, atom);
        (lib.XCloseDisplay)(display);
        (owner != 0).then_some(owner)
    }
}

#[cfg(target_os = "linux")]
enum Readback {
    Text(String),
    Failed(String),
    /// The clipboard's owner didn't answer.
    NoAnswer,
}

/// The clipboard's text as `notteams --read-clipboard` reads it. An owner that doesn't answer
/// makes arboard wait 4 seconds per text format it tries, so the reader is stopped after 6.
#[cfg(target_os = "linux")]
fn read_from_outside() -> Readback {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let child = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .arg("--read-clipboard")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
    });
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return Readback::Failed(format!("the reader didn't start: {e}")),
    };
    let (mut stdout, mut stderr) = (child.stdout.take(), child.stderr.take());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut out, mut err) = (Vec::new(), String::new());
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut out);
        }
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_string(&mut err);
        }
        let _ = tx.send((out, err));
    });
    let Ok((out, err)) = rx.recv_timeout(std::time::Duration::from_secs(6)) else {
        let _ = child.kill();
        let _ = child.wait();
        return Readback::NoAnswer;
    };
    match child.wait() {
        Ok(status) if status.success() => match String::from_utf8(out) {
            Ok(text) => Readback::Text(text),
            Err(_) => Readback::Failed("text that isn't UTF-8".to_string()),
        },
        Ok(status) if err.trim().is_empty() => {
            Readback::Failed(format!("the reader ended ({status})"))
        }
        Ok(_) => Readback::Failed(err.trim().to_string()),
        Err(e) => Readback::Failed(e.to_string()),
    }
}

/// `notteams --read-clipboard`: prints the clipboard's text, for `read_from_outside`.
pub fn print_text() -> bool {
    use std::io::Write;
    match arboard::Clipboard::new().and_then(|mut cb| cb.get_text()) {
        Ok(text) => std::io::stdout().write_all(text.as_bytes()).is_ok(),
        Err(e) => {
            eprintln!("{e}");
            false
        }
    }
}

/// Starts `--hold-clipboard` with `text` on its input. The previous helper ends by itself
/// once this one owns the clipboard.
#[cfg(target_os = "linux")]
fn spawn_holder(text: &str) -> std::io::Result<std::process::Child> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--hold-clipboard")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    Ok(child)
}

/// The helper's whole life (`notteams --hold-clipboard`): owns the clipboard with the text
/// read from its input until something else is copied, then exits.
///
/// It waits in slices rather than for good: if its own arboard thread ends, nothing would wake
/// a plain wait. A wait that ends early means something else was copied, so it exits then
/// (even when that is the same text: two helpers re-taking it from each other would never
/// stop). After a full slice it reads the clipboard back, which fails on a dead connection.
pub fn hold_from_stdin() {
    use std::io::Read;
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        return;
    }
    let held = arboard::Clipboard::new().and_then(|mut cb| {
        #[cfg(target_os = "linux")]
        loop {
            use arboard::SetExtLinux;
            let slice_end = std::time::Instant::now() + std::time::Duration::from_secs(30);
            cb.set().wait_until(slice_end).text(text.clone())?;
            if std::time::Instant::now() < slice_end
                || cb.get_text().ok().as_deref() != Some(text.as_str())
            {
                return Ok(());
            }
        }
        #[cfg(not(target_os = "linux"))]
        cb.set_text(text)
    });
    if let Err(e) = held {
        note(&format!("the clipboard helper couldn't hold the text: {e}"));
    }
}

/// A line in the cache folder's `clipboard.log`; also where arboard's own warnings go (see
/// call.rs's logger), which say why its thread ended.
pub fn note(line: &str) {
    use std::io::Write;
    let dir = crate::brand::cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("clipboard.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 200_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(
            f,
            "{} {line}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
        );
    }
}

#[cfg(target_os = "linux")]
use x11_dl::xlib;

/// Watches for Ctrl+V while the clipboard holds no text. Linux only: elsewhere it never
/// sees the key.
#[cfg(not(target_os = "linux"))]
pub struct PasteKey;

#[cfg(not(target_os = "linux"))]
impl PasteKey {
    pub fn new() -> PasteKey {
        PasteKey
    }

    pub fn pressed(&mut self, _command_held: bool) -> bool {
        false
    }
}

#[cfg(target_os = "linux")]
pub struct PasteKey {
    x: Option<(xlib::Xlib, *mut xlib::Display, u8)>,
    was_down: bool,
}

#[cfg(target_os = "linux")]
impl PasteKey {
    pub fn new() -> PasteKey {
        let x = (|| {
            let lib = xlib::Xlib::open().ok()?;
            // SAFETY: plain Xlib calls on a connection we own; null means the default display.
            let display = unsafe { (lib.XOpenDisplay)(std::ptr::null()) };
            if display.is_null() {
                return None;
            }
            let keycode =
                unsafe { (lib.XKeysymToKeycode)(display, x11_dl::keysym::XK_v as xlib::KeySym) };
            Some((lib, display, keycode))
        })();
        PasteKey { x, was_down: false }
    }

    fn v_down(&self) -> bool {
        let Some((lib, display, keycode)) = &self.x else {
            return false;
        };
        let mut keys = [0 as std::os::raw::c_char; 32];
        // SAFETY: XQueryKeymap fills exactly 32 bytes, one bit per keycode.
        unsafe { (lib.XQueryKeymap)(*display, keys.as_mut_ptr()) };
        let k = *keycode as usize;
        keys[k / 8] as u8 & (1 << (k % 8)) != 0
    }

    /// True once per Ctrl+V press. Call every frame with whether Ctrl (Cmd) is held.
    pub fn pressed(&mut self, command_held: bool) -> bool {
        let down = command_held && self.v_down();
        let rising = down && !self.was_down;
        self.was_down = down;
        rising
    }
}

#[cfg(target_os = "linux")]
impl Drop for PasteKey {
    fn drop(&mut self) {
        if let Some((lib, display, _)) = &self.x {
            // SAFETY: closing the connection opened in new().
            unsafe { (lib.XCloseDisplay)(*display) };
        }
    }
}

/// Paths in pasted text when it's a list of copied files ("file:///a b.png", or GNOME's
/// "x-special/gnome-copied-files\ncopy\nfile:///..."), `None` for ordinary text.
pub fn copied_files(text: &str) -> Option<Vec<PathBuf>> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "copy" && *l != "cut" && !l.starts_with("x-special/"))
        .collect();
    if lines.is_empty() || !lines.iter().all(|l| l.starts_with("file://")) {
        return None;
    }
    let paths: Vec<PathBuf> = lines
        .iter()
        .map(|l| PathBuf::from(percent_decode(&l["file://".len()..])))
        .filter(|p| p.is_file())
        .collect();
    (!paths.is_empty()).then_some(paths)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the clipboard holds that can be attached: a picture (saved as a PNG in the cache)
/// or copied files. Empty when it holds text, which the message box pastes itself.
pub fn read_attachments() -> Result<Vec<PathBuf>, String> {
    let mut cb =
        arboard::Clipboard::new().map_err(|e| format!("Couldn't open the clipboard: {e}"))?;
    if cb.get_text().is_ok_and(|t| !t.trim().is_empty()) {
        return Ok(Vec::new());
    }
    if let Ok(img) = cb.get_image() {
        let folder = crate::settings::cache_folder("pasted");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let name = format!(
            "Pasted image {}.png",
            chrono::Local::now().format("%Y-%m-%d %H-%M-%S")
        );
        let path = folder.join(name);
        let buf =
            image::RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
                .ok_or("The pasted picture was damaged.")?;
        buf.save(&path)
            .map_err(|e| format!("Couldn't save the pasted picture: {e}"))?;
        return Ok(vec![path]);
    }
    if let Ok(files) = cb.get().file_list() {
        return Ok(files.into_iter().filter(|p| p.is_file()).collect());
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_text_is_not_files() {
        assert!(copied_files("hello").is_none());
        assert!(copied_files("file:///definitely/not/here.png").is_none());
    }

    #[test]
    fn decodes_file_uris() {
        assert_eq!(percent_decode("/tmp/a%20b.png"), "/tmp/a b.png");
        let dir = std::env::temp_dir().join("notteams-paste-test.txt");
        std::fs::write(&dir, "x").unwrap();
        let uri = format!(
            "x-special/gnome-copied-files\ncopy\nfile://{}",
            dir.display()
        );
        assert_eq!(copied_files(&uri), Some(vec![dir.clone()]));
        let _ = std::fs::remove_file(dir);
    }
}
