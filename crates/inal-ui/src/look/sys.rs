//! What the look reads from the system: Windows' accent palette and build number. Only the look watcher's thread calls
//! these, never the UI thread. Other systems get `None` (no accent, no Mica).

#[cfg(windows)]
mod imp {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::HSTRING;

    fn read(root: HKEY, subkey: &str, value: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        let (subkey, value) = (HSTRING::from(subkey), HSTRING::from(value));
        let mut len = 0u32;
        // SAFETY: the strings outlive the calls; the first call asks for the size, the second writes at most `len`
        // bytes into a buffer of exactly that size.
        unsafe {
            RegGetValueW(root, &subkey, &value, flags, None, None, Some(&mut len)).ok().ok()?;
            let mut buf = vec![0u8; len as usize];
            RegGetValueW(root, &subkey, &value, flags, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
                .ok()
                .ok()?;
            buf.truncate(len as usize);
            Some(buf)
        }
    }

    pub fn accent_palette() -> Option<Vec<u8>> {
        read(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent",
            "AccentPalette",
            RRF_RT_REG_BINARY,
        )
    }

    pub fn build_number() -> Option<String> {
        let raw = read(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
            RRF_RT_REG_SZ,
        )?;
        let wide: Vec<u16> =
            raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
        Some(String::from_utf16_lossy(&wide))
    }

    /// A Remote Desktop (RDP) session: Windows itself says so.
    fn session_is_remote() -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
        // SAFETY: a plain query.
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }

    /// A viewer's capture program running in the same Windows session as this program.
    fn viewer_process_in_my_session() -> bool {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        };
        use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        let mut mine = 0u32;
        // SAFETY: plain queries; the snapshot handle is closed before returning.
        unsafe {
            if ProcessIdToSessionId(std::process::id(), &mut mine).is_err() {
                return false;
            }
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = false;
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                    if super::is_viewer_process(&String::from_utf16_lossy(&e.szExeFile[..len])) {
                        let mut theirs = u32::MAX;
                        if ProcessIdToSessionId(e.th32ProcessID, &mut theirs).is_ok() && theirs == mine {
                            found = true;
                            break;
                        }
                    }
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    pub fn remote_session() -> bool {
        session_is_remote() || viewer_process_in_my_session()
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn accent_palette() -> Option<Vec<u8>> {
        None
    }

    pub fn build_number() -> Option<String> {
        None
    }

    pub fn remote_session() -> bool {
        false
    }
}

pub use imp::{accent_palette, build_number};

/// The programs that take the picture of the user's desktop for a remote viewer, lowercase and without ".exe". Chrome Remote
/// Desktop runs `remoting_desktop` inside the signed-in session (its `remoting_host` and the others stay in session 0).
const VIEWER_PROCESSES: &[&str] = &["remoting_desktop"];

/// Whether an executable name (`remoting_desktop.exe`, any case) is one of the viewers' capture programs. Pure.
pub fn is_viewer_process(exe: &str) -> bool {
    let lower = exe.trim().to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    VIEWER_PROCESSES.contains(&name)
}

/// Whether a remote screen viewer (Chrome Remote Desktop, Remote Desktop) is watching this session. HyperGlass is drawn by the
/// graphics card over a copy of the screen, and such a viewer never receives that window: the person sees an empty screen while the
/// program runs. `INALTERM_FORCE_GLASS=1` says "no viewer" on any PC, for a viewer that does show the glass.
pub fn remote_viewer() -> bool {
    std::env::var_os("INALTERM_FORCE_GLASS").is_none() && glass_hidden_from_viewers(build_number().as_deref()) && imp::remote_session()
}

/// The first Windows 11 build whose glass leaves its windows in the capture (24H2): its engine puts them in the capture session's own
/// exclusion list, and a viewer shows the glass as it is (seen on a Windows 11 24H2 PC through Chrome Remote Desktop).
const SESSION_CAPTURE_BUILD: u32 = 26100;

/// Whether a viewer of this Windows cannot see the glass: Windows 10 and Windows 11 before 24H2 hide the windows from every capture
/// (`WDA_EXCLUDEFROMCAPTURE`). A build that cannot be read counts as "cannot". Pure.
pub fn glass_hidden_from_viewers(build: Option<&str>) -> bool {
    build.and_then(|b| b.trim().parse::<u32>().ok()).is_none_or(|b| b < SESSION_CAPTURE_BUILD)
}

/// Mica, from Windows 11 22H2 (build 22621): the GPUI fork ignores the request below that and a window asking for it
/// would show black. (HyperGlass is drawn by the program and does not wait for this.)
pub fn mica_build(build: &str) -> bool {
    build.trim().parse::<u32>().is_ok_and(|b| b >= 22621)
}

/// `INALTERM_NO_MICA=1` answers "no" on any Windows, to look at the Windows 10 behaviour on a newer PC.
pub fn mica_supported() -> bool {
    std::env::var_os("INALTERM_NO_MICA").is_none() && build_number().is_some_and(|b| mica_build(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_number_decides_mica() {
        assert!(!mica_build("22000"));
        assert!(mica_build("22621"));
        assert!(mica_build(" 26100 "));
        assert!(!mica_build("garbage"));
    }

    #[test]
    fn only_windows_that_hide_the_glass_from_a_viewer_need_the_plain_look() {
        assert!(glass_hidden_from_viewers(Some("19045")), "Windows 10");
        assert!(glass_hidden_from_viewers(Some("22631")), "Windows 11 23H2");
        assert!(glass_hidden_from_viewers(None), "unreadable build");
        assert!(glass_hidden_from_viewers(Some("garbage")));
        assert!(!glass_hidden_from_viewers(Some("26100")), "Windows 11 24H2 keeps the glass in the capture");
        assert!(!glass_hidden_from_viewers(Some(" 26300 ")));
    }

    /// The real Windows path: a program of ours called `remoting_desktop.exe` runs in this session, and the scan finds it.
    #[cfg(windows)]
    #[test]
    fn a_running_capture_program_in_this_session_is_found() {
        let dir = std::env::temp_dir().join(format!("inalterm-viewer-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("remoting_desktop.exe");
        let ping = std::path::Path::new(&std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\PING.EXE");
        std::fs::copy(&ping, &fake).unwrap();
        let mut child = std::process::Command::new(&fake)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let seen = imp::remote_session();
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(seen, "the scan did not find the running remoting_desktop.exe");
    }

    #[test]
    fn only_the_capture_program_in_the_users_session_is_a_viewer() {
        for yes in ["remoting_desktop.exe", "REMOTING_DESKTOP.EXE", " remoting_desktop.exe ", "remoting_desktop"] {
            assert!(is_viewer_process(yes), "{yes}");
        }
        for no in ["remoting_host.exe", "remoting_network.exe", "remoting_crashpad_handler.exe", "explorer.exe", ""] {
            assert!(!is_viewer_process(no), "{no}");
        }
    }
}
