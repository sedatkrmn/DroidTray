<div align="center">

<img src="logo.png" alt="DroidTray Logo" width="110" />

# DroidTray

**Low-latency wireless Android-to-Windows audio, input, and clipboard receiver for the system tray.**  
*Android cihazların sesini, girişini ve panosunu düşük gecikmeyle Windows görev çubuğuna aktaran kablosuz tepsi uygulaması.*

[![License](https://img.shields.io/github/license/sedatkrmn/DroidTray?label=License)](https://github.com/sedatkrmn/DroidTray/blob/main/LICENSE)
[![Release](https://img.shields.io/github/v/release/sedatkrmn/DroidTray?label=Release)](https://github.com/sedatkrmn/DroidTray/releases)
[![Downloads](https://img.shields.io/github/downloads/sedatkrmn/DroidTray/total?label=Downloads)](https://github.com/sedatkrmn/DroidTray/releases)
[![Stars](https://img.shields.io/github/stars/sedatkrmn/DroidTray?style=flat)](https://github.com/sedatkrmn/DroidTray/stargazers)  
[![Last Commit](https://img.shields.io/github/last-commit/sedatkrmn/DroidTray?label=Last%20Commit)](https://github.com/sedatkrmn/DroidTray/commits)
[![Issues](https://img.shields.io/github/issues/sedatkrmn/DroidTray?label=Issues)](https://github.com/sedatkrmn/DroidTray/issues)
![Rust](https://img.shields.io/badge/Language-Rust-orange?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Android-0078D6?logo=windows&logoColor=white)

<img src="SystemTray.png" alt="DroidTray System Tray States" style="width: 50%; max-width: 50px; height: auto;" />
</div>

---

## 🎯 Why DroidTray? / Neden DroidTray?

- **EN:** Listen to your Android phone through your Windows headset between rounds without taking off a cup or missing Discord callouts, while keeping audio, input, and clipboard controls one click away in the tray.
- **TR:** Rekabetçi oyunlarda tur aralarında telefonunuzdaki sesi kulaklığı çıkarmadan ve Discord çağrılarını kaçırmadan dinleyin; ses, girdi ve pano ayarlarını tepsi menüsünden yönetin.

---

## ✨ Key Features / Öne Çıkan Özellikler

- **⚡ Low-Latency Audio Pipeline:** Streams audio to Windows with selectable buffer profiles (`10ms (düşük)`, `20ms (standart)`, `50ms (kararlı)`), Opus codec support, and lock-free ring buffers (`rtrb`).
- **⌨️ UHID Input & Clipboard:** Prioritizes `UHID` input (without forcing `mouse=sdk` or special `Fn` workarounds), mouse sensitivity/toggle shortcuts, and **Pano Senkronizasyonu**.
- **📋 Compact Win32 Tray Menu:** Shows device name/alias in the top status line (IPs stay inside **Cihazlar**), a dynamic `0–4+` device counter in the **Cihazlar** gutter, cached refreshes without extra pings, and standard `TrackPopupMenu` re-open for toggles.
- **🪟 Centered Non-Intrusive Mute OSD:** Displays the mute shortcut OSD centered on the active/primary monitor's working area without stealing focus.
- **🚀 Startup & Recovery:** Includes **Başlangıçta Çalıştır** (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), **Otomatik Bağlan**, **Sıfırla ve Yeniden Başlat...**, and automatic reconnect recovery after Wi-Fi drops.

---

## 🎨 Tray Icon States & Controls / Tepsi Durumları ve Kontroller

| State / Durum | Meaning / Anlamı |
| :--- | :--- |
| 🔴 Red (Kırmızı) | Waiting for device; connect via USB once. |
| 🔵 Blue (Mavi) | Device ready; **Left-Click** to start streaming. |
| 🟠 Orange (Turuncu) | Connecting or attempting automatic reconnection. |
| 🟢 Solid Green (Sabit Yeşil) | Connected, currently silent or muted. |
| 🌈 Live RGB Equalizer | Connected and actively streaming audio. |

### Mouse Shortcuts & Menu Actions / Fare Kısayolları ve Menü

- **Left-Click:** Connect or disconnect the wireless stream (manual disconnect cancels auto-reconnect).
- **Middle-Click:** Mute / Unmute (`0%` ↔ previous volume) with centered OSD.
- **Scroll Up / Down:** Adjust volume in `5%` steps.
- **Right-Click:** Open the compact tray menu: **Cihazlar** (with count, rename `✎`, disconnect `✕`, custom IP), **Ses Aktarımı** (buffer, codec, mute shortcut), **Klavye, Fare & Pano** (input mode, toggle shortcut, mouse sensitivity), **Pano Senkronizasyonu**, **Otomatik Bağlan**, **Başlangıçta Çalıştır**, **Sıfırla ve Yeniden Başlat...**, and **Çıkış**.

---

## 🚀 Quick Start / Hızlı Kurulum (Android 11+)

1. Download **`DroidTray.exe`** from **[Releases](https://github.com/sedatkrmn/DroidTray/releases)** and run it.
2. On Android, enable **Settings > Developer Options > USB Debugging**.
3. Connect over **USB once**, approve the debugging prompt, and unplug after the *"Device Ready!"* notification.
4. Enable **Otomatik Bağlan** (and **Başlangıçta Çalıştır** if desired), or **Left-Click** the **Blue** tray icon.

---

## 🛡️ Requirements, Security & Known Limitations

- **Platforms:** Windows 10/11 (`x64`) receiver; Android 11+ source on the same local Wi-Fi network.
- **Networking & ADB:** Uses ADB and local network transport between your phone and PC; no cloud relay is required.
- **Limitations:** Rebooting the phone can require re-attaching USB to re-enable debugging; some DRM-protected apps may restrict audio capture.

---

## 🔧 Troubleshooting / Sorun Giderme

- **Device not detected:** Verify USB debugging authorization, try another cable/port, and use **Sıfırla ve Yeniden Başlat...** from the tray menu.
- **No audio output:** Confirm the Windows default playback device and check **Ses Tamponu** / **Codec**.
- **SmartScreen warning:** Unsigned community builds can trigger Windows SmartScreen; verify the release checksum before running.
- **Logs:** Inspect `%LOCALAPPDATA%\DroidTray\DroidTray.log` when opening an issue.

---

## 🛠️ Build from Source / Kaynak Koddan Derleme

Requires **Rust (MSVC toolchain)** on Windows:

```powershell
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1
cargo test
cargo build --release      # target\release\DroidTray.exe
