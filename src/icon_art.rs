//! WaveTray logosu: ince dikey kapsül çubuklardan Android robot kafası.
//!
//! Ölçüler `logo.png` referansından (1024x1024) alındı. Hem `tray.rs` hem de
//! `build.rs` kullanır; bu yüzden dış bağımlılığı yoktur.
#![allow(dead_code)] // build.rs ve uygulama farklı alt kümeleri kullanır

pub const BAR_COUNT: usize = 27;

/// Kaynak görseldeki her çubuk: (sol, sağ, dikey parçalar).
/// Boşluklar anten ve göz oyuklarını oluşturur.
type Bar = (u16, u16, &'static [(u16, u16)]);
const BARS: [Bar; BAR_COUNT] = [
    (179, 194, &[(632, 709)]),
    (202, 217, &[(568, 709)]),
    (226, 241, &[(523, 709)]),
    (250, 265, &[(491, 709)]),
    (275, 293, &[(293, 326), (467, 708)]),
    (299, 316, &[(303, 364), (445, 708)]),
    (324, 340, &[(341, 402), (426, 550), (584, 708)]),
    (349, 364, &[(382, 532), (602, 709)]),
    (375, 390, &[(401, 538), (595, 709)]),
    (401, 416, &[(390, 709)]),
    (427, 442, &[(383, 709)]),
    (453, 468, &[(378, 709)]),
    (479, 493, &[(375, 709)]),
    (505, 519, &[(373, 709)]),
    (530, 545, &[(375, 708)]),
    (556, 571, &[(378, 708)]),
    (582, 597, &[(383, 709)]),
    (608, 623, &[(390, 709)]),
    (634, 649, &[(401, 538), (594, 709)]),
    (660, 675, &[(382, 533), (602, 709)]),
    (684, 700, &[(341, 402), (426, 551), (584, 708)]),
    (708, 725, &[(303, 364), (444, 709)]),
    (731, 749, &[(293, 326), (466, 708)]),
    (759, 773, &[(491, 709)]),
    (782, 797, &[(523, 709)]),
    (807, 822, &[(569, 709)]),
    (830, 845, &[(632, 709)]),
];
const LEFT: f32 = 179.0;
const RIGHT: f32 = 845.0;
const TOP: f32 = 293.0;
const BOTTOM: f32 = 709.0;

/// Pembe -> mor/mavi -> turkuaz -> neon yeşil (konum 0..1).
const STOPS: [(f32, [u8; 3]); 4] = [
    (0.00, [0xFF, 0x2A, 0x85]),
    (0.36, [0x5B, 0x5F, 0xEF]),
    (0.70, [0x00, 0xDF, 0xD8]),
    (1.00, [0x00, 0xFF, 0x87]),
];

/// Çubuk başına yükseklik yüzdesi (100 = logonun tam hali).
pub type Heights = [u8; BAR_COUNT];
pub const FULL: Heights = [100; BAR_COUNT];

#[derive(Clone, Copy)]
pub enum Paint {
    Solid([u8; 3]),
    Rainbow,
}

impl Paint {
    fn at(self, position: f32) -> [u8; 3] {
        match self {
            Self::Solid(rgb) => rgb,
            Self::Rainbow => {
                let p = position.clamp(0.0, 1.0);
                let i = STOPS.iter().rposition(|s| s.0 <= p).unwrap_or(0).min(2);
                let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
                let f = (p - a) / (b - a);
                std::array::from_fn(|c| {
                    (f32::from(from[c]) + (f32::from(to[c]) - f32::from(from[c])) * f).round() as u8
                })
            }
        }
    }
}

/// `size` x `size` RGBA. Arka plan tamamen şeffaf, gölge ve kontur yok.
///
/// 64 pikselden büyükte 27 kapsülün tamamı çizilir. Küçük boyutlarda 27 çubuk
/// fiziksel olarak sığmadığı için aynı siluet 1 piksellik çubuklarla kurulur.
pub fn render(size: u32, paint: Paint, heights: &Heights) -> Vec<u8> {
    if size >= 64 {
        render_capsules(size, paint, heights)
    } else {
        render_stripes(size, paint, heights)
    }
}

/// Bu yükseklikten yukarıda biten parçalar antendir; dalgada sabit kalır.
const ANTENNA_END: u16 = 405;

fn is_antenna(segment: (u16, u16)) -> bool {
    segment.1 <= ANTENNA_END
}

/// Dalga için: gövde çubuğunun bu yükseklik yüzdesinde görünen en üst noktası.
fn cut(bar: &Bar, percent: u8) -> f32 {
    let top = bar
        .2
        .iter()
        .find(|s| !is_antenna(**s))
        .map_or(BOTTOM, |s| f32::from(s.0));
    BOTTOM - (BOTTOM - top) * f32::from(percent) / 100.0
}

/// Parçanın çizilecek (üst, alt) aralığı.
fn visible(segment: (u16, u16), limit: f32) -> (f32, f32) {
    let top = f32::from(segment.0);
    let top = if is_antenna(segment) {
        top
    } else {
        top.max(limit)
    };
    (top, f32::from(segment.1))
}

fn render_capsules(size: u32, paint: Paint, heights: &Heights) -> Vec<u8> {
    const SUB: u32 = 4;
    let scale = size as f32 * 0.96 / (RIGHT - LEFT);
    let origin_x = size as f32 / 2.0 - (LEFT + RIGHT) / 2.0 * scale;
    let origin_y = size as f32 / 2.0 - (TOP + BOTTOM) / 2.0 * scale;
    let mut pixels = vec![0u8; (size * size * 4) as usize];

    for (bar, &percent) in BARS.iter().zip(heights) {
        let (x0, x1) = (f32::from(bar.0), f32::from(bar.1));
        let radius = (x1 - x0) / 2.0;
        let centre = x0 + radius;
        let rgb = paint.at((centre - LEFT) / (RIGHT - LEFT));
        let limit = cut(bar, percent);
        for &segment in bar.2 {
            let (y0, y1) = visible(segment, limit);
            if y1 - y0 < radius {
                continue;
            }
            let cap = radius.min((y1 - y0) / 2.0);
            let range = |a: f32, b: f32, o: f32| {
                ((a * scale + o).floor().max(0.0) as u32)
                    ..((b * scale + o).ceil().min(size as f32) as u32)
            };
            for py in range(y0, y1, origin_y) {
                for px in range(x0, x1, origin_x) {
                    let mut hits = 0;
                    for s in 0..SUB * SUB {
                        let fx = px as f32 + ((s % SUB) as f32 + 0.5) / SUB as f32;
                        let fy = py as f32 + ((s / SUB) as f32 + 0.5) / SUB as f32;
                        let (x, y) = ((fx - origin_x) / scale, (fy - origin_y) / scale);
                        let nearest = y.clamp(y0 + cap, y1 - cap);
                        let inside = y >= y0
                            && y <= y1
                            && (x - centre).powi(2) + (y - nearest).powi(2) <= radius * radius;
                        hits += u32::from(inside);
                    }
                    if hits > 0 {
                        let i = ((py * size + px) * 4) as usize;
                        let alpha = (hits * 255 / (SUB * SUB)) as u8;
                        pixels[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], alpha]);
                    }
                }
            }
        }
    }
    pixels
}

