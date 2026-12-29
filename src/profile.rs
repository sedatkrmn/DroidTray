//! Otomatik codec / tampon / girdi seçimi. Platformdan bağımsızdır.

use crate::decode::Codec;
use crate::jitter::{BufferMode, CUSTOM_RANGE};

/// Menüdeki codec seçimi.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodecChoice {
    #[default]
    Auto,
    Fixed(Codec),
}

impl CodecChoice {
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Fixed(c) => c.name(),
        }
    }

    pub fn from_key(key: &str) -> Self {
        [Codec::Opus, Codec::Aac, Codec::Flac, Codec::Raw]
            .into_iter()
            .find(|c| c.name() == key)
            .map_or(Self::Auto, Self::Fixed)
    }
}

/// Menüdeki girdi modu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputChoice {
    #[default]
    Auto,
    Uhid,
    Aoa,
    Sdk,
}

impl InputChoice {
    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Uhid => "uhid",
            Self::Aoa => "aoa",
            Self::Sdk => "sdk",
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "uhid" => Self::Uhid,
            "aoa" => Self::Aoa,
            "sdk" => Self::Sdk,
            _ => Self::Auto,
        }
    }
}

/// Oturumda fiilen kullanılan klavye yolu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    Uhid,
    Sdk,
}

impl InputKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Uhid => "UHID",
            Self::Sdk => "SDK",
        }
    }
}

/// Otomatik: önce UHID, olmazsa SDK (AOA bu mimaride yok). Elle UHID
/// seçildiyse yedeğe geçilmez.
pub fn resolve_input(choice: InputChoice, uhid_available: bool) -> Option<InputKind> {
    match choice {
        InputChoice::Auto if uhid_available => Some(InputKind::Uhid),
        InputChoice::Auto | InputChoice::Sdk => Some(InputKind::Sdk),
        InputChoice::Uhid => uhid_available.then_some(InputKind::Uhid),
        InputChoice::Aoa => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Usb,
    /// Ölçülen gidiş-dönüş; None = yanıt yok.
    Wifi(Option<u32>),
}

/// "Zayıf" Wi-Fi sınırı (ms).
pub const WEAK_RTT: u32 = 50;

/// Denenecek codec'ler (sırayla) ve etkin tampon.
pub fn resolve_audio(
    codec: CodecChoice,
    buffer: BufferMode,
    link: Link,
    bluetooth: bool,
) -> (Vec<Codec>, BufferMode) {
    let weak = matches!(link, Link::Wifi(rtt) if rtt.is_none_or(|ms| ms > WEAK_RTT));
    let codecs = match codec {
        CodecChoice::Fixed(c) => vec![c],
        CodecChoice::Auto if bluetooth || weak => vec![Codec::Aac, Codec::Raw],
        CodecChoice::Auto => vec![Codec::Opus, Codec::Raw],
    };
    let user = match buffer {
        BufferMode::Auto => None,
        BufferMode::Ultra => Some(10),
        BufferMode::Low => Some(20),
        BufferMode::Balanced => Some(35),
        BufferMode::Custom(v) | BufferMode::Adaptive(v) => Some(v),
    };
    let effective = match user {
        // Bluetooth'ta en az 35 ms; daha büyük seçim korunur.
        Some(v) if bluetooth && v < 35 => BufferMode::Custom(35),
        Some(_) => buffer,
        None => {
            let start = if bluetooth {
                40
            } else {
                match link {
                    Link::Usb => 10,
                    Link::Wifi(Some(ms)) if ms <= WEAK_RTT => 10,
                    Link::Wifi(_) => 60,
                }
            };
            BufferMode::Adaptive(start.clamp(*CUSTOM_RANGE.start(), *CUSTOM_RANGE.end()))
        }
    };
    (codecs, effective)
}

/// `dumpsys audio`: medya sesi A2DP/SCO/LE kulaklığa mı gidiyor?
pub fn bluetooth_active(dumpsys: &str) -> bool {
    const HEADSETS: [&str; 4] = ["bt_a2dp", "bt_sco", "ble_headset", "ble_speaker"];
    let mut in_music = false;
    for line in dumpsys.lines() {
        let line = line.trim();
        if let Some(stream) = line.strip_prefix("- STREAM_") {
            in_music = stream.starts_with("MUSIC");
        } else if in_music {
            if let Some(devices) = line.strip_prefix("Devices:") {
                if HEADSETS.iter().any(|h| devices.contains(h)) {
                    return true;
                }
                in_music = false;
            }
        } else if line.starts_with("mScoAudioState:")
            && line.contains("ACTIVE")
            && !line.contains("INACTIVE")
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_profiles() {
        let auto = |link, bt| resolve_audio(CodecChoice::Auto, BufferMode::Auto, link, bt);
        assert_eq!(
            auto(Link::Usb, false),
            (vec![Codec::Opus, Codec::Raw], BufferMode::Adaptive(10))
        );
        assert_eq!(
            auto(Link::Wifi(Some(12)), false),
            (vec![Codec::Opus, Codec::Raw], BufferMode::Adaptive(10))
        );
        assert_eq!(
            auto(Link::Wifi(Some(180)), false),
            (vec![Codec::Aac, Codec::Raw], BufferMode::Adaptive(60))
        );
        assert_eq!(auto(Link::Wifi(None), false).1, BufferMode::Adaptive(60));
        assert_eq!(auto(Link::Usb, true).0, vec![Codec::Aac, Codec::Raw]);
    }

    #[test]
    fn explicit_choices_are_kept() {
        let flac = CodecChoice::Fixed(Codec::Flac);
        let r = resolve_audio(flac, BufferMode::Low, Link::Usb, true);
        assert_eq!(r, (vec![Codec::Flac], BufferMode::Custom(35)));
        let r = resolve_audio(flac, BufferMode::Custom(120), Link::Usb, true);
        assert_eq!(r.1, BufferMode::Custom(120));
        let r = resolve_audio(flac, BufferMode::Ultra, Link::Wifi(None), false);
        assert_eq!(r.1, BufferMode::Ultra);
    }

    #[test]
    fn input_fallback() {
        use InputChoice as C;
        assert_eq!(resolve_input(C::Auto, true), Some(InputKind::Uhid));
        assert_eq!(resolve_input(C::Auto, false), Some(InputKind::Sdk));
        assert_eq!(resolve_input(C::Uhid, false), None);
        assert_eq!(resolve_input(C::Sdk, true), Some(InputKind::Sdk));
        for c in [C::Auto, C::Uhid, C::Aoa, C::Sdk] {
            assert_eq!(C::from_key(c.key()), c);
        }
    }

    #[test]
    fn bluetooth_detection() {
        let on = "- STREAM_RING:\n   Devices: speaker(2)\n- STREAM_MUSIC:\n   Muted: false\n   Devices: bt_a2dp(80)\n";
        let off = "- STREAM_MUSIC:\n   Devices: speaker(2)\n- STREAM_VOICE_CALL:\n   Devices: bt_sco(10)\nmScoAudioState: SCO_STATE_INACTIVE\n";
        assert!(bluetooth_active(on));
        assert!(!bluetooth_active(off));
    }
}
