//! Kısayol metni ve "bu tuş kime gidecek" mantığı. Platformdan bağımsızdır.
//!
//! Her basılı tuşun bir sahibi vardır; bırakma olayı her zaman basmayı gören
//! tarafa gider. Böylece odak değişirken hiçbir tarafta tuş takılı kalmaz.

use crate::hid;

const ESC: u8 = 0x1B;
const CTRL_ONLY: Mods = Mods {
    ctrl: true,
    alt: false,
    shift: false,
    win: false,
};
/// Türkçe Q gibi düzenlerde AltGr'den önce Windows'un ürettiği sahte sol Ctrl.
const FAKE_CTRL_SCAN: u16 = 0x21D;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub mods: Mods,
    pub vk: u8,
}

const NAMED: [(u8, &str); 16] = [
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x13, "Pause"),
    (0x14, "CapsLock"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
];

fn key_name(vk: u8) -> String {
    if let Some((_, name)) = NAMED.iter().find(|(code, _)| *code == vk) {
        return (*name).into();
    }
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' => char::from(vk).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x90 => "NumLock".into(),
        0x91 => "ScrollLock".into(),
        _ => format!("VK{vk:02X}"),
    }
}

impl Shortcut {
    /// "Ctrl+Alt+S" biçimi. "none" ve bozuk metin için None.
    pub fn parse(text: &str) -> Option<Self> {
        let mut mods = Mods::default();
        let mut vk = None;
        for part in text.split('+') {
            match part {
                "Ctrl" => mods.ctrl = true,
                "Alt" => mods.alt = true,
                "Shift" => mods.shift = true,
                "Win" => mods.win = true,
                name => vk = (1..=254u8).find(|&v| key_name(v) == name),
            }
        }
        vk.map(|vk| Self { mods, vk })
    }

    pub fn format(self) -> String {
        let m = self.mods;
        let mut text = String::new();
        for (on, name) in [
            (m.ctrl, "Ctrl+"),
            (m.alt, "Alt+"),
            (m.shift, "Shift+"),
            (m.win, "Win+"),
        ] {
            if on {
                text += name;
            }
        }
        text + &key_name(self.vk)
    }
}

fn is_modifier(vk: u8) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub vk: u8,
    pub scan: u16,
    pub extended: bool,
    pub up: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Windows,
    Android,
    /// Kısayol tuşu vb.: iki tarafa da gitmez.
    Nobody,
}

struct Down {
    id: (u16, bool),
    vk: u8,
    usage: Option<u8>,
    owner: Owner,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    ToAndroid,
    ToWindows,
    /// Android'e yeni klavye raporu.
    Report,
    Recorded(Shortcut),
    RecordCancelled,
    /// Susturma kısayolu.
    Mute,
    /// Android odaktayken Ctrl+V.
    Paste,
}

#[derive(Default)]
pub struct Router {
    down: Vec<Down>,
    pub shortcut: Option<Shortcut>,
    pub mute: Option<Shortcut>,
    /// Android odaktayken Ctrl+V Windows panosunu yapıştırsın.
    pub paste: bool,
    /// Giriş kutusu açık: kısayollar tuş yutmasın.
    pub suspended: bool,
    /// Bağlantı var: Android'e geçilebilir.
    pub can_switch: bool,
    pub recording: bool,
    android: bool,
}

impl Router {
    /// Kanca yeniden kurulurken eski basılı tuş kayıtlarını siler.
    pub fn reset(&mut self) {
        self.down.clear();
    }

    pub fn android(&self) -> bool {
        self.android
    }

    pub fn focus_windows(&mut self) {
        self.android = false;
        // Android'e basılı görünen tuşların bırakılması Windows'a sızmasın.
        for d in &mut self.down {
            if d.owner == Owner::Android {
                d.owner = Owner::Nobody;
            }
        }
    }

    /// Kancanın göremediği bırakmaları (ör. yönetici penceresi) temizler.
    pub fn prune(&mut self, current: u8, is_down: impl Fn(u8) -> bool) {
        self.down
            .retain(|d| d.owner != Owner::Windows || d.vk == current || is_down(d.vk));
    }

