//! Platformdan bağımsız titreşim (jitter) tamponu ve saat kayması düzeltmesi.
//!
//! Telefonun ses saati ile PC'nin ses saati birebir aynı hızda çalışmaz. Düzeltme
//! yapılmazsa gecikme yavaş yavaş büyür ya da tampon boşalır. Düzeltme yalnızca
//! gerektiğinde, 256 karede bir kare atlayarak/tekrarlayarak (%0,4) yapılır.

use rtrb::Consumer;

pub const SAMPLE_RATE: usize = 48_000;
pub const CHANNELS: usize = 2;

const fn ms(v: usize) -> usize {
    v * SAMPLE_RATE / 1000
}

/// Ölçüm penceresi: bu süredeki en düşük doluluk değerlendirilir.
const WINDOW: usize = ms(2000);
/// Bundan büyük birikme (ör. Wi-Fi takılması sonrası) bir kerede atılır.
const HARD_EXCESS: usize = ms(100);
const CORRECTION_STEP: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BufferMode {
    #[default]
    Auto,
    Ultra,
    Low,
    Balanced,
    /// Kullanıcının girdiği süre (ms).
    Custom(u16),
    /// Otomatik profil: bu süreden başlar, takılırsa büyür.
    Adaptive(u16),
}

const ADAPTIVE_CODE: u16 = 1000;
pub const CUSTOM_RANGE: std::ops::RangeInclusive<u16> = 5..=200;

impl BufferMode {
    pub fn key(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Ultra => "ultra".into(),
            Self::Low => "low".into(),
            Self::Balanced => "balanced".into(),
            Self::Custom(v) => format!("custom:{v}"),
            // Kalıcı ayarda Otomatik olarak saklanır.
            Self::Adaptive(_) => "auto".into(),
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s {
            "ultra" => Self::Ultra,
            "low" => Self::Low,
            "balanced" => Self::Balanced,
            "high" => Self::Custom(50), // eski 50 ms seçeneği
            other => other
                .strip_prefix("custom:")
                .and_then(|v| v.parse().ok())
                .filter(|v| CUSTOM_RANGE.contains(v))
                .map_or(Self::Auto, Self::Custom),
        }
    }

    /// İş parçacıkları arasında paylaşmak için tek sayı (özel: ms, en az 5).
    pub fn code(self) -> u16 {
        match self {
            Self::Auto => 0,
            Self::Ultra => 1,
            Self::Low => 2,
            Self::Balanced => 3,
            Self::Custom(v) => v,
            Self::Adaptive(v) => ADAPTIVE_CODE + v,
        }
    }

    pub fn from_code(code: u16) -> Self {
        match code {
            1 => Self::Ultra,
            2 => Self::Low,
            3 => Self::Balanced,
            v if CUSTOM_RANGE.contains(&v) => Self::Custom(v),
            v if v >= ADAPTIVE_CODE && CUSTOM_RANGE.contains(&(v - ADAPTIVE_CODE)) => {
                Self::Adaptive(v - ADAPTIVE_CODE)
            }
            _ => Self::Auto,
        }
    }
}

pub struct JitterBuffer {
    mode: BufferMode,
    target: usize,
    primed: bool,
    min_left: usize,
    window_frames: usize,
    clean_frames: usize,
    /// Pozitif: atılacak kare sayısı. Negatif: tekrarlanacak kare sayısı.
    correction: isize,
    since_correction: usize,
    last: [i16; CHANNELS],
}

impl JitterBuffer {
    pub fn new(mode: BufferMode) -> Self {
        let mut jb = Self {
            mode,
            target: 0,
            primed: false,
            min_left: usize::MAX,
            window_frames: 0,
            clean_frames: 0,
            correction: 0,
            since_correction: 0,
            last: [0; CHANNELS],
        };
        jb.reset_target();
        jb
    }

    fn reset_target(&mut self) {
        self.target = match self.mode {
            BufferMode::Auto => ms(30),
            BufferMode::Ultra => ms(10),
            BufferMode::Low => ms(20),
            BufferMode::Balanced => ms(35),
            BufferMode::Custom(v) | BufferMode::Adaptive(v) => ms(usize::from(v)),
        };
    }

    pub fn set_mode(&mut self, mode: BufferMode) {
        if mode != self.mode {
            self.mode = mode;
            self.reset_target();
            self.reset_window();
        }
    }

    /// Uyarlanan modların alt sınırı; sabit modlarda None.
    fn adaptive_start(&self) -> Option<usize> {
        match self.mode {
            BufferMode::Auto => Some(ms(30)),
            BufferMode::Adaptive(v) => Some(ms(usize::from(v))),
            _ => None,
        }
    }

    fn reset_window(&mut self) {
        self.min_left = usize::MAX;
        self.window_frames = 0;
        self.correction = 0;
    }

