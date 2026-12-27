//! Durum makinesi: tüm yavaş işler (adb, bağlanma) bu iş parçacığında yapılır.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, ensure, Result};

use crate::adb_bridge::{Adb, ServerHandle};
use crate::audio_engine::{self, AudioSession};
use crate::config::Config;
use crate::i18n::{self, t};
use crate::jitter::BufferMode;
use crate::system;

const CONNECT_WINDOW: Duration = Duration::from_secs(15);
/// Kendiliğinden kopmada sessiz yeniden bağlanma.
const RETRIES: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Kırmızı
    Off,
    /// Turuncu
    Connecting,
    /// Mavi
    Ready,
    /// Yeşil
    Streaming,
}

#[derive(Clone, Debug)]
pub struct UiState {
    pub status: Status,
    pub ip: Option<Ipv4Addr>,
    pub name: Option<String>,
}

pub enum Event {
    /// Açılış: cihazı tara ve gerekiyorsa otomatik bağlan.
    Startup,
    Toggle,
    UsbChanged,
    SaveConfig,
    AudioEnded {
        session: u64,
        reason: String,
    },
    Quit,
}

/// Arayüz, denetleyici ve ses iş parçacıklarının ortak bayrakları.
pub struct Shared {
    cancel: AtomicBool,
    connecting: AtomicBool,
    auto_connect: AtomicBool,
    buffer: AtomicU8,
    /// Yüzde 0..=100.
    volume: AtomicU8,
    /// Susturmadan önceki seviye.
    last_volume: AtomicU8,
    /// Son okumadan bu yana çalınan sesin en yüksek seviyesi (kilitsiz).
    level: AtomicU8,
}

impl Shared {
    pub fn new(cfg: &Config) -> Self {
        Self {
            cancel: AtomicBool::new(false),
            connecting: AtomicBool::new(false),
            auto_connect: AtomicBool::new(cfg.auto_connect),
            buffer: AtomicU8::new(cfg.buffer as u8),
            volume: AtomicU8::new(cfg.volume),
            last_volume: AtomicU8::new(cfg.last_volume),
            level: AtomicU8::new(0),
        }
    }

