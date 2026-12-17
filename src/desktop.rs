//! Desktop integration on Linux: the app menu entry and icon for the current user.
//!
//! GNOME and its taskbars show a window's icon by matching its class
//! (`com.hawwwran.notteams`) to an installed .desktop entry; a window without one gets a
//! generic icon. So on start we make sure `~/.local/share` has our entry (pointing at the
//! program that is running) and our icon, rewriting them only when they differ.
//! `NOTTEAMS_NO_DESKTOP_ENTRY=1` turns this off, and so does running as a Flatpak, which
//! installs its own entry and icon. With a NotTeams Flatpak installed, a build run from a
//! checkout writes no entry and removes the one it wrote before: under the same name in
//! `~/.local/share`, it would hide the Flatpak's, and the app menu would start the checkout's
//! build instead of the installed app.

#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};

/// Whether NotTeams runs inside a Flatpak sandbox (Flatpak puts this file in every one).
pub fn in_flatpak() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

#[cfg(target_os = "linux")]
pub fn ensure_installed() {
    if crate::brand::env("NO_DESKTOP_ENTRY").is_some() || in_flatpak() {
        return;
    }
    let Some(data) = dirs::data_dir() else { return };
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // The user's installation, and the system's at its usual place.
    let flatpaks = [data.join("flatpak"), PathBuf::from("/var/lib/flatpak")];
    if sync_entry(&data, &flatpaks, &exe) {
        let apps = data.join("applications");
        std::thread::spawn(move || {
            let _ = std::process::Command::new("update-desktop-database")
                .arg(apps)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }
}

/// Writes the entry for `exe` and the icon under `data`, or removes them when one of the
/// installations `flatpaks` holds a NotTeams Flatpak, and removes what builds from before
/// the rename left. Whether anything changed.
#[cfg(target_os = "linux")]
fn sync_entry(data: &Path, flatpaks: &[PathBuf], exe: &Path) -> bool {
    let icon_path = data.join("icons/hicolor/scalable/apps/com.hawwwran.notteams.svg");
    let entry_path = data.join("applications/com.hawwwran.notteams.desktop");
    let flatpak_installed = flatpaks.iter().any(|installation| {
        installation
            .join("exports/share/applications/com.hawwwran.notteams.desktop")
            .exists()
    });

    let mut changed = false;
    if flatpak_installed {
        for path in [&entry_path, &icon_path] {
            changed |= std::fs::remove_file(path).is_ok();
        }
    } else {
        let icon = include_bytes!("../packaging/com.hawwwran.notteams.svg").as_slice();
        // Exec gets the running program's path, quoted as the desktop-entry spec asks.
        let exec = format!(
            "\"{}\"",
            exe.display()
                .to_string()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        );
        let entry = include_str!("../packaging/com.hawwwran.notteams.desktop")
            .replace("Exec=notteams", &format!("Exec={exec}"));
        for (path, bytes) in [(&icon_path, icon), (&entry_path, entry.as_bytes())] {
            if std::fs::read(path).is_ok_and(|old| old == bytes) {
                continue;
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            changed |= std::fs::write(path, bytes).is_ok();
        }
    }
    // Builds from before the rename may have left their own entry behind.
    for old in [
        data.join("applications/com.hawwwran.teams-rs.desktop"),
        data.join("icons/hicolor/scalable/apps/com.hawwwran.teams-rs.svg"),
    ] {
        changed |= std::fs::remove_file(old).is_ok();
    }
    changed
}

#[cfg(not(target_os = "linux"))]
pub fn ensure_installed() {}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_checkout_run_leaves_an_installed_flatpaks_entry_alone() {
        let scratch = std::env::temp_dir().join(format!("notteams-desktop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let data = scratch.join("data");
        let flatpak = scratch.join("flatpak");
        let entry = data.join("applications/com.hawwwran.notteams.desktop");
        let icon = data.join("icons/hicolor/scalable/apps/com.hawwwran.notteams.svg");
        let exe = Path::new("/checkout/target/debug/notteams");

        assert!(sync_entry(&data, std::slice::from_ref(&flatpak), exe));
        let written = std::fs::read_to_string(&entry).unwrap();
        assert!(
            written.contains("Exec=\"/checkout/target/debug/notteams\""),
            "{written}"
        );
        assert!(icon.exists());
        assert!(!sync_entry(&data, std::slice::from_ref(&flatpak), exe));

        let export = flatpak.join("exports/share/applications/com.hawwwran.notteams.desktop");
        std::fs::create_dir_all(export.parent().unwrap()).unwrap();
        std::fs::write(&export, "").unwrap();
        assert!(sync_entry(&data, std::slice::from_ref(&flatpak), exe));
        assert!(!entry.exists());
        assert!(!icon.exists());
        assert!(!sync_entry(&data, std::slice::from_ref(&flatpak), exe));

        std::fs::remove_dir_all(&scratch).unwrap();
    }
}
