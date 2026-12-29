//! DroidTray: Android sistem sesini ham PCM olarak Windows'a aktaran tepsi uygulaması.
#![windows_subsystem = "windows"]
// .exe adı bilerek "DroidTray".
#![allow(non_snake_case)]

mod adb_bridge;
mod audio_engine;
mod clipboard;
mod config;
mod control;
mod controller;
mod decode;
mod dialog;
mod health;
mod hid;
mod i18n;
mod icon_art;
mod input;
mod jitter;
mod keys;
mod menu;
mod mouse;
mod osd;
mod ping;
mod procs;
mod profile;
mod sdk;
mod system;
mod tray;
mod usb_watcher;
mod wheel;

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};

use config::Target;
use control::Msg;
use controller::{Event, Shared, Status, UiState};
use i18n::t;
use jitter::{BufferMode, CUSTOM_RANGE};
use keys::Shortcut;
use menu::Cmd;
use mouse::{parse_multiplier, Sensitivity};
use ping::Monitor;
use profile::InputChoice;
use usb_watcher::Waker;

/// Tekerleğin bir çentiği (yüzde).
const VOLUME_STEP: i32 = 5;
/// "Yenile" sonucu bu süreden geç gelirse menü kendiliğinden açılmaz.
const REFRESH_WAIT: Duration = Duration::from_secs(3);
/// Menü kapanırken sıraya giren sağ tık onu ikinci kez açmasın.
const REOPEN_GUARD: Duration = Duration::from_millis(250);
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Hangi kısayol ayarlanıyor.
#[derive(Clone, Copy)]
enum Binding {
    Focus,
    Mute,
}

fn main() {
    // İkinci kopya açılırsa sessizce çık (çift ses oluşmasın).
    let Some(instance) = system::SingleInstance::acquire() else {
        return;
    };

    match run() {
        Ok(false) => {}
        Ok(true) => {
            // Kilit bırakılmadan yeni kopya hemen kapanırdı.
            drop(instance);
            if let Err(e) = std::env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).spawn().map(drop))
            {
                system::log(&format!("yeniden başlatılamadı: {e}"));
            }
        }
        Err(e) => {
            system::log(&format!("ölümcül hata: {e:#}"));
            system::notify(
                i18n::t("DroidTray başlatılamadı", "DroidTray could not start"),
                &format!("{e:#}"),
            );
        }
    }
}

/// Menü ve tepsi eylemlerinin ortak bağlamı.
struct App {
    shared: Arc<Shared>,
    events: mpsc::Sender<Event>,
    monitor: Arc<Monitor>,
    tray: tray::Tray,
    waker: Waker,
    owner: HWND,
    /// Kaydı süren kısayol.
    recording: Binding,
    /// "Sıfırla ve Yeniden Başlat" onaylandı.
    restart: bool,
    ui: mpsc::Receiver<UiState>,
    menu_open: bool,
    menu_anchor: POINT,
    menu_closed: Option<Instant>,
    /// "Yenile" sonrası yeni liste gelince menü yeniden açılır.
    refreshing: Option<Instant>,
}