    pub fn report(&self) -> Vec<u8> {
        hid::keyboard(
            self.down
                .iter()
                .filter(|d| d.owner == Owner::Android)
                .filter_map(|d| d.usage),
        )
    }

    /// Tuş Android'e ait olarak basılı mı?
    pub fn android_holds(&self, vk: u8) -> bool {
        self.down
            .iter()
            .any(|d| d.vk == vk && d.owner == Owner::Android)
    }

    pub fn mods(&self) -> Mods {
        let any = |codes: &[u8]| self.down.iter().any(|d| codes.contains(&d.vk));
        Mods {
            ctrl: any(&[0x11, 0xA2, 0xA3]),
            alt: any(&[0x12, 0xA4, 0xA5]),
            shift: any(&[0x10, 0xA0, 0xA1]),
            win: any(&[0x5B, 0x5C]),
        }
    }

    /// (olay Windows'tan gizlensin mi, ne yapılacak)
    pub fn key(&mut self, key: Key) -> (bool, Effect) {
        if key.scan == FAKE_CTRL_SCAN {
            return (self.android, Effect::None);
        }
        let id = (key.scan, key.extended);
        let held = self.down.iter().position(|d| d.id == id);
        if key.up {
            let Some(i) = held else {
                return (false, Effect::None);
            };
            return match self.down.remove(i).owner {
                Owner::Windows => (false, Effect::None),
                Owner::Nobody => (true, Effect::None),
                Owner::Android => (true, Effect::Report),
            };
        }
        if let Some(i) = held {
            // Otomatik tekrar.
            return (self.down[i].owner != Owner::Windows, Effect::None);
        }

        let mods = self.mods();
        let (owner, effect) = if key.vk == ESC && mods.ctrl && mods.alt && self.android {
            self.focus_windows();
            (Owner::Nobody, Effect::ToWindows)
        } else if self.suspended {
            (Owner::Windows, Effect::None)
        } else if self.recording {
            if key.vk == ESC {
                self.recording = false;
                (Owner::Nobody, Effect::RecordCancelled)
            } else if is_modifier(key.vk) {
                (Owner::Windows, Effect::None)
            } else {
                self.recording = false;
                let new = Shortcut { mods, vk: key.vk };
                (Owner::Nobody, Effect::Recorded(new))
            }
        } else if self.shortcut == Some(Shortcut { mods, vk: key.vk })
            && (self.android || self.can_switch)
        {
            if self.android {
                self.focus_windows();
                (Owner::Nobody, Effect::ToWindows)
            } else {
                self.android = true;
                (Owner::Nobody, Effect::ToAndroid)
            }
        } else if self.mute == Some(Shortcut { mods, vk: key.vk }) {
            (Owner::Nobody, Effect::Mute)
        } else if self.android && self.paste && key.vk == b'V' && mods == CTRL_ONLY {
            (Owner::Nobody, Effect::Paste)
        } else if self.android {
            (Owner::Android, Effect::Report)
        } else {
            (Owner::Windows, Effect::None)
        };
        self.down.push(Down {
            id,
            vk: key.vk,
            usage: hid::usage(key.vk, key.scan, key.extended),
            owner,
        });
        (owner != Owner::Windows, effect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: (u8, u16) = (0xA2, 0x1D);
    const ALT: (u8, u16) = (0xA4, 0x38);
    const S: (u8, u16) = (b'S', 0x1F);
    const A: (u8, u16) = (b'A', 0x1E);
    const ESCAPE: (u8, u16) = (ESC, 0x01);

    fn send(r: &mut Router, (vk, scan): (u8, u16), up: bool) -> (bool, Effect) {
        r.key(Key {
            vk,
            scan,
            extended: false,
            up,
        })
    }

    fn router() -> Router {
        Router {
            shortcut: Shortcut::parse("Ctrl+Alt+S"),
            can_switch: true,
            ..Router::default()
        }
    }

    #[test]
    fn shortcut_text_roundtrip() {
        for text in [
            "Ctrl+Alt+S",
            "Ctrl+Shift+Space",
            "F9",
            "CapsLock",
            "Insert",
            "Ctrl+Q",
            "Alt+X",
            "VKBA",
        ] {
            assert_eq!(Shortcut::parse(text).unwrap().format(), text);
        }
        assert_eq!(Shortcut::parse("none"), None);
        assert_eq!(Shortcut::parse(""), None);
    }

    #[test]
    fn switching_never_leaves_keys_stuck() {
        let mut r = router();
        assert_eq!(send(&mut r, CTRL, false), (false, Effect::None));
        assert_eq!(send(&mut r, ALT, false), (false, Effect::None));
        assert_eq!(send(&mut r, S, false), (true, Effect::ToAndroid));
        // Windows basıldığını gördüğü tuşların bırakılmasını da görür.
        assert_eq!(send(&mut r, S, true), (true, Effect::None));
        assert_eq!(send(&mut r, ALT, true), (false, Effect::None));
        assert_eq!(send(&mut r, CTRL, true), (false, Effect::None));

        assert_eq!(send(&mut r, A, false), (true, Effect::Report));
        assert_eq!(r.report()[7], 0x04);
        assert_eq!(send(&mut r, CTRL, false), (true, Effect::Report));
        assert_eq!(send(&mut r, ALT, false), (true, Effect::Report));
        assert_eq!(send(&mut r, S, false), (true, Effect::ToWindows));
        assert_eq!(r.report()[5..], [0; 8], "Android'de basılı tuş kalmaz");
        for key in [A, CTRL, ALT, S] {
            assert_eq!(send(&mut r, key, true), (true, Effect::None));
        }
    }

    #[test]
    fn emergency_exit_and_disconnected_shortcut() {
        let mut r = router();
        r.can_switch = false;
        send(&mut r, CTRL, false);
        send(&mut r, ALT, false);
        assert_eq!(send(&mut r, S, false), (false, Effect::None), "bağlı değil");
        send(&mut r, S, true);
        r.can_switch = true;
        assert_eq!(send(&mut r, S, false), (true, Effect::ToAndroid));
        send(&mut r, S, true);
        r.can_switch = false; // bağlantı koptu
        send(&mut r, CTRL, true);
        send(&mut r, ALT, true);
        send(&mut r, CTRL, false);
        send(&mut r, ALT, false);
        assert_eq!(send(&mut r, ESCAPE, false), (true, Effect::ToWindows));
    }

    #[test]
    fn recording_takes_first_real_key() {
        let mut r = router();
        r.recording = true;
        assert_eq!(send(&mut r, ALT, false), (false, Effect::None));
        let (hidden, effect) = send(&mut r, A, false);
        assert!(hidden);
        assert_eq!(effect, Effect::Recorded(Shortcut::parse("Alt+A").unwrap()));
        assert!(!r.recording);
        send(&mut r, A, true);
        send(&mut r, ALT, true);
        r.recording = true;
        assert_eq!(send(&mut r, ESCAPE, false), (true, Effect::RecordCancelled));
    }

    #[test]
    fn mute_and_paste() {
        let m = (b'M', 0x32);
        let v = (b'V', 0x2F);
        let mut r = router();
        r.mute = Shortcut::parse("Ctrl+Alt+M");
        r.paste = true;
        send(&mut r, CTRL, false);
        assert_eq!(send(&mut r, v, false), (false, Effect::None), "Windows'ta");
        send(&mut r, v, true);
        send(&mut r, ALT, false);
        assert_eq!(send(&mut r, m, false), (true, Effect::Mute));
        send(&mut r, m, true);
        send(&mut r, ALT, true);
        send(&mut r, CTRL, true);
        send(&mut r, CTRL, false);
        send(&mut r, ALT, false);
        send(&mut r, S, false);
        for key in [S, ALT, CTRL] {
            send(&mut r, key, true);
        }
        send(&mut r, CTRL, false);
        assert_eq!(send(&mut r, v, false), (true, Effect::Paste));
    }

    #[test]
    fn altgr_does_not_count_as_ctrl() {
        let mut r = router();
        let fake = (0xA2, FAKE_CTRL_SCAN);
        send(&mut r, fake, false);
        send(&mut r, ALT, false);
        assert_eq!(send(&mut r, S, false), (false, Effect::None));
    }
}
