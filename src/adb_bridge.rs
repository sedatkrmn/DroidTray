//! Gömülü adb.exe ile cihaz keşfi, kablosuz bağlantı ve scrcpy sunucusunu başlatma.

use std::fs;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use crate::decode::Codec;
use crate::i18n::t;
use crate::mouse::parse_wm_size;
use crate::profile::bluetooth_active;

pub const PORT: u16 = 5555;
const ADB_SERVER_PORT: u16 = 5037;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// assets/scrcpy-server ile birebir aynı sürüm olmalı.
const SERVER_VERSION: &str = "5.2";
/// Sabit oturum kimliği: kalan eski sunucu yalnızca bununla bulunup kapatılır.
const SCID: &str = "5e57a0d1";
const REMOTE_JAR: &str = "/data/local/tmp/droidtray-server.jar";

const ASSETS: [(&str, &[u8]); 4] = [
    ("adb.exe", include_bytes!("../assets/adb.exe")),
    ("AdbWinApi.dll", include_bytes!("../assets/AdbWinApi.dll")),
    (
        "AdbWinUsbApi.dll",
        include_bytes!("../assets/AdbWinUsbApi.dll"),
    ),
    ("scrcpy-server", include_bytes!("../assets/scrcpy-server")),
];

#[derive(Debug, PartialEq, Eq)]
pub struct Device {
    pub serial: String,
    pub state: String,
}

impl Device {
    pub fn is_usb(&self) -> bool {
        !self.serial.contains(':')
            && !self.serial.contains("._adb")
            && !self.serial.starts_with("emulator-")
    }
}

/// Kapatılınca içindeki tüm süreçleri sonlandıran Windows Job nesnesi.
struct Job(HANDLE);

// SAFETY: çekirdek tanıtıcısı herhangi bir iş parçacığından kullanılabilir.
unsafe impl Send for Job {}

impl Job {
    fn new() -> Result<Self> {
        // SAFETY: yapı boyutu doğru veriliyor, tanıtıcı Drop'ta kapatılıyor.
        unsafe {
            let job = Self(CreateJobObjectW(None, None)?);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            )?;
            Ok(job)
        }
    }

    fn add(&self, child: &Child) {
        // SAFETY: child tanıtıcısı `child` yaşadığı sürece geçerlidir.
        unsafe {
            let _ = AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle()));
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: tanıtıcı bize ait.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub struct Adb {
    dir: PathBuf,
    owns_server: bool,
    job: Job,
}

impl Adb {
    /// Gömülü dosyaları %LOCALAPPDATA%\DroidTray\bin içine çıkarır.
    pub fn new() -> Result<Self> {
        let dir = crate::system::data_dir().join("bin");
        fs::create_dir_all(&dir)?;
        for (name, bytes) in ASSETS {
            let path = dir.join(name);
            // Aynı içerik varsa dokunma (çalışan adb.exe kilitli olabilir).
            if !same_content(&path, bytes) {
                fs::write(&path, bytes).with_context(|| {
                    format!("{}: {name}", t("çıkarılamadı", "could not extract"))
                })?;
            }
        }
        Ok(Self {
            dir,
            owns_server: false,
            job: Job::new()?,
        })
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(self.dir.join("adb.exe"));
        cmd.current_dir(&self.dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null());
        cmd
    }

