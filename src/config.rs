//! %LOCALAPPDATA%\DroidTray\config.json içindeki ayarlar.

use std::collections::BTreeMap;
use std::fs;
use std::net::Ipv4Addr;
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::jitter::BufferMode;

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Shift+Space";
/// Eski sürümlerin kendiliğinden yazdığı varsayılan; taşırken güncellenir.
const OLD_DEFAULT_SHORTCUT: &str = "Ctrl+Alt+S";
const HISTORY: usize = 5;

/// Bağlanılacak cihaz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Wifi(Ipv4Addr),
    Usb(String),
}

impl Target {
    /// Ayarlardaki anahtar.
    pub fn key(&self) -> String {
        match self {
            Self::Wifi(ip) => ip.to_string(),
            Self::Usb(serial) => serial.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    /// USB ile en son tanıtılan cihaz.
    pub serial: Option<String>,
    /// Etkin kablosuz adres ("active_ip"); ilk açılışta boş.
    pub ip: Option<Ipv4Addr>,
    /// Etkin cihaz USB üzerindense seri numarası.
    pub usb: Option<String>,
    /// Daha önce kullanılan adresler, en yenisi başta.
    pub history: Vec<Ipv4Addr>,
    /// Kullanıcının verdiği adlar; anahtar: seri numarası ya da IP.
    pub aliases: BTreeMap<String, String>,
    /// Okunan model adları (önbellek).
    pub models: BTreeMap<String, String>,
    /// USB seri numarası -> aynı telefonun Wi-Fi adresi.
    pub wireless: BTreeMap<String, Ipv4Addr>,
    /// `profile::CodecChoice` anahtarı.
    pub codec: String,
    /// `profile::InputChoice` anahtarı.
    pub input_mode: String,
    pub clipboard_sync: bool,
    pub buffer: BufferMode,
    /// Yüzde 0..=100.
    pub volume: u8,
    pub last_volume: u8,
    pub auto_connect: bool,
    /// Ses akışı. Varsayılan açık.
    pub audio_stream: bool,
    /// Klavye, fare ve pano (kontrol kanalı). Varsayılan kapalı.
    pub keyboard_mouse: bool,
    /// Odak kısayolu; "none" = kapalı.
    pub shortcut: String,
    pub mute_shortcut: String,
    /// `mouse::Sensitivity` anahtarı.
    pub mouse_sensitivity: String,
    /// Susturma kısayolunda ekran bildirimi.
    pub osd_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            serial: None,
            ip: None,
            usb: None,
            history: Vec::new(),
            aliases: BTreeMap::new(),
            models: BTreeMap::new(),
            wireless: BTreeMap::new(),
            codec: "auto".into(),
            input_mode: "auto".into(),
            clipboard_sync: true,
            buffer: BufferMode::Auto,
            volume: 100,
            last_volume: 100,
            auto_connect: true,
            audio_stream: true,
            keyboard_mouse: false,
            shortcut: DEFAULT_SHORTCUT.into(),
            mute_shortcut: "none".into(),
            mouse_sensitivity: "auto".into(),
            osd_enabled: true,
        }
    }
}

fn map_of(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(std::env::temp_dir, PathBuf::from)
}

fn path() -> PathBuf {
    env_dir("LOCALAPPDATA")
        .join("DroidTray")
        .join("config.json")
}

impl Config {
    pub fn exists() -> bool {
        path().is_file()
    }

    pub fn load() -> Self {
        if let Ok(text) = fs::read_to_string(path()) {
            return Self::parse(&text);
        }
        // Önceki adlardaki ayarları bir kez devral.
        let wave = env_dir("LOCALAPPDATA").join("WaveTray").join("config.json");
        if let Ok(text) = fs::read_to_string(wave) {
            let mut cfg = Self::parse(&text);
            if cfg.shortcut == OLD_DEFAULT_SHORTCUT {
                cfg.shortcut = DEFAULT_SHORTCUT.into();
            }
            return cfg;
        }
        let ses = env_dir("APPDATA").join("SesTray").join("config.txt");
        fs::read_to_string(ses).map_or_else(|_| Self::default(), |s| Self::parse_legacy(&s))
    }

