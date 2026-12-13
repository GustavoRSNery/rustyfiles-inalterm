//! Keys to the bytes a terminal program expects (xterm's encoding, as Windows Terminal and alacritty send it).
//!
//! Only keys that are not plain text are encoded here: a printable key with no modifier (or with AltGr) returns `None`
//! and arrives as text through the input handler, so IME, dead keys and Turkish/CJK layouts work.

use alacritty_terminal::term::TermMode;
use gpui_kit::Keystroke;

/// xterm's modifier parameter: 1 + shift + 2·alt + 4·ctrl.
fn modifier_param(shift: bool, alt: bool, ctrl: bool) -> u8 {
    1 + shift as u8 + 2 * alt as u8 + 4 * ctrl as u8
}

/// The bytes for a key, or `None` when the key is text (or not something a terminal sends).
pub fn encode(ks: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let m = &ks.modifiers;
    if m.platform {
        return None;
    }
    let (shift, alt, ctrl) = (m.shift, m.alt, m.control);
    let param = modifier_param(shift, alt, ctrl);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let esc = |s: &str| -> Option<Vec<u8>> { Some(s.as_bytes().to_vec()) };

    // cursor keys and Home/End: CSI 1;m X with modifiers, SS3 X in application cursor mode
    let cursor_letter = match ks.key.as_str() {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        _ => None,
    };
    if let Some(letter) = cursor_letter {
        return if param > 1 {
            esc(&format!("\x1b[1;{param}{letter}"))
        } else if app_cursor {
            esc(&format!("\x1bO{letter}"))
        } else {
            esc(&format!("\x1b[{letter}"))
        };
    }

    // CSI n ~ keys
    let tilde = match ks.key.as_str() {
        "insert" => Some(2),
        "delete" => Some(3),
        "pageup" => Some(5),
        "pagedown" => Some(6),
        "f5" => Some(15),
        "f6" => Some(17),
        "f7" => Some(18),
        "f8" => Some(19),
        "f9" => Some(20),
        "f10" => Some(21),
        "f11" => Some(23),
        "f12" => Some(24),
        "f13" => Some(25),
        "f14" => Some(26),
        "f15" => Some(28),
        "f16" => Some(29),
        "f17" => Some(31),
        "f18" => Some(32),
        "f19" => Some(33),
        "f20" => Some(34),
        _ => None,
    };
    if let Some(n) = tilde {
        return if param > 1 { esc(&format!("\x1b[{n};{param}~")) } else { esc(&format!("\x1b[{n}~")) };
    }

    // F1-F4: SS3 P..S, CSI 1;m P..S with modifiers
    let f14 = match ks.key.as_str() {
        "f1" => Some('P'),
        "f2" => Some('Q'),
        "f3" => Some('R'),
        "f4" => Some('S'),
        _ => None,
    };
    if let Some(letter) = f14 {
        return if param > 1 { esc(&format!("\x1b[1;{param}{letter}")) } else { esc(&format!("\x1bO{letter}")) };
    }

    match ks.key.as_str() {
        "enter" => {
            return Some(match (alt, ctrl || shift) {
                (false, false) => b"\r".to_vec(),
                (true, false) => b"\x1b\r".to_vec(),
                // shift/ctrl-enter: a line feed, which line editors take as "new line without running"
                (false, true) => b"\n".to_vec(),
                (true, true) => b"\x1b\n".to_vec(),
            });
        }
        "tab" => {
            return match (shift, alt, ctrl) {
                (false, false, false) => esc("\t"),
                (true, false, false) => esc("\x1b[Z"),
                (false, true, false) => esc("\x1b\t"),
                (true, true, false) => esc("\x1b\x1b[Z"),
                // ctrl-tab is the app's (switching tabs)
                _ => None,
            };
        }
        "escape" => return if alt { esc("\x1b\x1b") } else { esc("\x1b") },
        "backspace" => {
            return match (alt, ctrl) {
                (false, false) => esc("\x7f"),
                (false, true) => esc("\x08"),
                (true, false) => esc("\x1b\x7f"),
                (true, true) => esc("\x1b\x08"),
            };
        }
        "space" => {
            return match (alt, ctrl) {
                (false, false) => None, // text
                (false, true) => Some(vec![0]),
                (true, false) => esc("\x1b "),
                (true, true) => Some(vec![0x1b, 0]),
            };
        }
        _ => {}
    }

    // AltGr is ctrl+alt on Windows: when the layout typed a character with it, that character is text (Turkish
    // AltGr+Q is '@', and AltGr+I is 'i'). A real ctrl+alt chord types nothing and is encoded below.
    if ctrl && alt && let Some(kc) = &ks.key_char {
        let mut typed = kc.chars();
        if let (Some(c), None) = (typed.next(), typed.next())
            && !c.is_control()
        {
            return None;
        }
    }

    let mut chars = ks.key.chars();
    let key = chars.next()?;
    if chars.next().is_some() {
        // a named key not handled above (a modifier on its own, "menu", ...)
        return None;
    }

    if ctrl {
        let byte = control_byte(key, shift)?;
        return Some(if alt { vec![0x1b, byte] } else { vec![byte] });
    }
    if alt {
        // meta: ESC then the character the key types (with shift applied)
        let typed = ks.key_char.clone().filter(|s| !s.is_empty() && !s.chars().any(char::is_control));
        let text = typed.unwrap_or_else(|| if shift { key.to_uppercase().collect() } else { key.to_string() });
        let mut out = vec![0x1b];
        out.extend_from_slice(text.as_bytes());
        return Some(out);
    }
    None
}

