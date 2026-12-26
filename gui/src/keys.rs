//! Host keyboard to C64 keyboard matrix.
//!
//! Letters, digits, RETURN, SPACE, cursor keys, F-keys, DEL, HOME, RUN/STOP,
//! CTRL and C= are mapped by key; punctuation is mapped by the character
//! the host keyboard produces (so `"` types `"` whatever the layout), and is
//! then typed with the C64's own SHIFT where needed.
//
// Copyright (C) 2026 VERA Labs by Brian Scott.
// Licensed under the GNU General Public License v3 or later.

use eframe::egui::{Key, Modifiers};

pub const HELP: &str = "\
Letters, digits, Space, Return  as on the C64
Backspace = INST/DEL     Insert = INST (Shift+DEL)
Home = CLR/HOME          Esc = RUN/STOP
Page Up = RESTORE        Tab / Ctrl = CTRL
Alt = C= (Commodore)     F1-F8 = F1-F8 (F2 = Shift+F1 …)
Cursor keys: Right/Down, Left = Shift+Right, Up = Shift+Down
Shift+letter = shifted letter (graphics in upper case mode)
Punctuation: type it as on your keyboard
F9 pause   F10 warp   F11 debugger   F12 reset   Shift+F12 power cycle
Joystick (Machine menu): cursor keys + Space = fire";

/// C64 keys to hold for a host key, or None (handled by text / not mapped).
pub fn map_key(key: Key, m: Modifiers) -> Option<Vec<&'static str>> {
    let mut v: Vec<&'static str> = Vec::new();
    let base: &'static str = match key {
        Key::A => "A", Key::B => "B", Key::C => "C", Key::D => "D", Key::E => "E", Key::F => "F",
        Key::G => "G", Key::H => "H", Key::I => "I", Key::J => "J", Key::K => "K", Key::L => "L",
        Key::M => "M", Key::N => "N", Key::O => "O", Key::P => "P", Key::Q => "Q", Key::R => "R",
        Key::S => "S", Key::T => "T", Key::U => "U", Key::V => "V", Key::W => "W", Key::X => "X",
        Key::Y => "Y", Key::Z => "Z",
        Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8 | Key::Num9 => {
            if m.shift {
                return None; // shifted digits are symbols: typed from the text event
            }
            match key {
                Key::Num0 => "0", Key::Num1 => "1", Key::Num2 => "2", Key::Num3 => "3", Key::Num4 => "4",
                Key::Num5 => "5", Key::Num6 => "6", Key::Num7 => "7", Key::Num8 => "8", _ => "9",
            }
        }
        Key::Space => "SPACE",
        Key::Enter => "RETURN",
        Key::Backspace => "DEL",
        Key::Insert => {
            return Some(vec!["LSHIFT", "DEL"]);
        }
        Key::Home => "HOME",
        Key::Escape => "STOP",
        Key::Tab => "CTRL",
        Key::ArrowRight => "RIGHT",
        Key::ArrowDown => "DOWN",
        Key::ArrowLeft => {
            return Some(vec!["LSHIFT", "RIGHT"]);
        }
        Key::ArrowUp => {
            return Some(vec!["LSHIFT", "DOWN"]);
        }
        Key::F1 => "F1",
        Key::F3 => "F3",
        Key::F5 => "F5",
        Key::F7 => "F7",
        Key::F2 => return Some(vec!["LSHIFT", "F1"]),
        Key::F4 => return Some(vec!["LSHIFT", "F3"]),
        Key::F6 => return Some(vec!["LSHIFT", "F5"]),
        Key::F8 => return Some(vec!["LSHIFT", "F7"]),
        _ => return None,
    };
    if m.shift {
        v.push("LSHIFT");
    }
    if m.ctrl {
        v.push("CTRL");
    }
    if m.alt {
        v.push("CBM");
    }
    v.push(base);
    Some(v)
}

/// Joystick bit for a host key when cursor keys act as a joystick.
pub fn joy_bit(key: Key) -> Option<u8> {
    match key {
        Key::ArrowUp => Some(1),
        Key::ArrowDown => Some(2),
        Key::ArrowLeft => Some(4),
        Key::ArrowRight => Some(8),
        Key::Space => Some(16),
        _ => None,
    }
}
