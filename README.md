&#x20;\<div align="center">

\<img src="logo.png" alt="WaveTray Logo" width="120" />

# WaveTray

**Wireless Android-to-Windows Audio, Keyboard/Mouse Input & Clipboard Receiver**

Android cihazların sesini, klavye/fare girdisini ve pano içeriğini kablosuz olarak Windows'a aktaran hafif sistem tepsisi uygulaması.

\<p>
\<a href="[https://github.com/sedatkrmn/WaveTray/releases/latest](https://github.com/sedatkrmn/WaveTray/releases/latest)">\<img src="[https://img.shields.io/github/v/release/sedatkrmn/WaveTray?style=for-the-badge&label=Latest%20Release](https://img.shields.io/github/v/release/sedatkrmn/WaveTray?style=for-the-badge\&label=Latest%20Release)" />\</a>
\<a href="[https://github.com/sedatkrmn/WaveTray/releases](https://github.com/sedatkrmn/WaveTray/releases)">\<img src="[https://img.shields.io/github/downloads/sedatkrmn/WaveTray/total?style=for-the-badge&label=Downloads](https://img.shields.io/github/downloads/sedatkrmn/WaveTray/total?style=for-the-badge\&label=Downloads)" />\</a>
\<a href="[https://github.com/sedatkrmn/WaveTray/stargazers](https://github.com/sedatkrmn/WaveTray/stargazers)">\<img src="[https://img.shields.io/github/stars/sedatkrmn/WaveTray?style=for-the-badge&label=Stars](https://img.shields.io/github/stars/sedatkrmn/WaveTray?style=for-the-badge\&label=Stars)" />\</a>
\<a href="LICENSE">\<img src="[https://img.shields.io/github/license/sedatkrmn/WaveTray?style=for-the-badge&label=License](https://img.shields.io/github/license/sedatkrmn/WaveTray?style=for-the-badge\&label=License)" />\</a>
\</p>

\<p>
\<a href="[https://github.com/sedatkrmn/WaveTray/releases](https://github.com/sedatkrmn/WaveTray/releases)">\<img src="[https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=for-the-badge&logo=windows&logoColor=white](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=for-the-badge\&logo=windows\&logoColor=white)" />\</a>
\<img src="[https://img.shields.io/badge/Android-11%2B-3DDC84?style=for-the-badge&logo=android&logoColor=white](https://img.shields.io/badge/Android-11%2B-3DDC84?style=for-the-badge\&logo=android\&logoColor=white)" />
\<img src="[https://img.shields.io/badge/Architecture-x64-555555?style=for-the-badge](https://img.shields.io/badge/Architecture-x64-555555?style=for-the-badge)" />
\</p>

\<img src="SystemTray.png" alt="WaveTray System Tray Interface" width="600" />

\</div>

---

## 🎯 Overview

**WaveTray** brings Android audio streaming, keyboard/mouse input, and clipboard synchronization to Windows through a compact native system tray application.

Built with **Rust**, powered by `adb` and `scrcpy-server`, and designed to work over your local network.

**Türkçe:** WaveTray; Android sesini, klavye/fare kontrolünü ve pano senkronizasyonunu tek bir kompakt Windows uygulamasında birleştirir. Yerel ağ üzerinden ADB ve scrcpy-server kullanır.

## ✨ Features

### 🔊 Audio & Latency

- **WASAPI Audio Output:** Direct Windows audio output using lock-free ring buffers (`rtrb`).
- **Multiple Codecs:** Automatic, Opus, AAC, FLAC and RAW (PCM).
- **Smart Auto Selection:**
  - Bluetooth: At least 35 ms buffer + AAC.
  - USB / Wi-Fi (≤50 ms): Opus + 10 ms buffer.
  - Weak Wi-Fi: 60 ms + AAC, with RAW fallback if AAC fails.
- **Adjustable Buffer:** Low (10 ms), Standard (20 ms), Stable (50 ms) and custom values (5–200 ms).
- **Audio-Reactive RGB Equalizer:** Live audio visualization directly in the system tray icon.

### ⌨️ Keyboard, Mouse & Clipboard

