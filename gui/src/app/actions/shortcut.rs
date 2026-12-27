//! The key combinations of the action list.
use eframe::egui::{Key, Modifiers};

/// A key combination (`Ctrl` is `Cmd` on a Mac, as everywhere in the app).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Modifiers,
    pub key: Key,
}

pub(super) const fn plain(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers::NONE,
        key,
    }
}
pub(super) const fn cmd(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers::COMMAND,
        key,
    }
}
pub(super) const fn cmd_shift(key: Key) -> Shortcut {
    Shortcut {
        mods: Modifiers {
            alt: false,
            ctrl: false,
            shift: true,
            mac_cmd: false,
            command: true,
        },
        key,
    }
}

impl Shortcut {
    /// As the menus and the shortcut window write it: "Ctrl+Shift+Z", "Del", "F1".
    pub fn text(self) -> String {
        let mut s = String::new();
        if self.mods.command {
            s.push_str(if cfg!(target_os = "macos") {
                "Cmd+"
            } else {
                "Ctrl+"
            });
        }
        if self.mods.shift {
            s.push_str("Shift+");
        }
        s.push_str(match self.key {
            Key::Delete => "Del",
            Key::Comma => ",",
            Key::Backspace => "Backspace",
            Key::Num1 => "1",
            Key::Num2 => "2",
            Key::Num3 => "3",
            k => k.name(),
        });
        s
    }
    /// A plain letter or Delete: off while tabs are placed or points edited (those modes have keys of their own).
    pub(super) fn is_plain(self) -> bool {
        !self.mods.command && !self.mods.alt && !matches!(self.key, Key::F1 | Key::F2)
    }
}
