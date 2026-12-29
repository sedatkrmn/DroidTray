//! scrcpy 5.2 kontrol protokolünün UHID alt kümesi ve HID raporları.
//! Rapor tanımlayıcıları scrcpy'den alınmıştır (Apache-2.0, Genymobile/scrcpy).
//! Platformdan bağımsızdır.

const UHID_CREATE: u8 = 12;
const UHID_INPUT: u8 = 13;
const UHID_DESTROY: u8 = 14;

pub const KEYBOARD: u16 = 1;
pub const MOUSE: u16 = 2;

#[rustfmt::skip]
const KEYBOARD_DESC: [u8; 63] = [0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x75, 0x08, 0x95, 0x01, 0x81, 0x01, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x75, 0x01, 0x95, 0x05, 0x91, 0x02, 0x75, 0x03, 0x95, 0x01, 0x91, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x15, 0x00, 0x25, 0x65, 0x75, 0x08, 0x95, 0x06, 0x81, 0x00, 0xC0];
#[rustfmt::skip]
const MOUSE_DESC: [u8; 67] = [0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x09, 0x01, 0xA1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x05, 0x15, 0x00, 0x25, 0x01, 0x95, 0x05, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x03, 0x81, 0x01, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x03, 0x81, 0x06, 0x05, 0x0C, 0x0A, 0x38, 0x02, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06, 0xC0, 0xC0];

pub fn create(id: u16) -> Vec<u8> {
    let (name, desc): (&str, &[u8]) = if id == KEYBOARD {
        ("DroidTray Keyboard", &KEYBOARD_DESC)
    } else {
        ("DroidTray Mouse", &MOUSE_DESC)
    };
    let mut m = vec![UHID_CREATE];
    m.extend(id.to_be_bytes());
    m.extend([0; 4]); // üretici ve ürün kimliği
    m.push(name.len() as u8);
    m.extend(name.as_bytes());
    m.extend((desc.len() as u16).to_be_bytes());
    m.extend(desc);
    m
}

pub fn destroy(id: u16) -> Vec<u8> {
    let mut m = vec![UHID_DESTROY];
    m.extend(id.to_be_bytes());
    m
}

fn input(id: u16, data: &[u8]) -> Vec<u8> {
    let mut m = vec![UHID_INPUT];
    m.extend(id.to_be_bytes());
    m.extend((data.len() as u16).to_be_bytes());
    m.extend(data);
    m
}

/// Basılı tuşların HID kullanım kodlarından 8 baytlık klavye raporu.
pub fn keyboard(usages: impl Iterator<Item = u8>) -> Vec<u8> {
    let mut report = [0u8; 8];
    let mut slot = 2;
    for usage in usages {
        match usage {
            0xE0..=0xE7 => report[0] |= 1 << (usage - 0xE0),
            1..=0x65 if slot < report.len() => {
                report[slot] = usage;
                slot += 1;
            }
            _ => {}
        }
    }
    input(KEYBOARD, &report)
}

/// `buttons`: bit 0 sol, 1 sağ, 2 orta, 3 ve 4 yan tuşlar.
pub fn mouse(buttons: u8, dx: i32, dy: i32, wheel: i32, pan: i32) -> Vec<u8> {
    let axis = |v: i32| v.clamp(-127, 127) as i8 as u8;
    input(
        MOUSE,
        &[buttons, axis(dx), axis(dy), axis(wheel), axis(pan)],
    )
}

