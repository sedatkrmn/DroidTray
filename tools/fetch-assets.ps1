# Resmi scrcpy 5.2 paketinden yalnizca 4 dosyayi alir: adb.exe, iki USB DLL'i ve scrcpy-server.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$version = '5.2'
$sha256  = 'f5f70ed1f7fa09577f1b6d79743623bfd52f325c5e4d3c37eec6771d8234e0fa'
$url     = "https://github.com/Genymobile/scrcpy/releases/download/v$version/scrcpy-win64-v$version.zip"

$assets = Join-Path $PSScriptRoot '..\assets'
$tmp    = Join-Path $env:TEMP "droidtray-assets-$([guid]::NewGuid())"
New-Item -ItemType Directory -Force -Path $assets, $tmp | Out-Null

try {
    $zip = Join-Path $tmp 'scrcpy.zip'
    Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sha256) { throw 'SHA-256 uyusmuyor!' }
    Expand-Archive -Path $zip -DestinationPath $tmp
    foreach ($f in 'adb.exe', 'AdbWinApi.dll', 'AdbWinUsbApi.dll', 'scrcpy-server') {
        Copy-Item (Join-Path $tmp "scrcpy-win64-v$version\$f") $assets -Force
    }
    Write-Host 'Tamam. Simdi: cargo build --release'
}
finally {
    Remove-Item -Recurse -Force $tmp
}