/// `true`: uygulama temiz biçimde yeniden başlatılmalı.
fn run() -> anyhow::Result<bool> {
    system::migrate_autostart();
    system::log(&format!("DroidTray {VERSION}"));
    let cfg = config::Config::load();
    // İlk açılışta (ve eski addan geçişte) config.json hemen oluşsun.
    if !config::Config::exists() {
        if let Err(e) = cfg.save() {
            system::log(&format!("ayarlar yazılamadı: {e}"));
        }
    }
    let shared = Arc::new(Shared::new(&cfg));
    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiState>();

    // Menü oluşturulmadan önce: koyu tema desteği.
    system::enable_dark_menus();

    // Gizli pencere: WM_DEVICECHANGE alır, menünün sahibidir ve döngüyü uyandırır.
    let watcher = usb_watcher::UsbWatcher::new(event_tx.clone())?;
    let waker = watcher.waker();

    let health_changed = Arc::new(AtomicBool::new(false));
    let monitor = {
        let changed = Arc::clone(&health_changed);
        Monitor::start(move || {
            changed.store(true, Ordering::Release);
            waker.wake();
        })?
    };

    let tray = tray::Tray::new(&cfg, waker, Arc::clone(&monitor))?;

    let worker = controller::spawn(
        cfg,
        Arc::clone(&shared),
        event_tx.clone(),
        event_rx,
        Arc::clone(&monitor),
        move |state| {
            let _ = ui_tx.send(state);
            waker.wake();
        },
    )?;

    // Telefondan gelen pano metni ana döngüde yazılır.
    shared.set_ui_waker(waker);
    let mut app = App {
        shared,
        events: event_tx,
        monitor,
        tray,
        waker,
        owner: watcher.window(),
        recording: Binding::Focus,
        restart: false,
        ui: ui_rx,
        menu_open: false,
        menu_anchor: POINT::default(),
        menu_closed: None,
        refreshing: None,
    };
    // Yalnızca ayarlar gerektiriyorsa klavye kancası kurulur.
    input::configure(&app.shared, waker);

    // Açılışta zaten takılı bir cihaz olabilir.
    let _ = app.events.send(Event::Startup);

    usb_watcher::run_message_loop(|| {
        let updated = app.apply_states();
        if updated
            && app
                .refreshing
                .take()
                .is_some_and(|at| at.elapsed() < REFRESH_WAIT)
            && !app.menu_loop(Some(Cmd::Refresh))
        {
            return false;
        }
        if health_changed.swap(false, Ordering::Acquire) {
            app.tray.refresh_osd();
        }
        app.notices();
        if let Some(text) = app.shared.take_clipboard() {
            clipboard::write(app.owner, &text);
        }
        app.tray.animate(|| app.shared.take_level());
        for action in app.tray.poll_actions() {
            if !app.action(action) {
                return false;
            }
        }
        if let Some(android) = input::sync() {
            wheel::disarm();
            if android {
                osd::flash(t(
                    "Odak: Android — dönmek için Ctrl+Alt+Esc",
                    "Focus: Android — press Ctrl+Alt+Esc to return",
                ));
            } else {
                osd::flash(t("Odak: Windows", "Focus: Windows"));
            }
        }
        true
    });

    input::disable();
    wheel::disarm();

    // Temiz kapanış: bağlanma yoklamasını iptal et, ses oturumunu ve adb'yi kapat.
    app.shared.cancel();
    if !app.restart {
        let _ = app.events.send(Event::Quit);
    }
    let _ = worker.join();
    Ok(app.restart)
}

impl App {
    fn save(&self) {
        let _ = self.events.send(Event::SaveConfig);
    }

    /// Elle yapılan codec/tampon/girdi/pano değişikliği: temizle ve yeniden kur.
    fn reconfigure(&mut self) {
        // Yeniden açılan menü eski oturumun bilgisini göstermesin.
        self.tray.mark_restarting();
        let _ = self.events.send(Event::Reconfigure);
    }

    /// Klavye kancasından gelen bildirimler.
    fn notices(&mut self) {
        for notice in input::take_notices() {
            match notice {
                input::Notice::Recorded(shortcut) => {
                    osd::unpin();
                    let text = shortcut.format();
                    if apply_shortcut(&self.shared, self.recording, &text) {
                        let label = match self.recording {
                            Binding::Focus => t("Kısayol", "Shortcut"),
                            Binding::Mute => t("Susturma Kısayolu", "Mute Shortcut"),
                        };
                        osd::flash(&format!("{label}: {text}"));
                        self.save();
                    }
                    input::configure(&self.shared, self.waker);
                }
                input::Notice::RecordCancelled => {
                    osd::unpin();
                    input::configure(&self.shared, self.waker);
                }
                input::Notice::Mute if self.shared.audio_stream() => {
                    let volume = self.shared.toggle_mute();
                    self.tray.sync_volume(volume);
                    if self.shared.osd_enabled {
                        osd::flash_center(if volume == 0 {
                            t("Ses Susturuldu", "Audio Muted")
                        } else {
                            t("Ses Açıldı", "Audio Unmuted")
                        });
                    }
                    self.save();
                }
                input::Notice::Mute => {}
                input::Notice::Paste => {
                    if let Some(text) = clipboard::read(self.owner) {
                        self.shared
                            .send_control(Msg::Raw(control::set_clipboard(&text, true)));
                    }
                }
            }
        }
    }