- **Focus Handoff:** Switch keyboard and mouse control to Android using `Ctrl+Shift+Space`.
- **Return to Windows:** `Ctrl+Alt+Esc`.
- **Input Modes:**
  - Automatic: Tries UHID first and falls back to SDK.
  - SDK: Keyboard-only mode; Turkish characters may be limited.
- **Mouse Sensitivity:**
  - Automatic: Windows pointer speed + screen ratio.
  - Default: Raw 1:1.
  - Custom: Adjustable from 0.10 to 5.00.
- **Clipboard Synchronization:** Android clipboard transfers to Windows. When Android has input focus, `Ctrl+V` pastes Windows clipboard text.
- Disabling clipboard synchronization disables both directions.

### 🖥️ System Tray & Interface

- Native Win32 context menu.
- Unified status line displaying:
  - Connection status.
  - Device alias or model.
  - Input connection path.
  - Active audio codec.
  - Connection ping.
- IP addresses and serial numbers are displayed only in the Devices menu.
- Dynamic connected-device counter.
- Background ping updates every 10 seconds using a shared cache.
- Manual device scanning through Refresh.
- Menu remains open when changing settings.
- Dark mode support.
- Automatic Turkish / English interface detection.
- Non-intrusive mute notifications without stealing focus.

### 📱 Device Management & Connection

- USB and Wi-Fi device support.
- Multiple device management.
- Device renaming and removal.
- Connection status indicators:
  - 🟢 Green: ≤50 ms.
  - 🟠 Orange: 51–100 ms or fluctuating.
  - 🔴 Red: >100 ms or no response.
- Single controller thread for serialized connection and reconnection.
- Automatic USB-to-Wi-Fi transition.
- USB connection prepares port `5555` for wireless access.
- Automatic reconnection support.
- Optional Windows startup entry.
- Session recovery and ADB process management.

---

## 🎨 System Tray States

| Icon | Status     | Description                                       |
| :--: | ---------- | ------------------------------------------------- |
|  🔴  | Waiting    | No device detected.                               |
|  🔵  | Ready      | Device detected and ready to connect.             |
|  🟠  | Connecting | Connecting or reconnecting.                       |
|  🟢  | Connected  | Connected but muted or audio disabled.            |
|  🌈  | Streaming  | Audio actively streaming with live RGB equalizer. |

### Mouse Controls

| Action       | Function              |
| ------------ | --------------------- |
| Left Click   | Connect / Disconnect  |
| Middle Click | Mute / Unmute         |
| Scroll Up    | Increase volume by 5% |
| Scroll Down  | Decrease volume by 5% |
| Right Click  | Open settings menu    |

**Additional behavior:**

- Manual disconnect stops automatic reconnection after connection drops.
- USB cable insertion/removal can still trigger automatic connection if enabled.
- Left-click off/on applies Bluetooth or network changes during an active session.

---

## 🚀 Installation & Setup

### 1. Download

Download the latest Windows executable:

\<p align="center"> \<a href="[https://github.com/sedatkrmn/WaveTray/releases/latest](https://github.com/sedatkrmn/WaveTray/releases/latest)"> \<img src="[https://img.shields.io/badge/Download-Windows%20Release-0078D6?style=for-the-badge&logo=windows&logoColor=white](https://img.shields.io/badge/Download-Windows%20Release-0078D6?style=for-the-badge\&logo=windows\&logoColor=white)" /> \</a> \</p>

Download `DroidTray.exe` from the Releases page and launch it.

### 2. Enable USB Debugging

On your Android device:

1. Open Settings.
2. Go to Developer Options.
3. Enable USB Debugging.
4. Connect your phone to your PC using a USB cable.
5. Approve the USB debugging authorization prompt.

### 3. Establish Wireless Connection

- WaveTray configures port `5555` for wireless access.
- Wait for the **"Cihaz Hazır!"** notification.
- Disconnect the USB cable.
- The device can now continue over Wi-Fi.

### 4. Optional: Manual IP Connection

Open the **Devices** submenu and enter your phone's IPv4 address.

- IPv4 address only.
- Port entry is not supported.
- Port `5555` is fixed.
- USB initialization is required before using manual IP.

### 5. Enable Automatic Connection

Enable:

- **Otomatik Bağlan:** Automatically reconnect devices.
- **Başlangıçta Çalıştır:** Launch with Windows.

