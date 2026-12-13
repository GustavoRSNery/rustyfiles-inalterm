//! The shells a terminal can start, found on this machine.

use std::path::PathBuf;
#[cfg(not(windows))]
use std::path::Path;

/// A shell a terminal can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellProfile {
    /// Stable id, stored in settings ("pwsh", "powershell", "cmd", "git-bash", "wsl", "bash", "zsh").
    pub id: String,
    /// What the UI shows ("PowerShell 7").
    pub name: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// A hint for the icon: "powershell", "cmd", "git", "linux" or "shell".
    pub icon: Option<String>,
}

impl ShellProfile {
    fn new(id: &str, name: &str, program: PathBuf, args: &[&str], icon: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            program,
            args: args.iter().map(|a| a.to_string()).collect(),
            icon: Some(icon.into()),
        }
    }
}

/// A program on PATH.
fn on_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file())
}

fn first_file(candidates: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    candidates.into_iter().find(|p| p.is_file())
}

/// The shells found here, best first: the first one is the default when the settings name none.
#[cfg(windows)]
pub fn detect_shells() -> Vec<ShellProfile> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let sysroot = env("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let system32 = sysroot.join("System32");
    let program_files: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|k| env(k))
        .chain(env("LOCALAPPDATA").map(|l| l.join("Programs")))
        .collect();
    let mut out = Vec::new();
    let pwsh = on_path("pwsh.exe")
        .or_else(|| first_file(program_files.iter().map(|p| p.join(r"PowerShell\7\pwsh.exe"))));
    if let Some(p) = pwsh {
        out.push(ShellProfile::new("pwsh", "PowerShell", p, &["-NoLogo"], "powershell"));
    }
    let winps = system32.join(r"WindowsPowerShell\v1.0\powershell.exe");
    if winps.is_file() {
        out.push(ShellProfile::new("powershell", "Windows PowerShell", winps, &["-NoLogo"], "powershell"));
    }
    let cmd = env("ComSpec").filter(|p| p.is_file()).unwrap_or_else(|| system32.join("cmd.exe"));
    if cmd.is_file() {
        out.push(ShellProfile::new("cmd", "Command Prompt", cmd, &[], "cmd"));
    }
    let git_bash = first_file(program_files.iter().map(|p| p.join(r"Git\bin\bash.exe")));
    if let Some(p) = git_bash {
        out.push(ShellProfile::new("git-bash", "Git Bash", p, &["--login", "-i"], "git"));
    }
    let wsl = system32.join("wsl.exe");
    if wsl.is_file() {
        out.push(ShellProfile::new("wsl", "WSL", wsl, &[], "linux"));
    }
    out
}

#[cfg(not(windows))]
pub fn detect_shells() -> Vec<ShellProfile> {
    let mut out = Vec::new();
    if let Some(sh) = std::env::var_os("SHELL").map(PathBuf::from).filter(|p| p.is_file()) {
        let name = sh.file_name().and_then(|n| n.to_str()).unwrap_or("shell").to_string();
        out.push(ShellProfile::new(&name, &name, sh.clone(), &["-l"], "shell"));
    }
    for (id, p) in [("zsh", "/bin/zsh"), ("bash", "/bin/bash"), ("fish", "/usr/local/bin/fish")] {
        let p = Path::new(p);
        if p.is_file() && !out.iter().any(|s: &ShellProfile| s.program == p) {
            out.push(ShellProfile::new(id, id, p.to_path_buf(), &["-l"], "shell"));
        }
    }
    out
}

/// The shell for an id from the settings, else the best one found.
pub fn pick_shell(id: &str) -> Option<ShellProfile> {
    let all = detect_shells();
    all.iter().find(|s| s.id == id).cloned().or_else(|| all.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_at_least_one_shell() {
        let all = detect_shells();
        assert!(!all.is_empty());
        assert!(all.iter().all(|s| s.program.is_file()));
    }
}
