//! Durum makinesi: tüm yavaş işler (adb, bağlanma) bu iş parçacığında yapılır.

use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, ensure, Result};

use crate::adb_bridge::{Adb, Device, ServerHandle, PORT};
use crate::audio_engine::{self, AudioSession};
use crate::config::{Config, Target};
use crate::control::{ControlSession, Motion, Msg};
use crate::decode::Codec;
use crate::i18n::{self, t};
use crate::jitter::BufferMode;
use crate::ping::{self, Monitor};
use crate::procs;
use crate::profile::{self, CodecChoice, InputChoice, InputKind, Link};
use crate::system;
use crate::usb_watcher::Waker;

const CONNECT_WINDOW: Duration = Duration::from_secs(15);
/// Kendiliğinden kopmada sessiz yeniden bağlanma.
const RETRIES: u32 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(2);
/// Boştayken cihaz listesi bu kadar 2 sn'lik turda bir taranır.
const SCAN_EVERY: u32 = 5;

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

/// Menüde listelenen cihaz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceEntry {
    pub target: Target,
    /// Takma ad ya da model; bilinmiyorsa None.
    pub name: Option<String>,
}

/// Akan oturumun özellikleri.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub codec: Option<Codec>,
    pub buffer_ms: u16,
    pub input: Option<InputKind>,
    /// UHID fare kullanılabiliyor.
    pub mouse: bool,
}

#[derive(Clone, Debug)]
pub struct UiState {
    pub status: Status,
    /// Etkin cihaz.
    pub active: Option<Target>,
    pub devices: Vec<DeviceEntry>,
    /// Etkin cihazın adı.
    pub name: Option<String>,
    /// Klavye/fare kanalı açık.
    pub control: bool,
    /// Ses akışı seçili.
    pub audio: bool,
    pub session: Option<SessionInfo>,
}

pub enum Event {
    /// Açılış: cihazı tara ve gerekiyorsa otomatik bağlan.
    Startup,
    Toggle,
    UsbChanged,
    /// Ses Aktarımı ya da Klavye & Fare değişti. `enabled`: biri açıldı.
    ModesChanged {
        enabled: bool,
    },
    SaveConfig,
    /// Codec, tampon, girdi ya da pano elle değiştirildi.
    Reconfigure,
    /// Menüden cihaz seçildi ya da adres eklendi.
    Select(Target),
    /// Takma ad; boş metin siler.
    Rename(Target, String),
    Forget(Target),
    /// Cihaz listesini yenile.
    Refresh,
    /// Her şeyi sıfırla ve döngüyü bitir (uygulama yeniden başlayacak).
    Reset,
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
    buffer: AtomicU16,
    /// Oturumda fiilen uygulanan tampon (otomatik profil, BT alt sınırı).
    effective_buffer: AtomicU16,
    codec: Mutex<CodecChoice>,
    input: Mutex<InputChoice>,
    clipboard_sync: AtomicBool,
    /// 0 yok, 1 UHID, 2 SDK.
    input_kind: AtomicU8,
    mouse_ok: AtomicBool,
    /// Yüzde 0..=100.
    volume: AtomicU8,
    /// Susturmadan önceki seviye.
    last_volume: AtomicU8,
    /// Son okumadan bu yana çalınan sesin en yüksek seviyesi (kilitsiz).
    level: AtomicU8,
    audio_stream: AtomicBool,
    keyboard_mouse: AtomicBool,
    shortcut: Mutex<String>,
    control: Mutex<Option<SyncSender<Msg>>>,
    motion: Arc<Motion>,
    mute_shortcut: Mutex<String>,
    sensitivity: Mutex<String>,
    pub osd_enabled: bool,
    /// Telefondan gelen, henüz Windows panosuna yazılmamış metin.
    clipboard: Mutex<Option<String>>,
    /// Telefon ekranı: genişlik << 16 | yükseklik; 0 = bilinmiyor.
    phone_screen: AtomicU32,
    ui_waker: OnceLock<Waker>,
}