    pub fn target(&self) -> Option<Target> {
        self.usb
            .clone()
            .map(Target::Usb)
            .or_else(|| self.ip.map(Target::Wifi))
    }

    /// Takma ad, yoksa model adı.
    pub fn name_of(&self, target: &Target) -> Option<&str> {
        let key = target.key();
        // Aynı telefonun USB satırına verilen ad kablosuzda da geçerlidir.
        let paired = || match target {
            Target::Wifi(ip) => self
                .wireless
                .iter()
                .filter(|(_, known)| *known == ip)
                .find_map(|(serial, _)| self.aliases.get(serial)),
            Target::Usb(_) => None,
        };
        self.aliases
            .get(&key)
            .or_else(paired)
            .or_else(|| self.models.get(&key))
            .map(String::as_str)
    }

    /// Boş ad takma adı siler.
    pub fn rename(&mut self, target: &Target, name: &str) {
        // Sekme ve satır sonu menü düzenini bozar.
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = name.trim();
        if name.is_empty() {
            self.aliases.remove(&target.key());
        } else {
            self.aliases.insert(target.key(), name.to_owned());
        }
    }

    /// Cihazı listeden ve ayarlardan siler.
    pub fn forget(&mut self, target: &Target) {
        let key = target.key();
        self.aliases.remove(&key);
        self.models.remove(&key);
        match target {
            Target::Wifi(ip) => {
                self.history.retain(|known| known != ip);
                self.wireless.retain(|_, known| known != ip);
            }
            Target::Usb(serial) => {
                self.wireless.remove(serial);
                if self.serial.as_ref() == Some(serial) {
                    self.serial = None;
                }
            }
        }
        if self.target().as_ref() == Some(target) {
            (self.ip, self.usb) = (None, None);
        }
    }

    /// Etkin cihazı değiştirir.
    pub fn select(&mut self, target: &Target) {
        match target {
            Target::Wifi(ip) => {
                (self.ip, self.usb) = (Some(*ip), None);
                self.remember(*ip);
            }
            Target::Usb(serial) => (self.ip, self.usb) = (None, Some(serial.clone())),
        }
    }

    pub fn remember(&mut self, ip: Ipv4Addr) {
        self.history.retain(|&known| known != ip);
        self.history.insert(0, ip);
        self.history.truncate(HISTORY);
    }

    fn parse(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        let text_of = |key: &str| value[key].as_str().filter(|s| !s.is_empty());
        let percent = |key: &str| value[key].as_u64().map(|v| v.min(100) as u8);
        let flag = |key: &str, default| value[key].as_bool().unwrap_or(default);
        let mut cfg = Self {
            volume: percent("volume").unwrap_or(100),
            last_volume: percent("last_volume").filter(|&v| v > 0).unwrap_or(100),
            auto_connect: flag("auto_connect", true),
            audio_stream: flag("audio_stream", true),
            keyboard_mouse: flag("keyboard_mouse", false),
            osd_enabled: flag("osd_enabled", true),
            shortcut: text_of("shortcut").unwrap_or(DEFAULT_SHORTCUT).to_owned(),
            mute_shortcut: text_of("mute_shortcut").unwrap_or("none").to_owned(),
            mouse_sensitivity: text_of("mouse_sensitivity").unwrap_or("auto").to_owned(),
            serial: text_of("serial").map(str::to_owned),
            // "ip" eski anahtardır.
            ip: text_of("active_ip")
                .or_else(|| text_of("ip"))
                .and_then(|s| s.parse().ok()),
            usb: text_of("active_usb").map(str::to_owned),
            history: value["history"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str()?.parse().ok())
                .take(HISTORY)
                .collect(),
            aliases: map_of(&value["aliases"]),
            models: map_of(&value["models"]),
            wireless: map_of(&value["wireless"])
                .into_iter()
                .filter_map(|(k, v)| Some((k, v.parse().ok()?)))
                .collect(),
            codec: text_of("codec").unwrap_or("auto").to_owned(),
            input_mode: text_of("input_mode").unwrap_or("auto").to_owned(),
            clipboard_sync: flag("clipboard_sync", true),
            buffer: BufferMode::from_key(text_of("buffer").unwrap_or_default()),
        };
        if let Some(ip) = cfg.ip {
            cfg.remember(ip);
        }
        // Önceki sürümün tek cihaz adı.
        if let (Some(name), Some(target)) = (text_of("device_name"), cfg.target()) {
            cfg.models
                .entry(target.key())
                .or_insert_with(|| name.to_owned());
        }
        cfg
    }

