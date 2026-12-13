//! Finds the working-folder reports in a shell's output before the parser sees it: OSC 7 (`file://host/path`),
//! OSC 9;9 (Windows Terminal's `9;9;"C:\path"`) and OSC 1337;CurrentDir= (iTerm2). alacritty_terminal ignores these,
//! so the PTY reader passes every chunk through an [`OscScanner`] on its way to the parser.

use std::path::PathBuf;

/// An OSC longer than this is not a path report: it is dropped.
const MAX_OSC: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Esc,
    Osc,
    /// ESC seen inside an OSC: a `\` ends it.
    OscEsc,
}

/// A byte-at-a-time scanner; it keeps its state between chunks, so a sequence split across two reads is still found.
#[derive(Debug)]
pub struct OscScanner {
    state: State,
    buf: Vec<u8>,
    overflow: bool,
}

impl Default for OscScanner {
    fn default() -> Self {
        Self::new()
    }
}

impl OscScanner {
    pub fn new() -> Self {
        Self { state: State::Ground, buf: Vec::new(), overflow: false }
    }

    /// Scans a chunk and calls `found` with each working folder reported in it.
    pub fn feed(&mut self, bytes: &[u8], mut found: impl FnMut(PathBuf)) {
        for &b in bytes {
            match self.state {
                State::Ground => {
                    if b == 0x1b {
                        self.state = State::Esc;
                    }
                }
                State::Esc => {
                    if b == b']' {
                        self.state = State::Osc;
                        self.buf.clear();
                        self.overflow = false;
                    } else if b != 0x1b {
                        self.state = State::Ground;
                    }
                }
                State::Osc => match b {
                    0x07 => self.finish(&mut found),
                    0x1b => self.state = State::OscEsc,
                    // a control character that cannot be in an OSC: it was cut off
                    0x18 | 0x1a => self.state = State::Ground,
                    _ => self.push(b),
                },
                State::OscEsc => {
                    if b == b'\\' {
                        self.finish(&mut found);
                    } else if b == b']' {
                        // ESC ] again: a new OSC starts
                        self.state = State::Osc;
                        self.buf.clear();
                        self.overflow = false;
                    } else {
                        self.state = State::Ground;
                    }
                }
            }
        }
    }

    fn push(&mut self, b: u8) {
        if self.buf.len() < MAX_OSC {
            self.buf.push(b);
        } else {
            self.overflow = true;
        }
    }

    fn finish(&mut self, found: &mut impl FnMut(PathBuf)) {
        self.state = State::Ground;
        if self.overflow {
            return;
        }
        if let Ok(text) = std::str::from_utf8(&self.buf)
            && let Some(path) = parse_cwd_osc(text)
        {
            found(path);
        }
    }
}

/// The folder an OSC body (what is between `ESC ]` and the terminator) reports, if it is a folder report.
pub fn parse_cwd_osc(body: &str) -> Option<PathBuf> {
    if let Some(rest) = body.strip_prefix("7;") {
        return parse_file_url(rest);
    }
    if let Some(rest) = body.strip_prefix("9;9;") {
        let rest = rest.trim();
        let rest = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(rest);
        return normalize(rest);
    }
    if let Some(rest) = body.strip_prefix("1337;CurrentDir=") {
        return normalize(rest);
    }
    None
}

/// `file://host/path` (or `file:///path`) to a path; the path is percent-decoded.
fn parse_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // the host runs to the first slash; a Windows path written raw (`file://host/C:\x`) has its slash before the drive
    let slash = rest.find('/')?;
    let path = percent_decode(&rest[slash..]);
    normalize(&path)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// A reported path as a path of this system. On Windows: `/C:/x` and `C:/x` become `C:\x`, Git Bash's `/c/x` and
