//! TCP'den ham PCM (48 kHz, stereo, s16le) okur ve WASAPI'ye yazar.
//!
//! İki iş parçacığı: "net" (soket -> halka tampon) ve "wasapi" (halka tampon -> hoparlör).

use std::io::Read;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use rtrb::{Consumer, Producer, RingBuffer};
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};

use crate::controller::Shared;
use crate::decode::{self, Codec, Decoder};
use crate::i18n::{self, t};
use crate::jitter::{JitterBuffer, CHANNELS, SAMPLE_RATE};
use crate::system;

const RING_SAMPLES: usize = SAMPLE_RATE * CHANNELS; // en fazla 1 sn

pub struct AudioSession {
    stop: Arc<AtomicBool>,
    socket: TcpStream,
    threads: Vec<JoinHandle<()>>,
}

/// scrcpy sunucusuna bağlanır ve ses başlığını doğrular.
///
/// `adb forward` sunucu henüz dinlemiyorken de bağlantıyı kabul edip kapatır,
/// bu yüzden "dummy byte" okunana kadar yeniden denenir.
/// (ses soketi, kontrol soketi) döndürür. İkisi de istenirse ses başlığı ancak
/// kontrol soketi bağlandıktan sonra gelir. Ses yoksa ilk soket kontroldür.
pub fn handshake(
    addr: SocketAddr,
    audio: bool,
    control: bool,
    expected: Codec,
    cancel: &AtomicBool,
) -> Result<(Option<TcpStream>, Option<TcpStream>)> {
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut stream = loop {
        ensure!(
            !cancel.load(Ordering::Relaxed),
            t("iptal edildi", "cancelled")
        );
        ensure!(
            Instant::now() < deadline,
            t(
                "ses sunucusu yanıt vermedi",
                "the audio server did not respond"
            )
        );
        if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) {
            s.set_read_timeout(Some(Duration::from_secs(2)))?;
            let mut dummy = [0u8; 1];
            if s.read_exact(&mut dummy).is_ok() {
                break s;
            }
        }
        thread::sleep(Duration::from_millis(100));
    };

    if !audio {
        return Ok((None, Some(stream)));
    }
    let control = if control {
        Some(TcpStream::connect_timeout(&addr, Duration::from_secs(2))?)
    } else {
        None
    };
    stream.set_read_timeout(Some(Duration::from_secs(6)))?;
    let mut codec = [0u8; 4];
    stream.read_exact(&mut codec).context(t(
        "ses başlığı okunamadı",
        "could not read the audio header",
    ))?;
    match codec {
        id if id == expected.id() => Ok((Some(stream), control)),
        [0, 0, 0, 0] => bail!(t(
            "telefon sesi yakalayamadı (Android 11'de ekran kilidi açık olmalı)",
            "the phone could not capture audio (on Android 11 the screen must be unlocked)"
        )),
        other => bail!(
            "{}: {other:?}",
            i18n::t("beklenmeyen ses başlığı", "unexpected audio header")
        ),
    }
}

impl AudioSession {
    /// `on_end` yalnızca akış kendiliğinden koparsa çağrılır.
    pub fn start(
        socket: TcpStream,
        codec: Codec,
        shared: Arc<Shared>,
        on_end: impl FnOnce(String) + Send + 'static,
    ) -> Result<Self> {
        // Sessizlikte bile örnek gelir; 10 sn veri yoksa bağlantı ölmüştür.
        socket.set_read_timeout(Some(Duration::from_secs(10)))?;
        let reader = socket.try_clone()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (producer, consumer) = RingBuffer::new(RING_SAMPLES);
        let mut session = Self {
            stop: Arc::clone(&stop),
            socket,
            threads: Vec::new(),
        };

        let render_stop = Arc::clone(&stop);
        session.threads.push(
            thread::Builder::new()
                .name("wasapi".into())
                .spawn(move || {
                    render_thread(consumer, &shared, &render_stop);
                })?,
        );

        session
            .threads
            .push(thread::Builder::new().name("net".into()).spawn(move || {
                let reason = match codec {
                    Codec::Raw => receive(reader, producer, &stop),
                    _ => receive_encoded(reader, codec, producer, &stop),
                };
                if !stop.load(Ordering::Relaxed) {
                    on_end(reason);
                }
            })?);

        Ok(session)
    }
}

impl Drop for AudioSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.socket.shutdown(Shutdown::Both);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

fn receive(mut socket: TcpStream, mut ring: Producer<i16>, stop: &AtomicBool) -> String {
    let mut buf = [0u8; 4096];
    let mut filled = 0;
    const FRAME: usize = CHANNELS * 2;

    while !stop.load(Ordering::Relaxed) {
        match socket.read(&mut buf[filled..]) {
            Ok(0) => return "telefon bağlantıyı kapattı".into(),
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return e.to_string(),
        }

        // TCP kare sınırlarını korumaz: yarım kalan kareyi sonraki okumaya sakla.
        let whole = filled / FRAME * FRAME;
        // Tampon doluysa fazlası atılır; kare hizası bozulmaz.
        let samples = (whole / 2).min(ring.slots() / CHANNELS * CHANNELS);
        for pair in buf[..samples * 2].chunks_exact(2) {
            let _ = ring.push(i16::from_le_bytes([pair[0], pair[1]]));
        }
        buf.copy_within(whole..filled, 0);
        filled -= whole;
    }
    "durduruldu".into()
}