    fn parse_legacy(text: &str) -> Self {
        let mut cfg = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "serial" if !value.is_empty() => cfg.serial = Some(value.to_owned()),
                "ip" => cfg.ip = value.parse().ok(),
                "buffer" => cfg.buffer = BufferMode::from_key(value),
                _ => {}
            }
        }
        cfg
    }

    fn serialize(&self) -> String {
        let value = json!({
            "serial": self.serial,
            "active_ip": self.ip.map(|ip| ip.to_string()).unwrap_or_default(),
            "active_usb": self.usb,
            "history": self.history.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "aliases": self.aliases,
            "models": self.models,
            "wireless": self
                .wireless
                .iter()
                .map(|(k, v)| (k.clone(), v.to_string()))
                .collect::<BTreeMap<_, _>>(),
            "codec": self.codec,
            "input_mode": self.input_mode,
            "clipboard_sync": self.clipboard_sync,
            "buffer": self.buffer.key(),
            "volume": self.volume,
            "last_volume": self.last_volume,
            "auto_connect": self.auto_connect,
            "audio_stream": self.audio_stream,
            "keyboard_mouse": self.keyboard_mouse,
            "shortcut": self.shortcut,
            "mute_shortcut": self.mute_shortcut,
            "mouse_sensitivity": self.mouse_sensitivity,
            "osd_enabled": self.osd_enabled,
        });
        format!("{value:#}\n")
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.serialize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut cfg = Config {
            serial: Some("R58M123".into()),
            codec: "flac".into(),
            clipboard_sync: false,
            buffer: BufferMode::Custom(15),
            volume: 0,
            last_volume: 40,
            auto_connect: false,
            audio_stream: false,
            keyboard_mouse: true,
            shortcut: "Alt+X".into(),
            mute_shortcut: "Ctrl+Alt+M".into(),
            mouse_sensitivity: "custom:1.50".into(),
            osd_enabled: false,
            ..Config::default()
        };
        let phone = Target::Wifi(Ipv4Addr::new(10, 0, 0, 7));
        cfg.select(&phone);
        cfg.rename(&phone, " Oyun \"Telefonu\" Ş\t ");
        let back = Config::parse(&cfg.serialize());
        assert_eq!(back.serial, cfg.serial);
        assert_eq!(back.target(), cfg.target());
        assert_eq!(back.history, cfg.history);
        assert_eq!(back.buffer, cfg.buffer);
        assert_eq!(back.name_of(&phone), Some("Oyun \"Telefonu\" Ş"));
        assert_eq!((back.codec.as_str(), back.clipboard_sync), ("flac", false));
        let mut gone = back.clone();
        gone.forget(&phone);
        assert!(gone.target().is_none() && gone.name_of(&phone).is_none());
        assert_eq!((back.volume, back.last_volume), (0, 40));
        assert!(!back.auto_connect && !back.audio_stream && !back.osd_enabled);
        assert_eq!(back.mute_shortcut, "Ctrl+Alt+M");
        assert_eq!(back.mouse_sensitivity, "custom:1.50");
    }

    #[test]
    fn first_run_defaults() {
        let cfg = Config::parse("{}");
        assert_eq!(cfg.target(), None);
        assert!(cfg.auto_connect && cfg.audio_stream && !cfg.keyboard_mouse);
        assert_eq!(cfg.shortcut, "Ctrl+Shift+Space");
        assert_eq!(cfg.mute_shortcut, "none");
        assert!(Config::parse("{bozuk").ip.is_none());
    }
}
