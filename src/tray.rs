//! Tepsi simgesi (kod içinde çizilir), durum ipuçları ve sağ tık menüsü.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, KillTimer, SetTimer, SM_CXSMICON};

use crate::config::Config;
use crate::controller::{Status, UiState};
use crate::i18n::{self, t};
use crate::icon_art::{self, Equalizer, Heights, Paint, FULL};
use crate::jitter::BufferMode;
use crate::osd;
use crate::system;
use crate::usb_watcher::Waker;
use crate::wheel;

const FRAME_MS: u32 = 190;

pub enum Action {
    Toggle,
    ToggleMute,
    /// Fare tekerleği çentikleri (yukarı pozitif).
    Scroll(i32),
    Buffer(BufferMode),
    AutoConnect(bool),
    Autostart(bool),
    Quit,
}

/// Yalnızca yeşil ve sesi açık durumda var olan iş parçacığı zamanlayıcısı.
/// WM_TIMER ana ileti döngüsünü uyandırır; bırakıldığında (Drop) durur.
struct Animation {
    timer: usize,
    equalizer: Equalizer,
    last: Instant,
}

impl Animation {
    fn start() -> Option<Self> {
        // SAFETY: penceresiz zamanlayıcı; iletiler bu iş parçacığının kuyruğuna düşer.
        let timer = unsafe { SetTimer(None, 0, FRAME_MS, None) };
        (timer != 0).then(|| Self {
            timer,
            equalizer: Equalizer::default(),
            last: Instant::now(),
        })
    }
}

impl Drop for Animation {
    fn drop(&mut self) {
        // SAFETY: kimlik SetTimer'dan geldi, aynı iş parçacığında kapatılıyor.
        unsafe {
            let _ = KillTimer(None, self.timer);
        }
    }
}

pub struct Tray {
    icon: TrayIcon,
    state: UiState,
    volume: u8,
    /// Bu üzerine gelişte ses değiştirildi: Windows ipucu gizli, bilgi OSD'de.
    adjusted: bool,
    ip: MenuItem,
    buffers: [CheckMenuItem; 3],
    auto_connect: CheckMenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    clicks: Receiver<TrayIconEvent>,
    menu_events: Receiver<MenuEvent>,
    animation: Option<Animation>,
}

