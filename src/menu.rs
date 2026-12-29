//! Sağ tık menüsü: her açılışta güncel durumdan kurulan yerel Win32 menüsü.
//!
//! `build` saf bir model üretir (sınanabilir), `show` onu gösterir. Cihaz
//! satırlarının sağındaki ✎ ve ✕ ayrı tıklama bölgeleridir.

use std::cell::Cell;
use std::collections::HashMap;
use std::net::Ipv4Addr;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW, CreateFontW, DeleteDC, DeleteObject,
    DrawTextW, GdiFlush, GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextColor,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HBITMAP, OUT_DEFAULT_PRECIS,
    TRANSPARENT,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, SystemParametersInfoForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreatePopupMenu, DestroyMenu, EndMenu, GetCursorPos, GetMenuItemCount,
    GetMenuItemID, GetMenuItemRect, GetSystemMetrics, InsertMenuItemW, PostMessageW,
    SetForegroundWindow, SetMenuInfo, SetWindowsHookExW, TrackPopupMenuEx, UnhookWindowsHookEx,
    HHOOK, HMENU, MENUINFO, MENUITEMINFOW, MFS_CHECKED, MFS_GRAYED, MFT_SEPARATOR, MFT_STRING,
    MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, MIM_STYLE,
    MNS_CHECKORBMP, MSG, MSGF_MENU, NONCLIENTMETRICSW, SM_CXMENUCHECK, SPI_GETNONCLIENTMETRICS,
    TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WH_MSGFILTER, WM_KEYDOWN, WM_NULL,
};

use crate::config::Target;
use crate::controller::{DeviceEntry, Status, UiState};
use crate::decode::Codec;
use crate::health::{Health, Level};
use crate::i18n::t;
use crate::jitter::BufferMode;
use crate::keys::Shortcut;
use crate::mouse::Sensitivity;
use crate::profile::{CodecChoice, InputChoice};

/// "50ms (kararlı)" seçeneği.
const STABLE: BufferMode = BufferMode::Custom(50);
const PENCIL: &str = "✎";
const CROSS: &str = "✕";
const GAP: &str = "\u{2003}\u{2003}";

pub const FOCUS_PRESETS: [&str; 4] = ["Ctrl+Alt+S", "Ctrl+Alt+A", "Ctrl+Alt+D", "Ctrl+Shift+Space"];
pub const MUTE_PRESETS: [&str; 2] = ["Ctrl+Alt+M", "Ctrl+Shift+M"];

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    ToggleAudio,
    ToggleKm,
    Buffer(BufferMode),
    CustomBuffer,
    Codec(CodecChoice),
    /// Hazır kısayol ya da "none".
    Mute(&'static str),
    RecordMute,
    Focus(&'static str),
    RecordFocus,
    Input(InputChoice),
    Sensitivity(Sensitivity),
    CustomSensitivity,
    Clipboard,
    Select(Target),
    Rename(Target),
    Forget(Target),
    AddIp,
    Refresh,
    AutoConnect,
    Autostart,
    Reset,
    Quit,
}

/// Menünün gösterdiği her şey.
pub struct Model<'a> {
    pub state: &'a UiState,
    pub health: &'a HashMap<Ipv4Addr, Health>,
    pub audio: bool,
    pub keyboard_mouse: bool,
    pub buffer: BufferMode,
    pub codec: CodecChoice,
    pub input: InputChoice,
    pub clipboard: bool,
    pub mute: &'a str,
    pub focus: &'a str,
    pub sensitivity: Sensitivity,
    pub auto_connect: bool,
    pub autostart: bool,
}

#[derive(Default, Debug)]
pub struct Item {
    pub label: String,
    pub cmd: Option<Cmd>,
    pub checked: bool,
    pub dot: Option<Level>,
    pub children: Vec<Item>,
    pub separator: bool,
    /// Sağında ✎ ve ✕ bölgeleri olan cihaz satırı.
    pub device: bool,
    /// Sol sütundaki sayaç (cihaz sayısı).
    pub count: Option<usize>,
}

fn item(label: impl Into<String>, cmd: Cmd, checked: bool) -> Item {
    Item {
        label: label.into(),
        cmd: Some(cmd),
        checked,
        ..Item::default()
    }
}

