//! Keys as the system PressCraft runs on names them. On Apple systems shortcuts keep the Mac's
//! symbols (⌘ ⌥ ⌃ ⇧). Elsewhere (Windows, Linux, Android) Control stands for Command and Alt for
//! Option: «⌥⇧⌘W» reads «Ctrl+Alt+Mayús+W», «⌥ clic» reads «Alt+clic». The Mac's own Control
//! shortcuts move to Alt there (⌃1 → Alt+1), and to Alt+Mayús when they also use Command
//! (⌃⌘= → Ctrl+Alt+Mayús+=), so none falls on another shortcut.

/// Whether this build is for an Apple system.
pub const APPLE: bool = cfg!(any(target_os = "macos", target_os = "ios"));

/// The modifiers of a menu shortcut ("Alt+Shift+Cmd+S": Cmd is Command, Alt is Option, Ctrl the
/// Mac's Control) as this system has them: (command, alt, shift, mac control) and the key.
pub fn mods_of(k: &str, apple: bool) -> (bool, bool, bool, bool, String) {
    let parts: Vec<&str> = k.split('+').collect();
    let (mods, key) = if parts.len() > 1 && parts.last() == Some(&"") {
        // "Cmd++" style: the key is "+".
        (&parts[..parts.len() - 2], "+")
    } else {
        let (m, k) = parts.split_at(parts.len().saturating_sub(1));
        (m, k.first().copied().unwrap_or(""))
    };
    let (mut cmd, mut alt, mut shift, mut ctrl) = (false, false, false, false);
    for m in mods {
        match *m {
            "Cmd" => cmd = true,
            "Alt" => alt = true,
            "Shift" => shift = true,
            "Ctrl" => ctrl = true,
            _ => {}
        }
    }
    if !apple && ctrl {
        // No third key there: the Mac's Control becomes Alt (and Alt+Shift beside Command).
        ctrl = false;
        alt = true;
        if cmd {
            shift = true;
        }
    }
    (cmd, alt, shift, ctrl, key.to_string())
}

/// A menu shortcut as this system writes it: ⌥⇧⌘S on Apple systems, Ctrl+Alt+Mayús+S elsewhere.
pub fn shortcut_label(k: &str) -> String {
    label_for(k, APPLE)
}

pub fn label_for(k: &str, apple: bool) -> String {
    let (cmd, alt, shift, ctrl, key) = mods_of(k, apple);
    let key = match key.as_str() {
        "Enter" => if apple { "↩" } else { "Intro" }.to_string(),
        "Backspace" => if apple { "⌫" } else { "Retroceso" }.to_string(),
        "Tab" => if apple { "⇥" } else { "Tab" }.to_string(),
        "Space" => if apple { "Espacio" } else { "Espacio" }.to_string(),
        _ => key,
    };
    if apple {
        let mut s = String::new();
        if ctrl {
            s.push('⌃');
        }
        if alt {
            s.push('⌥');
        }
        if shift {
            s.push('⇧');
        }
        if cmd {
            s.push('⌘');
        }
        s.push_str(&key);
        s
    } else {
        let mut parts: Vec<String> = vec![];
        if cmd {
            parts.push("Ctrl".into());
        }
        if alt {
            parts.push("Alt".into());
        }
        if shift {
            parts.push("Mayús".into());
        }
        parts.push(key);
        parts.join("+")
    }
}

/// egui's shortcut for a menu shortcut on this system.
pub fn egui_shortcut(k: &str) -> Option<eframe::egui::KeyboardShortcut> {
    use eframe::egui::{Key, KeyboardShortcut, Modifiers};
    let (cmd, alt, shift, ctrl, key) = mods_of(k, APPLE);
    let mut m = Modifiers::NONE;
    m.alt = alt;
    m.shift = shift;
    m.ctrl = ctrl;
    if cmd {
        m.command = true;
        if APPLE {
            m.mac_cmd = true;
        } else {
            m.ctrl = true;
        }
    }
    let key = match key.as_str() {
        "=" => Key::Equals,
        "-" => Key::Minus,
        "+" => Key::Plus,
        "[" => Key::OpenBracket,
        "]" => Key::CloseBracket,
        ";" => Key::Semicolon,
        "'" => Key::Quote,
        "," => Key::Comma,
        "." => Key::Period,
        "Enter" => Key::Enter,
        k => Key::from_name(k)?,
    };
    Some(KeyboardShortcut::new(m, key))
}

/// A text that names keys with the Mac's symbols, as this system names them.
pub fn os(s: &str) -> String {
    if APPLE {
        s.to_string()
    } else {
        os_for(s)
    }
}

/// [`os`] for a system other than Apple's (kept apart so the checks can try it on a Mac).
pub fn os_for(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let is_mod = |c: char| matches!(c, '⌘' | '⌥' | '⌃' | '⇧');
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if !is_mod(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // A run of modifier symbols, then (maybe) the key they go with.
        let (mut cmd, mut alt, mut shift, mut ctrl) = (false, false, false, false);
        while i < chars.len() && is_mod(chars[i]) {
            match chars[i] {
                '⌘' => cmd = true,
                '⌥' => alt = true,
                '⌃' => ctrl = true,
                _ => shift = true,
            }
            i += 1;
        }
        if ctrl {
            alt = true;
            if cmd {
                shift = true;
            }
        }
        let mut names: Vec<&str> = vec![];
        if cmd {
            names.push("Ctrl");
        }
        if alt {
            names.push("Alt");
        }
        if shift {
            names.push("Mayús");
        }
        let joined = names.join("+");
        // Right after the symbols: a key («⌘B», «⌘,», «⌘−») or a space and a word («⌥ clic»).
        match chars.get(i) {
            Some(c) if !c.is_whitespace() && !matches!(c, ')' | ':') => {
                out.push_str(&joined);
                out.push('+');
            }
            Some(' ') if chars.get(i + 1..i + 5).is_some_and(|w| w.iter().collect::<String>() == "clic") => {
                out.push_str(&joined);
                out.push('+');
                i += 1;
            }
            _ => out.push_str(&joined),
        }
    }
    out
}