fn buffer_modes() -> [(BufferMode, &'static str); 3] {
    [
        (
            BufferMode::Auto,
            t("Orijinal (Otomatik)", "Original (Automatic)"),
        ),
        (BufferMode::Low, t("Düşük (20ms)", "Low (20ms)")),
        (BufferMode::Balanced, t("Dengeli (35ms)", "Balanced (35ms)")),
    ]
}

impl Tray {
    pub fn new(cfg: &Config, waker: Waker) -> Result<Self> {
        // Olay geldiğinde ana döngü mutlaka uyansın diye kanal + uyandırma.
        let (click_tx, clicks) = mpsc::channel();
        TrayIconEvent::set_event_handler(Some(move |e| {
            // Tekerlek kancası yalnızca imleç simgenin üzerindeyken yaşar.
            match e {
                TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => {
                    let (x, y) = (rect.position.x as i32, rect.position.y as i32);
                    let (w, h) = (rect.size.width as i32, rect.size.height as i32);
                    wheel::arm((x, y, x + w, y + h), waker);
                }
                TrayIconEvent::Leave { .. } => wheel::disarm(),
                TrayIconEvent::Click { .. } => {
                    let _ = click_tx.send(e);
                    waker.wake();
                }
                _ => {}
            }
        }));
        let (menu_tx, menu_events) = mpsc::channel();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
            let _ = menu_tx.send(e);
            waker.wake();
        })));

        let ip = MenuItem::new(ip_label(cfg.ip.map(|i| i.to_string())), false, None);
        let buffers = buffer_modes()
            .map(|(mode, label)| CheckMenuItem::new(label, true, mode == cfg.buffer, None));
        let buffer_menu = Submenu::new(t("Ses Tamponu (Buffer)", "Audio Buffer"), true);
        for item in &buffers {
            buffer_menu.append(item)?;
        }
        let auto_connect = CheckMenuItem::new(
            t("Otomatik Bağlan", "Connect Automatically"),
            true,
            cfg.auto_connect,
            None,
        );
        let autostart = CheckMenuItem::new(
            t("Windows Başlangıcında Çalıştır", "Run at Windows Startup"),
            true,
            system::autostart_enabled(),
            None,
        );
        let quit = MenuItem::new(t("Çıkış", "Exit"), true, None);

        let menu = Menu::new();
        menu.append(&ip)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&buffer_menu)?;
        menu.append(&auto_connect)?;
        menu.append(&autostart)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit)?;

        let state = UiState {
            status: Status::Off,
            ip: cfg.ip,
            name: cfg.device_name.clone(),
        };
        let icon = TrayIconBuilder::new()
            .with_icon(draw(Paint::Solid(color(state.status)), &FULL)?)
            .with_tooltip(tooltip(&state, cfg.volume))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Self {
            icon,
            state,
            volume: cfg.volume,
            adjusted: false,
            ip,
            buffers,
            auto_connect,
            autostart,
            quit,
            clicks,
            menu_events,
            animation: None,
        })
    }

    pub fn apply(&mut self, state: UiState) {
        self.ip.set_text(ip_label(state.ip.map(|i| i.to_string())));
        self.state = state;
        self.refresh();
    }

    /// Orta tık ve tekerlek: geri bildirim yalnızca koyu OSD kutusunda.
    pub fn set_volume(&mut self, volume: u8) {
        let mute_changed = (self.volume == 0) != (volume == 0);
        self.volume = volume;
        self.adjusted = true;
        // Önce standart ipucunu boşalt, sonra kutuyu onun üstüne aç.
        if mute_changed {
            self.refresh();
        } else {
            self.update_tooltip();
        }
        osd::show(&osd_text(&self.state, volume));
    }

    /// Ses ayarlanırken ipucu boştur (Windows baloncuk göstermez); imleç
    /// simgeden ayrılınca güncel metin geri yazılır.
    fn update_tooltip(&self) {
        let text = (!self.adjusted).then(|| tooltip(&self.state, self.volume));
        let _ = self.icon.set_tooltip(text);
    }

    /// İpucunu, sabit simgeyi ve animasyon zamanlayıcısını duruma göre ayarlar.
    fn refresh(&mut self) {
        self.update_tooltip();
        let live = self.state.status == Status::Streaming && self.volume > 0;
        if !live {
            self.animation = None;
        } else if self.animation.is_some() {
            return; // oynuyor: simgeyi ezme
        }
        self.show(Paint::Solid(color(self.state.status)), &FULL);
        if live {
            self.animation = Animation::start();
        }
    }

    fn show(&self, paint: Paint, heights: &Heights) {
        if let Ok(icon) = draw(paint, heights) {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    /// Ana döngü her iletide çağırır; süre dolmadıysa hiçbir şey yapmaz.
    /// Görüntü değişmiyorsa (ör. sessizlik) simgeye hiç dokunulmaz.
    pub fn animate(&mut self, level: impl FnOnce() -> u8) {
        let Some(animation) = self.animation.as_mut() else {
            return;
        };
        // WM_TIMER ~15 ms oynayabilir: eşiği biraz altta tut.
        if animation.last.elapsed() < Duration::from_millis(u64::from(FRAME_MS) - 20) {
            return;
        }
        animation.last = Instant::now();
        match animation.equalizer.push(level()) {
            Some(Some(heights)) => self.show(Paint::Rainbow, &heights),
            Some(None) => self.show(Paint::Solid(color(Status::Streaming)), &FULL),
            None => {}
        }
    }

    pub fn set_buffer(&self, selected: BufferMode) {
        for (item, (mode, _)) in self.buffers.iter().zip(buffer_modes()) {
            item.set_checked(mode == selected);
        }
    }

    pub fn set_autostart(&self, on: bool) {
        self.autostart.set_checked(on);
    }

    pub fn poll_actions(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let steps = wheel::take_steps();
        if steps != 0 {
            actions.push(Action::Scroll(steps));
        }
        if wheel::take_hover_ended() && self.adjusted {
            self.adjusted = false;
            self.update_tooltip();
        }
        while let Ok(event) = self.clicks.try_recv() {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                match button {
                    MouseButton::Left => {
                        // Aç/kapa sonrası durum ipucu yeniden görünsün.
                        self.adjusted = false;
                        self.update_tooltip();
                        actions.push(Action::Toggle);
                    }
                    MouseButton::Middle => actions.push(Action::ToggleMute),
                    MouseButton::Right => {}
                }
            }
        }
        while let Ok(event) = self.menu_events.try_recv() {
            let id = event.id();
            if id == self.quit.id() {
                actions.push(Action::Quit);
            } else if id == self.auto_connect.id() {
                actions.push(Action::AutoConnect(self.auto_connect.is_checked()));
            } else if id == self.autostart.id() {
                actions.push(Action::Autostart(self.autostart.is_checked()));
            } else if let Some(i) = self.buffers.iter().position(|b| id == b.id()) {
                actions.push(Action::Buffer(buffer_modes()[i].0));
            }
        }
        actions
    }
}