/// Tıklanamayan bilgi satırı.
fn info(label: impl Into<String>) -> Item {
    Item {
        label: label.into(),
        ..Item::default()
    }
}

fn submenu(label: &str, children: Vec<Item>) -> Item {
    Item {
        label: label.into(),
        children,
        ..Item::default()
    }
}

/// Üst seçeneğine bağlı alt menü.
fn branch(label: &str, children: Vec<Item>) -> Item {
    submenu(&format!(" └─ {label}"), children)
}

fn separator() -> Item {
    Item {
        separator: true,
        ..Item::default()
    }
}

fn health_of(model: &Model, target: &Target) -> Option<Health> {
    match target {
        Target::Wifi(ip) => model.health.get(ip).copied(),
        Target::Usb(_) => None,
    }
}

/// "∞ [USB] Ana Tel (ADTSK41100)"; Wi-Fi'de renk noktası ayrı çizilir.
fn device_title(target: &Target, name: Option<&str>, port: bool) -> String {
    let address = match target {
        Target::Usb(serial) => serial.clone(),
        Target::Wifi(ip) if port => format!("{ip}:5555"),
        Target::Wifi(ip) => ip.to_string(),
    };
    let body = match name {
        Some(name) => format!("{name} ({address})"),
        None => address,
    };
    match target {
        Target::Usb(_) => format!("∞ [USB] {body}"),
        Target::Wifi(_) => format!("[Wi-Fi] {body}"),
    }
}

/// Satırın altındaki ayrıntı; tepsi bilgi kutusu da bunu kullanır.
pub fn detail(target: &Target, health: Option<Health>) -> String {
    match target {
        Target::Usb(_) => t(
            "USB • ∞ (ping yok / sıfır gecikme profili)",
            "USB • ∞ (no ping / zero latency profile)",
        )
        .into(),
        Target::Wifi(_) => health.map_or_else(
            || t("Wi-Fi • ölçülüyor...", "Wi-Fi • measuring...").into(),
            Health::describe,
        ),
    }
}

/// "● Aktif: Oyun Tel • UHID • Opus • 20 ms". Adres burada asla gösterilmez.
fn status_line(model: &Model) -> Item {
    let state = model.state;
    let Some(active) = &state.active else {
        return info(t(
            "Cihaz bekleniyor (USB takın)",
            "Waiting for device (plug in USB)",
        ));
    };
    let name = state.name.as_deref().unwrap_or(match active {
        Target::Usb(_) => t("USB cihazı", "USB device"),
        Target::Wifi(_) => t("Wi-Fi cihazı", "Wi-Fi device"),
    });
    let mut label = format!("{}: {name}", t("Aktif", "Active"));
    match (state.status, state.session) {
        (Status::Streaming, Some(session)) => {
            if let Some(input) = session.input {
                label += &format!(" • {}", input.label());
            }
            if let Some(codec) = session.codec {
                label += &format!(" • {}", codec.label());
            }
        }
        (Status::Connecting, _) => label += &format!(" • {}", t("bağlanıyor...", "connecting...")),
        _ => label += &format!(" • {}", t("bağlı değil", "not connected")),
    }
    let health = health_of(model, active);
    match active {
        Target::Usb(_) if state.status == Status::Streaming => label += " • ∞",
        Target::Usb(_) => {}
        Target::Wifi(_) => {
            if let Some(health) = health {
                label += &format!(" • {}", health.latency());
            }
        }
    }
    Item {
        dot: health.map(|h| h.level),
        ..info(label)
    }
}

fn warning_line(model: &Model) -> Option<Item> {
    let health = health_of(model, model.state.active.as_ref()?)?;
    (health.level == Level::Bad).then(|| {
        info(format!(
            "⚠ {}: {}{}",
            t("Bağlantı Uyarısı", "Connection warning"),
            health.latency(),
            if health.rtt.is_some() { " ping" } else { "" }
        ))
    })
}