impl Shared {
    pub fn new(cfg: &Config) -> Self {
        Self {
            cancel: AtomicBool::new(false),
            connecting: AtomicBool::new(false),
            auto_connect: AtomicBool::new(cfg.auto_connect),
            buffer: AtomicU16::new(cfg.buffer.code()),
            effective_buffer: AtomicU16::new(cfg.buffer.code()),
            codec: Mutex::new(CodecChoice::from_key(&cfg.codec)),
            input: Mutex::new(InputChoice::from_key(&cfg.input_mode)),
            clipboard_sync: AtomicBool::new(cfg.clipboard_sync),
            input_kind: AtomicU8::new(0),
            mouse_ok: AtomicBool::new(false),
            volume: AtomicU8::new(cfg.volume),
            last_volume: AtomicU8::new(cfg.last_volume),
            level: AtomicU8::new(0),
            audio_stream: AtomicBool::new(cfg.audio_stream),
            keyboard_mouse: AtomicBool::new(cfg.keyboard_mouse),
            shortcut: Mutex::new(cfg.shortcut.clone()),
            control: Mutex::new(None),
            motion: Arc::default(),
            mute_shortcut: Mutex::new(cfg.mute_shortcut.clone()),
            sensitivity: Mutex::new(cfg.mouse_sensitivity.clone()),
            osd_enabled: cfg.osd_enabled,
            clipboard: Mutex::new(None),
            phone_screen: AtomicU32::new(0),
            ui_waker: OnceLock::new(),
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

    pub fn auto_connect(&self) -> bool {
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

    pub fn audio_stream(&self) -> bool {
        self.audio_stream.load(Ordering::Relaxed)
    }

    pub fn set_audio_stream(&self, on: bool) {
        self.audio_stream.store(on, Ordering::Relaxed);
    }

    /// Ses ya da Klavye & Fare seçili: kurulacak bir oturum var.
    pub fn any_mode(&self) -> bool {
        self.audio_stream() || self.keyboard_mouse()
    }

    pub fn keyboard_mouse(&self) -> bool {
        self.keyboard_mouse.load(Ordering::Relaxed)
    }

    pub fn set_keyboard_mouse(&self, on: bool) {
        self.keyboard_mouse.store(on, Ordering::Relaxed);
    }

    pub fn shortcut(&self) -> String {
        lock(&self.shortcut).clone()
    }

    pub fn set_shortcut(&self, text: &str) {
        text.clone_into(&mut lock(&self.shortcut));
    }

    pub fn mute_shortcut(&self) -> String {
        lock(&self.mute_shortcut).clone()
    }

    pub fn set_mute_shortcut(&self, text: &str) {
        text.clone_into(&mut lock(&self.mute_shortcut));
    }

    pub fn sensitivity(&self) -> String {
        lock(&self.sensitivity).clone()
    }

    pub fn set_sensitivity(&self, text: &str) {
        text.clone_into(&mut lock(&self.sensitivity));
    }

    /// Klavye/fare kancaları çağırır: asla beklemez, kanal yoksa atılır.
    pub fn send_control(&self, message: Msg) {
        if let Some(sender) = lock(&self.control).as_ref() {
            let _ = sender.try_send(message);
        }
    }

    /// Fare hareketini biriktirir; yazıcı 200 Hz'i aşmadan gönderir.
    pub fn move_mouse(&self, dx: i32, dy: i32) {
        if self.motion.add(dx, dy) {
            let sent = lock(&self.control)
                .as_ref()
                .is_some_and(|s| s.try_send(Msg::Motion).is_ok());
            if !sent {
                self.motion.unpend();
            }
        }
    }

    /// Tuş/tekerlek olayından önce biriken hareket.
    pub fn take_motion(&self) -> (i32, i32) {
        self.motion.take()
    }

    pub fn set_ui_waker(&self, waker: Waker) {
        let _ = self.ui_waker.set(waker);
    }

    fn put_clipboard(&self, text: String) {
        *lock(&self.clipboard) = Some(text);
        if let Some(waker) = self.ui_waker.get() {
            waker.wake();
        }
    }

    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.clipboard).take()
    }

    pub fn phone_screen(&self) -> (u32, u32) {
        let packed = self.phone_screen.load(Ordering::Relaxed);
        (packed >> 16, packed & 0xFFFF)
    }

    fn set_phone_screen(&self, (w, h): (u32, u32)) {
        let packed = (w.min(0xFFFF) << 16) | h.min(0xFFFF);
        self.phone_screen.store(packed, Ordering::Relaxed);
    }

    pub fn set_buffer(&self, mode: BufferMode) {
        self.buffer.store(mode.code(), Ordering::Relaxed);
    }

    pub fn effective_buffer(&self) -> BufferMode {
        BufferMode::from_code(self.effective_buffer.load(Ordering::Relaxed))
    }

    fn set_effective_buffer(&self, mode: BufferMode) {
        self.effective_buffer.store(mode.code(), Ordering::Relaxed);
    }

    pub fn codec(&self) -> CodecChoice {
        *lock(&self.codec)
    }

    pub fn set_codec(&self, value: CodecChoice) {
        *lock(&self.codec) = value;
    }

    pub fn input(&self) -> InputChoice {
        *lock(&self.input)
    }

    pub fn set_input(&self, value: InputChoice) {
        *lock(&self.input) = value;
    }

    pub fn clipboard_sync(&self) -> bool {
        self.clipboard_sync.load(Ordering::Relaxed)
    }

    pub fn set_clipboard_sync(&self, on: bool) {
        self.clipboard_sync.store(on, Ordering::Relaxed);
    }

    /// Oturumun klavye yolu; None = klavye gönderilemiyor.
    pub fn input_kind(&self) -> Option<InputKind> {
        match self.input_kind.load(Ordering::Relaxed) {
            1 => Some(InputKind::Uhid),
            2 => Some(InputKind::Sdk),
            _ => None,
        }
    }

    pub fn mouse_ok(&self) -> bool {
        self.mouse_ok.load(Ordering::Relaxed)
    }

    fn set_input_kind(&self, kind: Option<InputKind>, mouse: bool) {
        let code = match kind {
            Some(InputKind::Uhid) => 1,
            Some(InputKind::Sdk) => 2,
            None => 0,
        };
        self.input_kind.store(code, Ordering::Relaxed);
        self.mouse_ok.store(mouse, Ordering::Relaxed);
    }

    pub fn buffer(&self) -> BufferMode {
        BufferMode::from_code(self.buffer.load(Ordering::Relaxed))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Durum satırında gösterilecek tampon süresi.
fn buffer_ms(mode: BufferMode) -> u16 {
    match mode {
        BufferMode::Auto => 30,
        BufferMode::Ultra => 10,
        BufferMode::Low => 20,
        BufferMode::Balanced => 35,
        BufferMode::Custom(v) | BufferMode::Adaptive(v) => v,
    }
}

/// adb seri adından cihaz; mDNS ve öykünücü kayıtları sayılmaz.
fn target_of(device: &Device) -> Option<Target> {
    if device.is_usb() {
        return Some(Target::Usb(device.serial.clone()));
    }
    let (ip, port) = device.serial.split_once(':')?;
    (port == PORT.to_string())
        .then(|| ip.parse().ok().map(Target::Wifi))
        .flatten()
}

pub fn spawn(
    cfg: Config,
    shared: Arc<Shared>,
    events_tx: Sender<Event>,
    events_rx: Receiver<Event>,
    monitor: Arc<Monitor>,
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
                seen: Vec::new(),
                online: Vec::new(),
                user_initiated: false,
                monitor,
                info: None,
                idle_ticks: 0,
            };
            c.publish_idle();
            c.run(&events_rx);
        })?;
    Ok(handle)
}