/// Sol yarıda hangi kaynak çubukların kullanılacağı (sağ yarı aynadır).
/// Anten ve göz çubukları her boyutta korunur.
fn picks(per_side: u32) -> &'static [usize] {
    match per_side {
        0..=4 => &[1, 4, 7, 11],
        5 => &[1, 4, 6, 7, 11],
        6 => &[0, 2, 4, 7, 8, 11],
        7 => &[0, 2, 4, 5, 7, 8, 11],
        8 | 9 => &[0, 2, 4, 5, 6, 7, 8, 11],
        10 | 11 => &[0, 1, 2, 4, 5, 6, 7, 8, 10, 13],
        _ => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 13],
    }
}

fn render_stripes(size: u32, paint: Paint, heights: &Heights) -> Vec<u8> {
    let rows = (size * 3 + 2) / 4;
    let first_row = (size - rows) / 2;
    let left = picks(size / 4);
    let mut pixels = vec![0u8; (size * size * 4) as usize];

    for (slot, &index) in left.iter().enumerate() {
        let column = slot as u32 * 2;
        // Sağ yarı solun aynası: kaynaktaki 1 birimlik farklar satır kaydırmasın.
        let bar = &BARS[index];
        for (x, index) in [(column, index), (size - 1 - column, BAR_COUNT - 1 - index)] {
            let rgb = paint.at(x as f32 / (size - 1) as f32);
            let limit = cut(bar, heights[index]);
            for row in 0..rows {
                let y = TOP + (row as f32 + 0.5) / rows as f32 * (BOTTOM - TOP);
                let inside = bar.2.iter().any(|&segment| {
                    let (a, b) = visible(segment, limit);
                    y >= a && y < b
                });
                if inside {
                    let i = (((first_row + row) * size + x) * 4) as usize;
                    pixels[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
                }
            }
        }
    }
    if size <= 20 {
        // En küçük boyutta anten tek nokta kalmasın: merkeze doğru bir piksel daha.
        let tip = slot_of_antenna(left) * 2;
        for x in [tip + 1, size - 2 - tip] {
            let rgb = paint.at(x as f32 / (size - 1) as f32);
            let i = (((first_row + 1) * size + x) * 4) as usize;
            pixels[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    pixels
}

/// Anten ucunu taşıyan sütunun sırası.
fn slot_of_antenna(picks: &[usize]) -> u32 {
    picks.iter().position(|&i| i == 4).unwrap_or(1) as u32
}

/// Dalga sırasında bir çubuğun inebileceği en düşük yükseklik (kafa tanınsın).
const FLOOR: f32 = 55.0;
const GAIN: [f32; 4] = [0.75, 1.0, 0.85, 0.65];
const WAVE: [f32; 4] = [1.0, 0.6, 0.3, 0.75];

/// Gerçek ses seviyesinden çubuk yükseklikleri üretir. Rastgelelik yoktur.
#[derive(Default)]
pub struct Equalizer {
    /// En yeni seviye başta.
    history: [u8; 3],
    tick: usize,
}

impl Equalizer {
    /// None: ses yok, sabit simge gösterilmeli.
    pub fn frame(&self) -> Option<Heights> {
        if self.history == [0; 3] {
            return None;
        }
        Some(std::array::from_fn(|bar| {
            let level = f32::from(self.history[(bar / 2) % 3]) / 255.0;
            let strength = level * GAIN[bar % 4] * WAVE[(self.tick + bar / 3) % 4];
            (FLOOR + (100.0 - FLOOR) * (strength * 1.15).min(1.0)).round() as u8
        }))
    }

    /// Yeni seviyeyi ekler. Görüntü değişmediyse None (yeniden çizim gerekmez).
    pub fn push(&mut self, level: u8) -> Option<Option<Heights>> {
        let before = self.frame();
        self.history.rotate_right(1);
        self.history[0] = level;
        self.tick = self.tick.wrapping_add(1);
        let after = self.frame();
        (after != before).then_some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(px: &[u8], size: u32, x: u32, y: u32) -> u8 {
        px[((y * size + x) * 4 + 3) as usize]
    }

    #[test]
    fn background_is_transparent_at_every_size() {
        for size in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
            let px = render(size, Paint::Rainbow, &FULL);
            assert_eq!(alpha(&px, size, 0, 0), 0);
            assert_eq!(alpha(&px, size, size / 2, size - 1), 0);
            assert!(px.chunks_exact(4).any(|p| p[3] == 255), "boş simge: {size}");
        }
    }

    #[test]
    fn small_icons_are_mirrored_and_crisp() {
        for size in [16u32, 20, 24, 32] {
            let px = render(size, Paint::Solid([1, 2, 3]), &FULL);
            for y in 0..size {
                for x in 0..size {
                    let a = alpha(&px, size, x, y);
                    assert!(a == 0 || a == 255);
                    assert_eq!(a, alpha(&px, size, size - 1 - x, y));
                }
            }
        }
    }

    #[test]
    fn rainbow_runs_pink_to_green() {
        assert_eq!(Paint::Rainbow.at(0.0), [0xFF, 0x2A, 0x85]);
        assert_eq!(Paint::Rainbow.at(0.36), [0x5B, 0x5F, 0xEF]);
        assert_eq!(Paint::Rainbow.at(1.0), [0x00, 0xFF, 0x87]);
    }

    #[test]
    fn antennae_stay_during_wave() {
        for size in [16, 32, 256] {
            let full = render(size, Paint::Solid([9; 3]), &FULL);
            let low = render(size, Paint::Solid([9; 3]), &[55; BAR_COUNT]);
            // En üstteki dolu satır (anten ucu) değişmez.
            let top = |px: &[u8]| px.chunks_exact(4).position(|p| p[3] > 0).unwrap();
            assert_eq!(top(&full), top(&low));
            assert_ne!(full, low);
        }
    }

    #[test]
    fn quietest_level_still_moves_at_tray_size() {
        let mut eq = Equalizer::default();
        let frames: Vec<_> = (0..8)
            .filter_map(|_| eq.push(128).flatten())
            .map(|h| render(16, Paint::Rainbow, &h))
            .collect();
        assert!(frames.windows(2).skip(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn equalizer_is_static_in_silence() {
        let mut eq = Equalizer::default();
        assert_eq!(eq.push(0), None);
        assert!(matches!(eq.push(200), Some(Some(_))));
        let changes: Vec<_> = (0..20).filter_map(|_| eq.push(0)).collect();
        assert_eq!(changes.last(), Some(&None));
        assert!(changes.len() <= 3);
    }
}
