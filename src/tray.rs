//! Tepsi simgesi (kod içinde çizilir), durum ipuçları ve sağ tık menüsü.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use anyhow::Result;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::config::Config;
use crate::controller::{Status, UiState};
use crate::icon_art::{self, Equalizer};
use crate::jitter::BufferMode;
use crate::system;
use crate::usb_watcher::Waker;

const SIZE: u32 = 32;
const FRAME_MS: u32 = 200;
const MODES: [(BufferMode, &str); 3] = [
    (BufferMode::Auto, "Orijinal (Otomatik)"),
    (BufferMode::Low, "Düşük (20ms)"),
    (BufferMode::Balanced, "Dengeli (35ms)"),
];

pub enum Action {
    Toggle,
    Buffer(BufferMode),
    Autostart(bool),
    Quit,
}

/// Yalnızca yeşil durumda var olan iş parçacığı zamanlayıcısı. WM_TIMER ana
/// ileti döngüsünü uyandırır; bırakıldığında (Drop) zamanlayıcı durur.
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
    ip: MenuItem,
    buffers: [CheckMenuItem; 3],
    autostart: CheckMenuItem,
    quit: MenuItem,
    clicks: Receiver<TrayIconEvent>,
    menu_events: Receiver<MenuEvent>,
    animation: Option<Animation>,
}

impl Tray {
    pub fn new(cfg: &Config, waker: Waker) -> Result<Self> {
        // Olay geldiğinde ana döngü mutlaka uyansın diye kanal + uyandırma.
        let (click_tx, clicks) = mpsc::channel();
        TrayIconEvent::set_event_handler(Some(move |e| {
            let _ = click_tx.send(e);
            waker.wake();
        }));
        let (menu_tx, menu_events) = mpsc::channel();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
            let _ = menu_tx.send(e);
            waker.wake();
        })));

        let ip = MenuItem::new(ip_label(cfg.ip.map(|i| i.to_string())), false, None);
        let buffers =
            MODES.map(|(mode, label)| CheckMenuItem::new(label, true, mode == cfg.buffer, None));
        let submenu = Submenu::new("Ses Tamponu (Buffer)", true);
        for item in &buffers {
            submenu.append(item)?;
        }
        let autostart = CheckMenuItem::new(
            "Windows Başlangıcında Çalıştır",
            true,
            system::autostart_enabled(),
            None,
        );
        let quit = MenuItem::new("Çıkış", true, None);

        let menu = Menu::new();
        menu.append(&ip)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&submenu)?;
        menu.append(&autostart)?;
        menu.append(&PredefinedMenuItem::separator())?;
        menu.append(&quit)?;

        let initial = UiState {
            status: Status::Off,
            ip: cfg.ip,
            name: cfg.device_name.clone(),
        };
        let icon = TrayIconBuilder::new()
            .with_icon(draw(color(initial.status))?)
            .with_tooltip(tooltip(&initial))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Self {
            icon,
            ip,
            buffers,
            autostart,
            quit,
            clicks,
            menu_events,
            animation: None,
        })
    }

    pub fn apply(&mut self, state: &UiState) {
        if state.status == Status::Streaming {
            // Zaten oynuyorsa baştan başlatma (USB taraması durumu yineleyebilir).
            if self.animation.is_none() {
                self.animation = Animation::start();
                // Ses gelene kadar dinlenme konumu.
                self.show_bars(Equalizer::default().tops());
            }
        } else {
            self.animation = None;
            self.show_static(state.status);
        }
        let _ = self.icon.set_tooltip(Some(tooltip(state)));
        self.ip.set_text(ip_label(state.ip.map(|i| i.to_string())));
    }

    fn show_static(&self, status: Status) {
        if let Ok(icon) = draw(color(status)) {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    fn show_bars(&self, tops: [u32; 4]) {
        let rgba = icon_art::render_bars(SIZE, color(Status::Streaming), tops);
        if let Ok(icon) = Icon::from_rgba(rgba, SIZE, SIZE) {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    /// Ana döngü her iletide çağırır; süre dolmadıysa hiçbir şey yapmaz.
    /// `level` yalnızca yeni kare zamanı geldiğinde okunur. Çubuklar
    /// değişmiyorsa (ör. sessizlik) simgeye hiç dokunulmaz.
    pub fn animate(&mut self, level: impl FnOnce() -> u8) {
        let Some(animation) = self.animation.as_mut() else {
            return;
        };
        // WM_TIMER ~15 ms oynayabilir: eşiği biraz altta tut.
        if animation.last.elapsed() < Duration::from_millis(u64::from(FRAME_MS) - 20) {
            return;
        }
        animation.last = Instant::now();
        if let Some(tops) = animation.equalizer.push(level()) {
            self.show_bars(tops);
        }
    }

    pub fn set_buffer(&self, selected: BufferMode) {
        for (item, (mode, _)) in self.buffers.iter().zip(MODES) {
            item.set_checked(mode == selected);
        }
    }

    pub fn set_autostart(&self, on: bool) {
        self.autostart.set_checked(on);
    }

    pub fn poll_actions(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Ok(event) = self.clicks.try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                actions.push(Action::Toggle);
            }
        }
        while let Ok(event) = self.menu_events.try_recv() {
            if event.id() == self.quit.id() {
                actions.push(Action::Quit);
            } else if event.id() == self.autostart.id() {
                actions.push(Action::Autostart(self.autostart.is_checked()));
            } else if let Some(i) = self.buffers.iter().position(|b| event.id() == b.id()) {
                actions.push(Action::Buffer(MODES[i].0));
            }
        }
        actions
    }
}

fn ip_label(ip: Option<String>) -> String {
    ip.map_or_else(
        || "Cihaz: tanıtılmadı".into(),
        |ip| format!("Cihaz IP: {ip}"),
    )
}

fn color(status: Status) -> [u8; 3] {
    match status {
        Status::Off => [0xFF, 0x3B, 0x30],
        Status::Ready => [0x0A, 0x84, 0xFF],
        Status::Connecting => [0xFF, 0x9F, 0x0A],
        Status::Streaming => [0x30, 0xD1, 0x58],
    }
}

fn tooltip(state: &UiState) -> String {
    match state.status {
        Status::Off => "WaveTray: Cihaz bekleniyor (USB takın)".into(),
        Status::Ready => "bağlanmak için tıkla".into(),
        Status::Connecting => "bağlanıyor..".into(),
        Status::Streaming => {
            let name = state
                .name
                .clone()
                .or_else(|| state.ip.map(|ip| ip.to_string()))
                .unwrap_or_default();
            format!("{name} bağlandı")
        }
    }
}

fn draw(rgb: [u8; 3]) -> Result<Icon> {
    Ok(Icon::from_rgba(icon_art::render(SIZE, rgb), SIZE, SIZE)?)
}
