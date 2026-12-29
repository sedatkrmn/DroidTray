//! Wi-Fi cihazlarının gecikme izlemesi. USB cihazlar hiç yoklanmaz.
//! Ayrı iş parçacığında ICMP (yanıt yoksa TCP 5555) kullanır.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use windows::Win32::NetworkManagement::IpHelper::{
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY,
};

use crate::adb_bridge::PORT;
use crate::health::{Alarm, Health, Level};
use crate::i18n::t;
use crate::system;

const TIMEOUT: Duration = Duration::from_millis(900);
const INTERVAL: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Monitor {
    targets: Mutex<Vec<Ipv4Addr>>,
    /// Uyarı verilecek (seçili) cihaz.
    active: Mutex<Option<Ipv4Addr>>,
    results: Mutex<HashMap<Ipv4Addr, Health>>,
    thread: OnceLock<Thread>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Monitor {
    /// `changed`: renk ya da süre değiştiğinde çağrılır.
    pub fn start(changed: impl Fn() + Send + 'static) -> std::io::Result<Arc<Self>> {
        let monitor = Arc::new(Self::default());
        let worker = Arc::clone(&monitor);
        let handle = thread::Builder::new()
            .name("ping".into())
            .spawn(move || worker.run(&changed))?;
        let _ = monitor.thread.set(handle.thread().clone());
        Ok(monitor)
    }

    fn wake(&self) {
        if let Some(thread) = self.thread.get() {
            thread.unpark();
        }
    }

    pub fn watch(&self, targets: Vec<Ipv4Addr>, active: Option<Ipv4Addr>) {
        *lock(&self.active) = active;
        let mut current = lock(&self.targets);
        if *current != targets {
            *current = targets;
            drop(current);
            self.wake();
        }
    }

    pub fn health(&self) -> HashMap<Ipv4Addr, Health> {
        lock(&self.results).clone()
    }

    pub fn clear(&self) {
        lock(&self.results).clear();
    }

    fn run(&self, changed: &dyn Fn()) {
        let mut alarm = Alarm::default();
        loop {
            let targets = lock(&self.targets).clone();
            lock(&self.results).retain(|ip, _| targets.contains(ip));
            for ip in targets {
                let rtt = probe(ip);
                let previous = lock(&self.results).get(&ip).copied();
                let health = Health::new(rtt, previous.and_then(|h| h.rtt));
                lock(&self.results).insert(ip, health);
                if previous != Some(health) {
                    changed();
                }
                if health.level == Level::Bad
                    && *lock(&self.active) == Some(ip)
                    && alarm.ready(Instant::now())
                {
                    system::notify(
                        t("Bağlantı Uyarısı", "Connection warning"),
                        &health.describe(),
                    );
                }
            }
            thread::park_timeout(INTERVAL);
        }
    }
}

/// Gidiş-dönüş süresi (ms); None = zaman aşımı.
pub fn probe(ip: Ipv4Addr) -> Option<u32> {
    icmp(ip).or_else(|| {
        let start = Instant::now();
        TcpStream::connect_timeout(&SocketAddr::from((ip, PORT)), TIMEOUT).ok()?;
        u32::try_from(start.elapsed().as_millis()).ok()
    })
}

fn icmp(ip: Ipv4Addr) -> Option<u32> {
    let data = [0u8; 16];
    // Yanıt yapısı + veri + 8 baytlık ICMP hata payı; u64 ile hizalı.
    let mut reply = [0u64; 16];
    // SAFETY: tamponlar belirtilen boyutta ve çağrı süresince geçerli.
    unsafe {
        let handle = IcmpCreateFile().ok()?;
        let count = IcmpSendEcho(
            handle,
            u32::from_ne_bytes(ip.octets()),
            data.as_ptr().cast(),
            data.len() as u16,
            None,
            reply.as_mut_ptr().cast(),
            size_of_val(&reply) as u32,
            TIMEOUT.as_millis() as u32,
        );
        let _ = IcmpCloseHandle(handle);
        let reply = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
        (count > 0 && reply.Status == 0).then_some(reply.RoundTripTime)
    }
}
