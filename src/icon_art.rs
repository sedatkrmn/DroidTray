//! WaveTray logosu: 4 keskin ses çubuğu (kenar yumuşatma yok, arka plan şeffaf).
//!
//! Hem `tray.rs` hem de `build.rs` (.exe ikonu) bu dosyayı kullanır; bu yüzden
//! dış bağımlılığı yoktur ve her iki tarafta kullanılmayan öğeler olabilir.
#![allow(dead_code)]

/// Çubukların (sol, sağ) kenarları, 16x16'lık ızgarada.
const COLUMNS: [(u32, u32); 4] = [(0, 3), (4, 7), (9, 12), (13, 16)];
const GRID: u32 = 16;

/// Sabit logonun çubuk üst kenarları (tüm çubuklar tabana oturur).
pub const LOGO_TOPS: [u32; 4] = [7, 2, 0, 5];

/// Dinlenme ve tam boy yükseklikleri (ızgara birimi).
const REST: u32 = 3;
const RANGE: f32 = (GRID - REST) as f32;

/// Çubuk başına: çarpan, seviye gecikmesi (kare) ve dalga fazı.
const GAIN: [f32; 4] = [0.75, 1.0, 0.85, 0.65];
const DELAY: [usize; 4] = [1, 0, 1, 2];
const PHASE: [usize; 4] = [0, 1, 3, 2];
/// Sabit seviyede de çubukların canlı kalması için küçük salınım.
const WAVE: [f32; 4] = [1.0, 0.82, 0.68, 0.88];

/// Marka renkleri: her çubuk için (üst renk, alt renk).
const BRAND: [([u8; 3], [u8; 3]); 4] = [
    ([0xFF, 0x2A, 0x85], [0xFF, 0x2A, 0x85]), // neon pembe
    ([0x79, 0x28, 0xCA], [0x00, 0x70, 0xF3]), // elektrik moru -> mavi
    ([0x00, 0xDF, 0xD8], [0x00, 0xDF, 0xD8]), // camgöbeği
    ([0x00, 0xFF, 0x87], [0x00, 0xFF, 0x87]), // neon yeşil
];

/// Tek renkli sabit logo (`size` x `size` RGBA).
pub fn render(size: u32, rgb: [u8; 3]) -> Vec<u8> {
    render_bars(size, rgb, LOGO_TOPS)
}

/// Tek renkli, çubuk üst kenarları verilen kare.
pub fn render_bars(size: u32, rgb: [u8; 3], tops: [u32; 4]) -> Vec<u8> {
    paint(size, tops, |_, _, _| rgb)
}

/// .exe / Görev Yöneticisi için RGB renkli sabit logo.
pub fn render_brand(size: u32) -> Vec<u8> {
    paint(size, LOGO_TOPS, |bar, row, rows| {
        let (top, bottom) = BRAND[bar];
        let span = rows.saturating_sub(1).max(1);
        std::array::from_fn(|c| {
            ((u32::from(top[c]) * (span - row.min(span)) + u32::from(bottom[c]) * row.min(span))
                / span) as u8
        })
    })
}

/// `color(çubuk, çubuk içindeki satır, satır sayısı)`. Çubuk dışı (0,0,0,0).
fn paint(size: u32, tops: [u32; 4], color: impl Fn(usize, u32, u32) -> [u8; 3]) -> Vec<u8> {
    let scale = |v: u32| (v * size + GRID / 2) / GRID;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for (bar, ((left, right), top)) in COLUMNS.into_iter().zip(tops).enumerate() {
        let first = scale(top);
        for y in first..size {
            let rgb = color(bar, y - first, size - first);
            for x in scale(left)..scale(right) {
                let i = ((y * size + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    pixels
}

/// Gerçek ses seviyesinden 4 çubuk üretir. Rastgelelik yoktur: yükseklik,
/// seviyenin çubuğa özgü çarpan, gecikme ve salınım fazıyla çarpımıdır.
#[derive(Default)]
pub struct Equalizer {
    /// En yeni seviye başta.
    history: [u8; 3],
    tick: usize,
}

impl Equalizer {
    pub fn tops(&self) -> [u32; 4] {
        std::array::from_fn(|bar| {
            let level = f32::from(self.history[DELAY[bar]]) / 255.0;
            let wave = WAVE[(self.tick + PHASE[bar]) % WAVE.len()];
            let height = REST + (level * GAIN[bar] * wave * RANGE).round() as u32;
            GRID - height
        })
    }

    /// Yeni seviyeyi ekler. Görüntü değişmediyse None (yeniden çizim gerekmez).
    pub fn push(&mut self, level: u8) -> Option<[u32; 4]> {
        let before = self.tops();
        self.history.rotate_right(1);
        self.history[0] = level;
        self.tick = self.tick.wrapping_add(1);
        let after = self.tops();
        (after != before).then_some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_opaque_color_or_fully_transparent() {
        let px = render(32, [1, 2, 3]);
        assert!(px
            .chunks_exact(4)
            .all(|p| p == [0, 0, 0, 0] || p == [1, 2, 3, 255]));
        let on = |x: usize, y: usize| px[(y * 32 + x) * 4 + 3] == 255;
        assert!(on(0, 31) && on(31, 31) && on(18, 0));
    }

    #[test]
    fn brand_colors_per_bar() {
        let px = render_brand(32);
        let at = |x: usize, y: usize| px[(y * 32 + x) * 4..][..4].to_vec();
        assert_eq!(at(0, 31), [0xFF, 0x2A, 0x85, 255]);
        assert_eq!(at(8, 4), [0x79, 0x28, 0xCA, 255]);
        assert_eq!(at(8, 31), [0x00, 0x70, 0xF3, 255]);
        assert_eq!(at(18, 31), [0x00, 0xDF, 0xD8, 255]);
        assert_eq!(at(31, 31), [0x00, 0xFF, 0x87, 255]);
        assert_eq!(at(15, 31), [0, 0, 0, 0]);
    }

    #[test]
    fn steady_sound_waves_with_different_bar_heights() {
        let mut eq = Equalizer::default();
        for _ in 0..3 {
            eq.push(255);
        }
        let frames: Vec<_> = (0..4)
            .map(|_| {
                eq.push(255);
                eq.tops()
            })
            .collect();
        assert!(frames.windows(2).all(|w| w[0] != w[1]));
        assert!(frames.iter().all(|f| f.iter().any(|&t| t != f[0])));
        // En yüksek çarpanlı çubuk tam boya ulaşır.
        assert!(frames.iter().any(|f| f[1] == 0));
    }

    #[test]
    fn silence_settles_then_stops_redrawing() {
        let mut eq = Equalizer::default();
        assert_eq!(eq.push(0), None);
        assert!(eq.push(255).is_some());
        let redraws = (0..20).filter(|_| eq.push(0).is_some()).count();
        assert!((1..=3).contains(&redraws));
        assert_eq!(eq.tops(), [13; 4]);
    }
}
