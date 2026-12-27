//! Tek kopya kilidi, başlangıçta çalıştırma, bildirim ve küçük günlük dosyası.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use windows::core::{w, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

const APP: &str = "WaveTray";
/// Önceki ad; başlangıç kaydı taşınır.
const OLD_APP: &str = "SesTray";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire() -> Option<Self> {
        // SAFETY: adlandırılmış mutex; GetLastError hemen ardından okunuyor.
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\WaveTray.SingleInstance")).ok()?;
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
    let path = dir.join("WaveTray.log");
    // Günlük sınırsız büyümesin.
    if fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = fs::remove_file(&path);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{secs} {message}");
    }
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

/// Eski SesTray başlangıç kaydı kalırsa iki uygulama birden açılır: taşı.
pub fn migrate_autostart() {
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) else {
        return;
    };
    if key.delete_value(OLD_APP).is_ok() {
        if let Err(e) = set_autostart(true) {
            log(&format!("başlangıç kaydı taşınamadı: {e:#}"));
        }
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
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        "<toast><visual><binding template=\"ToastGeneric\">\
         <text>{}</text><text>{}</text></binding></visual></toast>",
        escape(title),
        escape(body)
    )))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?;
    notifier.Show(&ToastNotification::CreateToastNotification(&xml)?)?;
    Ok(())
}