    fn action(&mut self, action: tray::Action) -> bool {
        match action {
            tray::Action::Toggle => self.shared.toggle(&self.events),
            // Ses kapalıyken ayar değişmez; kutu nedenini söyler.
            tray::Action::ToggleMute | tray::Action::Scroll(_) if !self.shared.audio_stream() => {
                self.tray.set_volume(self.shared.volume());
            }
            tray::Action::ToggleMute => {
                let volume = self.shared.toggle_mute();
                self.tray.set_volume(volume);
                self.save();
            }
            tray::Action::Scroll(steps) => {
                let volume = self.shared.step_volume(steps.saturating_mul(VOLUME_STEP));
                self.tray.set_volume(volume);
                self.save();
            }
            tray::Action::Menu => {
                let just_closed = self
                    .menu_closed
                    .is_some_and(|at| at.elapsed() < REOPEN_GUARD);
                if !just_closed {
                    return self.menu_loop(None);
                }
            }
        }
        true
    }

    /// Denetleyiciden gelen durumları uygular; en az biri geldiyse true.
    fn apply_states(&mut self) -> bool {
        let mut updated = false;
        while let Ok(state) = self.ui.try_recv() {
            input::set_connected(state.status == Status::Streaming && state.control);
            self.tray.apply(state);
            updated = true;
        }
        updated
    }

    /// Menüyü açar; ayar tıklamalarında aynı yerde yeniden açar. Açılışta ping
    /// ya da cihaz taraması yapılmaz, önbellekteki durum gösterilir.
    /// `previous`: genişletilecek alt menüyü belirleyen son komut.
    fn menu_loop(&mut self, mut previous: Option<Cmd>) -> bool {
        if self.menu_open {
            return true;
        }
        self.menu_open = true;
        wheel::disarm();
        osd::block();
        if previous.is_none() {
            self.menu_anchor = menu::cursor();
        }
        let mut running = true;
        loop {
            self.apply_states();
            let items = self.build_menu();
            let open = previous
                .as_ref()
                .and_then(|cmd| menu::submenu_of(&items, cmd));
            let Some(cmd) = menu::show(self.owner, &items, self.menu_anchor, open) else {
                break; // boş alana tıklama ya da Esc
            };
            previous = Some(cmd.clone());
            let keeps_open = cmd.keeps_open();
            let forgetting = matches!(cmd, Cmd::Forget(_));
            let count = self.tray.state().devices.len();
            if !self.command(cmd) {
                running = false;
                break;
            }
            // ✕ onaylandıysa Cihazlar açık kalır ve sayaç güncellenir.
            if forgetting && self.tray.state().devices.len() < count {
                previous = Some(Cmd::Refresh);
            } else if !keeps_open {
                break;
            }
        }
        self.menu_open = false;
        self.menu_closed = Some(Instant::now());
        osd::hide();
        // Modal döngü bu sırada gelen uyandırmaları tüketti.
        self.waker.wake();
        running
    }

    fn build_menu(&self) -> Vec<menu::Item> {
        let health = self.monitor.health();
        let mute = self.shared.mute_shortcut();
        let focus = self.shared.shortcut();
        menu::build(&menu::Model {
            state: self.tray.state(),
            health: &health,
            audio: self.shared.audio_stream(),
            keyboard_mouse: self.shared.keyboard_mouse(),
            buffer: self.shared.buffer(),
            codec: self.shared.codec(),
            input: self.shared.input(),
            clipboard: self.shared.clipboard_sync(),
            mute: &mute,
            focus: &focus,
            sensitivity: Sensitivity::from_key(&self.shared.sensitivity()),
            auto_connect: self.shared.auto_connect(),
            autostart: system::autostart_enabled(),
        })
    }

