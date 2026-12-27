# 🎧 WaveTray

**Android cihazların sesini sıfır gecikmeyle ve kayıpsız olarak Windows görev çubuğuna aktaran, Rust ile yazılmış hafif kablosuz ses alıcısı.**  
*Zero-latency, lossless wireless Android audio receiver for the Windows system tray, built in Rust.*

![WaveTray Simge Durumları](WaveTray-simgeler.png)

---

## 🎯 Neden WaveTray? / Why WaveTray?

Rekabetçi oyunlarda öldüğünüzde veya tur beklerken elinize telefonunuzu alıp kulaklığın tek tarafını çıkardığınız için **yeni turun başladığını ya da Discord'daki arkadaşlarınızın sesini kaçırmaya son!** Ayrıca bilgisayarınızda tarayıcı veya müzik uygulaması açıp FPS düşürmeden, telefonunuzdaki müziği veya videoyu kayıpsız kalitede doğrudan oyun kulaklığınızdan dinleyebilirsiniz.

* **⚡ Sıfır Gecikme (Zero-Latency WASAPI):** Gelen ses paketleri araya `scrcpy.exe`, FFmpeg veya SDL gibi ağır katmanlar girmeden doğrudan Rust'ın kilitsiz bellek tamponu (`rtrb`) üzerinden Windows ses kartına (**WASAPI — Pro Audio önceliğiyle**) basılır.
* **🎵 Kayıpsız Orijinal Ses (`raw` PCM):** Telefondaki ses hiçbir sıkıştırmaya uğramadan orijinal **48 kHz / 16-bit stereo** kalitesinde aktarılır.
* **🪶 Ultra Hafif:** Arka planda yalnızca **~3.4 MB RAM** ve **%0.1 CPU** harcar; oyun içi FPS'inizi kesinlikle etkilemez.
* **🔌 Akıllı USB Keşfi:** Telefon USB kablosuyla takıldığı an otomatik algılar, IP adresini kaydeder, `5555` portunu açar ve *"Cihaz Hazır!"* bildirimi verir.
* **📊 Sese Duyarlı Canlı İkon:** Bağlantı kurulduğunda sağ alt görev çubuğunda yalnızca telefondan gelen sese tepki veren canlı bir ekolayzıra dönüşür.

---

## 🎨 Tepsi Simgesi Renk Rehberi / Tray Icon Guide

| Renk / Color | Durum / Status | Açıklama / Description |
| :--- | :--- | :--- |
| 🔴 **Kırmızı** | Cihaz Bekleniyor | Henüz cihaz tanıtılmadı. Telefonu USB ile bağlayın. |
| 🟠 **Turuncu** | Bağlanıyor | USB cihazı yapılandırılıyor veya kablosuz bağlantı kuruluyor. |
| 🔵 **Mavi** | Hazır | Kablosuz bağlantı hazır. **Sol tıklayarak** sesi başlatabilirsiniz. |
| 🟢 **Yeşil (Hareketli)** | Aktif / Bağlı | Kayıpsız ses aktarımı aktif. Sese duyarlı ekolayzır çalışır. |

---

## 🚀 Hızlı Kurulum ve Kullanım / Quick Start

1. Sağ taraftaki **[Releases](https://github.com)** bölümünden en güncel **`WaveTray.exe`** dosyasını indirin ve çalıştırın.
2. Telefonunuzda **Ayarlar > Geliştirici Seçenekleri > USB Hata Ayıklama** ayarını açın.
3. Telefonu bir kez **USB kablosuyla** bilgisayara bağlayın ve telefon ekranında çıkan izin onayını verin.
4. Sağ alttan **"Cihaz Hazır! USB kablosunu çekebilirsiniz"** bildirimi geldikten sonra kabloyu çıkarın.
5. Görev çubuğundaki **Mavi** `WaveTray` simgesine **sol tıklayın** — telefonunuzun sesi anında kulaklığınıza gelecektir!

*(Not: Bilgisayar ve telefon aynı yerel Wi-Fi ağında olmalıdır. Telefon yeniden başlatıldığında `5555` portunu tekrar açmak için kabloyu bir kez takıp çıkarmanız yeterlidir.)*

---

## 🛠️ Kaynak Koddan Derleme / Build from Source

Projeyi kendi bilgisayarınızda derlemek için **Rust (MSVC toolchain)** kurulu olmalıdır:

```powershell
# Gerekli resmi ADB ve scrcpy-server bileşenlerini indirir
powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1

# Tek parça release sürümünü derler
cargo build --release
```
Çıktı dosyası `target\release\WaveTray.exe` konumunda oluşturulacaktır.

---

## 📜 Üçüncü Taraf Yazılımlar ve Lisans / Third-Party Software & License

* **scrcpy-server (v5.2):** [Genymobile/scrcpy](https://github.com) — *Apache License 2.0* kapsamında değiştirilmeden kullanılmıştır.
* **Android SDK Platform-Tools (ADB):** [Android Developers](https://android.com) — *Apache License 2.0 / Android SDK* koşullarına tabidir.

*Bu proje bağımsız bir açık kaynak çalışmasıdır; Google veya Genymobile ile resmi bir bağlantısı yoktur.*
