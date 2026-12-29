<div align="center">

<img src="logo.png" alt="DroidTray Logo" width="110" />

# DroidTray

**Wireless Android-to-Windows audio, keyboard/mouse input, and clipboard receiver for the Windows system tray.**  
*Android cihazların ses, klavye/fare girdisi ve pano içeriğini Windows görev çubuğuna aktaran kablosuz tepsi uygulaması.*

[![License](https://img.shields.io/badge/License-GPLv3-dc2626?style=flat-square)](https://github.com/sedatkrmn/WaveTray/blob/main/LICENSE)
[![Release](https://img.shields.io/github/v/release/sedatkrmn/DroidTray?label=Release&color=dc2626&style=flat-square)](https://github.com/sedatkrmn/WaveTray/releases)
[![Downloads](https://img.shields.io/github/downloads/sedatkrmn/DroidTray/total?label=Downloads&color=dc2626&style=flat-square)](https://github.com/sedatkrmn/WaveTray/releases)
[![GitHub Repo stars](https://img.shields.io/github/stars/sedatkrmn/DroidTray?style=flat-square&color=dc2626&labelColor=374151)](https://github.com/sedatkrmn/DroidTray/stargazers)
[![Last Commit](https://img.shields.io/github/last-commit/sedatkrmn/DroidTray?label=Last%20Commit&color=dc2626&style=flat-square)](https://github.com/sedatkrmn/DroidTray/commits)
[![Issues](https://img.shields.io/github/issues/sedatkrmn/DroidTray?label=Issues&color=dc2626&style=flat-square)](https://github.com/sedatkrmn/DroidTray/issues)
[![Rust](https://img.shields.io/badge/Language-Rust-dc2626?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Android](https://img.shields.io/badge/Android-11%2B-dc2626?style=flat-square&logo=android&logoColor=white)](https://developer.android.com/about/versions)
[![Windows](https://img.shields.io/badge/Windows-10%2F11-dc2626?style=flat-square&logo=windows&logoColor=white)](https://www.microsoft.com/)

<img src="SystemTray.png" alt="DroidTray System Tray States" width="520" />

</div>

---

## 🎯 About DroidTray / DroidTray Nedir?

- **EN:** DroidTray brings Android audio, keyboard/mouse input, and clipboard sync into a compact, standard Win32 system tray app—built with Rust and powered by `adb` and `scrcpy-server` over your local network.
- **TR:** DroidTray; Android sesini, klavye/fare kontrolünü ve pano senkronizasyonunu tek bir kompakt Win32 görev çubuğu uygulamasında toplar. Yerel ağ üzerinden `adb` ve `scrcpy-server` kullanarak çalışır.

---

## ✨ Key Features / Öne Çıkan Özellikler

### Audio & Latency / Ses ve Gecikme
- **WASAPI Audio Output:** Streams audio to Windows WASAPI with lock-free ring buffers (`rtrb`).
- **Codec Options:** `Otomatik`, `Opus`, `AAC`, `FLAC`, and `RAW` (PCM).
- **Smart Auto Selection:** If Bluetooth audio is active on the phone, selects at least `35 ms` + `AAC`. On USB or Wi-Fi (`≤50 ms`), selects `Opus` + `10 ms` (expands if stuttering). On weaker Wi-Fi, selects `60 ms` + `AAC` (falls back to `RAW` if `AAC` fails to start).
- **Buffer Profiles:** `10ms (düşük)`, `20ms (standart)`, `50ms (kararlı)`, plus custom range (`5–200 ms`).
- **Audio-Reactive RGB Equalizer:** Displays live audio levels directly in the tray icon.

### Input & Clipboard / Girdi ve Pano
- **Focus Handoff:** Switch keyboard and mouse control to Android with the configured shortcut (default `Ctrl+Shift+Space`); return to Windows with `Ctrl+Alt+Esc`.
- **Input Modes:** `Otomatik` tries `UHID` first and falls back to `SDK` (keyboard-only; Turkish characters may be limited). `mouse=sdk` is not forced, and no special `Fn` workarounds are added. `AOA` is not included in this build (ADB holds the USB interface on Windows).
- **Mouse Sensitivity:** `Otomatik` (Windows speed + screen ratio), `Varsayılan` (raw `1:1`), or `Özel` (`0.10–5.00`).
- **Pano Senkronizasyonu:** Syncs phone clipboard to Windows; when focused on Android, `Ctrl+V` pastes Windows clipboard text. Turning it off disables both directions.

### Tray Menu & OSD / Tepsi Menüsü ve OSD
- **Standard Win32 Menu:** Compact, readable layout without owner-draw popups.
- **Unified Top Status Line:** Shows colored status dot, device alias (or model name), input path, codec, and ping (`∞` on USB). IP addresses and serial numbers stay strictly inside **Cihazlar**.
- **Dynamic Device Counter:** Displays the live device count (`0, 1, 2, 3, 4...`) in the left gutter of **Cihazlar**.
- **Cached Refreshes:** Menu open and re-open never trigger extra pings or ADB scans; ping updates every `10s` in the background from a shared cache, and **Yenile** rescans on demand.
- **Standard Re-Open:** Toggling settings keeps the menu open via standard `TrackPopupMenu` re-open; outside click or `Esc` closes it in one step. **Sıfırla ve Yeniden Başlat...** and **Çıkış** close immediately.
- **Mute OSD vs. Middle-Click Feedback:** The mute shortcut OSD opens centered on the active/primary monitor's working area without stealing focus (`SWP_NOACTIVATE`). Middle-click mute/unmute feedback appears next to the cursor.
- **Dark Mode & Localization:** Supports dark theme menus and automatic **TR / EN** UI detection.

### Devices, Startup & Recovery / Cihazlar, Başlangıç ve Kurtarma
- **Cihazlar Submenu:** Lists `∞ [USB]` and `[Wi-Fi]` devices with ping dots (green `≤50 ms`, orange `51–100 ms` or fluctuating, red `>100 ms` / no response), inline rename (`✎`), and remove (`✕`).
- **Single Controller Thread:** Connection and reconnection flows are serialized through a single controller thread and event queue.
- **Otomatik Bağlan & USB ↔ Wi-Fi Transition:** Connected USB devices work immediately over USB and prepare port `5555` for wireless use; unplugging switches to the same phone's Wi-Fi address.
- **Başlangıçta Çalıştır:** Optional Windows startup entry via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`DroidTray`).
- **Clean Reset & Process Management:** Changing codec, buffer, input, or clipboard recreates the session and closes active `scrcpy.exe` processes. **Sıfırla ve Yeniden Başlat...** also resets the ADB server while keeping settings and aliases.

---

## 🎨 Tray Icon States & Controls / Tepsi Durumları ve Kontroller

| State / Durum | Meaning / Anlamı |
| :--- | :--- |
| 🔴 Red (Kırmızı) | Waiting for device; no device detected yet. |
| 🔵 Blue (Mavi) | Device ready; **Left-Click** to start streaming. |
| 🟠 Orange (Turuncu) | Connecting or attempting automatic reconnection. |
| 🟢 Solid Green (Sabit Yeşil) | Connected and silent/muted, or connected with keyboard/mouse only (audio disabled). |
| 🌈 Live RGB Equalizer | Connected and actively streaming audio. |

### Mouse Shortcuts / Fare Kısayolları
- **Left-Click:** Connect or disconnect. Manual disconnect stops auto-reconnect after drops (note: plugging/unplugging the USB cable can still trigger **Otomatik Bağlan** if enabled). Use left-click off/on to apply mid-session Bluetooth or network changes.
- **Middle-Click:** Mute / Unmute (`0%` ↔ previous volume) with a notification next to the cursor.
- **Scroll Up / Down:** Adjust volume in `5%` steps.
- **Right-Click:** Open the compact tray menu (**Cihazlar**, **Ses Aktarımı**, **Klavye, Fare & Pano**, **Pano Senkronizasyonu**, **Otomatik Bağlan**, **Başlangıçta Çalıştır**, **Sıfırla ve Yeniden Başlat...**, **Çıkış**).

---

## 🚀 First-Time Setup & Usage / İlk Kurulum ve Kullanım

> **Important:** On first launch, DroidTray does **not** discover your phone automatically. Android 11+ wireless debugging **pairing** is **not** supported in `1.3.0`.

1. Download **`DroidTray.exe`** from **[Releases](https://github.com/sedatkrmn/DroidTray/releases)** and launch it.
2. On your Android phone, open **Settings > Developer Options** and enable **USB Debugging** (*USB Hata Ayıklama*).
3. Connect using USB for the initial handshake:
   - Plug the phone into your PC via USB cable and approve the debugging prompt on the phone.
   - DroidTray configures port `5555` for wireless access and shows the *"Cihaz Hazır!"* notification.
   - Unplug the cable to continue over Wi-Fi.
4. *(Optional — Manual IP after USB setup)* Open **Cihazlar** and enter the phone's **IPv4 address only** (port entry is not supported; port **`5555`** is fixed). Manual IP alone is not a first-time setup method because port `5555` must already be opened via USB.
5. Enable **Otomatik Bağlan** (and **Başlangıçta Çalıştır** if desired), or **Left-Click** the **Blue** tray icon to start.

**Notes:**
- Phone and PC must be on the same local Wi-Fi network.
- Rebooting the phone can require a one-time USB reconnect to reopen port `5555`.
- For Turkish characters in `UHID` mode, select a Turkish physical keyboard layout in Android settings.
- Log file: `%LOCALAPPDATA%\DroidTray\DroidTray.log`

---

## 🛡️ Requirements & Known Limitations / Gereksinimler ve Sınırlamalar

- **Platforms:** Windows 10/11 (`x64`) receiver; Android 11+ source on the same local network.
- **No Wireless Pairing:** Android 11 wireless debugging pairing code flow is not supported; USB debugging is required first.
- **Fixed Port for Manual IP:** Manual IP dialog accepts IPv4 addresses only and always connects on port `5555`.
- **No AOA Mode:** `AOA` is unavailable on Windows because ADB holds the USB interface.
- **Audio & Performance Notes:** End-to-end latency depends on local Wi-Fi quality, codec, and buffer mode (not yet benchmarked for competitive gaming claims on real hardware). Some DRM-protected apps may restrict audio capture.
- **SmartScreen:** Unsigned community builds can trigger Windows SmartScreen; verify the release before running.

---

## 🔧 Troubleshooting / Sorun Giderme

- **Device not detected:** Verify **USB Debugging** authorization, reconnect via USB to reopen port `5555`, try another cable/port, or run **Sıfırla ve Yeniden Başlat...**.
- **No audio or stutter:** Check your Windows default playback device, switch between `10ms (düşük)`, `20ms (standart)`, and `50ms (kararlı)`, or try another codec.
- **Leftover processes:** Use **Sıfırla ve Yeniden Başlat...** or **Çıkış** to clean up `adb.exe` / `scrcpy.exe`.
- **Diagnostics:** Include `%LOCALAPPDATA%\DroidTray\DroidTray.log` when opening a GitHub issue.

---

## 🛠️ Build from Source / Kaynak Koddan Derleme

Requires **Rust** (Windows `MSVC` toolchain is listed as target; `1.3.0` release binaries were cross-compiled on Linux with GNU tools and MSVC has not yet been tested):

```powershell
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1
cargo test
cargo build --release      # target\release\DroidTray.exe

## 📜 License & Third-Party Notices / Lisans ve Üçüncü Taraf

- **DroidTray:** [GNU General Public License v3.0 (GPL-3.0)](https://github.com/sedatkrmn/DroidTray/blob/main/LICENSE)
- **adb** (Android SDK Platform-Tools) — *Apache License 2.0*
- **scrcpy-server** ([Genymobile/scrcpy](https://github.com/Genymobile/scrcpy)) — *Apache License 2.0*