fn ip_label(ip: Option<String>) -> String {
    match ip {
        Some(ip) => format!("{}: {ip}", t("Cihaz IP", "Device IP")),
        None => t("Cihaz: tanıtılmadı", "Device: not paired").into(),
    }
}

fn color(status: Status) -> [u8; 3] {
    match status {
        Status::Off => [0xFF, 0x3B, 0x30],
        Status::Ready => [0x0A, 0x84, 0xFF],
        Status::Connecting => [0xFF, 0x9F, 0x0A],
        Status::Streaming => [0x00, 0xE6, 0x76],
    }
}

/// Üzerine gelince görünen standart Windows ipucu.
fn tooltip(state: &UiState, volume: u8) -> String {
    let base = status_text(state);
    if state.status != Status::Streaming || volume == 100 {
        base
    } else if volume == 0 {
        format!("{base} — {} ({})", t("Sessiz", "Muted"), i18n::percent(0))
    } else {
        format!("{base} — {} {}", t("Ses", "Volume"), i18n::percent(volume))
    }
}

/// "<CİHAZ_ADI> bağlandı — Ses %0 (Sessiz)"
fn osd_text(state: &UiState, volume: u8) -> String {
    let mut text = format!(
        "{} — {} {}",
        status_text(state),
        t("Ses", "Volume"),
        i18n::percent(volume)
    );
    if volume == 0 {
        text = format!("{text} ({})", t("Sessiz", "Muted"));
    }
    text
}

fn status_text(state: &UiState) -> String {
    match state.status {
        Status::Off => t(
            "WaveTray: Cihaz bekleniyor (USB takın)",
            "WaveTray: Waiting for device (plug in USB)",
        )
        .into(),
        Status::Ready => t("bağlanmak için tıkla", "click to connect").into(),
        Status::Connecting => t("bağlanıyor..", "connecting..").into(),
        Status::Streaming => {
            let name = state
                .name
                .clone()
                .or_else(|| state.ip.map(|ip| ip.to_string()))
                .unwrap_or_default();
            format!("{name} {}", t("bağlandı", "connected"))
        }
    }
}

/// Sistemin gerçek tepsi simgesi boyutunda çizer (%100'de 16, %200'de 32 px);
/// Windows yeniden ölçeklemediği için 1 piksellik çubuklar bulanmaz.
fn draw(paint: Paint, heights: &Heights) -> Result<Icon> {
    // SAFETY: yalnızca bir sistem ölçüsü okunur.
    let metric = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let size = u32::try_from(metric).unwrap_or(32).clamp(16, 48);
    Ok(Icon::from_rgba(
        icon_art::render(size, paint, heights),
        size,
        size,
    )?)
}