Alternatively, left-click the blue system tray icon to start streaming.

### Important Notes

- PC and Android must be connected to the same local Wi-Fi network.
- Rebooting the phone may require reconnecting through USB to reopen port `5555`.
- For Turkish characters in UHID mode, select a Turkish physical keyboard layout in Android settings.

---

## ⚙️ Requirements & Limitations

| Component     | Requirement                      |
| ------------- | -------------------------------- |
| Windows       | Windows 10 / 11                  |
| Architecture  | x64                              |
| Android       | Android 11+                      |
| Connection    | USB initialization + local Wi-Fi |
| ADB           | Android Debug Bridge             |
| Audio         | WASAPI                           |
| Wireless Port | TCP 5555                         |

### Known Limitations

- **Wireless Pairing:** Android 11 wireless debugging pairing-code flow is not supported in version 1.3.0.
- **USB Required:** Initial USB debugging authorization is required.
- **Fixed Port:** Manual IP connections always use port `5555`.
- **AOA Mode:** Android Open Accessory mode is unavailable because ADB holds the USB interface on Windows.
- **Audio Latency:** Depends on Wi-Fi quality, codec and buffer configuration. Competitive gaming latency has not yet been benchmarked on real hardware.
- **DRM:** Some DRM-protected applications may restrict audio capture.
- **SmartScreen:** Unsigned community builds may trigger Windows SmartScreen warnings. Verify releases before running.

---

## 🔧 Troubleshooting

| Problem                   | Solution                                                                    |
| ------------------------- | --------------------------------------------------------------------------- |
| Device not detected       | Check USB debugging authorization and reconnect via USB.                    |
| Wireless connection fails | Verify that port `5555` is available and both devices use the same network. |
| No audio                  | Check the Windows default playback device.                                  |
| Audio stuttering          | Try 20 ms or 50 ms buffer profiles.                                         |
| Audio codec failure       | Switch to another codec.                                                    |
| Leftover processes        | Use Reset & Restart or Exit to clean up ADB / scrcpy processes.             |

### Log Files

For diagnostics, check:

```text
%LOCALAPPDATA%\DroidTray\DroidTray.log
```

When reporting a bug, include the log file whenever possible.

---

## 🛠️ Build from Source

### Requirements

- Rust toolchain.
- Windows MSVC toolchain (listed target; not yet tested with the 1.3.0 release build).
- PowerShell.
- Required ADB and scrcpy-server assets.

### Build

```powershell
# Fetch required assets
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1

# Run tests
cargo test

# Build release
cargo build --release
```

Output:

```text
target\release\DroidTray.exe
```

**Build note:** Version 1.3.0 release binaries were cross-compiled on Linux using GNU tools. Windows MSVC has not yet been tested.

---

## 📜 License & Third-Party Notices

WaveTray is licensed under the **GNU General Public License v3.0 (GPL-3.0)**.

| Component                        | License            |
| -------------------------------- | ------------------ |
| WaveTray                         | GPL-3.0            |
| Android SDK Platform-Tools (ADB) | Apache License 2.0 |
| Genymobile scrcpy-server         | Apache License 2.0 |

See the [LICENSE](LICENSE) file for details.

---

## ⭐ Support the Project

If you find WaveTray useful:

- ⭐ Star this repository.
- 🐛 Report bugs through GitHub Issues.
- 💡 Suggest new features.
- 🔄 Share the project.

\<p align="center">
\<a href="[https://github.com/sedatkrmn/WaveTray/stargazers](https://github.com/sedatkrmn/WaveTray/stargazers)">
\<img src="[https://img.shields.io/badge/⭐\_Star-WaveTray-yellow?style=for-the-badge](https://img.shields.io/badge/⭐_Star-WaveTray-yellow?style=for-the-badge)" />
\</a>
\<a href="[https://github.com/sedatkrmn/WaveTray/issues](https://github.com/sedatkrmn/WaveTray/issues)">
\<img src="[https://img.shields.io/badge/Report-a_Bug-red?style=for-the-badge&logo=github](https://img.shields.io/badge/Report-a_Bug-red?style=for-the-badge\&logo=github)" />
\</a>
\</p>

\<div align="center">

**WaveTray — Android connectivity, directly from your Windows system tray.**

\</div>
