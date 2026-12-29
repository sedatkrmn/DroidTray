//! scrcpy kontrol soketi: tek yazıcı iş parçacığı (fare hareketini 200 Hz'e
//! toplar) ve telefonun iletilerini (pano) okuyan iş parçacığı.
//! Platformdan bağımsızdır.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::hid;

/// İki fare hareketi raporu arasındaki en kısa süre (~200 Hz).
const MOTION_INTERVAL: Duration = Duration::from_millis(5);
const SET_CLIPBOARD: u8 = 9;
/// scrcpy'nin ileti boyu sınırı.
const MAX_MESSAGE: usize = 1 << 18;

/// Kilitsiz hareket biriktiricisi: fare kancası yalnızca buraya ekler.
#[derive(Default)]
pub struct Motion {
    dx: AtomicI32,
    dy: AtomicI32,
    pending: AtomicBool,
}

impl Motion {
    /// true: yazıcıya `Msg::Motion` gönderilmeli.
    pub fn add(&self, dx: i32, dy: i32) -> bool {
        self.dx.fetch_add(dx, Ordering::SeqCst);
        self.dy.fetch_add(dy, Ordering::SeqCst);
        !self.pending.swap(true, Ordering::SeqCst)
    }

    /// Uyandırma iletilemedi: sonraki hareket yeniden denesin.
    pub fn unpend(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }

    pub fn take(&self) -> (i32, i32) {
        self.pending.store(false, Ordering::SeqCst);
        (
            self.dx.swap(0, Ordering::SeqCst),
            self.dy.swap(0, Ordering::SeqCst),
        )
    }
}

pub enum Msg {
    /// Hazır ileti (klavye raporu, aygıt ekleme, pano).
    Raw(Vec<u8>),
    /// Tuş/tekerlek; `dx`,`dy` olaydan önce biriken harekettir.
    Mouse {
        buttons: u8,
        dx: i32,
        dy: i32,
        wheel: i32,
        pan: i32,
    },
    /// Biriktiricide hareket var.
    Motion,
}

/// Android panosunu ayarlar; `paste` ise etkin kutuya yapıştırır.
pub fn set_clipboard(text: &str, paste: bool) -> Vec<u8> {
    let mut end = text.len().min(MAX_MESSAGE - 14);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut m = vec![SET_CLIPBOARD];
    m.extend(0u64.to_be_bytes()); // sıra numarası 0: onay istenmez
    m.push(u8::from(paste));
    m.extend((end as u32).to_be_bytes());
    m.extend(&text.as_bytes()[..end]);
    m
}

/// Tamamlanan pano iletilerini döndürür, yarım kalanı tamponda bırakır.
/// Tanınmayan ya da bozuk veri gelirse false (eşitleme artık yapılamaz).
fn parse_device(buffer: &mut Vec<u8>, texts: &mut Vec<String>) -> bool {
    loop {
        let Some(&kind) = buffer.first() else {
            return true;
        };
        let length = match kind {
            0 if buffer.len() >= 5 => {
                5 + u32::from_be_bytes([buffer[1], buffer[2], buffer[3], buffer[4]]) as usize
            }
            1 => 9, // pano onayı
            2 if buffer.len() >= 5 => 5 + usize::from(u16::from_be_bytes([buffer[3], buffer[4]])),
            0 | 2 => return true,
            _ => return false,
        };
        if length > MAX_MESSAGE + 5 {
            return false;
        }
        if buffer.len() < length {
            return true;
        }
        if kind == 0 {
            texts.push(String::from_utf8_lossy(&buffer[5..length]).into_owned());
        }
        buffer.drain(..length);
    }
}

fn write_motion(out: &mut impl Write, buttons: u8, mut dx: i32, mut dy: i32) -> io::Result<()> {
    // Büyük hareketler birkaç rapora bölünür.
    while dx != 0 || dy != 0 {
        let (x, y) = (dx.clamp(-127, 127), dy.clamp(-127, 127));
        out.write_all(&hid::mouse(buttons, x, y, 0, 0))?;
        (dx, dy) = (dx - x, dy - y);
    }
    Ok(())
}

