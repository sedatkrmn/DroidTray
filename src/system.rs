//! Tek kopya kilidi, başlangıçta çalıştırma, bildirim ve küçük günlük dosyası.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use windows::core::{w, HSTRING, PCSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const APP: &str = "DroidTray";
/// Önceki adlar; başlangıç kaydı taşınır.
const OLD_APPS: [&str; 2] = ["WaveTray", "SesTray"];
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> Option<Self> {
        // SAFETY: adlandırılmış mutex; GetLastError hemen ardından okunuyor.
        unsafe {
            let handle =
                CreateMutexW(None, false, w!("Global\\DroidTray_SingleInstance_Mutex")).ok()?;
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            let lock = Self(handle);
            (!exists).then_some(lock)
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: tanıtıcı bize ait.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join(APP)
}

pub fn log(message: &str) {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("DroidTray.log");
    // Günlük sınırsız büyümesin.
    if fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{secs} {message}");
    }
}

pub fn clear_log() {
    let _ = fs::remove_file(data_dir().join("DroidTray.log"));
}

pub fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(APP))
        .is_ok()
}

pub fn set_autostart(on: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
    if on {
        let exe = std::env::current_exe()?;
        key.set_value(APP, &format!("\"{}\"", exe.display()))?;
    } else {
        key.delete_value(APP)?;
    }
    Ok(())
}

/// Eski adla başlangıç kaydı kalırsa iki uygulama birden açılır: taşı.
pub fn migrate_autostart() {
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) else {
        return;
    };
    let mut found = false;
    for old in OLD_APPS {
        found |= key.delete_value(old).is_ok();
    }
    if found {
        if let Err(e) = set_autostart(true) {
            log(&format!("başlangıç kaydı taşınamadı: {e:#}"));
        }
    }
}

/// uxtheme.dll'deki belgelenmemiş SetPreferredAppMode (sıra no 135) ile sağ tık
/// menüsü Windows koyu temasını izler. Bulunamazsa menü açık renkte kalır.
pub fn enable_dark_menus() {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const ALLOW_DARK: i32 = 1;
    // SAFETY: DLL yalnızca System32'den yüklenir; sıra numaralı işlevlerin
    // imzaları Windows 10 1903 ve sonrası içindir.
    unsafe {
        let Ok(dll) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return;
        };
        if let Some(f) = GetProcAddress(dll, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(ALLOW_DARK);
        }
        if let Some(f) = GetProcAddress(dll, PCSTR(FLUSH_MENU_THEMES as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

/// Açılışta kullanılıp bir daha gerekmeyen sayfaları çalışma kümesinden çıkarır.
/// Gerekirse Windows onları sayfa hatasıyla geri getirir.
pub fn trim_memory() {
    // SAFETY: sözde tanıtıcı; (-1, -1) "çalışma kümesini boşalt" demektir.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Windows bildirimi. Hata olursa yalnızca günlüğe yazılır.
pub fn notify(title: &str, body: &str) {
    if let Err(e) = toast(title, body) {
        log(&format!("bildirim gösterilemedi: {e:#} ({title}: {body})"));
    }
}

fn toast(title: &str, body: &str) -> Result<()> {
    // Paketlenmemiş uygulamalar için bildirim kimliği kaydı.
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(format!(r"Software\Classes\AppUserModelId\{APP}"))?;
    key.set_value("DisplayName", &APP)?;

    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut text = format!("<text>{}</text>", escape(title));
    if !body.is_empty() {
        text += &format!("<text>{}</text>", escape(body));
    }
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template=\"ToastGeneric\">{text}</binding></visual></toast>"
    )))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    notifier.Show(&toast)?;
    Ok(())
}
