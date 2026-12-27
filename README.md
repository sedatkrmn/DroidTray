<div align="center">

<img src="logo.png" alt="WaveTray Logo" width="110" />

# WaveTray

**Zero-latency, lossless wireless Android-to-Windows audio receiver for the system tray.**  
*Android cihazların sesini sıfır gecikmeyle ve kayıpsız olarak Windows görev çubuğuna aktaran kablosuz ses alıcısı.*

[![Release](https://shields.io)](https://github.com)
[![Platform](https://shields.io)](https://github.com)
[![Android](https://shields.io)](https://github.com)
[![Built with Rust](https://shields.io)](https://rust-lang.org)

<br />

<img src="SystemTray.png" alt="WaveTray System Tray States" width="540" />

</div>

---

## 🎯 Why WaveTray? / Neden WaveTray?

* **EN:** Stop taking off one side of your gaming headset just to watch videos on your Android phone between rounds—never miss round starts or Discord callouts again. Stream uncompressed audio from your phone directly to your PC headset without losing FPS.
* **TR:** Rekabetçi oyunlarda tur beklerken telefonunuzdan video veya müzik açmak için kulaklığın tek tarafını çıkarmaya ve Discord seslerini kaçırmaya son. Telefonunuzdaki sesi FPS kaybı olmadan doğrudan bilgisayar kulaklığınıza aktarın.

---

## ✨ Key Features / Öne Çıkan Özellikler

* **⚡ Zero-Latency WASAPI Engine:** Streams raw PCM audio directly to Windows WASAPI (Pro Audio thread priority) via lock-free ring buffers (`rtrb`) with selectable buffer modes—no heavy `scrcpy.exe`, FFmpeg, or SDL overhead.
* **🎵 Lossless Audio (`raw` PCM):** Uncompressed **48 kHz / 16-bit stereo** audio straight from Android 11+ devices.
* **🪶 Ultra Lightweight:** Minimal memory and CPU footprint in the background, preserving maximum gaming performance.
* **📊 Audio-Reactive RGB Equalizer:** Transforms into a live RGB equalizer in the system tray whenever audio plays on your phone.
* **🖱️ Smart Tray Controls:** Instant mute via **Middle Click**, `5%` step volume control via **Mouse Wheel Scroll**, **Auto-Connect**, **Dark Mode** context menu, automatic **Turkish / English** UI detection, and automatic Wi-Fi drop recovery.

---

## 🎨 Tray Icon States & Controls / Tepsi Durumları ve Kontroller

* 🔴 **Red (Kırmızı):** Waiting for device — connect your Android phone via USB once.
* 🔵 **Blue (Mavi):** Device ready — **Left-Click** to start wireless audio streaming.
* 🟠 **Orange (Turuncu):** Connecting or attempting automatic Wi-Fi reconnection.
* 🟢 **Solid Green (Sabit Yeşil):** Connected, currently silent or muted.
* 🌈 **Live RGB Equalizer:** Connected and actively streaming phone audio.

### Mouse Shortcuts / Fare Kısayolları

* **Left-Click (Sol Tık):** Connect / Disconnect wireless audio stream (cancels auto-reconnect if disconnected manually).
* **Middle-Click (Orta Tık):** Instant Mute / Unmute (`0%` ↔ previous volume).
* **Scroll Up / Down (Tekerlek):** Increase / Decrease app volume in `5%` steps.
* **Right-Click (Sağ Tık):** Toggle *Auto-Connect*, switch buffer mode, reset ADB connection, or exit cleanly (terminates background `adb.exe`).

---

## 🚀 Quick Start / Hızlı Kurulum (Android 11+)

1. Download the latest **`WaveTray.exe`** from **[Releases](https://github.com)** and launch it.
2. On your Android device, enable **Settings > Developer Options > USB Debugging** *(Ayarlar > Geliştirici Seçenekleri > USB Hata Ayıklama)*.
3. Plug your phone into your PC via **USB cable once**, approve the debugging prompt on your phone, and **unplug the cable** after the *"Device Ready!"* (*"Cihaz Hazır!"*) notification appears.
4. If **Auto-Connect** (*Otomatik Bağlan*) is enabled, audio starts automatically; otherwise, **Left-Click** the **Blue** tray icon.

*(Note: Both devices must be on the same local Wi-Fi network. If your phone restarts, plug in the USB cable once to re-enable wireless debugging. Log file location: `%LOCALAPPDATA%\WaveTray\WaveTray.log`)*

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

* **scrcpy-server:** [Genymobile/scrcpy](https://github.com) (*Apache License 2.0*)
* **Android SDK Platform-Tools (ADB):** [Android Developers](https://android.com) (*Apache License 2.0*)

*Independent open-source project; not affiliated with Google or Genymobile.*
<div align="center">

<img src="logo.png" alt="WaveTray Logo" width="110" />

# WaveTray

**Zero-latency, lossless wireless Android-to-Windows audio receiver for the system tray.**  
*Android cihazların sesini sıfır gecikmeyle ve kayıpsız olarak Windows görev çubuğuna aktaran kablosuz ses alıcısı.*

[![Release](https://shields.io)](https://github.com)
[![Platform](https://shields.io)](https://github.com)
[![Android](https://shields.io)](https://github.com)
[![Built with Rust](https://shields.io)](https://rust-lang.org)

<br />

<img src="SystemTray.png" alt="WaveTray System Tray States" width="540" />

</div>

---

## 🎯 Why WaveTray? / Neden WaveTray?

* **EN:** Stop taking off one side of your gaming headset just to watch videos on your Android phone between rounds—never miss round starts or Discord callouts again. Stream uncompressed audio from your phone directly to your PC headset without losing FPS.
* **TR:** Rekabetçi oyunlarda tur beklerken telefonunuzdan video veya müzik açmak için kulaklığın tek tarafını çıkarmaya ve Discord seslerini kaçırmaya son. Telefonunuzdaki sesi FPS kaybı olmadan doğrudan bilgisayar kulaklığınıza aktarın.

---

## ✨ Key Features / Öne Çıkan Özellikler

* **⚡ Zero-Latency WASAPI Engine:** Streams raw PCM audio directly to Windows WASAPI (Pro Audio thread priority) via lock-free ring buffers (`rtrb`) with selectable buffer modes—no heavy `scrcpy.exe`, FFmpeg, or SDL overhead.
* **🎵 Lossless Audio (`raw` PCM):** Uncompressed **48 kHz / 16-bit stereo** audio straight from Android 11+ devices.
* **🪶 Ultra Lightweight:** Minimal memory and CPU footprint in the background, preserving maximum gaming performance.
* **📊 Audio-Reactive RGB Equalizer:** Transforms into a live RGB equalizer in the system tray whenever audio plays on your phone.
* **🖱️ Smart Tray Controls:** Instant mute via **Middle Click**, `5%` step volume control via **Mouse Wheel Scroll**, **Auto-Connect**, **Dark Mode** context menu, automatic **Turkish / English** UI detection, and automatic Wi-Fi drop recovery.

---

## 🎨 Tray Icon States & Controls / Tepsi Durumları ve Kontroller

* 🔴 **Red (Kırmızı):** Waiting for device — connect your Android phone via USB once.
* 🔵 **Blue (Mavi):** Device ready — **Left-Click** to start wireless audio streaming.
* 🟠 **Orange (Turuncu):** Connecting or attempting automatic Wi-Fi reconnection.
* 🟢 **Solid Green (Sabit Yeşil):** Connected, currently silent or muted.
* 🌈 **Live RGB Equalizer:** Connected and actively streaming phone audio.

### Mouse Shortcuts / Fare Kısayolları

* **Left-Click (Sol Tık):** Connect / Disconnect wireless audio stream (cancels auto-reconnect if disconnected manually).
* **Middle-Click (Orta Tık):** Instant Mute / Unmute (`0%` ↔ previous volume).
* **Scroll Up / Down (Tekerlek):** Increase / Decrease app volume in `5%` steps.
* **Right-Click (Sağ Tık):** Toggle *Auto-Connect*, switch buffer mode, reset ADB connection, or exit cleanly (terminates background `adb.exe`).

---

## 🚀 Quick Start / Hızlı Kurulum (Android 11+)

1. Download the latest **`WaveTray.exe`** from **[Releases](https://github.com)** and launch it.
2. On your Android device, enable **Settings > Developer Options > USB Debugging** *(Ayarlar > Geliştirici Seçenekleri > USB Hata Ayıklama)*.
3. Plug your phone into your PC via **USB cable once**, approve the debugging prompt on your phone, and **unplug the cable** after the *"Device Ready!"* (*"Cihaz Hazır!"*) notification appears.
4. If **Auto-Connect** (*Otomatik Bağlan*) is enabled, audio starts automatically; otherwise, **Left-Click** the **Blue** tray icon.

*(Note: Both devices must be on the same local Wi-Fi network. If your phone restarts, plug in the USB cable once to re-enable wireless debugging. Log file location: `%LOCALAPPDATA%\WaveTray\WaveTray.log`)*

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

* **scrcpy-server:** [Genymobile/scrcpy](https://github.com) (*Apache License 2.0*)
* **Android SDK Platform-Tools (ADB):** [Android Developers](https://android.com) (*Apache License 2.0*)

*Independent open-source project; not affiliated with Google or Genymobile.*