/// Windows sanal tuş + tarama kodu -> HID kullanım kodu. Tarama kodu kullanıldığı
/// için eşleme klavye düzeninden bağımsızdır; düzeni Android uygular.
pub fn usage(vk: u8, scan: u16, extended: bool) -> Option<u8> {
    match vk {
        0x13 => return Some(0x48), // Pause (tarama kodu NumLock ile aynı)
        0x90 => return Some(0x53), // NumLock
        0x2C => return Some(0x46), // PrintScreen
        _ => {}
    }
    let code = if extended {
        match scan {
            0x1C => 0x58, // tuş takımı Enter
            0x1D => 0xE4, // sağ Ctrl
            0x35 => 0x54, // tuş takımı /
            0x38 => 0xE6, // sağ Alt / AltGr
            0x47 => 0x4A, // Home
            0x48 => 0x52, // yukarı
            0x49 => 0x4B, // PageUp
            0x4B => 0x50, // sol
            0x4D => 0x4F, // sağ
            0x4F => 0x4D, // End
            0x50 => 0x51, // aşağı
            0x51 => 0x4E, // PageDown
            0x52 => 0x49, // Insert
            0x53 => 0x4C, // Delete
            0x5B => 0xE3, // sol Win
            0x5C => 0xE7, // sağ Win
            0x5D => 0x65, // menü
            _ => return None,
        }
    } else {
        // Tarama kodu 0x01..=0x58 sırasıyla.
        #[rustfmt::skip]
        const PLAIN: [u8; 0x58] = [
            0x29, 0x1E, 0x1F, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x2D, 0x2E, 0x2A, 0x2B,
            0x14, 0x1A, 0x08, 0x15, 0x17, 0x1C, 0x18, 0x0C, 0x12, 0x13, 0x2F, 0x30, 0x28, 0xE0,
            0x04, 0x16, 0x07, 0x09, 0x0A, 0x0B, 0x0D, 0x0E, 0x0F, 0x33, 0x34, 0x35, 0xE1, 0x31,
            0x1D, 0x1B, 0x06, 0x19, 0x05, 0x11, 0x10, 0x36, 0x37, 0x38, 0xE5, 0x55, 0xE2, 0x2C, 0x39,
            0x3A, 0x3B, 0x3C, 0x3D, 0x3E, 0x3F, 0x40, 0x41, 0x42, 0x43, 0x53, 0x47,
            0x5F, 0x60, 0x61, 0x56, 0x5C, 0x5D, 0x5E, 0x57, 0x59, 0x5A, 0x5B, 0x62, 0x63,
            0x00, 0x00, 0x64, 0x44, 0x45,
        ];
        match scan {
            // Sağ Shift bazı sürücülerde genişletilmemiş gelir.
            1..=0x58 => PLAIN[usize::from(scan) - 1],
            _ => return None,
        }
    };
    (code != 0).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_match_scrcpy_layout() {
        let c = create(KEYBOARD);
        assert_eq!(&c[..7], [12, 0, 1, 0, 0, 0, 0]);
        let n = usize::from(c[7]);
        let len = u16::from_be_bytes([c[8 + n], c[9 + n]]);
        assert_eq!(usize::from(len), c.len() - 10 - n);
        assert_eq!(destroy(MOUSE), [14, 0, 2]);
        assert_eq!(mouse(1, 500, -2, 1, 0), [13, 0, 2, 0, 5, 1, 127, 254, 1, 0]);
        assert_eq!(
            keyboard([0xE0, 0x04, 0xE6].into_iter()),
            [13, 0, 1, 0, 8, 0x41, 0, 4, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn scancodes_map_to_usages() {
        for (scan, usage_code) in [
            (0x01, 0x29),
            (0x02, 0x1E),
            (0x10, 0x14),
            (0x1C, 0x28),
            (0x1D, 0xE0),
            (0x1E, 0x04),
            (0x27, 0x33),
            (0x2A, 0xE1),
            (0x2C, 0x1D),
            (0x32, 0x10),
            (0x36, 0xE5),
            (0x39, 0x2C),
            (0x3A, 0x39),
            (0x3B, 0x3A),
            (0x44, 0x43),
            (0x47, 0x5F),
            (0x52, 0x62),
            (0x53, 0x63),
            (0x56, 0x64),
            (0x57, 0x44),
            (0x58, 0x45),
        ] {
            assert_eq!(usage(0, scan, false), Some(usage_code), "tarama {scan:#x}");
        }
        assert_eq!(usage(0, 0x48, true), Some(0x52));
        assert_eq!(usage(0x90, 0x45, true), Some(0x53));
        assert_eq!(usage(0, 0x99, false), None);
    }
}