    /// adb daemon'u çalışmıyorsa başlatır. Daemon boruları miras almasın diye
    /// çıktısı yakalanmaz.
    fn ensure_server(&mut self) -> Result<()> {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, ADB_SERVER_PORT));
        if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
            return Ok(());
        }
        let mut child = self
            .command()
            .arg("start-server")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        // Daemon'u biz başlattık: işe (job) ekle ve çıkışta kapat.
        self.job.add(&child);
        self.owns_server = true;
        wait(&mut child, Duration::from_secs(10))?;
        Ok(())
    }

    /// Kısa adb komutu çalıştırır; zaman aşımında süreci öldürür.
    fn run(&mut self, args: &[&str], timeout: Duration) -> Result<String> {
        self.ensure_server()?;
        let mut child = self
            .command()
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let out = drain(child.stdout.take());
        let err = drain(child.stderr.take());
        let status = wait(&mut child, timeout)?;
        let out = out.join().unwrap_or_default();
        let err = err.join().unwrap_or_default();
        ensure!(
            status,
            "adb {}: {}",
            args.join(" "),
            format!("{out}{err}").trim()
        );
        Ok(out)
    }

    fn on(&mut self, serial: &str, args: &[&str], secs: u64) -> Result<String> {
        let mut full = vec!["-s", serial];
        full.extend_from_slice(args);
        self.run(&full, Duration::from_secs(secs))
    }

    pub fn devices(&mut self) -> Result<Vec<Device>> {
        Ok(parse_devices(
            &self.run(&["devices"], Duration::from_secs(5))?,
        ))
    }

    /// "HONOR ELP-NX9" gibi görünen ad. Model okunamazsa None.
    pub fn device_name(&mut self, serial: &str) -> Option<String> {
        let model = self.on(serial, &["shell", "getprop", "ro.product.model"], 5);
        let maker = self.on(serial, &["shell", "getprop", "ro.product.manufacturer"], 5);
        display_name(&maker.unwrap_or_default(), &model.ok()?)
    }

    /// Wi-Fi IP'sini alır ve gerekiyorsa adbd'yi TCP 5555'te yeniden başlatır.
    pub fn enable_wireless(&mut self, serial: &str) -> Result<Ipv4Addr> {
        let port = self.on(serial, &["shell", "getprop", "service.adb.tcp.port"], 5)?;
        // Port zaten açıksa adbd'yi yeniden başlatma (çalan sesi keser).
        if port.trim() != PORT.to_string() {
            self.on(serial, &["tcpip", &PORT.to_string()], 10)?;
            // adbd yeniden başlarken cihaz USB'den kısa süre kaybolur.
            thread::sleep(Duration::from_secs(2));
            self.on(serial, &["wait-for-device"], 10)?;
        }

        let routes = self.on(serial, &["shell", "ip", "route"], 5)?;
        parse_wifi_ip(&routes)
            .or_else(|| {
                let addr = self.on(serial, &["shell", "ip", "addr", "show", "wlan0"], 5);
                parse_inet(&addr.ok()?)
            })
            .context(t(
                "telefon Wi-Fi ağına bağlı değil",
                "the phone is not connected to Wi-Fi",
            ))
    }

    /// Telefon ekranının piksel ölçüsü (fare hassasiyeti için).
    pub fn screen_size(&mut self, serial: &str) -> Option<(u32, u32)> {
        parse_wm_size(&self.on(serial, &["shell", "wm", "size"], 5).ok()?)
    }

    /// Kablosuz bağlanmayı bir kez dener; başarılıysa adb seri adını döndürür.
    pub fn connect(&mut self, ip: Ipv4Addr) -> Result<String> {
        let target = format!("{ip}:{PORT}");
        // `adb connect` başarısızlıkta da 0 döndürebilir; durumu ayrıca doğrula.
        let reply = self.run(&["connect", &target], Duration::from_secs(4))?;
        match self.on(&target, &["get-state"], 3) {
            Ok(state) if state.trim() == "device" => Ok(target),
            _ => {
                // Bayat (offline) kaydı sil ki sonraki deneme temiz olsun.
                let _ = self.run(&["disconnect", &target], Duration::from_secs(3));
                bail!("{}", reply.trim())
            }
        }
    }

    fn kill_remote_server(&mut self, serial: &str) {
        // Köşeli parantez, pkill'in kendi kabuğunu eşlemesini önler.
        let (head, tail) = SCID.split_at(SCID.len() - 1);
        let pattern = format!("'scid={head}[{tail}]'");
        let _ = self.on(serial, &["shell", "pkill", "-f", &pattern], 3);
    }

    /// Sunucuyu yükler, tüneli kurar ve başlatır. `audio`: seçilen codec.
    pub fn start_server(
        &mut self,
        serial: &str,
        audio: Option<Codec>,
        control: bool,
        clipboard: bool,
    ) -> Result<ServerHandle> {
        self.kill_remote_server(serial);

        let jar = self.dir.join("scrcpy-server");
        let jar = jar
            .to_str()
            .context(t("yol UTF-8 değil", "path is not UTF-8"))?
            .to_owned();
        self.on(serial, &["push", &jar, REMOTE_JAR], 15)?;

        let socket = format!("localabstract:scrcpy_{SCID}");
        let port: u16 = self
            .on(serial, &["forward", "tcp:0", &socket], 5)?
            .trim()
            .parse()
            .context(t(
                "adb forward port döndürmedi",
                "adb forward returned no port",
            ))?;

        let classpath = format!("CLASSPATH={REMOTE_JAR}");
        let scid = format!("scid={SCID}");
        let child = self
            .command()
            .args(["-s", serial, "shell", &classpath, "app_process", "/"])
            .args(["com.genymobile.scrcpy.Server", SERVER_VERSION, &scid])
            .args([
                "log_level=warn",
                // Video hiç açılmaz; ses ve kontrol menüdeki seçime göre.
                "video=false",
                "audio_source=output",
                "tunnel_forward=true",
                "send_device_meta=false",
                "cleanup=false",
                "power_on=false",
            ])
            .args([
                if audio.is_some() {
                    "audio=true"
                } else {
                    "audio=false"
                }
                .to_owned(),
                format!("audio_codec={}", audio.unwrap_or(Codec::Raw).name()),
                // Sıkıştırılmış seste paket sınırları için kare başlığı gerekir.
                format!("send_frame_meta={}", audio.is_some_and(|c| c != Codec::Raw)),
                format!("control={control}"),
                format!("clipboard_autosync={}", control && clipboard),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        self.job.add(&child);

        Ok(ServerHandle {
            child,
            serial: serial.to_owned(),
            addr: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        })
    }

    pub fn stop_server(&mut self, mut server: ServerHandle) {
        let _ = server.child.kill();
        let _ = server.child.wait();
        let local = format!("tcp:{}", server.addr.port());
        let _ = self.on(&server.serial, &["forward", "--remove", &local], 3);
        self.kill_remote_server(&server.serial);
    }

    /// Takılı kalmış kablosuz soketi bırakır.
    pub fn disconnect(&mut self, ip: Ipv4Addr) {
        let target = format!("{ip}:{PORT}");
        let _ = self.run(&["disconnect", &target], Duration::from_secs(3));
    }

    /// Kabuk kullanıcısı /dev/uhid'e yazabiliyor mu?
    pub fn uhid_available(&mut self, serial: &str) -> bool {
        self.on(serial, &["shell", "test -w /dev/uhid && echo ok"], 5)
            .is_ok_and(|out| out.trim() == "ok")
    }

    /// Telefonun medya sesi Bluetooth'a mı gidiyor?
    pub fn bluetooth_active(&mut self, serial: &str) -> bool {
        self.on(serial, &["shell", "dumpsys", "audio"], 5)
            .is_ok_and(|out| bluetooth_active(&out))
    }

    pub fn remove_remote_jar(&mut self, serial: &str) {
        let _ = self.on(serial, &["shell", "rm", "-f", REMOTE_JAR], 3);
    }

    /// ADB sunucusunu ve tüm soketlerini sıfırlar.
    pub fn restart_server(&mut self) {
        let _ = self.run(&["kill-server"], Duration::from_secs(5));
        if let Err(e) = self.ensure_server() {
            crate::system::log(&format!("adb start-server: {e:#}"));
        }
        // Yeniden başlayan uygulama kendi sunucusunu yönetsin.
        self.owns_server = false;
    }

    /// Yalnızca daemon'u biz başlattıysak kapatır (Android Studio vb. etkilenmez).
    pub fn shutdown(&mut self) {
        if self.owns_server {
            let _ = self.run(&["kill-server"], Duration::from_secs(5));
            self.owns_server = false;
        }
    }
}

impl ServerHandle {
    pub fn serial(&self) -> &str {
        &self.serial
    }

    /// `adb shell` bitti: sunucu kapandı ya da cihaz bağlantısı koptu.
    pub fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
}

pub struct ServerHandle {
    child: Child,
    serial: String,
    pub addr: SocketAddr,
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn wait(child: &mut Child, timeout: Duration) -> Result<bool> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!(t("adb zaman aşımı", "adb timed out"));
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Dosyayı 8,7 MB'lık tek tampon ayırmadan, 64 KB'lık parçalarla karşılaştırır.
fn same_content(path: &Path, expected: &[u8]) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    if file
        .metadata()
        .map_or(true, |m| m.len() != expected.len() as u64)
    {
        return false;
    }
    let mut buf = vec![0u8; 64 * 1024];
    expected.chunks(buf.len()).all(|chunk| {
        let part = &mut buf[..chunk.len()];
        file.read_exact(part).is_ok() && part == chunk
    })
}

/// `ip addr show wlan0` çıktısındaki "inet 192.168.1.42/24".
fn parse_inet(text: &str) -> Option<Ipv4Addr> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("inet ")?;
        rest.split(['/', ' ']).next()?.parse().ok()
    })
}