fn device_rows(model: &Model) -> Vec<Item> {
    let mut rows = Vec::new();
    for DeviceEntry { target, name } in &model.state.devices {
        let health = health_of(model, target);
        rows.push(Item {
            label: format!(
                "{}\t{PENCIL}{GAP}{CROSS}",
                device_title(target, name.as_deref(), true)
            ),
            dot: health.map(|h| h.level),
            checked: model.state.active.as_ref() == Some(target),
            cmd: Some(Cmd::Select(target.clone())),
            device: true,
            ..Item::default()
        });
        rows.push(info(format!("      {}", detail(target, health))));
    }
    if !rows.is_empty() {
        rows.push(separator());
    }
    rows.push(item(
        t("IP Ekle / Özel...", "Add IP / Custom..."),
        Cmd::AddIp,
        false,
    ));
    rows.push(item(t("Yenile", "Refresh"), Cmd::Refresh, false));
    rows
}

fn buffer_items(current: BufferMode) -> Vec<Item> {
    let mut items: Vec<Item> = [
        (BufferMode::Auto, t("Otomatik", "Auto")),
        (BufferMode::Ultra, t("10ms (düşük)", "10ms (low)")),
        (BufferMode::Low, t("20ms (standart)", "20ms (standard)")),
        (STABLE, t("50ms (kararlı)", "50ms (stable)")),
    ]
    .into_iter()
    .map(|(mode, label)| item(label, Cmd::Buffer(mode), current == mode))
    .collect();
    // Menüde satırı olmayan her süre (eski 35 ms dahil) "Özel" sayılır.
    let custom = match current {
        BufferMode::Custom(v) if current != STABLE => Some(v),
        BufferMode::Balanced => Some(35),
        _ => None,
    };
    items.push(item(
        custom.map_or_else(
            || t("Özel...", "Custom...").into(),
            |v| format!("{} ({v} ms)", t("Özel", "Custom")),
        ),
        Cmd::CustomBuffer,
        custom.is_some(),
    ));
    items
}

fn codec_items(current: CodecChoice) -> Vec<Item> {
    [
        (
            CodecChoice::Auto,
            t(
                "Otomatik (Bağlantı ve BT durumuna göre en uygun codec/buffer)",
                "Auto (best codec/buffer for the link and Bluetooth state)",
            ),
        ),
        (
            CodecChoice::Fixed(Codec::Opus),
            t(
                "Opus (Düşük gecikme ve verimli sıkıştırma)",
                "Opus (low latency, efficient compression)",
            ),
        ),
        (
            CodecChoice::Fixed(Codec::Aac),
            t(
                "AAC (Bluetooth ve zayıf Wi-Fi hattında kararlı)",
                "AAC (stable on Bluetooth and weak Wi-Fi)",
            ),
        ),
        (
            CodecChoice::Fixed(Codec::Flac),
            t(
                "FLAC (Kayıpsız kalite, daha yüksek bant genişliği)",
                "FLAC (lossless, more bandwidth)",
            ),
        ),
        (
            CodecChoice::Fixed(Codec::Raw),
            t(
                "RAW (Sıkıştırmasız, en düşük işlem yükü / yedek)",
                "RAW (uncompressed, lowest CPU / fallback)",
            ),
        ),
    ]
    .into_iter()
    .map(|(choice, label)| item(label, Cmd::Codec(choice), current == choice))
    .collect()
}

fn input_items(current: InputChoice) -> Vec<Item> {
    [
        (
            InputChoice::Auto,
            t(
                "Otomatik (UHID öncelikli; sorun olursa AOA/SDK'ya geçer)",
                "Auto (UHID first; falls back to AOA/SDK)",
            ),
        ),
        (
            InputChoice::Uhid,
            t(
                "UHID (En iyi deneyim, USB ve Wi-Fi uyumlu)",
                "UHID (best experience, USB and Wi-Fi)",
            ),
        ),
        (
            InputChoice::Aoa,
            t(
                "AOA (Donanımsal düşük gecikme, sadece USB)",
                "AOA (hardware low latency, USB only)",
            ),
        ),
        (
            InputChoice::Sdk,
            t(
                "SDK (En geniş uyumluluk, yedek mod)",
                "SDK (widest compatibility, fallback)",
            ),
        ),
    ]
    .into_iter()
    .map(|(choice, label)| item(label, Cmd::Input(choice), current == choice))
    .collect()
}