/// Paketleri çözer. Bozuk tek paket atlanır; art arda hata akışı bitirir.
fn receive_encoded(
    socket: TcpStream,
    codec: Codec,
    mut ring: Producer<i16>,
    stop: &AtomicBool,
) -> String {
    let mut input = std::io::BufReader::new(socket);
    let mut data = Vec::new();
    let mut decoder = None;
    let mut failures = 0;

    while !stop.load(Ordering::Relaxed) {
        let config = match decode::read_packet(&mut input, &mut data) {
            Ok(config) => config,
            Err(e) => return e.to_string(),
        };
        if config {
            match Decoder::new(codec, &data) {
                Ok(d) => decoder = Some(d),
                Err(e) => return format!("{}: {e:#}", codec.label()),
            }
            continue;
        }
        // Opus yapılandırma paketi beklemeden de çözülebilir.
        if decoder.is_none() {
            match Decoder::new(codec, &[]) {
                Ok(d) => decoder = Some(d),
                Err(e) => return format!("{}: {e:#}", codec.label()),
            }
        }
        let Some(active) = decoder.as_mut() else {
            continue;
        };
        match active.decode(&data) {
            Ok(pcm) => {
                failures = 0;
                let samples = pcm.len().min(ring.slots() / CHANNELS * CHANNELS);
                for &sample in &pcm[..samples] {
                    let _ = ring.push(sample);
                }
            }
            Err(e) => {
                failures += 1;
                if failures > 50 {
                    return format!("{}: {e:#}", codec.label());
                }
            }
        }
    }
    "durduruldu".into()
}

fn render_thread(mut ring: Consumer<i16>, shared: &Shared, stop: &AtomicBool) {
    // SAFETY: COM bu iş parçacığında açılıp aynı iş parçacığında kapatılıyor;
    // tüm COM nesneleri play() içinde yaşayıp CoUninitialize'dan önce bırakılıyor.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            system::log("COM başlatılamadı");
            return;
        }
        let mut task = 0u32;
        let mmcss = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
        let mut jitter = JitterBuffer::new(shared.effective_buffer());

        // Aygıt değişirse (kulaklık takma vb.) akış yeniden açılır.
        while !stop.load(Ordering::Relaxed) {
            if let Err(e) = play(&mut ring, &mut jitter, shared, stop) {
                system::log(&format!("WASAPI: {e:#}"));
                thread::sleep(Duration::from_millis(500));
            }
        }

        if let Ok(h) = mmcss {
            let _ = AvRevertMmThreadCharacteristics(h);
        }
        CoUninitialize();
    }
}

/// Bu RMS ve altı (0.0..1.0; yaklaşık -72 dBFS) sessizlik sayılır.
const SILENCE_RMS: f32 = 0.00025;
/// Çubukların dB ölçeğinin alt ucu; üst ucu 0 dBFS.
const FLOOR_DB: f32 = -65.0;
/// Duyulan en kısık seste bile dalga görünsün diye en düşük seviye.
const MIN_LEVEL: f32 = 128.0;

/// Bloğun RMS şiddetini dB ölçeğinde ekolayzır seviyesine çevirir:
/// 0 = sessizlik, aksi halde MIN_LEVEL..=255.
fn level_of(samples: &[i16]) -> u8 {
    let sum: u64 = samples
        .iter()
        .map(|&s| u64::from(s.unsigned_abs()).pow(2))
        .sum();
    let rms = (sum as f32 / samples.len().max(1) as f32).sqrt() / 32768.0;
    if rms <= SILENCE_RMS {
        return 0;
    }
    let position = (1.0 - 20.0 * rms.log10() / FLOOR_DB).clamp(0.0, 1.0);
    (MIN_LEVEL + (255.0 - MIN_LEVEL) * position).round() as u8
}

