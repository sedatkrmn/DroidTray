<div align="center">

<img src="logo.png" alt="DroidTray logo" width="120" />

# DroidTray

**Wireless Android-to-Windows Audio, Keyboard/Mouse Input & Clipboard Receiver**  
*Android cihazların sesini, klavye/fare girdisini ve pano içeriğini kablosuz olarak Windows'a aktaran hafif sistem tepsisi uygulaması.*

<p>
  <a href="https://github.com/sedatkrmn/DroidTray/releases/latest">
    <img src="https://img.shields.io/github/v/release/sedatkrmn/DroidTray?style=for-the-badge&label=Latest%20Release&color=2563EB" alt="Latest Release" />
  </a>
  <a href="https://github.com/sedatkrmn/DroidTray/releases">
    <img src="https://img.shields.io/github/downloads/sedatkrmn/DroidTray/total?style=for-the-badge&label=Downloads&color=7C3AED" alt="Downloads" />
  </a>
  <a href="https://github.com/sedatkrmn/DroidTray/stargazers">
    <img src="https://img.shields.io/github/stars/sedatkrmn/DroidTray?style=for-the-badge&label=Stars&color=F59E0B" alt="Stars" />
  </a>
  <a href="https://github.com/sedatkrmn/DroidTray/blob/main/LICENSE">
    <img src="https://img.shields.io/badge/License-GPLv3-DC2626?style=for-the-badge" alt="License" />
  </a>
</p>

<p>
  <a href="https://github.com/sedatkrmn/DroidTray/releases">
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Windows 10 / 11" />
  </a>
  <a href="https://developer.android.com/about/versions/11">
    <img src="https://img.shields.io/badge/Android-11%2B-3DDC84?style=for-the-badge&logo=android&logoColor=white" alt="Android 11+" />
  </a>
  <a href="https://www.rust-lang.org/">
    <img src="https://img.shields.io/badge/Rust-Edition-DEA584?style=for-the-badge&logo=rust&logoColor=black" alt="Rust" />
  </a>
  <a href="https://github.com/sedatkrmn/DroidTray/releases">
    <img src="https://img.shields.io/badge/Architecture-x64-0F766E?style=for-the-badge" alt="x64" />
  </a>
</p>

<img src="SystemTray.png" alt="DroidTray System Tray Interface" width="600" />

</div>

---

<p align="center">
  <img src="menu.png" alt="DroidTray Menu Interface" width="100%">
</p>

---

## 🎯 Overview / Genel Bakış

**DroidTray** brings Android audio streaming, keyboard/mouse input, and clipboard synchronization to Windows through a compact native system tray application. Built with Rust, powered by `adb` and `scrcpy-server`, it runs over your local network.

**Türkçe:** DroidTray; Android sesini, klavye/fare kontrolünü ve pano senkronizasyonunu tek bir kompakt Windows tepsi uygulamasında birleştirir. Yerel ağ üzerinden `adb` ve `scrcpy-server` kullanır.

---

## ✨ Features / Özellikler

### 🔊 Audio & Latency / Ses ve Gecikme
- **WASAPI Audio Output:** Direct Windows audio output using lock-free ring buffers (`rtrb`).
- **Multiple Codecs:** `Otomatik`, `Opus`, `AAC`, `FLAC`, and `RAW` (PCM).
- **Smart Auto Selection:**
  - Bluetooth active on phone: at least `35 ms` buffer + `AAC`.
  - USB / Wi-Fi (`≤50 ms`): `Opus` + `10 ms` buffer (expands if stuttering).
  - Weak Wi-Fi: `60 ms` + `AAC`, with `RAW` fallback if `AAC` fails.
- **Buffer Profiles:** `10ms (düşük)`, `20ms (standart)`, `50ms (kararlı)`, and custom range (`5–200 ms`).
- **Audio-Reactive RGB Equalizer:** Live audio visualization directly in the system tray icon.

### ⌨️ Keyboard, Mouse & Clipboard / Klavye, Fare ve Pano
- **Focus Handoff:** Switch keyboard and mouse control to Android with `Ctrl+Shift+Space`; return to Windows with `Ctrl+Alt+Esc`.
- **Input Modes:** `Otomatik` tries `UHID` first and falls back to `SDK` (keyboard-only; Turkish characters may be limited). `mouse=sdk` is not forced, and no special `Fn` workarounds are added.
- **Mouse Sensitivity:** `Otomatik` (Windows pointer speed + screen ratio), `Varsayılan` (raw `1:1`), or `Özel` (`0.10–5.00`).
- **Pano Senkronizasyonu:** Syncs Android clipboard to Windows; when focused on Android, `Ctrl+V` pastes Windows clipboard text. Turning it off disables both directions.

### 🖥️ System Tray & Interface / Tepsi Menüsü ve Arayüz
- **Native Win32 Context Menu:** Standard Win32 menu without owner-draw popups.
- **Unified Status Line:** Shows status dot, device alias or model, input path, codec, and ping (`∞` on USB). IP addresses and serial numbers stay inside **Cihazlar**.
- **Device Management:** USB and Wi-Fi support, dynamic device counter, inline rename (`✎`), remove (`✕`), and ping dots (`≤50 ms` green, `51–100 ms` / fluctuating orange, `>100 ms` / no response red).
- **Cached Refreshes & Re-Open:** Background ping updates every `10s` from a shared cache; opening/re-opening the menu does not trigger extra scans. Toggling settings keeps the menu open; **Sıfırla ve Yeniden Başlat...** and **Çıkış** close immediately.
- **Controller & Recovery:** Single controller thread with an event queue for serialized connect/reconnect, automatic USB-to-Wi-Fi transition, dark mode, TR/EN auto-detection, and `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` startup option.
- **Notifications / OSD:** Mute shortcut OSD appears centered on the active/primary monitor's working area without stealing focus; middle-click mute/unmute feedback appears next to the cursor.

