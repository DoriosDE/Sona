#Requires -Version 7
# Testet ein ganzes Diktat ohne Sprechen: Kürzel, Aufnahme, Vosk, Einfügen. Braucht einen entsperrten Desktop.
$ErrorActionPreference = 'Stop'
if (Get-Process sona-desktop -ErrorAction Ignore) { throw 'Sona läuft bereits. Bitte zuerst beenden.' }
Add-Type -AssemblyName System.Speech, System.Windows.Forms
Add-Type -Namespace Sona -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
'@
$F23 = 0x86
$F24 = 0x87
function Send-Tap([byte]$Key) {
    [Sona.Native]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 80
    [Sona.Native]::keybd_event($Key, 0, 2, [UIntPtr]::Zero)
}
function Wait-Until([int]$Seconds, [scriptblock]$Done) {
    $end = (Get-Date).AddSeconds($Seconds)
    while (-not (& $Done)) {
        if ((Get-Date) -gt $end) { return $false }
        [Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 20
    }
    $true
}

$root = (Resolve-Path "$PSScriptRoot/../..").Path
cargo build --locked --manifest-path "$PSScriptRoot/Cargo.toml"
if ($LASTEXITCODE) { throw 'Der Build ist fehlgeschlagen.' }

$base = Join-Path ([IO.Path]::GetTempPath()) "sona-diktat-$PID"
$voice = [System.Speech.Synthesis.SpeechSynthesizer]::new()
$voice.SelectVoice('Microsoft Hedda Desktop')
$voice.SetOutputToWaveFile("$base.wav")
$voice.Speak('Wir treffen uns am Dienstag, nein, am Mittwoch um vierzehn Uhr.')
$voice.Dispose()

$environment = @{
    SONA_AUDIO_FILE   = "$base.wav"
    SONA_HOTKEY       = 'f24'
    SONA_HOTKEY_MODE  = 'both'
    # Eine eigene, noch fehlende Datei: Es gelten die Standardwerte, also Vosk ohne Korrektur.
    SONA_SETTINGS     = "$base.json"
    SONA_VOSK_LIBRARY = $env:SONA_VOSK_LIBRARY ?? 'C:\Sona\Vosk\libvosk.dll'
    SONA_VOSK_MODEL   = $env:SONA_VOSK_MODEL ?? 'C:\Sona\Modelle\vosk-model-small-de-0.15'
}
$form = [Windows.Forms.Form]@{ Text = 'Sona-Test'; Width = 700; Height = 120; TopMost = $true; StartPosition = 'CenterScreen' }
$box = [Windows.Forms.TextBox]@{ Dock = 'Fill'; Multiline = $true }
$form.Controls.Add($box)
$app = $null
try {
    $app = Start-Process "$root/target/debug/sona-desktop.exe" -Environment $environment -PassThru -WindowStyle Hidden -RedirectStandardError "$base.log"
    # Solange das Modell lädt, lehnt Sona Diktate ab. Diese Meldung ist die letzte von Vosk beim Laden.
    $loading = Get-Date
    $loaded = Wait-Until 60 { $app.HasExited -or (Select-String 'Loading winfo' "$base.log" -Quiet) }
    if ($app.HasExited) { throw 'Sona hat sich beim Start beendet.' }
    if (-not $loaded) { throw 'Das Vosk-Modell war nach 60 Sekunden nicht geladen.' }
    'Modell geladen nach {0:n1} s' -f ((Get-Date) - $loading).TotalSeconds
    [void](Wait-Until 1 { $false })
    $form.Show()
    # Windows gibt den Vordergrund nur dem Prozess, von dem die letzte Eingabe kam.
    $front = Wait-Until 5 {
        Send-Tap $F23
        $form.Activate()
        [void][Sona.Native]::SetForegroundWindow($form.Handle)
        [void]$box.Focus()
        [Sona.Native]::GetForegroundWindow() -eq $form.Handle
    }
    if (-not $front) { throw 'Das Testfenster kam nicht in den Vordergrund.' }
    Send-Tap $F24
    [void](Wait-Until 30 { $box.Text })
    $expected = 'wir treffen uns am dienstag nein am mittwoch um vierzehn uhr'
    if ($box.Text.Trim() -ne $expected) { throw "Erwartet: '$expected', eingefügt: '$($box.Text)', Testfenster vorn: $([Sona.Native]::GetForegroundWindow() -eq $form.Handle)" }
    # Sona stellt die Zwischenablage erst nach dem Einfügen wieder her.
    [void](Wait-Until 1 { $false })
    "Bestanden: $($box.Text)"
} catch {
    if (Test-Path "$base.log") { Get-Content "$base.log" -Tail 20 }
    throw
} finally {
    if ($app -and -not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
    $form.Dispose()
    Remove-Item "$base.wav", "$base.log", "$base.json" -ErrorAction Ignore
}
