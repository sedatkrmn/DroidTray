<div align="center">

<img src="logo.png" alt="WaveTray Logo" width="110" />

# WaveTray

**Ultra-low-latency, lossless wireless Android-to-Windows audio receiver for the system tray.**  
*Android cihazların sesini çok düşük gecikmeyle ve kayıpsız olarak Windows görev çubuğuna aktaran kablosuz ses alıcısı.*

[![License](https://img.shields.io/github/license/sedatkrmn/WaveTray?label=License)](https://github.com/sedatkrmn/WaveTray/blob/main/LICENSE)
[![Release](https://img.shields.io/github/v/release/sedatkrmn/WaveTray?label=Release)](https://github.com/sedatkrmn/WaveTray/releases)
[![Downloads](https://img.shields.io/github/downloads/sedatkrmn/WaveTray/total?label=Downloads)](https://github.com/sedatkrmn/WaveTray/releases)
[![Stars](https://img.shields.io/github/stars/sedatkrmn/WaveTray?style=flat)](https://github.com/sedatkrmn/WaveTray/stargazers)  
[![Last Commit](https://img.shields.io/github/last-commit/sedatkrmn/WaveTray?label=Last%20Commit)](https://github.com/sedatkrmn/WaveTray/commits)
[![Issues](https://img.shields.io/github/issues/sedatkrmn/WaveTray?label=Issues)](https://github.com/sedatkrmn/WaveTray/issues)
![Rust](https://img.shields.io/badge/Language-Rust-orange?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Android-0078D6?logo=windows&logoColor=white)

<br />

<img src="SystemTray.png" alt="WaveTray System Tray States" width="600" />
<img src="SystemTray.png" alt="WaveTray System Tray States" style="width: 100%; max-width: 650px; height: auto;" />
</div>

---

## 🎯 Why WaveTray? / Neden WaveTray?

- **EN:** Listen to your Android phone through your Windows headset between rounds without taking off a cup or missing Discord callouts. End-to-end latency depends on local Wi-Fi quality and the selected buffer mode.
- **TR:** Rekabetçi oyunlarda tur aralarında telefonunuzdaki sesi kulaklığı çıkarmadan ve Discord çağrılarını kaçırmadan dinleyin. Uçtan uca gecikme, yerel Wi-Fi kalitesine ve seçilen tampon (buffer) moduna göre değişir.

---

## ✨ Key Features / Öne Çıkan Özellikler

- **⚡ WASAPI Audio Engine:** Streams raw PCM audio to Windows WASAPI (Pro Audio thread priority) via lock-free ring buffers (`rtrb`) with selectable buffer modes, without bundling `scrcpy.exe`, FFmpeg, or SDL.
- **🎵 Lossless Audio (`raw` PCM):** Uncompressed **48 kHz / 16-bit stereo** audio from Android 11+ devices.
- **🪶 Lightweight Background Footprint:** Designed for low CPU and memory overhead during active sessions.
- **📊 Audio-Reactive RGB Equalizer:** Reflects active audio levels directly in the system tray icon.
- **🖱️ Tray Controls:** Instant mute on **Middle Click**, `5%` volume steps on **Scroll**, **Auto-Connect**, **Dark Mode** context menu, automatic **TR / EN** UI detection, and automatic reconnect recovery after Wi-Fi drops.

---

## 🎨 Tray Icon States & Controls / Tepsi Durumları ve Kontroller

| State / Durum | Meaning / Anlamı |
| :--- | :--- |
| 🔴 Red (Kırmızı) | Waiting for device; connect via USB once. |
| 🔵 Blue (Mavi) | Device ready; **Left-Click** to start streaming. |
| 🟠 Orange (Turuncu) | Connecting or attempting automatic reconnection. |
| 🟢 Solid Green (Sabit Yeşil) | Connected, currently silent or muted. |
| 🌈 Live RGB Equalizer | Connected and actively streaming audio. |

### Mouse Shortcuts / Fare Kısayolları

- **Left-Click:** Connect or disconnect the wireless stream (manual disconnect cancels auto-reconnect).
- **Middle-Click:** Mute / Unmute (`0%` ↔ previous volume).
- **Scroll Up / Down:** Adjust volume in `5%` steps.
- **Right-Click:** Toggle *Auto-Connect*, change buffer mode, reset ADB, or exit cleanly (terminates background `adb.exe`).

---

## 🚀 Quick Start / Hızlı Kurulum (Android 11+)

1. Download **`WaveTray.exe`** from **[Releases](https://github.com/sedatkrmn/WaveTray/releases)** and run it.
2. On Android, enable **Settings > Developer Options > USB Debugging**.
3. Connect over **USB once**, approve the debugging prompt, and unplug after the *"Device Ready!"* notification.
4. Enable **Auto-Connect** for automatic startup, or **Left-Click** the **Blue** tray icon.

---

## 🛡️ Requirements, Security & Known Limitations

- **Platforms:** Windows 10/11 (`x64`) receiver; Android 11+ source on the same local Wi-Fi network.
- **Networking & ADB:** Uses ADB and local network transport between your phone and PC; no cloud relay is required for audio streaming.
- **Limitations:** Rebooting the phone can require re-attaching USB to re-enable debugging; some DRM-protected apps may restrict audio capture.

---

## 🔧 Troubleshooting / Sorun Giderme

- **Device not detected:** Verify USB debugging authorization, try another cable/port, and use **Reset ADB** from the tray menu.
- **No audio output:** Confirm the Windows default playback device and check the selected buffer mode.
- **SmartScreen warning:** Unsigned community builds can trigger Windows SmartScreen; verify the release checksum before running.
- **Logs:** Inspect `%LOCALAPPDATA%\WaveTray\WaveTray.log` when opening an issue.

---

## 🛠️ Build from Source / Kaynak Koddan Derleme

Requires **Rust (MSVC toolchain)** on Windows:

```powershell
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1
cargo test
cargo build --release      # target\release\WaveTray.exe
```

---

## 📜 Third-Party Notices & License

- **scrcpy-server:** [Genymobile/scrcpy](https://github.com/Genymobile/scrcpy) (*Apache License 2.0*)
- **Android SDK Platform-Tools (ADB):** [Android Developers](https://android.com) · [AOSP Source](https://googlesource.com) (*Apache License 2.0*)

*Independent open-source project; not affiliated with Google or Genymobile.*