/// Yazılım ses seviyesi. %100'de örneklere hiç dokunulmaz (bit düzeyinde aynı).
fn apply_volume(samples: &mut [i16], percent: u8) {
    if percent >= 100 {
        return;
    }
    let factor = i32::from(percent);
    for s in samples {
        *s = (i32::from(*s) * factor / 100) as i16;
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: tanıtıcı CreateEventW'den geldi ve yalnızca burada kapatılır.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

unsafe fn default_device_id(devices: &IMMDeviceEnumerator) -> Result<String> {
    let raw: PWSTR = devices
        .GetDefaultAudioEndpoint(eRender, eConsole)?
        .GetId()?;
    let id = raw.to_string();
    CoTaskMemFree(Some(raw.0 as *const _));
    Ok(id?)
}

/// Varsayılan çıkış aygıtı değişene ya da durdurulana kadar çalar.
unsafe fn play(
    ring: &mut Consumer<i16>,
    jitter: &mut JitterBuffer,
    shared: &Shared,
    stop: &AtomicBool,
) -> Result<()> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device_id = default_device_id(&devices)?;
    let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let block = (CHANNELS * 2) as u16;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: CHANNELS as u16,
        nSamplesPerSec: SAMPLE_RATE as u32,
        nAvgBytesPerSec: SAMPLE_RATE as u32 * u32::from(block),
        nBlockAlign: block,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    // AUTOCONVERTPCM: aygıt 44,1 kHz / float olsa bile dönüşümü Windows yapar.
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        0, // en küçük paylaşımlı mod tamponu
        0,
        &format,
        None,
    )?;

    let event = Event(CreateEventW(None, false, false, None)?);
    client.SetEventHandle(event.0)?;
    let size = client.GetBufferSize()?;
    let render: IAudioRenderClient = client.GetService()?;
    client.Start()?;

    let mut checked = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        WaitForSingleObject(event.0, 200);
        let frames = size - client.GetCurrentPadding()?;
        if frames > 0 {
            let data = render.GetBuffer(frames)?;
            // SAFETY: WASAPI, istenen biçimde `frames` karelik yazılabilir alan verir.
            let out =
                std::slice::from_raw_parts_mut(data.cast::<i16>(), frames as usize * CHANNELS);
            jitter.set_mode(shared.effective_buffer());
            jitter.render(ring, out);
            let volume = shared.volume();
            // Sessizdeyken ekolayzır da durur.
            shared.report_level(if volume == 0 { 0 } else { level_of(out) });
            apply_volume(out, volume);
            render.ReleaseBuffer(frames, 0)?;
        }
        if checked.elapsed() >= Duration::from_secs(1) {
            checked = Instant::now();
            if default_device_id(&devices)? != device_id {
                break;
            }
        }
    }
    client.Stop()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    /// scrcpy sunucusunu taklit eder. İlk bağlantı, adb forward'un sunucu
    /// hazır değilken yaptığı gibi hemen kapatılır.
    fn fake_server(header: [u8; 4]) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            drop(listener.accept().unwrap());
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(&[0]).unwrap();
            s.write_all(&header).unwrap();
            s.write_all(&[1, 0, 2, 0]).unwrap();
        });
        addr
    }

    #[test]
    fn handshake_retries_and_leaves_pcm_in_stream() {
        let (s, control) = handshake(
            fake_server(Codec::Raw.id()),
            true,
            false,
            Codec::Raw,
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut s = s.unwrap();
        assert!(control.is_none());
        let mut pcm = [0u8; 4];
        s.read_exact(&mut pcm).unwrap();
        assert_eq!(pcm, [1, 0, 2, 0]);
    }

    #[test]
    fn very_quiet_sound_animates_and_silence_is_zero() {
        assert_eq!(level_of(&[]), 0);
        assert_eq!(level_of(&[0; 960]), 0);
        assert_eq!(level_of(&[8; 960]), 0); // -72,2 dBFS
        assert_eq!(level_of(&[9; 960]), 128); // -71,2 dBFS: ölçeğin altı
        assert_eq!(level_of(&[328; 960]), 177); // -40 dBFS
        assert_eq!(level_of(&[3277; 960]), 216); // -20 dBFS
        assert_eq!(level_of(&[i16::MIN; 960]), 255);
    }

    #[test]
    fn volume_scales_and_full_is_untouched() {
        let mut s = [i16::MIN, -100, 0, 100, i16::MAX];
        apply_volume(&mut s, 100);
        assert_eq!(s, [i16::MIN, -100, 0, 100, i16::MAX]);
        apply_volume(&mut s, 40);
        assert_eq!(s, [-13107, -40, 0, 40, 13106]);
        apply_volume(&mut s, 0);
        assert_eq!(s, [0; 5]);
    }

    /// Gerçek sunucu gibi: kontrol soketi kabul edilmeden ses başlığı gelmez.
    #[test]
    fn handshake_opens_control_before_the_header() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut audio, _) = listener.accept().unwrap();
            audio.write_all(&[0]).unwrap();
            let (_control, _) = listener.accept().unwrap();
            audio.write_all(&Codec::Raw.id()).unwrap();
            thread::sleep(Duration::from_millis(200));
        });
        let (_, control) =
            handshake(addr, true, true, Codec::Raw, &AtomicBool::new(false)).unwrap();
        assert!(control.is_some());
    }

    #[test]
    fn handshake_without_audio_uses_first_socket_for_control() {
        let addr = fake_server(Codec::Raw.id());
        let (audio, control) =
            handshake(addr, false, true, Codec::Raw, &AtomicBool::new(false)).unwrap();
        assert!(audio.is_none() && control.is_some());
    }

    #[test]
    fn handshake_reports_capture_failure() {
        assert!(handshake(
            fake_server([0; 4]),
            true,
            false,
            Codec::Raw,
            &AtomicBool::new(false)
        )
        .is_err());
    }
}
