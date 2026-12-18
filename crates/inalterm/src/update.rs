//! Updates for the copy installed with `inalterm-win-Setup.exe` (Velopack, from this repository's GitHub releases).
//!
//! The copy rustyfiles installs as an add-on is not a Velopack install: rustyfiles updates it, and nothing here does
//! anything for it (`UpdateManager::new` fails outside a Velopack install). The zip run from any folder is the same.
//!
//! HOW AN UPDATE ARRIVES. A while after the start, and then twice a day, a thread asks GitHub for a newer release and
//! downloads it. It is applied at the next start of inalterm, before any window opens; Velopack then starts the new
//! version in its place. Nothing is applied while inalterm runs: Velopack stops every process in the install folder to
//! swap the files, and those are the user's shells. For the same reason the start only applies it when no other inalterm
//! is running (a named mutex, held for the life of the process).

use std::time::Duration;

use velopack::sources::{FileSource, GithubSource};
use velopack::{UpdateCheck, UpdateManager, VelopackApp};

const REPO: &str = "https://github.com/gelenmedya/inalterm";
/// The first check waits until the window is up and the shell has started.
const FIRST_CHECK: Duration = Duration::from_secs(30);
const EVERY: Duration = Duration::from_secs(12 * 60 * 60);

/// Velopack's install, update and uninstall hooks (they return quickly and exit), and a downloaded update applied when
/// this is the only inalterm running. The first thing `main` does.
pub fn startup() {
    let alone = only_inalterm_running();
    VelopackApp::build().set_auto_apply_on_startup(alone).run();
}

/// Looks for a newer version now and then, and downloads it for the next start. Does nothing outside a Velopack install.
pub fn check_in_background() {
    std::thread::Builder::new()
        .name("updates".into())
        .spawn(|| {
            let Some(um) = manager() else { return };
            std::thread::sleep(FIRST_CHECK);
            loop {
                match um.check_for_updates() {
                    Ok(UpdateCheck::UpdateAvailable(info)) => match um.download_updates(&info, None) {
                        Ok(()) => log::info!("inalterm {} is downloaded; it is applied at the next start", info.TargetFullRelease.Version),
                        Err(e) => log::warn!("update download: {e}"),
                    },
                    Ok(_) => {}
                    Err(e) => log::warn!("update check: {e}"),
                }
                // downloaded now or by an earlier run that could not apply it: the window offers a restart
                *PENDING.lock().unwrap() = um.get_update_pending_restart();
                std::thread::sleep(EVERY);
            }
        })
        .ok();
}

/// A downloaded update waiting to be applied.
static PENDING: std::sync::Mutex<Option<velopack::VelopackAsset>> = std::sync::Mutex::new(None);

/// The version of a downloaded update, while one waits.
pub fn pending_version() -> Option<String> {
    PENDING.lock().unwrap().as_ref().map(|a| a.Version.clone())
}

/// Asks Velopack to apply the downloaded update once this process has ended, and start inalterm again after it
/// (the session host is not in the install folder: its shells keep running through the update).
pub fn apply_when_closed() -> Result<(), String> {
    let asset = PENDING.lock().unwrap().clone().ok_or("no update is waiting")?;
    let um = manager().ok_or("not an installed copy")?;
    um.wait_exit_then_apply_updates(&asset, true, true, Vec::<String>::new()).map_err(|e| e.to_string())
}

/// The Velopack install this copy belongs to. `INALTERM_UPDATE_FEED` names a local folder of packed releases to update
/// from instead of GitHub (for trying an update before it is released).
fn manager() -> Option<UpdateManager> {
    let made = match std::env::var_os("INALTERM_UPDATE_FEED") {
        Some(dir) => UpdateManager::new(FileSource::new(dir), None, None),
        None => UpdateManager::new(GithubSource::new(REPO, None, false), None, None),
    };
    made.ok()
}

/// Whether no other inalterm is running (any copy: they share the mutex). Also takes the mutex for this process.
#[cfg(windows)]
fn only_inalterm_running() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;
    // SAFETY: a named mutex with default security; the handle is kept open until the process ends
    match unsafe { CreateMutexW(None, false, w!("Local\\inalterm.running")) } {
        Ok(_handle) => (unsafe { GetLastError() }) != ERROR_ALREADY_EXISTS,
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn only_inalterm_running() -> bool {
    true
}