    /// Bağlanırken ikinci tıklama iptal eder; aksi halde aç/kapa.
    pub fn toggle(&self, events: &Sender<Event>) {
        if self.connecting.load(Ordering::SeqCst) {
            self.cancel();
        } else {
            let _ = events.send(Event::Toggle);
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn volume(&self) -> u8 {
        self.volume.load(Ordering::Relaxed)
    }

    pub fn set_volume(&self, volume: u8) {
        self.volume.store(volume, Ordering::Relaxed);
        if volume > 0 {
            self.last_volume.store(volume, Ordering::Relaxed);
        }
    }

    /// Sustur ya da önceki seviyeye dön; yeni seviyeyi döndürür.
    pub fn toggle_mute(&self) -> u8 {
        let next = if self.volume() > 0 {
            0
        } else {
            self.last_volume.load(Ordering::Relaxed).max(1)
        };
        self.set_volume(next);
        next
    }

    /// Tekerlek: yüzdeyi `delta` kadar değiştir (0..=100) ve döndür.
    pub fn step_volume(&self, delta: i32) -> u8 {
        let next = i32::from(self.volume()).saturating_add(delta).clamp(0, 100) as u8;
        self.set_volume(next);
        next
    }

    pub fn set_auto_connect(&self, on: bool) {
        self.auto_connect.store(on, Ordering::Relaxed);
    }

    fn auto_connect(&self) -> bool {
        self.auto_connect.load(Ordering::Relaxed)
    }

    /// Ses iş parçacığı çağırır.
    pub fn report_level(&self, level: u8) {
        self.level.fetch_max(level, Ordering::Relaxed);
    }

    /// Arayüz çağırır: seviyeyi alır ve sıfırlar.
    pub fn take_level(&self) -> u8 {
        self.level.swap(0, Ordering::Relaxed)
    }

    pub fn set_buffer(&self, mode: BufferMode) {
        self.buffer.store(mode as u8, Ordering::Relaxed);
    }

    pub fn buffer(&self) -> BufferMode {
        match self.buffer.load(Ordering::Relaxed) {
            1 => BufferMode::Ultra,
            2 => BufferMode::Low,
            3 => BufferMode::Balanced,
            4 => BufferMode::High,
            _ => BufferMode::Auto,
        }
    }
}

pub fn spawn(
    cfg: Config,
    shared: Arc<Shared>,
    events_tx: Sender<Event>,
    events_rx: Receiver<Event>,
    publish: impl Fn(UiState) + Send + 'static,
) -> Result<JoinHandle<()>> {
    let adb = Adb::new()?;
    let handle = thread::Builder::new()
        .name("controller".into())
        .spawn(move || {
            let mut c = Controller {
                adb,
                cfg,
                shared,
                events: events_tx,
                publish: Box::new(publish),
                active: None,
                session_id: 0,
                unauthorized_until: None,
                announced: None,
                user_initiated: false,
            };
            c.publish_idle();
            c.run(&events_rx);
        })?;
    Ok(handle)
}

struct Active {
    id: u64,
    audio: AudioSession,
    server: ServerHandle,
}

struct Controller {
    adb: Adb,
    cfg: Config,
    shared: Arc<Shared>,
    events: Sender<Event>,
    publish: Box<dyn Fn(UiState) + Send>,
    active: Option<Active>,
    session_id: u64,
    /// Telefondaki "USB hata ayıklamaya izin ver" onayı beklenirken yoklama süresi.
    unauthorized_until: Option<Instant>,
    /// USB'de takılıyken bildirimi verilmiş cihaz (tekrar bildirim çıkmasın).
    announced: Option<(String, Ipv4Addr)>,
    /// Kullanıcı bağlantıyı kendisi kapattı: yeniden bağlanma.
    user_initiated: bool,
}

impl Controller {
    fn run(&mut self, events: &Receiver<Event>) {
        loop {
            let event = match events.recv_timeout(Duration::from_secs(2)) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => {
                    // Onay verilmesi WM_DEVICECHANGE üretmez; bu yüzden yoklanır.
                    if self.unauthorized_until.is_some_and(|t| Instant::now() < t)
                        && self.scan_usb()
                    {
                        self.auto_start();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match event {
                Event::Startup => {
                    self.scan_usb();
                    self.auto_start();
                    // Açılış bitti: geçici belleği geri ver.
                    system::trim_memory();
                }
                Event::Toggle => {
                    if self.active.is_some() {
                        self.user_initiated = true;
                        self.stop();
                        self.publish_idle();
                    } else {
                        self.start(false);
                    }
                }
                Event::UsbChanged => {
                    // Windows tek takma için birçok olay üretir: durulmasını bekle.
                    thread::sleep(Duration::from_millis(1200));
                    let mut pending = Vec::new();
                    while let Ok(e) = events.try_recv() {
                        if !matches!(e, Event::UsbChanged) {
                            pending.push(e);
                        }
                    }
                    let unplugged = self.scan_usb();
                    for e in pending {
                        let _ = self.events.send(e);
                    }
                    if unplugged {
                        self.auto_start();
                    }
                }
                Event::SaveConfig => self.save(),
                Event::AudioEnded { session, reason } => {
                    // Eski oturumdan gelen gecikmiş bildirimleri yok say.
                    let current = self.active.as_ref().is_some_and(|a| a.id == session);
                    if current && !self.user_initiated {
                        system::log(&format!("akış koptu: {reason}"));
                        self.stop();
                        self.reconnect();
                    }
                }
                Event::Quit => break,
            }
        }
        self.stop();
        self.adb.shutdown();
    }

    fn set(&self, status: Status) {
        (self.publish)(UiState {
            status,
            ip: self.cfg.ip,
            name: self.cfg.device_name.clone(),
        });
    }

    /// Ses çalmıyorken: kayıtlı IP varsa Mavi, yoksa Kırmızı.
    fn publish_idle(&self) {
        self.set(if self.cfg.ip.is_some() {
            Status::Ready
        } else {
            Status::Off
        });
    }

    fn save(&mut self) {
        self.cfg.buffer = self.shared.buffer();
        self.cfg.volume = self.shared.volume();
        self.cfg.last_volume = self.shared.last_volume.load(Ordering::Relaxed);
        self.cfg.auto_connect = self.shared.auto_connect();
        if let Err(e) = self.cfg.save() {
            system::log(&format!("ayarlar yazılamadı: {e}"));
        }
    }

    /// USB cihazını tanıtır. Tanıtılmış cihazın kablosu çekildiyse true döner.
    fn scan_usb(&mut self) -> bool {
        let devices = match self.adb.devices() {
            Ok(d) => d,
            Err(e) => {
                system::log(&format!("{e:#}"));
                return false;
            }
        };
        let usb: Vec<_> = devices.into_iter().filter(|d| d.is_usb()).collect();

        // Birden çok cihaz varsa daha önce tanıtılanı seç.
        let Some(device) = usb
            .iter()
            .filter(|d| d.state == "device")
            .max_by_key(|d| Some(&d.serial) == self.cfg.serial.as_ref())
        else {
            if usb.iter().any(|d| d.state == "unauthorized") {
                if self.unauthorized_until.is_none() {
                    self.unauthorized_until = Some(Instant::now() + Duration::from_secs(60));
                    self.set(Status::Connecting);
                    system::notify(
                        t("Onay gerekiyor", "Approval needed"),
                        t(
                            "Telefonda USB hata ayıklamaya izin verin.",
                            "Allow USB debugging on your phone.",
                        ),
                    );
                } else if self.unauthorized_until.is_some_and(|t| Instant::now() >= t) {
                    self.publish_idle();
                }
                return false;
            }
            // Kablo çekildi: hata yok, hazır durumda kal.
            self.unauthorized_until = None;
            let unplugged = self.announced.take().is_some();
            if self.active.is_none() {
                self.publish_idle();
            }
            return unplugged;
        };
        self.unauthorized_until = None;

        let serial = device.serial.clone();
        let streaming = self.active.is_some();
        let known = self.announced.as_ref().is_some_and(|(s, _)| *s == serial);
        if !streaming && !known {
            self.set(Status::Connecting);
        }
        match self.adb.enable_wireless(&serial) {
            Ok(ip) => {
                let device = (serial.clone(), ip);
                let is_new = self.announced.as_ref() != Some(&device);
                // Ad alınamazsa: aynı cihazsa eskisi kalır, farklıysa IP gösterilir.
                let same_device = self.cfg.serial.as_deref() == Some(serial.as_str());
                let name = self.adb.device_name(&serial);
                if name.is_some() || !same_device {
                    self.cfg.device_name = name;
                }
                self.cfg.ip = Some(ip);
                self.cfg.serial = Some(serial);
                self.save();
                if streaming {
                    self.set(Status::Streaming);
                } else {
                    self.publish_idle();
                    if is_new {
                        system::notify(
                            t("Cihaz Hazır!", "Device Ready!"),
                            t(
                                "USB kablosunu çekebilirsiniz.",
                                "You can unplug the USB cable.",
                            ),
                        );
                    }
                }
                self.announced = Some(device);
            }
            Err(e) => {
                system::log(&format!("kablosuz hazırlık: {e:#}"));
                if !streaming {
                    self.publish_idle();
                    system::notify(
                        t("Cihaz hazırlanamadı", "Could not prepare device"),
                        &format!("{e:#}"),
                    );
                }
            }
        }
        false
    }

    fn auto_start(&mut self) {
        if self.shared.auto_connect() && self.active.is_none() && self.cfg.ip.is_some() {
            self.start(true);
        }
    }

    /// `quiet`: otomatik bağlanmada hata bildirimi gösterilmez.
    fn start(&mut self, quiet: bool) {
        let Some(ip) = self.cfg.ip else {
            system::notify(
                t("Cihaz tanıtılmadı", "No device paired"),
                t(
                    "Telefonu bir kez USB ile bağlayın.",
                    "Connect your phone by USB once.",
                ),
            );
            return;
        };
        self.stop(); // önce eski oturumu temizle

        self.begin_connecting();
        let result = self.try_start(ip, CONNECT_WINDOW);
        self.shared.connecting.store(false, Ordering::SeqCst);

        match result {
            Ok(()) => self.set(Status::Streaming),
            Err(e) => {
                self.user_initiated = self.shared.cancelled();
                self.publish_idle();
                if !self.shared.cancelled() {
                    system::log(&format!("bağlanılamadı: {e:#}"));
                    if !quiet {
                        system::notify(t("Bağlanılamadı", "Could not connect"), &format!("{e:#}"));
                    }
                }
            }
        }
    }

    fn begin_connecting(&mut self) {
        self.user_initiated = false;
        self.shared.cancel.store(false, Ordering::SeqCst);
        self.shared.connecting.store(true, Ordering::SeqCst);
        self.set(Status::Connecting);
    }

    /// En fazla 3 kez, 2 sn arayla. Sol tık yoklamayı iptal eder.
    fn reconnect(&mut self) {
        let Some(ip) = self.cfg.ip else {
            return self.publish_idle();
        };
        self.begin_connecting();
        let mut connected = false;
        for attempt in 1..=RETRIES {
            let wake = Instant::now() + RETRY_DELAY;
            while Instant::now() < wake && !self.shared.cancelled() {
                thread::sleep(Duration::from_millis(100));
            }
            if self.shared.cancelled() {
                break;
            }
            match self.try_start(ip, Duration::ZERO) {
                Ok(()) => {
                    connected = true;
                    break;
                }
                Err(e) => system::log(&format!("yeniden bağlanma {attempt}/{RETRIES}: {e:#}")),
            }
        }
        self.shared.connecting.store(false, Ordering::SeqCst);

        if connected {
            self.set(Status::Streaming);
            return;
        }
        self.publish_idle();
        if self.shared.cancelled() {
            self.user_initiated = true;
        } else {
            system::notify(
                t("Ses bağlantısı koptu", "Audio connection lost"),
                t(
                    "Yeniden bağlanmak için simgeye tıklayın.",
                    "Click the icon to reconnect.",
                ),
            );
        }
    }

    /// `window` boyunca yoklar; sıfırsa tek deneme yapar.
    fn try_start(&mut self, ip: Ipv4Addr, window: Duration) -> Result<()> {
        let cancelled = || t("iptal edildi", "cancelled");
        // USB hata ayıklama elle açılana kadar sessizce yokla.
        let deadline = Instant::now() + window;
        let serial = loop {
            ensure!(!self.shared.cancelled(), cancelled());
            match self.adb.connect(ip) {
                Ok(serial) => break serial,
                Err(e) if Instant::now() >= deadline => {
                    return Err(if i18n::turkish() {
                        anyhow!("{ip} adresine ulaşılamadı. USB hata ayıklamayı açın ({e})")
                    } else {
                        anyhow!("Cannot reach {ip}. Turn on USB debugging ({e})")
                    });
                }
                Err(_) => thread::sleep(Duration::from_millis(500)),
            }
        };

        // Eski ayarlardan gelindiyse adı kablosuz bağlantı üzerinden al.
        if self.cfg.device_name.is_none() {
            self.cfg.device_name = self.adb.device_name(&serial);
            if self.cfg.device_name.is_some() {
                self.save();
            }
        }

        let server = self.adb.start_server(&serial)?;
        self.session_id += 1;
        let id = self.session_id;
        let events = self.events.clone();

        let audio = audio_engine::handshake(server.addr, &self.shared.cancel).and_then(|socket| {
            AudioSession::start(socket, Arc::clone(&self.shared), move |reason| {
                let _ = events.send(Event::AudioEnded {
                    session: id,
                    reason,
                });
            })
        });
        match audio {
            // Tam bağlanırken iptal edildiyse oturumu açık bırakma.
            Ok(audio) if !self.shared.cancelled() => {
                self.active = Some(Active { id, audio, server });
                Ok(())
            }
            Ok(audio) => {
                drop(audio);
                self.adb.stop_server(server);
                Err(anyhow!(cancelled()))
            }
            Err(e) => {
                self.adb.stop_server(server);
                Err(e)
            }
        }
    }

    fn stop(&mut self) {
        if let Some(active) = self.active.take() {
            drop(active.audio); // soketi kapat, iş parçacıklarını bekle
            self.adb.stop_server(active.server);
        }
        self.shared.take_level();
    }
}