/// Model adı üreticiyi zaten içermiyorsa başına ekler.
fn display_name(maker: &str, model: &str) -> Option<String> {
    let (maker, model) = (maker.trim(), model.trim());
    if model.is_empty() {
        return None;
    }
    let has_maker = model.to_lowercase().starts_with(&maker.to_lowercase());
    // Tepsi ipucu 127 karakterle sınırlı: adı makul uzunlukta tut.
    let full = if has_maker {
        model.to_owned()
    } else {
        format!("{maker} {model}")
    };
    Some(full.chars().take(60).collect())
}

fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            Some(Device {
                serial: parts.next()?.into(),
                state: parts.next()?.into(),
            })
        })
        .collect()
}

/// `ip route` çıktısından Wi-Fi arayüzünün kaynak adresini bulur (mobil veri hariç).
fn parse_wifi_ip(routes: &str) -> Option<Ipv4Addr> {
    routes.lines().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let after = |key: &str| {
            words
                .iter()
                .position(|w| *w == key)
                .and_then(|i| words.get(i + 1))
        };
        let dev = after("dev")?;
        if !["wlan", "swlan", "ap"].iter().any(|p| dev.starts_with(p)) {
            return None;
        }
        after("src")?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_output() {
        let out = "* daemon started successfully *\nList of devices attached\n\
                   R58M123\tdevice\n192.168.1.7:5555\toffline\nZY22\tunauthorized\n\n";
        let d = parse_devices(out);
        assert_eq!(d.len(), 3);
        assert!(d[0].is_usb() && d[0].state == "device");
        assert!(!d[1].is_usb());
        assert_eq!(d[2].state, "unauthorized");
        let usb = parse_devices("List of devices attached\nADTSK41100 device\n");
        assert!(usb[0].is_usb() && usb[0].state == "device");
    }

    #[test]
    fn device_names() {
        let name = |a, b| display_name(a, b);
        assert_eq!(
            name("HONOR\n", "ELP-NX9\n").as_deref(),
            Some("HONOR ELP-NX9")
        );
        assert_eq!(
            name("Google", "Google Pixel").as_deref(),
            Some("Google Pixel")
        );
        assert_eq!(name("", "ELP-NX9").as_deref(), Some("ELP-NX9"));
        assert_eq!(name("HONOR", "  "), None);
    }

    #[test]
    fn wifi_ip_ignores_mobile_data() {
        let out = "10.20.0.0/30 dev rmnet_data0 proto kernel scope link src 10.20.0.2\n\
                   192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.42\n";
        assert_eq!(parse_wifi_ip(out), Some(Ipv4Addr::new(192, 168, 1, 42)));
        assert_eq!(parse_wifi_ip(""), None);
        let addr = "30: wlan0: <UP>\n    inet 192.168.1.42/24 brd 192.168.1.255 scope global";
        assert_eq!(parse_inet(addr), Some(Ipv4Addr::new(192, 168, 1, 42)));
    }
}