---

## 🎨 System Tray States & Controls / Durumlar ve Kontroller

| Icon / Simge | State / Durum | Description / Açıklama |
| :--- | :--- | :--- |
| 🔴 | Waiting (Bekleniyor) | No device detected yet. |
| 🔵 | Ready (Mavi) | Device ready; left-click to start streaming. |
| 🟠 | Connecting (Turuncu) | Connecting or attempting automatic reconnection. |
| 🟢 | Connected (Sabit Yeşil) | Connected and silent/muted, or connected with keyboard/mouse only (audio off). |
| 🌈 | Streaming (RGB) | Audio actively streaming with live RGB equalizer. |

| Action / Hareket | Function / İşlev |
| :--- | :--- |
| **Left Click** | Connect / Disconnect |
| **Middle Click** | Mute / Unmute (notification next to cursor) |
| **Scroll Up / Down** | Volume `+5%` / `-5%` |
| **Right Click** | Open tray menu |

- Manual disconnect stops automatic reconnection after drops; plugging/unplugging the USB cable can still trigger **Otomatik Bağlan** if enabled.
- Left-click off/on applies Bluetooth or network changes during an active session.

---

## 🚀 Installation & Setup / Kurulum

<p align="left">
  <a href="https://github.com/sedatkrmn/DroidTray/releases/latest">
    <img src="https://img.shields.io/badge/Download-Windows%20Release-0078D6?style=for-the-badge&logo=windows&logoColor=white" alt="Download Windows Release" />
  </a>
</p>

1. Download **`DroidTray.exe`** from [Releases](https://github.com/sedatkrmn/DroidTray/releases/latest) and launch it.
2. On Android, enable **Developer Options > USB Debugging** (*USB Hata Ayıklama*).
3. Connect via USB for the initial handshake, approve the prompt, wait for *"Cihaz Hazır!"* (port `5555` is prepared for wireless use), then unplug to continue over Wi-Fi.
4. *(Optional — Manual IP)* In **Cihazlar**, enter an **IPv4 address only** (no port field; port `5555` is fixed). Requires prior USB initialization.
5. Enable **Otomatik Bağlan** and **Başlangıçta Çalıştır** as needed, or left-click the blue tray icon.

**Notes:** Same local Wi-Fi network required; phone reboots may require a one-time USB reconnect; for Turkish characters in `UHID`, select a Turkish physical keyboard layout in Android.

---

## ⚙️ Requirements & Limitations / Gereksinimler ve Sınırlamalar

| Component | Requirement |
| :--- | :--- |
| **Windows** | Windows 10 / 11 (`x64`) |
| **Android** | Android 11+ (same local Wi-Fi) |
| **ADB / Port** | Android Debug Bridge, TCP `5555` |
| **Audio** | WASAPI |

- **No Wireless Pairing:** Android 11 wireless debugging pairing-code flow is not supported in `1.3.0`.
- **USB First:** Initial USB debugging authorization is required; manual IP alone is not a first-time setup.
- **No AOA Mode:** Unavailable on Windows because ADB holds the USB interface.
- **Latency & DRM:** Audio latency depends on Wi-Fi quality, codec, and buffer settings (not yet benchmarked on real hardware for competitive gaming). Some DRM-protected apps may block audio capture.
- **SmartScreen:** Unsigned community builds may trigger Windows SmartScreen warnings.

---

## 🔧 Troubleshooting / Sorun Giderme

- **Device not detected:** Verify USB debugging authorization and reconnect via USB to reopen port `5555`.
- **Wireless connection fails:** Confirm port `5555` and same-network access.
- **No audio / stutter:** Check Windows default playback device, try `20ms (standart)` / `50ms (kararlı)`, or switch codecs.
- **Leftover processes:** Use **Sıfırla ve Yeniden Başlat...** or **Çıkış** to clean up `adb` / `scrcpy` processes.
- **Logs:** `%LOCALAPPDATA%\DroidTray\DroidTray.log`

---

## 🛠️ Build from Source / Kaynak Koddan Derleme

```powershell
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1
cargo test
cargo build --release
```
---

## 📜 License & Third-Party Notices / Lisans ve Üçüncü Taraf

- **DroidTray:** [GNU General Public License v3.0 (GPL-3.0)](https://github.com/sedatkrmn/DroidTray/blob/main/LICENSE)
- **adb** (Android SDK Platform-Tools) — Apache License 2.0
- **scrcpy-server** ([Genymobile/scrcpy](https://github.com/Genymobile/scrcpy)) — Apache License 2.0

---

| Bileşen / Component | Lisans / License |
| :--- | :--- |
| **DroidTray** | [GPL-3.0](LICENSE) |
| **Android SDK Platform-Tools (ADB)** | Apache License 2.0 |
| **Genymobile scrcpy-server** | Apache License 2.0 |
