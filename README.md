# WaveTray

## Derleme (Windows, Rust + MSVC araçları)
    powershell -ExecutionPolicy Bypass -File tools\fetch-assets.ps1
    cargo test
    cargo build --release      # target\release\WaveTray.exe

## İlk kullanım
1. Telefonda Geliştirici Seçenekleri > USB hata ayıklamayı açın.
2. WaveTray.exe'yi çalıştırın, telefonu USB ile bağlayın, telefondaki onayı verin.
3. "Cihaz Hazır!" bildiriminden sonra kabloyu çekip mavi simgeye tıklayın.

Telefon ve PC aynı yerel ağda olmalı. Telefon yeniden başlarsa bir kez daha USB gerekir.
Günlük dosyası: %LOCALAPPDATA%\WaveTray\WaveTray.log

## Gerçek cihazda denenecekler
- [ ] USB tanıtma ve bildirim
- [ ] Kablo çekildikten sonra mavi simge ve sol tıkla bağlanma
- [ ] Hata ayıklamayı kapatıp 15 sn içinde yeniden açma
- [ ] Üç tampon modunda takılma ve gecikme
- [ ] Ses sürerken varsayılan çıkış aygıtını değiştirme
- [ ] Görev Yöneticisi'nde RAM / CPU (WaveTray.exe ve adb.exe ayrı ayrı)
- [ ] Çıkış sonrası adb.exe kalmaması

## Üçüncü taraf
adb (Android SDK Platform-Tools) ve scrcpy-server (Apache-2.0, Genymobile/scrcpy).