    /// `false`: uygulama kapanacak.
    fn command(&mut self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::ToggleAudio => {
                let on = !self.shared.audio_stream();
                self.shared.set_audio_stream(on);
                self.tray.set_audio(on);
                self.modes_changed(on);
            }
            Cmd::ToggleKm => {
                let on = !self.shared.keyboard_mouse();
                self.shared.set_keyboard_mouse(on);
                if !on {
                    osd::unpin();
                }
                self.modes_changed(on);
                let state = self.tray.state();
                input::set_connected(state.status == Status::Streaming && state.control);
            }
            Cmd::Buffer(mode) => self.set_buffer(mode),
            Cmd::CustomBuffer => {
                let initial = match self.shared.buffer() {
                    BufferMode::Custom(v) => v.to_string(),
                    _ => String::new(),
                };
                let parse = |text: &str| {
                    text.parse::<u16>()
                        .ok()
                        .filter(|v| CUSTOM_RANGE.contains(v))
                };
                let answer = self.prompt(
                    t("Ses Tamponu", "Audio Buffer"),
                    t("Süre (5 – 200 ms):", "Delay (5 – 200 ms):"),
                    &initial,
                    &|text| parse(text).is_some(),
                );
                if let Some(value) = answer.as_deref().and_then(parse) {
                    self.set_buffer(BufferMode::Custom(value));
                }
            }
            Cmd::Codec(choice) => {
                if choice != self.shared.codec() {
                    self.shared.set_codec(choice);
                    self.reconfigure();
                }
            }
            Cmd::Input(InputChoice::Aoa) => osd::flash(t(
                "AOA bu sürümde desteklenmiyor — Otomatik ya da UHID kullanın",
                "AOA is not supported in this version — use Auto or UHID",
            )),
            Cmd::Input(choice) => {
                if choice != self.shared.input() {
                    // Eski yolla basılı kalanlar oturum açıkken bırakılsın.
                    input::release();
                    self.shared.set_input(choice);
                    self.reconfigure();
                }
            }
            Cmd::Clipboard => {
                self.shared
                    .set_clipboard_sync(!self.shared.clipboard_sync());
                input::configure(&self.shared, self.waker);
                self.reconfigure();
            }
            Cmd::Mute(text) => self.set_shortcut(Binding::Mute, text),
            Cmd::Focus(text) => self.set_shortcut(Binding::Focus, text),
            Cmd::RecordMute => self.record(Binding::Mute),
            Cmd::RecordFocus => self.record(Binding::Focus),
            Cmd::Sensitivity(value) => {
                self.shared.set_sensitivity(&value.key());
                self.save();
            }
            Cmd::CustomSensitivity => {
                let initial = match Sensitivity::from_key(&self.shared.sensitivity()) {
                    Sensitivity::Custom(v) => format!("{v:.2}"),
                    _ => "1.00".into(),
                };
                let answer = self.prompt(
                    t("Fare Hassasiyeti", "Mouse Sensitivity"),
                    t("Çarpan (0.10 – 5.00):", "Multiplier (0.10 – 5.00):"),
                    &initial,
                    &|text| parse_multiplier(text).is_some(),
                );
                if let Some(value) = answer.as_deref().and_then(parse_multiplier) {
                    self.shared
                        .set_sensitivity(&Sensitivity::Custom(value).key());
                    self.save();
                }
            }
            Cmd::Select(target) => {
                self.shared.cancel(); // süren bağlanma denemesini bırak
                let _ = self.events.send(Event::Select(target));
            }
            Cmd::Rename(target) => {
                let current = self.device_name(&target);
                let answer = self.prompt(
                    t("Özel İsim", "Nickname"),
                    t(
                        "Cihazın adı (boş bırakılırsa model/seri no):",
                        "Device name (empty: model/serial):",
                    ),
                    &current,
                    &|_| true,
                );
                if let Some(name) = answer {
                    let _ = self.events.send(Event::Rename(target, name));
                }
            }
            Cmd::Forget(target) => {
                let name = self.device_name(&target);
                let label = if name.is_empty() { target.key() } else { name };
                let message = format!(
                    "{label}: {}",
                    t(
                        "cihaz listeden ve ayarlardan silinsin mi?",
                        "remove this device from the list and settings?"
                    )
                );
                if self.confirm(
                    t("Cihazı Sil", "Forget Device"),
                    &message,
                    t("Evet, Sil", "Yes, Remove"),
                ) {
                    // Sayaç ve liste hemen güncellensin.
                    self.tray.forget(&target);
                    let _ = self.events.send(Event::Forget(target));
                }
            }
            Cmd::AddIp => {
                let answer = self.prompt(
                    t("IP Ekle", "Add IP"),
                    t("Cihazın IP adresi:", "Device IP address:"),
                    "",
                    &|text| text.parse::<Ipv4Addr>().is_ok(),
                );
                if let Some(ip) = answer.and_then(|text| text.parse().ok()) {
                    self.shared.cancel();
                    let _ = self.events.send(Event::Select(Target::Wifi(ip)));
                }
            }
            // Kullanıcının istediği tek tarama; sonuç gelince menü geri açılır.
            Cmd::Refresh => {
                self.refreshing = Some(Instant::now());
                let _ = self.events.send(Event::Refresh);
            }
            Cmd::AutoConnect => {
                self.shared.set_auto_connect(!self.shared.auto_connect());
                self.save();
            }
            Cmd::Autostart => {
                if let Err(e) = system::set_autostart(!system::autostart_enabled()) {
                    system::log(&format!("başlangıç kaydı: {e:#}"));
                }
            }
            Cmd::Reset => {
                let confirmed = self.confirm(
                    t("Sıfırla ve Yeniden Başlat", "Reset and Restart"),
                    t(
                        "Tüm scrcpy.exe oturumları kapatılacak, ADB sunucusu sıfırlanacak, geçici önbellek temizlenecek ve DroidTray yeniden başlatılacak. Devam edilsin mi?",
                        "All scrcpy.exe sessions will be closed, the ADB server reset, the temporary cache cleared and DroidTray restarted. Continue?",
                    ),
                    t("Evet, Sıfırla", "Yes, Reset"),
                );
                if confirmed {
                    self.shared.cancel();
                    let _ = self.events.send(Event::Reset);
                    self.restart = true;
                    return false;
                }
            }
            Cmd::Quit => return false,
        }
        true
    }

    fn modes_changed(&mut self, enabled: bool) {
        input::configure(&self.shared, self.waker);
        if self.shared.any_mode() {
            self.tray.mark_restarting();
        }
        if !self.shared.any_mode() {
            self.shared.cancel(); // süren bağlanma denemesini de bırak
        }
        self.save();
        let _ = self.events.send(Event::ModesChanged { enabled });
    }

    fn set_buffer(&mut self, mode: BufferMode) {
        if mode != self.shared.buffer() {
            self.shared.set_buffer(mode);
            self.reconfigure();
        }
    }

    fn set_shortcut(&self, binding: Binding, text: &str) {
        if apply_shortcut(&self.shared, binding, text) {
            input::configure(&self.shared, self.waker);
            self.save();
        }
    }

    fn record(&mut self, binding: Binding) {
        self.recording = binding;
        wheel::disarm();
        input::start_recording();
        input::configure(&self.shared, self.waker);
        osd::pin(t(
            "Yeni kısayol tuşuna basın... (Esc: iptal)",
            "Press new shortcut key... (Esc: cancel)",
        ));
    }

    fn device_name(&self, target: &Target) -> String {
        self.tray
            .state()
            .devices
            .iter()
            .find(|d| d.target == *target)
            .and_then(|d| d.name.clone())
            .unwrap_or_default()
    }

    /// Giriş kutusu: açıkken kısayollar susar, kapanınca döngü uyandırılır
    /// (modal döngü bu sırada gelen uyandırmaları tüketir).
    fn prompt(
        &self,
        title: &str,
        label: &str,
        initial: &str,
        valid: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        wheel::disarm();
        input::set_suspended(true);
        let answer = dialog::ask(title, label, initial, valid);
        input::set_suspended(false);
        self.waker.wake();
        answer
    }

    fn confirm(&self, title: &str, message: &str, yes: &str) -> bool {
        wheel::disarm();
        input::set_suspended(true);
        let answer = dialog::confirm(title, message, yes);
        input::set_suspended(false);
        self.waker.wake();
        answer
    }
}

/// Kısayolu ayarlar; diğer kısayolla çakışıyorsa reddeder.
fn apply_shortcut(shared: &Shared, binding: Binding, text: &str) -> bool {
    let other = match binding {
        Binding::Focus => shared.mute_shortcut(),
        Binding::Mute => shared.shortcut(),
    };
    let new = Shortcut::parse(text);
    let clash = new.is_some() && new == Shortcut::parse(&other);
    if clash {
        osd::flash(match binding {
            Binding::Focus => t(
                "Bu tuş susturma kısayolunda kullanılıyor",
                "Already used by the mute shortcut",
            ),
            Binding::Mute => t(
                "Bu tuş odak kısayolunda kullanılıyor",
                "Already used by the focus shortcut",
            ),
        });
    } else {
        match binding {
            Binding::Focus => shared.set_shortcut(text),
            Binding::Mute => shared.set_mute_shortcut(text),
        }
    }
    !clash
}
