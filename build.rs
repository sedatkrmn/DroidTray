//! Gömülecek dosyaları denetler; DroidTray.ico, manifest ve sürüm kaynağını üretir.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[path = "src/icon_art.rs"]
mod icon_art;

const ICON_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity type="win32" name="DroidTray" version="@VERSION@.0"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    for name in [
        "adb.exe",
        "AdbWinApi.dll",
        "AdbWinUsbApi.dll",
        "scrcpy-server",
    ] {
        let path = Path::new("assets").join(name);
        println!("cargo:rerun-if-changed={}", path.display());
        assert!(
            path.is_file(),
            "{} eksik. Önce tools/fetch-assets.ps1 betiğini çalıştırın.",
            path.display()
        );
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon_art.rs");

    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let version = env::var("CARGO_PKG_VERSION").expect("sürüm");
    let icon = out.join("DroidTray.ico");
    let manifest = out.join("DroidTray.manifest");
    let rc = out.join("DroidTray.rc");

    fs::write(&icon, build_ico()).expect("ico yazılamadı");
    fs::write(&manifest, MANIFEST.replace("@VERSION@", &version)).expect("manifest yazılamadı");
    fs::write(&rc, resource_script(&icon, &manifest, &version)).expect("rc yazılamadı");

    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_required()
        .expect("Windows kaynakları gömülemedi");
}

/// Görev Yöneticisi "FileDescription", Gezgin özellikleri ise diğer alanları gösterir.
fn resource_script(icon: &Path, manifest: &Path, version: &str) -> String {
    let quote = |p: &Path| p.display().to_string().replace('\\', "/");
    let numeric = format!("{},0", version.replace('.', ","));
    let file_version = format!("{version}.0");
    format!(
        r#"1 ICON "{icon}"
1 24 "{manifest}"

1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "DroidTray"
            VALUE "ProductName", "DroidTray"
            VALUE "InternalName", "DroidTray"
            VALUE "OriginalFilename", "DroidTray.exe"
            VALUE "FileVersion", "{file_version}"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#,
        icon = quote(icon),
        manifest = quote(manifest),
    )
}

/// Her boyut için 32 bit BMP kaydı içeren .ico dosyası.
fn build_ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = ICON_SIZES.iter().map(|&s| dib(s)).collect();
    let mut ico = Vec::new();
    for v in [0u16, 1, ICON_SIZES.len() as u16] {
        ico.extend_from_slice(&v.to_le_bytes());
    }
    let mut offset = 6 + 16 * ICON_SIZES.len() as u32;
    for (&size, image) in ICON_SIZES.iter().zip(&images) {
        let side = if size >= 256 { 0 } else { size as u8 };
        ico.extend_from_slice(&[side, side, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(image.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    ico.extend(images.concat());
    ico
}

/// BITMAPINFOHEADER + alttan üste BGRA + 1 bitlik saydamlık maskesi.
fn dib(size: u32) -> Vec<u8> {
    let rgba = icon_art::render(size, icon_art::Paint::Rainbow, &icon_art::FULL);
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(size * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]);

    let rows: Vec<&[u8]> = rgba.chunks_exact((size * 4) as usize).rev().collect();
    for row in &rows {
        for p in row.chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    let stride = size.div_ceil(32) as usize * 4;
    for row in &rows {
        let mut mask = vec![0u8; stride];
        for (x, p) in row.chunks_exact(4).enumerate() {
            if p[3] == 0 {
                mask[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend(mask);
    }
    out
}
