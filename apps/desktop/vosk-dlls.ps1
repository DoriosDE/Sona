#requires -Version 7
# Legt die Vosk-DLLs neben die gebaute sona-desktop.exe. Nach dem ersten Debug- und dem ersten Release-Build sowie nach jedem cargo clean ausführen.
$ErrorActionPreference = 'Stop'
$name = 'vosk-win64-0.3.45'
# Vosk veröffentlicht keine Prüfsumme. Dieser Wert stammt vom Paket mit Stand 23.12.2026.
$sha256 = 'f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b'
$targets = 'debug', 'release' | ForEach-Object { "$PSScriptRoot/../../target/$_" } | Where-Object { Test-Path "$_/sona-desktop.exe" }
if (-not $targets) { throw 'Es gibt noch keine sona-desktop.exe. Bitte zuerst bauen.' }
$temp = Join-Path ([IO.Path]::GetTempPath()) "sona-vosk-$PID"
[void](New-Item -ItemType Directory $temp)
try {
    Invoke-WebRequest "https://github.com/alphacep/vosk-api/releases/download/v0.3.45/$name.zip" -OutFile "$temp/vosk.zip"
    if ((Get-FileHash "$temp/vosk.zip" -Algorithm SHA256).Hash -ne $sha256) { throw 'Die Prüfsumme des Vosk-Pakets stimmt nicht. Es wurde nichts kopiert.' }
    Expand-Archive "$temp/vosk.zip" $temp
    foreach ($target in $targets) {
        Copy-Item "$temp/$name/*.dll" $target
        "Vosk-DLLs liegen in $((Resolve-Path $target).Path)"
    }
} finally {
    Remove-Item $temp -Recurse -Force
}