/// Hazır kısayollar, "Özel..." ve "Kapalı".
fn shortcut_items(
    current: &str,
    presets: &[&'static str],
    set: fn(&'static str) -> Cmd,
    record: Cmd,
) -> Vec<Item> {
    let valid = Shortcut::parse(current).is_some();
    let custom = valid && !presets.contains(&current);
    let mut items: Vec<Item> = presets
        .iter()
        .map(|&p| item(p.replace('+', " + "), set(p), p == current))
        .collect();
    let label = if custom {
        format!("{} ({current})", t("Özel", "Custom"))
    } else {
        t("Özel...", "Custom...").into()
    };
    items.push(item(label, record, custom));
    items.push(item(t("Kapalı", "Off"), set("none"), !valid));
    items
}

fn sensitivity_items(current: Sensitivity) -> Vec<Item> {
    let custom = match current {
        Sensitivity::Custom(v) => Some(v),
        _ => None,
    };
    vec![
        item(
            t("Otomatik (Windows Hissi)", "Auto (Windows Feel)"),
            Cmd::Sensitivity(Sensitivity::Auto),
            current == Sensitivity::Auto,
        ),
        item(
            t("Varsayılan (1.0x)", "Default (1.0x)"),
            Cmd::Sensitivity(Sensitivity::Raw),
            current == Sensitivity::Raw,
        ),
        item(
            custom.map_or_else(
                || t("Özel...", "Custom...").into(),
                |v| format!("{} ({v:.2}x)", t("Özel", "Custom")),
            ),
            Cmd::CustomSensitivity,
            custom.is_some(),
        ),
    ]
}

pub fn build(model: &Model) -> Vec<Item> {
    let mut menu = vec![status_line(model)];
    menu.extend(warning_line(model));
    menu.push(separator());
    menu.push(Item {
        count: Some(model.state.devices.len()),
        ..submenu(t("Cihazlar", "Devices"), device_rows(model))
    });

    menu.push(item(
        t("Ses Aktarımı", "Audio Stream"),
        Cmd::ToggleAudio,
        model.audio,
    ));
    if model.audio {
        menu.push(branch(
            t("Ses Tamponu", "Audio Buffer"),
            buffer_items(model.buffer),
        ));
        menu.push(branch("Codec", codec_items(model.codec)));
        menu.push(branch(
            t("Mute Kısayolu", "Mute Shortcut"),
            shortcut_items(model.mute, &MUTE_PRESETS, Cmd::Mute, Cmd::RecordMute),
        ));
    }

    menu.push(item(
        t("Klavye, Fare & Pano", "Keyboard, Mouse & Clipboard"),
        Cmd::ToggleKm,
        model.keyboard_mouse,
    ));
    if model.keyboard_mouse {
        menu.push(branch(
            t("Girdi Modu", "Input Mode"),
            input_items(model.input),
        ));
        menu.push(branch(
            t("Geçiş Kısayolu", "Switch Shortcut"),
            shortcut_items(model.focus, &FOCUS_PRESETS, Cmd::Focus, Cmd::RecordFocus),
        ));
        menu.push(branch(
            t("Fare Hassasiyeti", "Mouse Sensitivity"),
            sensitivity_items(model.sensitivity),
        ));
        menu.push(item(
            format!(" └─ {}", t("Pano Senkronizasyonu", "Clipboard Sync")),
            Cmd::Clipboard,
            model.clipboard,
        ));
    }

    menu.push(separator());
    menu.push(item(
        t("Otomatik Bağlan", "Auto Connect"),
        Cmd::AutoConnect,
        model.auto_connect,
    ));
    menu.push(item(
        t("Başlangıçta Çalıştır", "Run at Startup"),
        Cmd::Autostart,
        model.autostart,
    ));
    menu.push(separator());
    menu.push(item(
        t("Sıfırla ve Yeniden Başlat...", "Reset and Restart..."),
        Cmd::Reset,
        false,
    ));
    menu.push(item(t("Çıkış", "Exit"), Cmd::Quit, false));
    menu
}

impl Cmd {
    /// Ayar tıklaması: uygulandıktan sonra menü yeniden açılır.
    pub fn keeps_open(&self) -> bool {
        matches!(
            self,
            Self::ToggleAudio
                | Self::ToggleKm
                | Self::Buffer(_)
                | Self::Codec(_)
                | Self::Mute(_)
                | Self::Focus(_)
                | Self::Input(_)
                | Self::Sensitivity(_)
                | Self::Clipboard
                | Self::AutoConnect
                | Self::Autostart
        )
    }
}

/// Komutu içeren alt menünün, ayraçlar sayılmadan kaçıncı satır olduğu.
pub fn submenu_of(items: &[Item], cmd: &Cmd) -> Option<usize> {
    items
        .iter()
        .filter(|item| !item.separator)
        .position(|item| {
            item.children
                .iter()
                .any(|child| child.cmd.as_ref() == Some(cmd))
        })
}

/// Cihaz satırında tıklanan bölge.
#[derive(Debug, PartialEq, Eq)]
enum Zone {
    Row,
    Pencil,
    Cross,
}

/// Sağ kenardan uzaklığa göre bölge. `widths`: ✎, boşluk ve ✕ genişlikleri.
fn zone(from_right: i32, pad: i32, widths: [i32; 3]) -> Zone {
    let [pencil, gap, cross] = widths;
    let cross_end = pad + cross + gap / 2;
    if from_right < 0 {
        Zone::Row
    } else if from_right < cross_end {
        Zone::Cross
    } else if from_right < pad + cross + gap + pencil + pad {
        Zone::Pencil
    } else {
        Zone::Row
    }
}

thread_local! {
    /// Üzerinde durulan cihaz satırı: (komut kimliği, ekran dikdörtgeni).
    static HOVER: Cell<Option<(u32, RECT)>> = const { Cell::new(None) };
}

/// Gizli pencerenin WM_MENUSELECT iletisi: seçili satırın yerini saklar.
pub fn on_select(wp: WPARAM, lp: LPARAM) {
    let id = (wp.0 & 0xFFFF) as u32;
    let menu = HMENU(lp.0 as *mut _);
    if id == 0 || menu.is_invalid() {
        return;
    }
    // SAFETY: tanıtıcı bu iletiyle geldi; menü açık.
    unsafe {
        for position in 0..GetMenuItemCount(Some(menu)) {
            if GetMenuItemID(menu, position) == id {
                let mut rect = RECT::default();
                if GetMenuItemRect(None, menu, position as u32, &mut rect).is_ok() {
                    HOVER.set(Some((id, rect)));
                }
                return;
            }
        }
    }
}

struct Native {
    /// Kimlik - 1 sırasıyla.
    commands: Vec<(Cmd, bool)>,
    dots: [HBITMAP; 3],
    size: i32,
    counts: Vec<HBITMAP>,
}

impl Native {
    fn dot(&self, level: Level) -> HBITMAP {
        self.dots[match level {
            Level::Good => 0,
            Level::Fair => 1,
            Level::Bad => 2,
        }]
    }

    unsafe fn fill(&mut self, menu: HMENU, items: &[Item]) -> windows::core::Result<()> {
        for (position, item) in items.iter().enumerate() {
            let mut entry = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE,
                ..Default::default()
            };
            // "&" menüde kısayol işaretidir.
            let mut label: Vec<u16> = item
                .label
                .replace('&', "&&")
                .encode_utf16()
                .chain([0])
                .collect();
            if item.separator {
                entry.fType = MFT_SEPARATOR;
            } else {
                entry.fType = MFT_STRING;
                entry.fMask |= MIIM_STRING | MIIM_STATE;
                entry.dwTypeData = PWSTR(label.as_mut_ptr());
                if item.checked {
                    entry.fState |= MFS_CHECKED;
                }
                if let Some(level) = item.dot {
                    entry.fMask |= MIIM_BITMAP;
                    entry.hbmpItem = self.dot(level);
                }
                if let Some(count) = item.count {
                    let bitmap = count_bitmap(self.size, count);
                    self.counts.push(bitmap);
                    entry.fMask |= MIIM_BITMAP;
                    entry.hbmpItem = bitmap;
                }
                if !item.children.is_empty() {
                    let child = CreatePopupMenu()?;
                    entry.fMask |= MIIM_SUBMENU;
                    entry.hSubMenu = child;
                    // Önce bağla: hata olursa üst menüyle birlikte silinsin.
                    InsertMenuItemW(menu, position as u32, true, &entry)?;
                    self.fill(child, &item.children)?;
                    continue;
                }
                if let Some(cmd) = &item.cmd {
                    self.commands.push((cmd.clone(), item.device));
                    entry.fMask |= MIIM_ID;
                    entry.wID = self.commands.len() as u32;
                } else {
                    entry.fState |= MFS_GRAYED;
                }
            }
            InsertMenuItemW(menu, position as u32, true, &entry)?;
        }
        Ok(())
    }
}

/// Önceden çarpılmış alfalı, yumuşak kenarlı renkli nokta.
unsafe fn dot_bitmap(size: i32, [r, g, b]: [u8; 3]) -> HBITMAP {
    let Some((bitmap, pixels)) = dib(size) else {
        return HBITMAP::default();
    };
    let center = size as f32 / 2.0;
    let radius = size as f32 * 0.3;
    for (i, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as i32 % size, i as i32 / size);
        let distance = (x as f32 + 0.5 - center).hypot(y as f32 + 0.5 - center);
        let alpha = (radius + 0.5 - distance).clamp(0.0, 1.0);
        let scale = |c: u8| (f32::from(c) * alpha).round() as u8;
        pixel.copy_from_slice(&[scale(b), scale(g), scale(r), (alpha * 255.0).round() as u8]);
    }
    bitmap
}

