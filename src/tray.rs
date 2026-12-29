//! Tepsi simgesi (kod içinde çizilir), animasyon ve bilgi kutusu.
//! Sağ tık menüsü `menu` modülündedir.

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, KillTimer, SetTimer, SM_CXSMICON};

use crate::config::{Config, Target};
use crate::controller::{Status, UiState};
use crate::i18n::{self, t};
use crate::icon_art::{self, Equalizer, Heights, Paint, FULL};
use crate::menu;
use crate::osd;
use crate::ping::Monitor;
use crate::usb_watcher::Waker;
use crate::wheel;

const FRAME_MS: u32 = 190;

pub enum Action {
    Toggle,
    ToggleMute,
    /// Fare tekerleği çentikleri (yukarı pozitif).
    Scroll(i32),
    /// Sağ tık: menüyü aç.
    Menu,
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
    monitor: Arc<Monitor>,
    clicks: Receiver<TrayIconEvent>,
    animation: Option<Animation>,
}

impl Tray {
    pub fn new(cfg: &Config, waker: Waker, monitor: Arc<Monitor>) -> Result<Self> {
        // Olay geldiğinde ana döngü mutlaka uyansın diye kanal + uyandırma.
        let (click_tx, clicks) = mpsc::channel();
        TrayIconEvent::set_event_handler(Some(move |e| {
            // Tekerlek kancası yalnızca imleç simgenin üzerindeyken yaşar.
            match e {
                TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => {
                    let (x, y) = (rect.position.x as i32, rect.position.y as i32);
                    let (w, h) = (rect.size.width as i32, rect.size.height as i32);
                    wheel::arm((x, y, x + w, y + h), waker);
                    // Kutu zaten açıkken her harekette döngüyü uyandırma.
                    if !osd::visible() && !osd::blocked() {
                        let _ = click_tx.send(e);
                        waker.wake();
                    }
                }
                TrayIconEvent::Leave { .. } => {
                    wheel::disarm();
                    osd::hide();
                }
                TrayIconEvent::Click {
                    button,
                    button_state,
                    ..
                } => {
                    // Menüden önce bilgi kutusunu kapat.
                    if button == MouseButton::Right {
                        osd::block();
                    }
                    if button_state == MouseButtonState::Up {
                        let _ = click_tx.send(e);
                        waker.wake();
                    }
                }
                _ => {}
            }
        }));

        let state = UiState {
            status: Status::Off,
            active: cfg.target(),
            devices: Vec::new(),
            name: None,
            control: false,
            audio: cfg.audio_stream,
            session: None,
        };
        let icon = TrayIconBuilder::new()
            .with_icon(draw(Paint::Solid(color(state.status)), &FULL)?)
            .build()?;
        Ok(Self {
            icon,
            state,
            volume: cfg.volume,
            monitor,
            clicks,
            animation: None,
        })
    }

    /// Denetleyicinin son bildirdiği durum.
    pub fn state(&self) -> &UiState {
        &self.state
    }

    /// Oturum yeniden kurulacak: denetleyici bildirene dek "bağlanıyor".
    pub fn mark_restarting(&mut self) {
        if self.state.status == Status::Streaming {
            self.state.status = Status::Connecting;
            self.state.session = None;
            self.refresh();
        }
    }

    /// Silinen cihazı denetleyiciyi beklemeden listeden çıkarır.
    pub fn forget(&mut self, target: &Target) {
        self.state.devices.retain(|d| d.target != *target);
        if self.state.active.as_ref() == Some(target) {
            (self.state.active, self.state.name, self.state.session) = (None, None, None);
            self.state.status = Status::Off;
            self.refresh();
        }
    }

    pub fn apply(&mut self, state: UiState) {
        self.state = state;
        self.refresh();
        self.refresh_osd();
    }

    /// Kutu açıksa (ör. sol tıkla bağlanırken, ping değişince) metni yenile.
    pub fn refresh_osd(&self) {
        if osd::visible() {
            self.show_osd(self.state.status == Status::Streaming);
        }
    }

    /// Ses Aktarımı açıldı/kapandı: oturum yeniden kurulana dek de doğru görünsün.
    pub fn set_audio(&mut self, on: bool) {
        self.state.audio = on;
        self.refresh();
    }

    /// Kısayolla susturma: simge güncellenir, kutu gösterilmez.
    pub fn sync_volume(&mut self, volume: u8) {
        let mute_changed = (self.volume == 0) != (volume == 0);
        self.volume = volume;
        if mute_changed {
            self.refresh();
        }
    }

    /// Orta tık ve tekerlek: ortak bilgi kutusunu günceller.
    pub fn set_volume(&mut self, volume: u8) {
        self.sync_volume(volume);
        // Bağlı değilken de yeni yüzde görünsün.
        self.show_osd(true);
    }

    /// Üzerine gelme, orta tık ve tekerlek için tek gösterim yolu.
    fn show_osd(&self, with_volume: bool) {
        let mut text = if with_volume {
            volume_text(&self.state, self.volume)
        } else {
            status_text(&self.state)
        };
        if let Some(active) = &self.state.active {
            let health = match active {
                Target::Wifi(ip) => self.monitor.health().get(ip).copied(),
                Target::Usb(_) => None,
            };
            // USB'de bağlıyken; Wi-Fi'de ölçüm varsa.
            let usb = matches!(active, Target::Usb(_)) && self.state.status == Status::Streaming;
            if usb || health.is_some() {
                text = format!("{text} — {}", menu::detail(active, health));
            }
        }
        osd::show(&text);
    }

    /// Sabit simgeyi ve animasyon zamanlayıcısını duruma göre ayarlar.
    fn refresh(&mut self) {
        let live = self.state.status == Status::Streaming && self.state.audio && self.volume > 0;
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

    pub fn poll_actions(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let steps = wheel::take_steps();
        if steps != 0 {
            actions.push(Action::Scroll(steps));
        }
        while let Ok(event) = self.clicks.try_recv() {
            match event {
                TrayIconEvent::Enter { .. } | TrayIconEvent::Move { .. } if wheel::hovering() => {
                    self.show_osd(self.state.status == Status::Streaming);
                }
                TrayIconEvent::Click { button, .. } => actions.push(match button {
                    MouseButton::Left => Action::Toggle,
                    MouseButton::Middle => Action::ToggleMute,
                    MouseButton::Right => Action::Menu,
                }),
                _ => {}
            }
        }
        actions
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

/// "<CİHAZ_ADI> bağlandı — Ses %0 (Sessiz)"
fn volume_text(state: &UiState, volume: u8) -> String {
    if !state.audio {
        return format!(
            "{} — {}",
            status_text(state),
            t("Ses aktarımı kapalı", "Audio stream off")
        );
    }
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
            "DroidTray: Cihaz bekleniyor (USB takın)",
            "DroidTray: Waiting for device (plug in USB)",
        )
        .into(),
        Status::Ready => t("bağlanmak için tıkla", "click to connect").into(),
        Status::Connecting => t("bağlanıyor..", "connecting..").into(),
        Status::Streaming => {
            let name = state
                .name
                .clone()
                .or_else(|| state.active.as_ref().map(Target::key))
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
