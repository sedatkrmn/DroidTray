//! Fare hassasiyeti ve telefon ekranı ölçüsü. Platformdan bağımsızdır.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sensitivity {
    /// Windows'un hız/ivme sonucu + ekran oranı dengelemesi.
    #[default]
    Auto,
    /// Ham fare hareketi, 1:1.
    Raw,
    /// Ham fare hareketi x çarpan.
    Custom(f32),
}

impl Sensitivity {
    pub fn key(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Raw => "default".into(),
            Self::Custom(v) => format!("custom:{v:.2}"),
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            "default" => Self::Raw,
            other => other
                .strip_prefix("custom:")
                .and_then(parse_multiplier)
                .map_or(Self::Auto, Self::Custom),
        }
    }
}

/// "1,5" ya da "1.5"; yalnızca 0,10 – 5,00.
pub fn parse_multiplier(text: &str) -> Option<f32> {
    let value: f32 = text.trim().replace(',', ".").parse().ok()?;
    (0.10..=5.0).contains(&value).then_some(value)
}

/// Alt piksel artığını biriktirerek çarpar; yavaş hareket kaybolmaz.
#[derive(Default)]
pub struct Scaler {
    x: f32,
    y: f32,
}

impl Scaler {
    pub fn apply(&mut self, dx: i32, dy: i32, factor: f32) -> (i32, i32) {
        self.x += dx as f32 * factor;
        self.y += dy as f32 * factor;
        let (x, y) = (self.x.trunc(), self.y.trunc());
        self.x -= x;
        self.y -= y;
        (x as i32, y as i32)
    }
}

/// Telefon/monitör köşegen oranı (yönden bağımsız). Bilinmiyorsa 1.
pub fn screen_ratio(phone: (u32, u32), monitor: (u32, u32)) -> f32 {
    let diagonal = |(w, h): (u32, u32)| (w as f32).hypot(h as f32);
    let (phone, monitor) = (diagonal(phone), diagonal(monitor));
    if phone == 0.0 || monitor == 0.0 {
        1.0
    } else {
        (phone / monitor).clamp(0.5, 2.0)
    }
}

/// `wm size` çıktısı; varsa "Override size" geçerlidir.
pub fn parse_wm_size(text: &str) -> Option<(u32, u32)> {
    let find = |prefix: &str| {
        text.lines().find_map(|line| {
            let (w, h) = line.trim().strip_prefix(prefix)?.trim().split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
    };
    find("Override size:").or_else(|| find("Physical size:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitivity_keys() {
        for s in [
            Sensitivity::Auto,
            Sensitivity::Raw,
            Sensitivity::Custom(1.5),
        ] {
            assert_eq!(Sensitivity::from_key(&s.key()), s);
        }
        assert_eq!(parse_multiplier("0,10"), Some(0.10));
        assert_eq!(parse_multiplier("5.01"), None);
        assert_eq!(parse_multiplier("abc"), None);
    }

    #[test]
    fn scaler_keeps_fractions() {
        let mut s = Scaler::default();
        let total: i32 = (0..10).map(|_| s.apply(1, 0, 0.25).0).sum();
        assert_eq!(total, 2);
    }

    #[test]
    fn wm_size_prefers_override() {
        let out = "Physical size: 1264x2800\nOverride size: 1080x2400\n";
        assert_eq!(parse_wm_size(out), Some((1080, 2400)));
        assert_eq!(
            parse_wm_size("Physical size: 1264x2800"),
            Some((1264, 2800))
        );
        assert_eq!(screen_ratio((0, 0), (1920, 1080)), 1.0);
    }
}
