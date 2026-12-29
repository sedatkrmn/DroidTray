//! Gecikme sınıflandırması ve uyarı sıklığı. Platformdan bağımsızdır.

use std::time::{Duration, Instant};

use crate::i18n::t;

/// Ardışık iki ölçüm arasında bu kadar fark "jitter" sayılır.
const JITTER_MS: u32 = 40;
const COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// <= 50 ms
    Good,
    /// 51-100 ms ya da jitter
    Fair,
    /// > 100 ms ya da yanıt yok
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Health {
    pub rtt: Option<u32>,
    pub level: Level,
}

impl Health {
    pub fn new(rtt: Option<u32>, previous: Option<u32>) -> Self {
        let level = match rtt {
            None => Level::Bad,
            Some(ms) if ms > 100 => Level::Bad,
            Some(ms) if ms > 50 || previous.is_some_and(|p| p.abs_diff(ms) > JITTER_MS) => {
                Level::Fair
            }
            Some(_) => Level::Good,
        };
        Self { rtt, level }
    }

    /// "185 ms" ya da "zaman aşımı".
    pub fn latency(self) -> String {
        self.rtt.map_or_else(
            || t("zaman aşımı", "timeout").into(),
            |ms| format!("{ms} ms"),
        )
    }

    /// "Wi-Fi • 185 ms • Yüksek ping / donma riski"
    pub fn describe(self) -> String {
        let state = match self.level {
            Level::Good => t("İyi", "Good"),
            Level::Fair => t("Orta / dalgalı", "Fair / unstable"),
            Level::Bad if self.rtt.is_none() => t("Bağlantı yok", "Unreachable"),
            Level::Bad => t("Yüksek ping / donma riski", "High ping / may stutter"),
        };
        format!("Wi-Fi • {} • {state}", self.latency())
    }
}

/// Bildirimler arasında en az 60 sn.
#[derive(Default)]
pub struct Alarm(Option<Instant>);

impl Alarm {
    pub fn ready(&mut self, now: Instant) -> bool {
        let ready = self
            .0
            .is_none_or(|last| now.duration_since(last) >= COOLDOWN);
        if ready {
            self.0 = Some(now);
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels() {
        let level = |a, b| Health::new(a, b).level;
        assert_eq!(level(Some(50), None), Level::Good);
        assert_eq!(level(Some(51), None), Level::Fair);
        assert_eq!(level(Some(100), None), Level::Fair);
        assert_eq!(level(Some(101), None), Level::Bad);
        assert_eq!(level(Some(10), Some(60)), Level::Fair);
        assert_eq!(level(None, Some(5)), Level::Bad);
    }

    #[test]
    fn cooldown() {
        let mut alarm = Alarm::default();
        let start = Instant::now();
        assert!(alarm.ready(start));
        assert!(!alarm.ready(start + Duration::from_secs(59)));
        assert!(alarm.ready(start + Duration::from_secs(60)));
    }
}