/// 32 bit, üstten alta DIB ve pikselleri (BGRA).
unsafe fn dib<'a>(size: i32) -> Option<(HBITMAP, &'a mut [u8])> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    // SAFETY: DIB tam olarak size * size adet 4 baytlık pikseldir.
    let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (size * size * 4) as usize);
    Some((bitmap, pixels))
}

/// Cihaz sayısı: 0 soluk gri, 1 ve üzeri vurgu rengi.
unsafe fn count_bitmap(size: i32, count: usize) -> HBITMAP {
    let Some((bitmap, pixels)) = dib(size) else {
        return HBITMAP::default();
    };
    let mut text: Vec<u16> = count.min(99).to_string().encode_utf16().collect();
    let height = if count < 10 { size } else { size * 3 / 4 };
    let dc = CreateCompatibleDC(None);
    let old_bitmap = SelectObject(dc, bitmap.into());
    let font = CreateFontW(
        -height,
        0,
        0,
        0,
        700, // FW_BOLD
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        ANTIALIASED_QUALITY,
        0,
        w!("Segoe UI"),
    );
    let old_font = SelectObject(dc, font.into());
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0x00FF_FFFF));
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: size,
        bottom: size,
    };
    DrawTextW(
        dc,
        &mut text,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    let _ = GdiFlush();
    SelectObject(dc, old_font);
    SelectObject(dc, old_bitmap);
    let _ = DeleteObject(font.into());
    let _ = DeleteDC(dc);

    let [r, g, b] = if count == 0 {
        [0x80u8, 0x80, 0x80]
    } else {
        [0x0A, 0x84, 0xFF]
    };
    // Beyaz yazının parlaklığı saydamlık olur; renk önceden çarpılır.
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = pixel[1];
        let scale = |c: u8| (u16::from(c) * u16::from(alpha) / 255) as u8;
        pixel.copy_from_slice(&[scale(b), scale(g), scale(r), alpha]);
    }
    bitmap
}

