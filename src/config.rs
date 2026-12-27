//! %LOCALAPPDATA%\WaveTray\config.json içindeki ayarlar.

use std::fs;
use std::net::Ipv4Addr;
use std::path::PathBuf;

use serde_json::{json, Value};

use crate::jitter::BufferMode;

#[derive(Clone, Debug)]
pub struct Config {
    pub serial: Option<String>,
    pub ip: Option<Ipv4Addr>,
    pub device_name: Option<String>,
    pub buffer: BufferMode,
    /// Yüzde 0..=100.
    pub volume: u8,
    pub last_volume: u8,
    pub auto_connect: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            serial: None,
            ip: None,
            device_name: None,
            buffer: BufferMode::Auto,
            volume: 100,
            last_volume: 100,
            auto_connect: true,
        }
    }
}

fn env_dir(var: &str) -> PathBuf {
    std::env::var_os(var).map_or_else(std::env::temp_dir, PathBuf::from)
}

fn path() -> PathBuf {
    env_dir("LOCALAPPDATA").join("WaveTray").join("config.json")
}

impl Config {
    pub fn load() -> Self {
        if let Ok(text) = fs::read_to_string(path()) {
            return Self::parse(&text);
        }
        // Eski SesTray ayarlarını bir kez devral (yeniden USB ile tanıtma gerekmesin).
        let old = env_dir("APPDATA").join("SesTray").join("config.txt");
        fs::read_to_string(old).map_or_else(|_| Self::default(), |s| Self::parse_legacy(&s))
    }

    fn parse(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        let text_of = |key: &str| value[key].as_str().filter(|s| !s.is_empty());
        let percent = |key: &str| value[key].as_u64().map(|v| v.min(100) as u8);
        Self {
            volume: percent("volume").unwrap_or(100),
            last_volume: percent("last_volume").filter(|&v| v > 0).unwrap_or(100),
            auto_connect: value["auto_connect"].as_bool().unwrap_or(true),
            serial: text_of("serial").map(str::to_owned),
            ip: text_of("ip").and_then(|s| s.parse().ok()),
            device_name: text_of("device_name").map(str::to_owned),
            buffer: BufferMode::from_key(text_of("buffer").unwrap_or_default()),
        }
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
            "ip": self.ip.map(|ip| ip.to_string()),
            "device_name": self.device_name,
            "buffer": self.buffer.key(),
            "volume": self.volume,
            "last_volume": self.last_volume,
            "auto_connect": self.auto_connect,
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
        let cfg = Config {
            serial: Some("R58M123".into()),
            ip: Some(Ipv4Addr::new(192, 168, 1, 7)),
            device_name: Some("HONOR ELP-NX9 \"Ş\"".into()),
            buffer: BufferMode::Low,
            volume: 0,
            last_volume: 40,
            auto_connect: false,
        };
        let back = Config::parse(&cfg.serialize());
        assert_eq!(back.serial, cfg.serial);
        assert_eq!(back.ip, cfg.ip);
        assert_eq!(back.device_name, cfg.device_name);
        assert_eq!(back.buffer, cfg.buffer);
        assert_eq!((back.volume, back.last_volume), (0, 40));
        assert!(!back.auto_connect);
    }

    #[test]
    fn damaged_file_gives_defaults() {
        assert!(Config::parse("{bozuk").ip.is_none());
    }
}