pub struct ControlSession {
    socket: TcpStream,
    stop: Arc<AtomicBool>,
}

impl ControlSession {
    /// Dönen gönderici asla bekletmez (`try_send`). `on_end` yalnızca bağlantı
    /// kendiliğinden koparsa çağrılır.
    pub fn start(
        socket: TcpStream,
        motion: Arc<Motion>,
        on_clipboard: impl Fn(String) + Send + 'static,
        on_end: impl FnOnce(String) + Send + 'static,
    ) -> Result<(Self, SyncSender<Msg>)> {
        socket.set_nodelay(true)?;
        socket.set_read_timeout(None)?;
        let mut reader = socket.try_clone()?;
        let mut writer = socket.try_clone()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let session = Self { socket, stop };
        motion.take(); // önceki oturumdan kalan hareket

        let (sender, messages) = mpsc::sync_channel::<Msg>(1024);
        thread::Builder::new()
            .name("control-tx".into())
            .spawn(move || {
                let mut buttons = 0;
                let mut moved = Instant::now();
                for message in messages {
                    let result = match message {
                        Msg::Raw(bytes) => writer.write_all(&bytes),
                        Msg::Mouse {
                            buttons: next,
                            dx,
                            dy,
                            wheel,
                            pan,
                        } => write_motion(&mut writer, buttons, dx, dy).and_then(|()| {
                            buttons = next;
                            writer.write_all(&hid::mouse(buttons, 0, 0, wheel, pan))
                        }),
                        Msg::Motion => {
                            // Boştayken beklemez; hareket sürerken 5 ms'de bir.
                            if let Some(rest) = MOTION_INTERVAL.checked_sub(moved.elapsed()) {
                                thread::sleep(rest);
                            }
                            moved = Instant::now();
                            let (dx, dy) = motion.take();
                            write_motion(&mut writer, buttons, dx, dy)
                        }
                    };
                    if result.is_err() {
                        break;
                    }
                }
            })?;
        thread::Builder::new()
            .name("control-rx".into())
            .spawn(move || {
                let mut chunk = [0u8; 4096];
                let mut pending = Vec::new();
                let mut texts = Vec::new();
                let mut readable = true;
                let reason = loop {
                    match reader.read(&mut chunk) {
                        Ok(0) => break "kontrol kanalı kapandı".to_owned(),
                        Ok(n) if readable => {
                            pending.extend_from_slice(&chunk[..n]);
                            readable = parse_device(&mut pending, &mut texts);
                            texts.drain(..).for_each(&on_clipboard);
                            if !readable {
                                pending = Vec::new();
                            }
                        }
                        Ok(_) => {} // yalnızca boşalt
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) => break e.to_string(),
                    }
                };
                if !stopped.load(Ordering::Relaxed) {
                    on_end(reason);
                }
            })?;
        Ok((session, sender))
    }
}

impl Drop for ControlSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_wakes_once_and_sums() {
        let m = Motion::default();
        assert!(m.add(3, -1));
        assert!(!m.add(2, -1));
        assert_eq!(m.take(), (5, -2));
        assert!(m.add(1, 0));
    }

    #[test]
    fn clipboard_messages() {
        let m = set_clipboard("ab", true);
        assert_eq!(m, [9, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2, b'a', b'b']);

        let mut buffer = vec![1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, b'h'];
        let mut texts = Vec::new();
        assert!(parse_device(&mut buffer, &mut texts));
        assert!(texts.is_empty());
        buffer.push(b'i');
        assert!(parse_device(&mut buffer, &mut texts));
        assert_eq!(texts, ["hi"]);
        assert!(buffer.is_empty());
        assert!(!parse_device(&mut vec![77], &mut texts));
    }
}