    /// `out` (iç içe stereo) her zaman tamamen doldurulur. Veri yoksa sessizlik yazılır.
    pub fn render(&mut self, src: &mut Consumer<i16>, out: &mut [i16]) {
        let want = out.len() / CHANNELS;
        let mut available = src.slots() / CHANNELS;

        if !self.primed {
            if available < self.target + want {
                out.fill(0);
                return;
            }
            self.primed = true;
            self.reset_window();
        }

        if available > self.target + want + HARD_EXCESS {
            skip(src, available - self.target - want);
            available = self.target + want;
        }

        for frame in out.chunks_exact_mut(CHANNELS) {
            self.since_correction += 1;
            let correct = self.correction != 0 && self.since_correction >= CORRECTION_STEP;

            if correct && self.correction < 0 {
                // Bir kareyi tekrarla: kaynaktan okuma yapma.
                frame.copy_from_slice(&self.last);
                self.correction += 1;
                self.since_correction = 0;
                continue;
            }
            if correct && self.correction > 0 {
                skip(src, 1);
                self.correction -= 1;
                self.since_correction = 0;
            }

            if src.slots() < CHANNELS {
                self.underrun();
                frame.fill(0);
                continue;
            }
            for sample in frame.iter_mut() {
                *sample = src.pop().unwrap_or(0);
            }
            self.last.copy_from_slice(frame);
        }

        self.observe(available.saturating_sub(want), want);
    }

    fn underrun(&mut self) {
        if !self.primed {
            return;
        }
        self.primed = false;
        self.clean_frames = 0;
        if let Some(start) = self.adaptive_start() {
            self.target = (self.target + ms(5)).min(ms(120).max(start));
        }
    }

    fn observe(&mut self, left: usize, frames: usize) {
        if !self.primed {
            return;
        }
        self.min_left = self.min_left.min(left);
        self.window_frames += frames;
        self.clean_frames += frames;

        if self.window_frames >= WINDOW {
            let min = self.min_left as isize;
            let target = self.target as isize;
            self.correction = if min > target + ms(10) as isize {
                min - target
            } else if min < target / 2 {
                min - target / 2
            } else {
                0
            };
            self.min_left = usize::MAX;
            self.window_frames = 0;
        }

        // Otomatik mod: 30 sn sorunsuz çalıştıysa gecikmeyi biraz azalt.
        if let Some(start) = self.adaptive_start() {
            if self.clean_frames >= SAMPLE_RATE * 30 {
                self.target = self.target.saturating_sub(ms(2)).max(start.min(ms(20)));
                self.clean_frames = 0;
            }
        }
    }
}

fn skip(src: &mut Consumer<i16>, frames: usize) {
    let samples = (frames * CHANNELS).min(src.slots() / CHANNELS * CHANNELS);
    if let Ok(chunk) = src.read_chunk(samples) {
        chunk.commit_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;

    fn push(p: &mut rtrb::Producer<i16>, frames: usize, value: i16) {
        for _ in 0..frames * CHANNELS {
            p.push(value).unwrap();
        }
    }

    #[test]
    fn silent_until_primed() {
        let (mut p, mut c) = RingBuffer::new(96_000);
        let mut jb = JitterBuffer::new(BufferMode::Low);
        let mut out = [1i16; 480 * 2];
        push(&mut p, ms(20), 7);
        jb.render(&mut c, &mut out);
        assert!(out.iter().all(|&s| s == 0));
        push(&mut p, 480, 7);
        jb.render(&mut c, &mut out);
        assert!(
            out.iter().all(|&s| s == 7),
            "veri bit düzeyinde aynen geçmeli"
        );
    }

    #[test]
    fn large_backlog_is_dropped() {
        let (mut p, mut c) = RingBuffer::new(96_000);
        let mut jb = JitterBuffer::new(BufferMode::Low);
        let mut out = [0i16; 480 * 2];
        push(&mut p, ms(500), 1);
        jb.render(&mut c, &mut out);
        assert_eq!(c.slots() / CHANNELS, ms(20));
    }

    #[test]
    fn auto_grows_after_underrun() {
        let (mut p, mut c) = RingBuffer::new(96_000);
        let mut jb = JitterBuffer::new(BufferMode::Auto);
        let mut out = [0i16; 480 * 2];
        push(&mut p, ms(40), 1);
        for _ in 0..6 {
            jb.render(&mut c, &mut out);
        }
        assert_eq!(jb.target, ms(35));
    }

    #[test]
    fn fixed_modes_have_their_target_and_key() {
        for (mode, target) in [
            (BufferMode::Ultra, 10),
            (BufferMode::Low, 20),
            (BufferMode::Balanced, 35),
            (BufferMode::Custom(15), 15),
        ] {
            assert_eq!(JitterBuffer::new(mode).target, ms(target));
            assert_eq!(BufferMode::from_key(&mode.key()), mode);
            assert_eq!(BufferMode::from_code(mode.code()), mode);
        }
    }

    /// Telefon PC'den %0,05 hızlıyken gecikme büyümemeli.
    #[test]
    fn drift_is_bounded() {
        let (mut p, mut c) = RingBuffer::new(96_000 * 2);
        let mut jb = JitterBuffer::new(BufferMode::Balanced);
        let mut out = [0i16; 480 * 2];
        push(&mut p, ms(45), 1);
        let mut acc = 0usize;
        for _ in 0..60_000 {
            acc += 4802; // 10 ms'de 480,2 kare
            let n = acc / 10;
            acc %= 10;
            push(&mut p, n, 1);
            jb.render(&mut c, &mut out);
        }
        assert!(
            c.slots() / CHANNELS < ms(60),
            "birikme: {}",
            c.slots() / CHANNELS
        );
    }
}
