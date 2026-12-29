//! SDK girdi modu: scrcpy'nin tuş ve metin enjeksiyonu iletileri.
//! Platformdan bağımsızdır.

const INJECT_KEYCODE: u8 = 0;
const INJECT_TEXT: u8 = 1;

pub const META_SHIFT: u32 = 0x1;
pub const META_ALT: u32 = 0x2;
pub const META_CTRL: u32 = 0x1000;
pub const META_META: u32 = 0x1_0000;

pub fn keycode(up: bool, code: u32, meta: u32) -> Vec<u8> {
    let mut m = vec![INJECT_KEYCODE, u8::from(up)];
    m.extend(code.to_be_bytes());
    m.extend(0u32.to_be_bytes()); // tekrar sayısı
    m.extend(meta.to_be_bytes());
    m
}

pub fn text(text: &str) -> Vec<u8> {
    let mut m = vec![INJECT_TEXT];
    m.extend((text.len() as u32).to_be_bytes());
    m.extend(text.as_bytes());
    m
}

/// Windows sanal tuş kodu -> Android `KeyEvent` kodu.
pub fn android_key(vk: u8, extended: bool) -> Option<u32> {
    let vk32 = u32::from(vk);
    Some(match vk {
        b'A'..=b'Z' => 29 + vk32 - u32::from(b'A'),
        b'0'..=b'9' => 7 + vk32 - u32::from(b'0'),
        0x60..=0x69 => 144 + vk32 - 0x60, // sayısal tuş takımı
        0x70..=0x7B => 131 + vk32 - 0x70, // F1..F12
        0x08 => 67,
        0x09 => 61,
        0x0D => {
            if extended {
                160
            } else {
                66
            }
        }
        0x10 | 0xA0 => 59,
        0xA1 => 60,
        0x11 | 0xA2 => 113,
        0xA3 => 114,
        0x12 | 0xA4 => 57,
        0xA5 => 58,
        0x14 => 115,
        0x1B => 111,
        0x20 => 62,
        0x21 => 92,
        0x22 => 93,
        0x23 => 123,
        0x24 => 122,
        0x25 => 21,
        0x26 => 19,
        0x27 => 22,
        0x28 => 20,
        0x2D => 124,
        0x2E => 112,
        0x5B => 117,
        0x5C => 118,
        0xBA => 74,
        0xBB => 70,
        0xBC => 55,
        0xBD => 69,
        0xBE => 56,
        0xBF => 76,
        0xC0 => 68,
        0xDB => 71,
        0xDC => 73,
        0xDD => 72,
        0xDE => 75,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(
            keycode(true, 66, META_CTRL),
            [0, 1, 0, 0, 0, 66, 0, 0, 0, 0, 0, 0, 0x10, 0]
        );
        assert_eq!(text("ş"), [1, 0, 0, 0, 2, 0xC5, 0x9F]);
        assert_eq!(android_key(b'A', false), Some(29));
        assert_eq!(android_key(b'Z', false), Some(54));
        assert_eq!(android_key(0x7B, false), Some(142));
        assert_eq!(android_key(0xFF, false), None);
    }
}
