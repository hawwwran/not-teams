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
//! this program (`--hold-clipboard`) when the thread is gone.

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
            failed: false,
            helpers: Vec::new(),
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
    /// Set once the in-app clipboard has failed, so the log says so once, not per copy.
    failed: bool,
    helpers: Vec<std::process::Child>,
}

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
        let Ok(mut clipboard) = self.clipboard.lock() else {
            return;
        };
        if clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => *clipboard = Some(cb),
                Err(e) => note(&format!("couldn't open the clipboard: {e}")),
            }
        }
        // Once arboard's thread has ended, this fails at once, so trying costs nothing.
        let copied = match clipboard.as_mut().map(|cb| cb.set_text(text.clone())) {
            Some(Ok(())) => return,
            Some(Err(e)) => e.to_string(),
            None => "no clipboard".to_string(),
        };
        if !self.failed {
            self.failed = true;
            note(&format!(
                "copying in the app failed ({copied}); a helper holds copied text from now on"
            ));
        }
        self.helpers
            .retain_mut(|h| matches!(h.try_wait(), Ok(None)));
        match spawn_holder(&text) {
            Ok(child) => self.helpers.push(child),
            Err(e) => note(&format!("the clipboard helper didn't start: {e}")),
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
    let path = crate::brand::cache_dir().join("clipboard.log");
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
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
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
