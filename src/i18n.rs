//! Sistem dili Türkçe ise Türkçe, değilse İngilizce.

use std::sync::OnceLock;

use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// Win32 LANG_TURKISH birincil dil kimliği.
const LANG_TURKISH: u16 = 0x1F;

pub fn turkish() -> bool {
    static TURKISH: OnceLock<bool> = OnceLock::new();
    // SAFETY: parametresiz, yan etkisiz Win32 çağrısı.
    *TURKISH.get_or_init(|| unsafe { GetUserDefaultUILanguage() } & 0x3FF == LANG_TURKISH)
}

pub fn t(tr: &'static str, en: &'static str) -> &'static str {
    if turkish() {
        tr
    } else {
        en
    }
}

/// Yüzde yazımı dile göre: "%40" ya da "40%".
pub fn percent(value: u8) -> String {
    if turkish() {
        format!("%{value}")
    } else {
        format!("{value}%")
    }
}
