//! WaveTray: Android sistem sesini ham PCM olarak Windows'a aktaran tepsi uygulaması.
#![windows_subsystem = "windows"]
// Paket ve .exe adı bilerek "WaveTray".
#![allow(non_snake_case)]

mod adb_bridge;
mod audio_engine;
mod config;
mod controller;
mod icon_art;
mod jitter;
mod system;
mod tray;
mod usb_watcher;

use std::sync::mpsc;
use std::sync::Arc;

use controller::{Event, Shared, UiState};

fn main() {
    // İkinci kopya açılırsa sessizce çık (çift ses oluşmasın).
    let Some(_instance) = system::SingleInstance::acquire() else {
        return;
    };

    if let Err(e) = run() {
        system::log(&format!("ölümcül hata: {e:#}"));
        system::notify("WaveTray başlatılamadı", &format!("{e:#}"));
    }
}

fn run() -> anyhow::Result<()> {
    system::migrate_autostart();
    let cfg = config::Config::load();
    let shared = Arc::new(Shared::new(cfg.buffer));
    let (event_tx, event_rx) = mpsc::channel::<Event>();
    let (ui_tx, ui_rx) = mpsc::channel::<UiState>();

    // Gizli pencere: WM_DEVICECHANGE alır ve ana döngüyü uyandırır.
    let watcher = usb_watcher::UsbWatcher::new(event_tx.clone())?;
    let waker = watcher.waker();

    let mut tray = tray::Tray::new(&cfg, watcher.waker())?;

    let worker = controller::spawn(
        cfg,
        Arc::clone(&shared),
        event_tx.clone(),
        event_rx,
        move |state| {
            let _ = ui_tx.send(state);
            waker.wake();
        },
    )?;

    // Açılışta zaten takılı bir cihaz olabilir.
    let _ = event_tx.send(Event::UsbChanged);

    usb_watcher::run_message_loop(|| {
        while let Ok(state) = ui_rx.try_recv() {
            tray.apply(&state);
        }
        tray.animate(|| shared.take_level());
        for action in tray.poll_actions() {
            match action {
                tray::Action::Toggle => shared.toggle(&event_tx),
                tray::Action::Buffer(mode) => {
                    shared.set_buffer(mode);
                    tray.set_buffer(mode);
                    let _ = event_tx.send(Event::SaveConfig);
                }
                tray::Action::Autostart(on) => {
                    if let Err(e) = system::set_autostart(on) {
                        system::log(&format!("başlangıç kaydı: {e:#}"));
                    }
                    tray.set_autostart(system::autostart_enabled());
                }
                tray::Action::Quit => return false,
            }
        }
        true
    });

    // Temiz kapanış: bağlanma yoklamasını iptal et, ses oturumunu ve adb'yi kapat.
    shared.cancel();
    let _ = event_tx.send(Event::Quit);
    let _ = worker.join();
    Ok(())
}