/// The control character ctrl+`key` makes, as xterm does it.
fn control_byte(key: char, shift: bool) -> Option<u8> {
    let k = key.to_ascii_lowercase();
    Some(match k {
        'a'..='z' => k as u8 - b'a' + 1,
        '@' | '2' | ' ' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '7' | '/' => 0x1f,
        '-' if shift => 0x1f,
        '8' | '?' => 0x7f,
        _ => return None,
    })
}

/// Text pasted into the terminal: line ends as the shell expects them (CR), wrapped in bracketed-paste markers when the
/// program asked for them. Escape characters inside are removed so a paste cannot end the bracket early.
pub fn paste_bytes(text: &str, mode: TermMode) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        let clean: String = normalized.chars().filter(|&c| c != '\x1b' && c != '\u{9b}').collect();
        let mut out = b"\x1b[200~".to_vec();
        out.extend_from_slice(clean.as_bytes());
        out.extend_from_slice(b"\x1b[201~");
        out
    } else {
        normalized.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::{encode, paste_bytes};
    use alacritty_terminal::term::TermMode;
    use gpui_kit::{Keystroke, Modifiers};

    fn ks(key: &str, mods: &str, key_char: Option<&str>) -> Keystroke {
        Keystroke {
            modifiers: Modifiers {
                control: mods.contains('c'),
                alt: mods.contains('a'),
                shift: mods.contains('s'),
                platform: mods.contains('p'),
                function: false,
            },
            key: key.into(),
            key_char: key_char.map(Into::into),
        }
    }

    fn enc(key: &str, mods: &str) -> Option<Vec<u8>> {
        encode(&ks(key, mods, None), TermMode::empty())
    }

    #[test]
    fn plain_text_is_left_to_the_input_handler() {
        assert_eq!(encode(&ks("a", "", Some("a")), TermMode::empty()), None);
        assert_eq!(encode(&ks("a", "s", Some("A")), TermMode::empty()), None);
        assert_eq!(enc("space", ""), None);
    }

    #[test]
    fn control_keys() {
        assert_eq!(enc("c", "c"), Some(vec![3]));
        assert_eq!(enc("a", "c"), Some(vec![1]));
        assert_eq!(enc("[", "c"), Some(vec![0x1b]));
        assert_eq!(enc("space", "c"), Some(vec![0]));
        assert_eq!(enc("backspace", ""), Some(vec![0x7f]));
        assert_eq!(enc("backspace", "c"), Some(vec![0x08]));
        assert_eq!(enc("enter", ""), Some(b"\r".to_vec()));
        assert_eq!(enc("tab", "s"), Some(b"\x1b[Z".to_vec()));
        assert_eq!(enc("tab", "c"), None);
    }

    #[test]
    fn alt_is_meta() {
        assert_eq!(encode(&ks("b", "a", Some("b")), TermMode::empty()), Some(b"\x1bb".to_vec()));
        assert_eq!(encode(&ks("b", "as", Some("B")), TermMode::empty()), Some(b"\x1bB".to_vec()));
        assert_eq!(enc("backspace", "a"), Some(b"\x1b\x7f".to_vec()));
    }

    #[test]
    fn altgr_types_its_character() {
        // AltGr+Q on a Turkish keyboard is '@'
        assert_eq!(encode(&ks("q", "ca", Some("@")), TermMode::empty()), None);
        assert_eq!(encode(&ks("i", "ca", Some("i")), TermMode::empty()), None);
        // a ctrl+alt chord that types nothing is meta + control
        assert_eq!(encode(&ks("b", "ca", None), TermMode::empty()), Some(vec![0x1b, 2]));
    }

    #[test]
    fn cursor_keys_follow_the_mode_and_modifiers() {
        assert_eq!(enc("up", ""), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode(&ks("up", "", None), TermMode::APP_CURSOR), Some(b"\x1bOA".to_vec()));
        assert_eq!(enc("left", "c"), Some(b"\x1b[1;5D".to_vec()));
        assert_eq!(enc("right", "s"), Some(b"\x1b[1;2C".to_vec()));
        assert_eq!(enc("home", ""), Some(b"\x1b[H".to_vec()));
        assert_eq!(enc("end", "ca"), Some(b"\x1b[1;7F".to_vec()));
    }

    #[test]
    fn function_and_editing_keys() {
        assert_eq!(enc("f1", ""), Some(b"\x1bOP".to_vec()));
        assert_eq!(enc("f1", "s"), Some(b"\x1b[1;2P".to_vec()));
        assert_eq!(enc("f5", ""), Some(b"\x1b[15~".to_vec()));
        assert_eq!(enc("f12", "c"), Some(b"\x1b[24;5~".to_vec()));
        assert_eq!(enc("delete", ""), Some(b"\x1b[3~".to_vec()));
        assert_eq!(enc("pageup", "a"), Some(b"\x1b[5;3~".to_vec()));
    }

    #[test]
    fn the_windows_key_is_not_sent() {
        assert_eq!(enc("a", "p"), None);
    }

    #[test]
    fn paste_brackets_and_normalizes() {
        assert_eq!(paste_bytes("a\r\nb\n", TermMode::empty()), b"a\rb\r".to_vec());
        assert_eq!(paste_bytes("x\x1b[201~y", TermMode::BRACKETED_PASTE), b"\x1b[200~x[201~y\x1b[201~".to_vec());
    }
}
