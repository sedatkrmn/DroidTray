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
use crate::jitter::BufferMode;
use crate::system;

const CONNECT_WINDOW: Duration = Duration::from_secs(15);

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
    Toggle,
    UsbChanged,
    SaveConfig,
    AudioEnded { session: u64, reason: String },
    Quit,
}

/// Arayüz, denetleyici ve ses iş parçacıklarının ortak bayrakları.
pub struct Shared {
    cancel: AtomicBool,
    connecting: AtomicBool,
    buffer: AtomicU8,
    /// Son okumadan bu yana çalınan sesin en yüksek seviyesi (kilitsiz).
    level: AtomicU8,
}

impl Shared {
    pub fn new(buffer: BufferMode) -> Self {
        Self {
            cancel: AtomicBool::new(false),
            connecting: AtomicBool::new(false),
            buffer: AtomicU8::new(buffer as u8),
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
            1 => BufferMode::Low,
            2 => BufferMode::Balanced,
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
}

impl Controller {
    fn run(&mut self, events: &Receiver<Event>) {
        loop {
            let event = match events.recv_timeout(Duration::from_secs(2)) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => {
                    // Onay verilmesi WM_DEVICECHANGE üretmez; bu yüzden yoklanır.
                    if self.unauthorized_until.is_some_and(|t| Instant::now() < t) {
                        self.scan_usb();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            match event {
                Event::Toggle => {
                    if self.active.is_some() {
                        self.stop();
                        self.publish_idle();
                    } else {
                        self.start();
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
                    self.scan_usb();
                    for e in pending {
                        let _ = self.events.send(e);
                    }
                }
                Event::SaveConfig => self.save(),
                Event::AudioEnded { session, reason } => {
                    // Eski oturumdan gelen gecikmiş bildirimleri yok say.
                    if self.active.as_ref().is_some_and(|a| a.id == session) {
                        system::log(&format!("akış koptu: {reason}"));
                        self.stop();
                        self.publish_idle();
                        system::notify(
                            "Ses bağlantısı koptu",
                            "Yeniden bağlanmak için simgeye tıklayın.",
                        );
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
        if let Err(e) = self.cfg.save() {
            system::log(&format!("ayarlar yazılamadı: {e}"));
        }
    }

    fn scan_usb(&mut self) {
        let devices = match self.adb.devices() {
            Ok(d) => d,
            Err(e) => return system::log(&format!("{e:#}")),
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
                        "Onay gerekiyor",
                        "Telefonda USB hata ayıklamaya izin verin.",
                    );
                } else if self.unauthorized_until.is_some_and(|t| Instant::now() >= t) {
                    self.publish_idle();
                }
            } else {
                // Kablo çekildi: hata yok, hazır durumda kal.
                self.unauthorized_until = None;
                self.announced = None;
                if self.active.is_none() {
                    self.publish_idle();
                }
            }
            return;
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
                        system::notify("Cihaz Hazır!", "USB kablosunu çekebilirsiniz.");
                    }
                }
                self.announced = Some(device);
            }
            Err(e) => {
                system::log(&format!("kablosuz hazırlık: {e:#}"));
                if !streaming {
                    self.publish_idle();
                    system::notify("Cihaz hazırlanamadı", &format!("{e:#}"));
                }
            }
        }
    }

    fn start(&mut self) {
        let Some(ip) = self.cfg.ip else {
            system::notify("Cihaz tanıtılmadı", "Telefonu bir kez USB ile bağlayın.");
            return;
        };
        self.stop(); // önce eski oturumu temizle

        self.shared.cancel.store(false, Ordering::SeqCst);
        self.shared.connecting.store(true, Ordering::SeqCst);
        self.set(Status::Connecting);
        let result = self.try_start(ip);
        self.shared.connecting.store(false, Ordering::SeqCst);

        match result {
            Ok(()) => self.set(Status::Streaming),
            Err(e) => {
                self.publish_idle();
                if !self.shared.cancel.load(Ordering::SeqCst) {
                    system::log(&format!("bağlanılamadı: {e:#}"));
                    system::notify("Bağlanılamadı", &format!("{e:#}"));
                }
            }
        }
    }

    fn try_start(&mut self, ip: Ipv4Addr) -> Result<()> {
        // USB hata ayıklama elle açılana kadar 15 sn sessizce yokla.
        let deadline = Instant::now() + CONNECT_WINDOW;
        let serial = loop {
            ensure!(!self.shared.cancel.load(Ordering::SeqCst), "iptal edildi");
            match self.adb.connect(ip) {
                Ok(serial) => break serial,
                Err(e) if Instant::now() >= deadline => {
                    return Err(anyhow!(
                        "{ip} adresine ulaşılamadı. USB hata ayıklamayı açın ({e})"
                    ));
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
            Ok(audio) => {
                self.active = Some(Active { id, audio, server });
                Ok(())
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
    }
}