struct Active {
    id: u64,
    audio: Option<AudioSession>,
    server: ServerHandle,
    control: Option<ControlSession>,
}

type Streams = (
    Option<AudioSession>,
    Option<(ControlSession, SyncSender<Msg>)>,
);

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
    /// Takılıyken işlenmiş USB seri numaraları (yeniden hazırlanmasın).
    seen: Vec<String>,
    /// Son `adb devices` çıktısındaki kullanılabilir cihazlar.
    online: Vec<Target>,
    /// Kullanıcı bağlantıyı kendisi kapattı: yeniden bağlanma.
    user_initiated: bool,
    monitor: Arc<Monitor>,
    info: Option<SessionInfo>,
    idle_ticks: u32,
}

impl Controller {
    fn run(&mut self, events: &Receiver<Event>) {
        loop {
            let event = match events.recv_timeout(Duration::from_secs(2)) {
                Ok(e) => e,
                Err(RecvTimeoutError::Timeout) => {
                    // Onay verilmesi WM_DEVICECHANGE üretmez; bu yüzden yoklanır.
                    // Ses yokken kopmayı fark eden tek şey adb sürecinin bitmesi.
                    let lost = self
                        .active
                        .as_mut()
                        .is_some_and(|a| a.audio.is_none() && a.server.exited());
                    if lost && !self.user_initiated {
                        self.stop();
                        self.reconnect();
                    }
                    let waiting = self.unauthorized_until.is_some_and(|t| Instant::now() < t);
                    self.idle_ticks += 1;
                    let due = self.active.is_none() && self.idle_ticks >= SCAN_EVERY;
                    if waiting || due {
                        self.idle_ticks = 0;
                        if self.scan_usb() {
                            self.auto_start();
                        }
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
                    let changed = self.scan_usb();
                    for e in pending {
                        let _ = self.events.send(e);
                    }
                    if changed {
                        self.auto_start();
                    }
                }
                Event::SaveConfig => self.save(),
                Event::Select(target) => self.select(target),
                Event::Reconfigure => {
                    self.save();
                    if self.active.is_some() {
                        self.cleanup();
                        self.start(false);
                    } else {
                        self.publish_idle();
                    }
                }
                Event::Rename(target, name) => {
                    self.cfg.rename(&target, &name);
                    self.save();
                    self.publish_current();
                }
                Event::Forget(target) => {
                    if self.cfg.target().as_ref() == Some(&target) {
                        self.stop();
                    }
                    self.cfg.forget(&target);
                    if let Target::Wifi(ip) = target {
                        self.adb.disconnect(ip);
                    }
                    self.online.retain(|t| *t != target);
                    self.save();
                    self.publish_current();
                }
                Event::Reset => {
                    self.reset();
                    return;
                }
                Event::Refresh => {
                    let changed = self.scan_usb();
                    self.publish_current();
                    if changed {
                        self.auto_start();
                    }
                }
                Event::ModesChanged { enabled } => self.apply_modes(enabled),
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
        let serial = self.active.as_ref().map(|a| a.server.serial().to_owned());
        self.stop();
        if let Some(serial) = serial {
            self.adb.remove_remote_jar(&serial);
        }
        self.adb.shutdown();
    }

    /// Elle yapılan bir değişiklik ya da USB ↔ Wi-Fi geçişi öncesi: asılı
    /// scrcpy.exe süreçleri, eski oturum ve takılı kablosuz soket temizlenir.
    fn cleanup(&mut self) {
        procs::kill_scrcpy();
        self.stop();
        self.shared.set_effective_buffer(self.shared.buffer());
        self.shared.set_phone_screen((0, 0));
        self.shared.take_clipboard();
        if let Some(Target::Wifi(ip)) = self.cfg.target() {
            self.adb.disconnect(ip);
        }
    }

    /// "Sıfırla ve Yeniden Başlat": scrcpy, ADB sunucusu ve önbellek.
    fn reset(&mut self) {
        procs::kill_scrcpy();
        let serial = self.active.as_ref().map(|a| a.server.serial().to_owned());
        self.stop();
        if let Some(serial) = serial {
            self.adb.remove_remote_jar(&serial);
        }
        self.adb.restart_server();
        // Ayarlar ve takma adlar kalır; öğrenilen bilgiler silinir.
        self.cfg.models.clear();
        self.cfg.wireless.clear();
        self.cfg.history = self.cfg.ip.into_iter().collect();
        self.monitor.clear();
        self.save();
        system::clear_log();
    }

    fn set(&self, status: Status) {
        let active = self.cfg.target();
        // Bağlı cihazlar, geçmiş adresler ve etkin seçim.
        let mut targets: Vec<Target> = Vec::new();
        let history = self.cfg.history.iter().map(|&ip| Target::Wifi(ip));
        for target in self
            .online
            .iter()
            .cloned()
            .chain(active.iter().cloned())
            .chain(history)
        {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        // Liste sırası seçime göre oynamasın.
        targets.sort_by_key(Target::key);
        let wifi: Vec<Ipv4Addr> = targets
            .iter()
            .filter_map(|t| match t {
                Target::Wifi(ip) => Some(*ip),
                Target::Usb(_) => None,
            })
            .collect();
        let active_ip = match &active {
            Some(Target::Wifi(ip)) => Some(*ip),
            _ => None,
        };
        self.monitor.watch(wifi, active_ip);
        let devices = targets
            .into_iter()
            .map(|target| DeviceEntry {
                name: self.cfg.name_of(&target).map(str::to_owned),
                target,
            })
            .collect();
        (self.publish)(UiState {
            status,
            name: active
                .as_ref()
                .and_then(|t| self.cfg.name_of(t))
                .map(str::to_owned),
            active,
            devices,
            control: self.active.as_ref().is_some_and(|a| a.control.is_some()),
            audio: self.shared.audio_stream(),
            session: self.info,
        });
    }

    /// Ses çalmıyorken: seçili cihaz varsa Mavi, yoksa Kırmızı.
    fn publish_idle(&self) {
        self.set(if self.cfg.target().is_some() {
            Status::Ready
        } else {
            Status::Off
        });
    }

    fn publish_current(&self) {
        if self.active.is_some() {
            self.set(Status::Streaming);
        } else {
            self.publish_idle();
        }
    }

    fn save(&mut self) {
        self.cfg.buffer = self.shared.buffer();
        self.cfg.volume = self.shared.volume();
        self.cfg.last_volume = self.shared.last_volume.load(Ordering::Relaxed);
        self.cfg.auto_connect = self.shared.auto_connect();
        self.cfg.audio_stream = self.shared.audio_stream();
        self.cfg.keyboard_mouse = self.shared.keyboard_mouse();
        self.cfg.shortcut = self.shared.shortcut();
        self.cfg.mute_shortcut = self.shared.mute_shortcut();
        self.cfg.mouse_sensitivity = self.shared.sensitivity();
        self.cfg.codec = self.shared.codec().key().into();
        self.cfg.input_mode = self.shared.input().key().into();
        self.cfg.clipboard_sync = self.shared.clipboard_sync();
        if let Err(e) = self.cfg.save() {
            system::log(&format!("ayarlar yazılamadı: {e}"));
        }
    }

    /// Menüden seçim: eski bağlantıyı kapat, kaydet, gerekiyorsa bağlan.
    fn select(&mut self, target: Target) {
        if let Target::Wifi(ip) = target {
            self.cfg.remember(ip);
        }
        if self.cfg.target().as_ref() == Some(&target) && self.active.is_some() {
            self.publish_current();
            return;
        }
        self.cleanup();
        self.cfg.select(&target);
        if let Target::Wifi(ip) = target {
            self.adb.disconnect(ip); // yeni hedefte bayat soket kalmasın
        }
        self.save();
        if self.shared.auto_connect() && self.shared.any_mode() {
            self.start(false);
        } else {
            self.publish_idle();
        }
    }

    /// Cihazları tarar, yeni takılan USB cihazını hazırlar. Otomatik bağlanma
    /// denenmesi gerekiyorsa (yeni cihaz ya da kablo çekildi) true döner.
    fn scan_usb(&mut self) -> bool {
        let devices = match self.adb.devices() {
            Ok(d) => d,
            Err(e) => {
                system::log(&format!("{e:#}"));
                return false;
            }
        };
        self.online = devices
            .iter()
            .filter(|d| d.state == "device")
            .filter_map(target_of)
            .collect();
        self.read_models();
        let ready: Vec<String> = devices
            .iter()
            .filter(|d| d.is_usb() && d.state == "device")
            .map(|d| d.serial.clone())
            .collect();
        let lost: Vec<String> = self
            .seen
            .iter()
            .filter(|s| !ready.contains(s))
            .cloned()
            .collect();
        self.seen.retain(|s| ready.contains(s));

        // Etkin USB cihazının kablosu çekildi: aynı telefonun Wi-Fi adresine geç.
        let mut switched = false;
        if let Some(Target::Usb(serial)) = self.cfg.target() {
            if lost.contains(&serial) {
                if let Some(&ip) = self.cfg.wireless.get(&serial) {
                    let was_streaming = self.active.is_some();
                    self.cleanup();
                    self.cfg.select(&Target::Wifi(ip));
                    self.adb.disconnect(ip);
                    self.save();
                    // Otomatik Bağlan kapalı olsa da süren oturum taşınır.
                    if was_streaming {
                        self.start(true);
                    }
                    switched = true;
                }
            }
        }

        // Birden çok yeni cihaz varsa daha önce tanıtılanı seç.
        let new = ready
            .iter()
            .filter(|s| !self.seen.contains(s))
            .max_by_key(|s| Some(*s) == self.cfg.serial.as_ref())
            .cloned();
        if let Some(serial) = new {
            self.unauthorized_until = None;
            self.prepare(serial);
            return true;
        }

        if ready.is_empty()
            && devices
                .iter()
                .any(|d| d.is_usb() && d.state == "unauthorized")
        {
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
            return switched;
        }
        self.unauthorized_until = None;
        // Seçim yoksa bağlı ilk kablosuz cihazı benimse.
        let found = self
            .online
            .iter()
            .find(|t| matches!(t, Target::Wifi(_)))
            .cloned();
        let adopted = match found {
            Some(target) if self.cfg.target().is_none() => {
                self.cfg.select(&target);
                self.save();
                true
            }
            _ => false,
        };
        self.publish_current();
        switched || adopted || !lost.is_empty()
    }

    /// Henüz bilinmeyen cihazların model adlarını okur.
    fn read_models(&mut self) {
        let mut changed = false;
        for target in self.online.clone() {
            let key = target.key();
            if self.cfg.models.contains_key(&key) {
                continue;
            }
            let serial = match &target {
                Target::Wifi(ip) => format!("{ip}:{PORT}"),
                Target::Usb(serial) => serial.clone(),
            };
            if let Some(model) = self.adb.device_name(&serial) {
                self.cfg.models.insert(key, model);
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    /// Yeni takılan USB cihazı: kablosuz kullanım için de hazırlanır, ama kablo
    /// takılıyken en düşük gecikme için USB üzerinden bağlanılır.
    fn prepare(&mut self, serial: String) {
        let streaming = self.active.is_some();
        if !streaming {
            self.set(Status::Connecting);
        }
        let ip = match self.adb.enable_wireless(&serial) {
            Ok(ip) => {
                self.cfg.wireless.insert(serial.clone(), ip);
                self.cfg.remember(ip);
                if let Some(model) = self.cfg.models.get(&serial).cloned() {
                    self.cfg.models.entry(ip.to_string()).or_insert(model);
                }
                Some(ip)
            }
            Err(e) => {
                system::log(&format!("kablosuz hazırlık yapılamadı: {e:#}"));
                None
            }
        };
        self.seen.push(serial.clone());
        self.cfg.serial = Some(serial.clone());

        // Akış sürerken yalnızca aynı telefonun Wi-Fi oturumu USB'ye taşınır.
        let same_phone = matches!(
            (self.cfg.target(), ip),
            (Some(Target::Wifi(active)), Some(ip)) if active == ip
        );
        let usb = Target::Usb(serial);
        if !streaming || same_phone {
            if same_phone {
                self.cleanup();
            }
            self.cfg.select(&usb);
        }
        if !self.online.contains(&usb) {
            self.online.push(usb);
        }
        self.save();
        if streaming && same_phone {
            self.start(true);
        }
        self.publish_current();
        if ip.is_some() {
            system::notify(
                t("Cihaz Hazır!", "Device Ready!"),
                t(
                    "USB kablosunu istediğiniz zaman çekebilirsiniz.",
                    "You can unplug the USB cable at any time.",
                ),
            );
        }
    }

    fn apply_modes(&mut self, enabled: bool) {
        let audio = self.shared.audio_stream();
        let control = self.shared.keyboard_mouse();
        if !self.shared.any_mode() {
            self.stop();
            self.publish_idle();
            return;
        }
        let restart = match &self.active {
            Some(a) => a.audio.is_some() != audio || a.control.is_some() != control,
            None => enabled && self.cfg.target().is_some(),
        };
        if restart {
            self.start(false);
        } else if self.active.is_none() {
            self.publish_idle();
        }
    }

    fn auto_start(&mut self) {
        if self.shared.auto_connect()
            && self.shared.any_mode()
            && self.active.is_none()
            && self.cfg.target().is_some()
        {
            self.start(true);
        }
    }

    /// `quiet`: otomatik bağlanmada hata bildirimi gösterilmez.
    fn start(&mut self, quiet: bool) {
        let Some(target) = self.cfg.target() else {
            // Cihaz yok: balon göstermeden bekle.
            self.publish_idle();
            return;
        };
        self.stop(); // önce eski oturumu temizle
        if !self.shared.any_mode() {
            self.publish_idle();
            if !quiet {
                system::notify(
                    t("Bağlanılacak bir şey yok", "Nothing to connect"),
                    t(
                        "Menüden Ses Aktarımı ya da Klavye & Fare'yi açın.",
                        "Turn on Audio Stream or Keyboard & Mouse in the menu.",
                    ),
                );
            }
            return;
        }

        self.begin_connecting();
        let result = self.try_start(&target, CONNECT_WINDOW);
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
        let Some(target) = self.cfg.target() else {
            return self.publish_idle();
        };
        // Kablosu çekilen USB cihazını yoklamanın anlamı yok.
        if let Target::Usb(serial) = &target {
            if !self.usb_ready(serial) {
                return self.publish_idle();
            }
        }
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
            match self.try_start(&target, Duration::ZERO) {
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

    fn usb_ready(&mut self, serial: &str) -> bool {
        self.adb.devices().is_ok_and(|list| {
            list.iter()
                .any(|d| d.serial == serial && d.state == "device")
        })
    }

    /// Cihaza ulaşmayı bir kez dener; başarılıysa adb seri adını döndürür.
    fn reach(&mut self, target: &Target) -> Result<String> {
        match target {
            Target::Wifi(ip) => self.adb.connect(*ip),
            Target::Usb(serial) => {
                ensure!(self.usb_ready(serial), "USB: {serial}");
                Ok(serial.clone())
            }
        }
    }

    /// `window` boyunca yoklar; sıfırsa tek deneme yapar.
    fn try_start(&mut self, target: &Target, window: Duration) -> Result<()> {
        let cancelled = || t("iptal edildi", "cancelled");
        // USB hata ayıklama elle açılana kadar sessizce yokla.
        let deadline = Instant::now() + window;
        let serial = loop {
            ensure!(!self.shared.cancelled(), cancelled());
            match self.reach(target) {
                Ok(serial) => break serial,
                Err(e) if Instant::now() >= deadline => {
                    let name = match target {
                        Target::Wifi(ip) => ip.to_string(),
                        Target::Usb(serial) => serial.clone(),
                    };
                    return Err(if i18n::turkish() {
                        anyhow!("{name} cihazına ulaşılamadı. USB hata ayıklamayı açın ({e})")
                    } else {
                        anyhow!("Cannot reach {name}. Turn on USB debugging ({e})")
                    });
                }
                Err(_) => thread::sleep(Duration::from_millis(500)),
            }
        };

        if self.cfg.name_of(target).is_none() {
            if let Some(model) = self.adb.device_name(&serial) {
                self.cfg.models.insert(target.key(), model);
                self.save();
            }
        }

        let with_audio = self.shared.audio_stream();
        let with_control = self.shared.keyboard_mouse();
        ensure!(with_audio || with_control, cancelled());

        // Codec ve tampon: seçim + bağlantı türü + Bluetooth durumu.
        let link = match target {
            Target::Usb(_) => Link::Usb,
            Target::Wifi(ip) => Link::Wifi(
                self.monitor
                    .health()
                    .get(ip)
                    .and_then(|h| h.rtt)
                    .or_else(|| ping::probe(*ip)),
            ),
        };
        let bluetooth = with_audio && self.adb.bluetooth_active(&serial);
        let (mut codecs, buffer) =
            profile::resolve_audio(self.shared.codec(), self.shared.buffer(), link, bluetooth);
        self.shared.set_effective_buffer(buffer);
        if !with_audio {
            codecs = vec![Codec::Raw];
        }

        // Klavye yolu.
        let mut kind = None;
        let mut mouse = false;
        if with_control {
            mouse = self.adb.uhid_available(&serial);
            kind = profile::resolve_input(self.shared.input(), mouse);
            if kind.is_none() {
                system::notify(
                    t("Girdi modu kullanılamıyor", "Input mode unavailable"),
                    t(
                        "Bu cihazda UHID açılamadı. Girdi Modu'ndan Otomatik'i seçin.",
                        "UHID is not available on this device. Pick Automatic input mode.",
                    ),
                );
            }
        }
        self.shared.set_input_kind(kind, mouse);

        // Otomatik modda codec başlamazsa sıradaki (raw) denenir.
        let mut failure = anyhow!(cancelled());
        for codec in codecs {
            ensure!(!self.shared.cancelled(), cancelled());
            let audio = with_audio.then_some(codec);
            let server = self.adb.start_server(
                &serial,
                audio,
                with_control,
                self.shared.clipboard_sync(),
            )?;
            self.session_id += 1;
            let id = self.session_id;
            match self.open_streams(id, &server, audio, with_control) {
                // Tam bağlanırken iptal edildiyse oturumu açık bırakma.
                Ok((audio_session, control)) if !self.shared.cancelled() => {
                    let control = control.map(|(session, sender)| {
                        *lock(&self.shared.control) = Some(sender);
                        session
                    });
                    self.active = Some(Active {
                        id,
                        audio: audio_session,
                        server,
                        control,
                    });
                    self.info = Some(SessionInfo {
                        codec: audio,
                        buffer_ms: buffer_ms(buffer),
                        input: kind,
                        mouse,
                    });
                    if with_control {
                        let size = self.adb.screen_size(&serial).unwrap_or_default();
                        self.shared.set_phone_screen(size);
                    }
                    return Ok(());
                }
                Ok(streams) => {
                    drop(streams);
                    self.adb.stop_server(server);
                    return Err(anyhow!(cancelled()));
                }
                Err(e) => {
                    self.adb.stop_server(server);
                    system::log(&format!("{}: {e:#}", codec.label()));
                    failure = e;
                }
            }
        }
        Err(failure)
    }

    fn open_streams(
        &self,
        id: u64,
        server: &ServerHandle,
        codec: Option<Codec>,
        with_control: bool,
    ) -> Result<Streams> {
        let (audio, control) = audio_engine::handshake(
            server.addr,
            codec.is_some(),
            with_control,
            codec.unwrap_or(Codec::Raw),
            &self.shared.cancel,
        )?;
        let on_end = || {
            let events = self.events.clone();
            move |reason| {
                let _ = events.send(Event::AudioEnded {
                    session: id,
                    reason,
                });
            }
        };
        let control = control
            .map(|socket| {
                let shared = Arc::clone(&self.shared);
                ControlSession::start(
                    socket,
                    Arc::clone(&self.shared.motion),
                    move |text| {
                        if shared.clipboard_sync() {
                            shared.put_clipboard(text);
                        }
                    },
                    on_end(),
                )
            })
            .transpose()?;
        let audio = audio
            .map(|socket| {
                AudioSession::start(
                    socket,
                    codec.unwrap_or(Codec::Raw),
                    Arc::clone(&self.shared),
                    on_end(),
                )
            })
            .transpose()?;
        Ok((audio, control))
    }

    fn stop(&mut self) {
        self.info = None;
        self.shared.set_input_kind(None, false);
        if let Some(active) = self.active.take() {
            *lock(&self.shared.control) = None;
            drop(active.control);
            drop(active.audio); // soketi kapat, iş parçacıklarını bekle
            self.adb.stop_server(active.server);
        }
        self.shared.take_level();
    }
}