/// Menü yazı tipinde ✎, boşluk ve ✕ genişlikleri.
unsafe fn zone_widths() -> [i32; 3] {
    let dpi = GetDpiForSystem();
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    let fallback = [12, 24, 10].map(|v| v * dpi as i32 / 96);
    if SystemParametersInfoForDpi(
        SPI_GETNONCLIENTMETRICS.0,
        metrics.cbSize,
        Some(std::ptr::from_mut(&mut metrics).cast()),
        0,
        dpi,
    )
    .is_err()
    {
        return fallback;
    }
    let dc = CreateCompatibleDC(None);
    let font = CreateFontIndirectW(&metrics.lfMenuFont);
    let old = SelectObject(dc, font.into());
    let widths = [PENCIL, GAP, CROSS].map(|text| {
        let mut size = SIZE::default();
        let wide: Vec<u16> = text.encode_utf16().collect();
        let _ = GetTextExtentPoint32W(dc, &wide, &mut size);
        size.cx
    });
    SelectObject(dc, old);
    let _ = DeleteObject(font.into());
    let _ = DeleteDC(dc);
    widths
}

thread_local! {
    static ESCAPE_HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
}

/// Esc alt menüden yalnızca bir düzey çıkar; burada tüm menüyü kapatır.
unsafe extern "system" fn menu_filter(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == MSGF_MENU as i32 {
        // SAFETY: WH_MSGFILTER için lp geçerli bir MSG'dir.
        let message = &*(lp.0 as *const MSG);
        if message.message == WM_KEYDOWN && message.wParam.0 == usize::from(VK_ESCAPE.0) {
            let _ = EndMenu();
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// İmlecin ekran konumu (menünün açılacağı yer).
pub fn cursor() -> POINT {
    let mut at = POINT::default();
    // SAFETY: yalnızca imleç konumu okunur.
    unsafe {
        let _ = GetCursorPos(&mut at);
    }
    at
}

/// Menüyü `anchor` noktasında açar ve seçilen komutu döndürür; kapanana kadar
/// bekler. `open`: açılışta genişletilecek alt menünün sırası.
pub fn show(owner: HWND, items: &[Item], anchor: POINT, open: Option<usize>) -> Option<Cmd> {
    // SAFETY: tüm menü, kanca ve bit eşlemler bu çağrı içinde oluşturulup bırakılıyor.
    unsafe {
        let size = GetSystemMetrics(SM_CXMENUCHECK).max(12);
        let mut native = Native {
            commands: Vec::new(),
            dots: [[0x00, 0xC8, 0x53], [0xFF, 0x9F, 0x0A], [0xFF, 0x3B, 0x30]]
                .map(|color| dot_bitmap(size, color)),
            size,
            counts: Vec::new(),
        };
        let chosen = CreatePopupMenu().ok().and_then(|menu| {
            // Üst menüde nokta ve sayaç, tik ile aynı sol sütunda durur.
            let style = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_STYLE,
                dwStyle: MNS_CHECKORBMP,
                ..Default::default()
            };
            let _ = SetMenuInfo(menu, &style);
            let chosen = native.fill(menu, items).ok().and_then(|()| {
                HOVER.set(None);
                // Dışarı tıklayınca menünün kapanması için gerekli ikili.
                let _ = SetForegroundWindow(owner);
                // Alt menüyü yeniden aç: menü döngüsü bu tuşları işler.
                if let Some(row) = open {
                    let keys = std::iter::repeat_n(VK_DOWN, row + 1).chain([VK_RIGHT]);
                    for key in keys {
                        let _ = PostMessageW(
                            Some(owner),
                            WM_KEYDOWN,
                            WPARAM(usize::from(key.0)),
                            LPARAM(0),
                        );
                    }
                }
                ESCAPE_HOOK.set(
                    SetWindowsHookExW(WH_MSGFILTER, Some(menu_filter), None, GetCurrentThreadId())
                        .ok(),
                );
                let id = TrackPopupMenuEx(
                    menu,
                    (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN).0,
                    anchor.x,
                    anchor.y,
                    owner,
                    None,
                )
                .0;
                if let Some(hook) = ESCAPE_HOOK.take() {
                    let _ = UnhookWindowsHookEx(hook);
                }
                let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
                u32::try_from(id).ok().filter(|&id| id > 0)
            });
            let _ = DestroyMenu(menu);
            chosen
        });
        for bitmap in native.dots.into_iter().chain(native.counts) {
            let _ = DeleteObject(bitmap.into());
        }
        let id = chosen?;
        let (cmd, device) = native.commands.get(id as usize - 1)?.clone();
        let (Cmd::Select(target), true) = (&cmd, device) else {
            return Some(cmd);
        };
        let at = cursor();
        let hovered = HOVER.get().filter(|(hover, rect)| {
            *hover == id
                && (rect.left..rect.right).contains(&at.x)
                && (rect.top..rect.bottom).contains(&at.y)
        });
        let Some((_, rect)) = hovered else {
            return Some(cmd); // klavyeyle seçildi
        };
        Some(match zone(rect.right - at.x, size, zone_widths()) {
            Zone::Row => cmd,
            Zone::Pencil => Cmd::Rename(target.clone()),
            Zone::Cross => Cmd::Forget(target.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controller::SessionInfo;
    use crate::profile::InputKind;

    fn sample() -> (UiState, HashMap<Ipv4Addr, Health>) {
        let wifi = Ipv4Addr::new(192, 168, 1, 111);
        let state = UiState {
            status: Status::Streaming,
            active: Some(Target::Wifi(wifi)),
            devices: vec![
                DeviceEntry {
                    target: Target::Wifi(wifi),
                    name: Some("Oyun Tel".into()),
                },
                DeviceEntry {
                    target: Target::Usb("ADTSK41100".into()),
                    name: Some("Ana Tel".into()),
                },
            ],
            name: Some("Oyun Tel".into()),
            control: true,
            audio: true,
            session: Some(SessionInfo {
                codec: Some(Codec::Opus),
                buffer_ms: 20,
                input: Some(InputKind::Uhid),
                mouse: true,
            }),
        };
        let health = HashMap::from([(wifi, Health::new(Some(185), None))]);
        (state, health)
    }

    fn model<'a>(state: &'a UiState, health: &'a HashMap<Ipv4Addr, Health>) -> Model<'a> {
        Model {
            state,
            health,
            audio: true,
            keyboard_mouse: true,
            buffer: BufferMode::Auto,
            codec: CodecChoice::Auto,
            input: InputChoice::Auto,
            clipboard: true,
            mute: "none",
            focus: "Ctrl+Shift+Space",
            sensitivity: Sensitivity::Auto,
            auto_connect: true,
            autostart: false,
        }
    }

    #[test]
    fn layout_and_status() {
        let (state, health) = sample();
        let menu = build(&model(&state, &health));
        assert!(menu[0].label.ends_with(": Oyun Tel • UHID • Opus • 185 ms"));
        assert!(!menu[0].label.contains("192.168"));
        assert_eq!(menu[3].count, Some(2));
        assert_eq!(
            submenu_of(&menu, &Cmd::Codec(CodecChoice::Auto)),
            Some(5),
            "durum, uyarı, Cihazlar, Ses, Tampon, Codec"
        );
        assert_eq!(submenu_of(&menu, &Cmd::Refresh), Some(2));
        assert_eq!(submenu_of(&menu, &Cmd::Quit), None);
        assert_eq!(menu[0].dot, Some(Level::Bad));
        assert!(menu[1].label.starts_with('⚠') && menu[1].label.contains("185 ms"));
        assert_eq!(menu.last().and_then(|i| i.cmd.clone()), Some(Cmd::Quit));
        assert_eq!(menu[menu.len() - 2].cmd, Some(Cmd::Reset));

        let devices = &menu[3].children;
        assert!(devices[0].checked && devices[0].label.contains("192.168.1.111:5555"));
        assert!(devices[2]
            .label
            .starts_with("∞ [USB] Ana Tel (ADTSK41100)\t"));
        assert_eq!(devices[2].dot, None);
        assert!(devices[3].label.contains("USB • ∞"));
    }

    #[test]
    fn children_follow_toggles_and_usb_has_no_warning() {
        let (mut state, health) = sample();
        state.active = Some(Target::Usb("ADTSK41100".into()));
        let mut m = model(&state, &health);
        let full = build(&m).len();
        m.audio = false;
        m.keyboard_mouse = false;
        let menu = build(&m);
        assert_eq!(menu.len(), full - 7);
        assert!(menu.iter().all(|i| !i.label.starts_with('⚠')));
    }

    #[test]
    fn click_zones() {
        let widths = [12, 24, 10];
        assert_eq!(zone(20, 16, widths), Zone::Cross);
        assert_eq!(zone(55, 16, widths), Zone::Pencil);
        assert_eq!(zone(120, 16, widths), Zone::Row);
    }

    /// Gözle denetim: `cargo test --release menu_on_screen -- --ignored`.
    #[test]
    #[ignore = "ekran gerektirir"]
    fn menu_on_screen() {
        let (state, health) = sample();
        let watcher =
            crate::usb_watcher::UsbWatcher::new(std::sync::mpsc::channel().0).expect("pencere");
        let items = build(&model(&state, &health));
        let open = std::env::var("MENU_OPEN").ok().and_then(|v| v.parse().ok());
        let anchor = POINT { x: 150, y: 700 };
        println!("secim: {:?}", show(watcher.window(), &items, anchor, open));
    }
}