/// WSL's `/mnt/c/x` become `C:\x`; a Unix path with no drive is not a Windows folder and gives `None`.
pub fn normalize(path: &str) -> Option<PathBuf> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    #[cfg(windows)]
    {
        let bytes = path.as_bytes();
        let drive_at = |i: usize| {
            bytes.len() > i + 1
                && bytes[i].is_ascii_alphabetic()
                && bytes[i + 1] == b':'
                && (bytes.len() == i + 2 || bytes[i + 2] == b'/' || bytes[i + 2] == b'\\')
        };
        let fix = |drive: u8, rest: &str| -> PathBuf {
            let rest = rest.replace('/', "\\");
            let rest = if rest.starts_with('\\') { rest } else { format!("\\{rest}") };
            PathBuf::from(format!("{}:{}", (drive as char).to_ascii_uppercase(), rest))
        };
        if drive_at(0) {
            return Some(fix(bytes[0], &path[2..]));
        }
        if bytes[0] == b'/' && drive_at(1) {
            return Some(fix(bytes[1], &path[3..]));
        }
        // Git Bash / MSYS: /c or /c/...
        if bytes.len() >= 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && (bytes.len() == 2 || bytes[2] == b'/')
        {
            return Some(fix(bytes[1], &path[2..]));
        }
        // WSL: /mnt/c/...
        if let Some(rest) = path.strip_prefix("/mnt/") {
            let rb = rest.as_bytes();
            if !rb.is_empty() && rb[0].is_ascii_alphabetic() && (rb.len() == 1 || rb[1] == b'/') {
                return Some(fix(rb[0], &rest[1..]));
            }
        }
        // UNC
        if path.starts_with("\\\\") || path.starts_with("//") {
            return Some(PathBuf::from(path.replace('/', "\\")));
        }
        None
    }
    #[cfg(not(windows))]
    {
        path.starts_with('/').then(|| PathBuf::from(path))
    }
}

#[cfg(test)]
mod tests {
    use super::{OscScanner, parse_cwd_osc};
    use std::path::PathBuf;

    fn scan(chunks: &[&[u8]]) -> Vec<PathBuf> {
        let mut s = OscScanner::new();
        let mut out = Vec::new();
        for c in chunks {
            s.feed(c, |p| out.push(p));
        }
        out
    }

    #[cfg(windows)]
    #[test]
    fn finds_both_reports_in_conpty_output() {
        // what ConPTY really sends for cmd with a PROMPT that reports the folder
        let out = scan(&[b"x\x1b]0;title\x07\x1b]9;9;C:\\Windows\x1b\\\x1b]7;file://host/C:\\Windows\x1b\\C:\\Windows>"]);
        assert_eq!(out, vec![PathBuf::from("C:\\Windows"), PathBuf::from("C:\\Windows")]);
    }

    #[cfg(windows)]
    #[test]
    fn a_report_split_across_reads_is_still_found() {
        let out = scan(&[b"\x1b]9;9;\"C:\\Us", b"ers\\x\"", b"\x07"]);
        assert_eq!(out, vec![PathBuf::from("C:\\Users\\x")]);
    }

    #[cfg(windows)]
    #[test]
    fn unix_style_paths_map_to_drives() {
        assert_eq!(parse_cwd_osc("7;file://pc/c/Users/a%20b"), Some(PathBuf::from("C:\\Users\\a b")));
        assert_eq!(parse_cwd_osc("7;file:///C:/Users/x"), Some(PathBuf::from("C:\\Users\\x")));
        assert_eq!(parse_cwd_osc("7;file://pc/mnt/d/src"), Some(PathBuf::from("D:\\src")));
        assert_eq!(parse_cwd_osc("7;file://pc/home/me"), None);
        assert_eq!(parse_cwd_osc("1337;CurrentDir=C:\\x"), Some(PathBuf::from("C:\\x")));
        assert_eq!(parse_cwd_osc("9;9;C:\\"), Some(PathBuf::from("C:\\")));
    }

    #[test]
    fn other_sequences_are_ignored() {
        assert!(scan(&[b"\x1b]0;title\x07\x1b[31mred\x1b]8;;http://x\x1b\\"]).is_empty());
        assert_eq!(parse_cwd_osc("2;hello"), None);
    }

    #[test]
    fn an_endless_osc_is_dropped() {
        let mut long = b"\x1b]9;9;C:\\".to_vec();
        long.extend(std::iter::repeat_n(b'a', 10_000));
        long.push(0x07);
        assert!(scan(&[&long]).is_empty());
    }
}
