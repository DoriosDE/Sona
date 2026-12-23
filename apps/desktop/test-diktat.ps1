#Requires -Version 7
# Testet Sona ohne Sprechen und ohne Mausklicks: Kürzel, Aufnahme, Erkennung, Einfügen und das Fenster von Sona.
# Braucht einen entsperrten Desktop. Mit OpenAI oder Anthropic gehen Testsatz und Text über das angemeldete Konto.
param(
    [ValidateSet('vosk', 'openai', 'anthropic')][string]$Speech = 'vosk',
    [ValidateSet('', 'openai', 'anthropic')][string]$Corrector = '',
    # Lädt zusätzlich das französische Modell, wechselt dorthin und löscht es wieder.
    [switch]$Models
)
$ErrorActionPreference = 'Stop'
if (Get-Process sona-desktop -ErrorAction Ignore) { throw 'Sona läuft bereits. Bitte zuerst beenden.' }
Add-Type -AssemblyName System.Speech, System.Windows.Forms
Add-Type -Namespace Sona -Name Native -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string type, string title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
'@
$F23 = 0x86
$F24 = 0x87
$Ctrl = 0xA2
$Shift = 0xA0
$Win = 0x5B
$Escape = 0x1B
function Send-Tap([byte[]]$Keys) {
    foreach ($key in $Keys) { [Sona.Native]::keybd_event($key, 0, 0, [UIntPtr]::Zero) }
    Start-Sleep -Milliseconds 80
    [array]::Reverse($Keys)
    foreach ($key in $Keys) { [Sona.Native]::keybd_event($key, 0, 2, [UIntPtr]::Zero) }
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
function Assert-Equal([string]$Name, $Actual, $Expected) {
    if ("$Actual" -cne "$Expected") { throw "${Name}: erwartet '$Expected', erhalten '$Actual'" }
    "Bestanden: $Name"
}
# Windows gibt den Vordergrund nur dem Prozess, von dem die letzte Eingabe kam.
function Set-Front([IntPtr]$Window) {
    $front = Wait-Until 5 {
        Send-Tap $F23
        [void][Sona.Native]::SetForegroundWindow($Window)
        [Sona.Native]::GetForegroundWindow() -eq $Window
    }
    if (-not $front) { throw 'Das Fenster kam nicht in den Vordergrund.' }
}
function Assert-Dictated([string]$Name, [string]$Text) {
    $plain = ($Text -replace '[^\p{L}\p{N} ]' -replace '\s+', ' ').Trim().ToLowerInvariant()
    if ($Speech -eq 'vosk' -and -not $script:correcting) {
        Assert-Equal $Name $Text.Trim() 'wir treffen uns am dienstag nein am mittwoch um fünf uhr'
    } elseif ($plain -notmatch 'mittwoch' -or ($script:correcting -and $plain -match 'dienstag')) {
        throw "${Name}: unerwarteter Text '$Text'"
    } else { "Bestanden: $Name ($Text)" }
}

# Führt JavaScript im Fenster von Sona aus und gibt dessen Ergebnis zurück.
function Invoke-Page([string]$Script, $On = $socket) {
    $id = ++$script:request
    $message = @{ id = $id; method = 'Runtime.evaluate'; params = @{
            expression = "(async () => { $Script })()"; awaitPromise = $true; returnByValue = $true
        } } | ConvertTo-Json -Depth 5
    $limit = [Threading.CancellationTokenSource]::new(20000)
    [void]$On.SendAsync([ArraySegment[byte]][Text.Encoding]::UTF8.GetBytes($message), 'Text', $true, $limit.Token).GetAwaiter().GetResult()
    $buffer = [byte[]]::new(65536)
    do {
        $bytes = [IO.MemoryStream]::new()
        do {
            $part = $On.ReceiveAsync([ArraySegment[byte]]$buffer, $limit.Token).GetAwaiter().GetResult()
            $bytes.Write($buffer, 0, $part.Count)
        } until ($part.EndOfMessage)
        $answer = [Text.Encoding]::UTF8.GetString($bytes.ToArray()) | ConvertFrom-Json
    } until ($answer.id -eq $id)
    if ($answer.result.exceptionDetails) { throw "Fehler im Fenster: $($answer.result.exceptionDetails | ConvertTo-Json -Depth 5)" }
    $answer.result.result.value
}
function Wait-Page([string]$Name, [string]$Condition, [int]$Seconds = 10) {
    if (-not (Wait-Until $Seconds { Invoke-Page "return !!($Condition)" })) { throw "${Name}: im Fenster nicht eingetreten" }
    "Bestanden: $Name"
}
function Read-Settings { Get-Content "$base.json" -Raw | ConvertFrom-Json }

function Start-Sona {
    $script:app = Start-Process "$root/target/debug/sona-desktop.exe" -Environment $environment -PassThru -WindowStyle Hidden -RedirectStandardError "$base.log"
    $script:socket = $null
    $page = $null
    $found = Wait-Until 30 {
        if ($app.HasExited) { throw 'Sona hat sich beim Start beendet.' }
        try { $script:page = (Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 2) | Where-Object url -Like '*main.html' } catch { $script:page = $null }
        $script:page
    }
    if (-not $found) { throw 'Das Fenster von Sona war nach 30 Sekunden nicht erreichbar.' }
    $script:socket = [Net.WebSockets.ClientWebSocket]::new()
    [void]$socket.ConnectAsync($script:page.webSocketDebuggerUrl, [Threading.CancellationToken]::None).GetAwaiter().GetResult()
    # Die Testeinstellungen nennen beim ersten Start kein Modell. Das geladene bleibt für den nächsten Lauf und für Sona selbst liegen.
    [void](Wait-Until 30 { Invoke-Page "return typeof view !== 'undefined' && !!view && view.problem !== 'loading'" })
    if ((Invoke-Page 'return view.problem') -eq 'model') { Select-Model }
    Assert-Equal 'UTF-8 für Modellpfade mit Umlauten' ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$root/target/debug/sona-desktop.exe")).Contains('>UTF-8</activeCodePage>')) $true
    # Solange das Modell lädt, lehnt Sona Diktate ab.
    $loading = Get-Date
    if (-not (Wait-Until 60 { Invoke-Page "return typeof view !== 'undefined' && !!view && !view.problem" })) {
        throw "Sona war nach 60 Sekunden nicht bereit: $(Invoke-Page 'return view?.problem')"
    }
    'Sona bereit nach {0:n1} s' -f ((Get-Date) - $loading).TotalSeconds
}
# Wählt das deutsche Modell im Fenster und lädt es vorher herunter, falls es fehlt.
function Select-Model {
    $model = 'vosk-model-small-de-0.15'
    Assert-Equal 'Hinweis auf das fehlende Modell' (Invoke-Page "return document.getElementById('noModel').hidden") $false
    Invoke-Page "document.querySelector('#noModel button').click()"
    Wait-Page 'Modellauswahl offen' "document.getElementById('voskDialog').open"
    if (-not (Invoke-Page "return view.models.find((m) => m.name === '$model').installed")) {
        Invoke-Page "voskModels['$model'].more.click()"
        if (-not (Wait-Until 300 { Invoke-Page "return view.models.find((m) => m.name === '$model').installed" })) { throw "Der Download ist fehlgeschlagen: $(Invoke-Page "return document.querySelector('[data-vosk-note]').textContent")" }
        'Bestanden: Modell heruntergeladen'
    }
    Invoke-Page "voskModels['$model'].pick.click()"
    Wait-Page 'Modell gewählt' "view.models.find((m) => m.name === '$model').chosen && voskModels['$model'].pick.ariaCurrent && !document.getElementById('voskDialog').open"
    Assert-Equal 'Modell gespeichert' (Read-Settings).vosk_model $model
    Assert-Equal 'Aktives Modell nicht löschbar' (Invoke-Page "return voskModels['$model'].more.disabled") $true
}
function Test-Models {
    $german = 'vosk-model-small-de-0.15'
    $french = 'vosk-model-small-fr-0.22'
    $model = "view.models.find((m) => m.name === '$french')"
    if (Invoke-Page "return $model.installed") { throw 'Das französische Modell ist schon geladen. Der Test würde es löschen.' }
    $script:ownModel = "$env:LOCALAPPDATA/de.sona.desktop/models/$french"
    Invoke-Page "await go('speech'); speeches.vosk.more.click(); voskModels['$french'].more.click()"
    Wait-Page 'Download läuft' "$model.percent > 0" 60
    Invoke-Page "voskModels['$french'].more.click()"
    Wait-Page 'Download abgebrochen' "$model.percent === null && !$model.installed && !document.querySelector('[data-vosk-note]').textContent"
    Assert-Equal 'Abbruch lässt nichts zurück' @(Get-ChildItem "$env:LOCALAPPDATA/de.sona.desktop/models" -Force | Where-Object Name -Like '.unfinished-*').Count 0
    Invoke-Page "voskModels['$french'].more.click()"
    Wait-Page 'Französisch geladen' "$model.installed" 300
    Assert-Equal 'Deutsch bleibt gewählt' (Read-Settings).vosk_model $german
    Invoke-Page "voskModels['$french'].pick.click()"
    Wait-Page 'Französisch gewählt und bereit' "!document.getElementById('voskDialog').open && $model.chosen && !view.problem" 60
    Assert-Equal 'Wechsel gespeichert' (Read-Settings).vosk_model $french
    # Der Testsatz ist deutsch. Hier zählt nur, dass Vosk mit dem Modell einen Text liefert.
    Invoke-Page "await go('start'); document.getElementById('try').value = ''"
    Open-Window
    Invoke-Page "document.getElementById('try').focus()"
    Send-Tap $hotkey
    Wait-Page 'Diktat mit dem französischen Modell' "document.getElementById('try').value.trim()" 45
    Invoke-Page "document.getElementById('try').value = ''; await go('speech')"
    Invoke-Page "speeches.vosk.more.click(); voskModels['$german'].pick.click()"
    Wait-Page 'Zurück zu Deutsch' "!$model.chosen && !view.problem" 60
    Invoke-Page "speeches.vosk.more.click(); voskModels['$french'].more.click()"
    Wait-Page 'Rückfrage vor dem Löschen des Modells' "document.getElementById('dialog').open"
    Invoke-Page "document.getElementById('yes').click()"
    Wait-Page 'Modell gelöscht' "!$model.installed"
    Assert-Equal 'Modellordner gelöscht' (Test-Path "$env:LOCALAPPDATA/de.sona.desktop/models/$french") $false
    Invoke-Page "document.getElementById('voskDialog').close()"
}
function Connect-Overlay {
    $page = (Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 2) | Where-Object title -EQ 'Sona Overlay'
    $script:overlay = [Net.WebSockets.ClientWebSocket]::new()
    [void]$overlay.ConnectAsync($page.webSocketDebuggerUrl, [Threading.CancellationToken]::None).GetAwaiter().GetResult()
}
function Stop-Sona {
    if ($script:overlay) { $script:overlay.Dispose(); $script:overlay = $null }
    if ($script:socket) { $script:socket.Dispose(); $script:socket = $null }
    if ($script:app -and -not $app.HasExited) { $app.Kill(); $app.WaitForExit() }
}
# Das Fenster öffnet sonst nur das Tray-Symbol.
function Open-Window {
    $window = [IntPtr]::Zero
    do {
        $window = [Sona.Native]::FindWindowEx([IntPtr]::Zero, $window, [NullString]::Value, 'Sona')
        $owner = 0u
        [void][Sona.Native]::GetWindowThreadProcessId($window, [ref]$owner)
    } until ($window -eq [IntPtr]::Zero -or $owner -eq $app.Id)
    if ($window -eq [IntPtr]::Zero) { throw 'Das Fenster von Sona fehlt.' }
    [void][Sona.Native]::ShowWindow($window, 5)
    Set-Front $window
}
# Diktiert in ein Feld im Fenster von Sona.
function Invoke-Dictation([string]$Field) {
    Open-Window
    Invoke-Page "document.getElementById('$Field').focus()"
    if (-not (Wait-Until 5 { Invoke-Page "return document.hasFocus() && document.activeElement.id === '$Field'" })) { throw "Das Feld $Field hat keinen Fokus." }
    Send-Tap $hotkey
    [void](Wait-Until 45 { Invoke-Page "return document.getElementById('$Field').value" })
    # Sona stellt die Zwischenablage erst nach dem Einfügen wieder her.
    [void](Wait-Until 1 { $false })
    Assert-Dictated "Diktat in das Feld $Field" (Invoke-Page "return document.getElementById('$Field').value")
}
# Ändert etwas auf der Seite „Allgemein“.
function Set-General([string]$Id, $Value) {
    $json = ConvertTo-Json $Value
    Invoke-Page "const e = document.getElementById('$Id'); e[e.type === 'checkbox' ? 'checked' : 'value'] = $json; e.dispatchEvent(new Event('change'))"
    Wait-Page "$Id = $Value" "view.general['$Id'] === $json"
    Assert-Equal "$Id gespeichert" (Read-Settings).general.$Id $Value
}
# Schaltet den Autostart um und vergleicht mit Windows.
function Set-Autostart([bool]$On) {
    Invoke-Page "const e = document.getElementById('autostart'); e.checked = $("$On".ToLower()); e.dispatchEvent(new Event('change'))"
    if (-not (Wait-Until 5 { [bool](Get-ItemProperty $runKeys[0]).Sona -eq $On })) { throw "Autostart: $On kam nicht in Windows an." }
    Assert-Equal "Autostart $On, im Fenster" (Invoke-Page "await readAutostart(); return document.getElementById('autostart').checked") $On
}
# Startet ein Diktat in das Testfenster.
function Start-Dictation {
    $box.Clear()
    Set-Front $form.Handle
    [void]$box.Focus()
    Send-Tap $hotkey
}
# Nimmt im Fenster ein neues Kürzel auf.
function Set-Hotkey([string]$Name, [byte[]]$Keys, [string]$Message, [string]$Saved) {
    Open-Window
    Invoke-Page "await go('shortcut'); document.getElementById('record').click()"
    if (-not (Wait-Until 5 { Invoke-Page 'return document.hasFocus() && recording' })) { throw "${Name}: Die Aufnahme beginnt nicht." }
    # Der Befehl braucht einen Moment bis zum Tastatur-Hook.
    [void](Wait-Until 1 { $false })
    Send-Tap $Keys
    Wait-Page $Name "!recording && document.getElementById('recordNote').textContent === t('hotkey.$Message')"
    Assert-Equal "$Name, gespeichert" (Read-Settings).hotkey $Saved
}

$root = (Resolve-Path "$PSScriptRoot/../..").Path
cargo build --locked --manifest-path "$PSScriptRoot/Cargo.toml"
if ($LASTEXITCODE) { throw 'Der Build ist fehlgeschlagen.' }
if (-not (Test-Path "$root/target/debug/libvosk.dll")) { & "$PSScriptRoot/vosk-dlls.ps1" }

$base = Join-Path ([IO.Path]::GetTempPath()) "sona-diktat-$PID"
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()
$voice = [System.Speech.Synthesis.SpeechSynthesizer]::new()
$voice.SelectVoice('Microsoft Hedda Desktop')
$voice.SetOutputToWaveFile("$base.wav")
$voice.Speak('Wir treffen uns am Dienstag, nein, am Mittwoch um fünf Uhr.')
$voice.Dispose()

$environment = @{
    # Die DLLs müssen ohne Variable neben dem Programm gefunden werden.
    SONA_VOSK_LIBRARY          = $null
    SONA_AUDIO_FILE            = "$base.wav"
    SONA_DEBUG_PORT            = "$port"
    # Eine eigene Datei: Bis auf das Kürzel gelten die Standardwerte, also Vosk ohne Korrektur.
    SONA_SETTINGS              = "$base.json"
    WEBVIEW2_USER_DATA_FOLDER  = "$base.webview"
}
'{"hotkey":"f24"}' | Set-Content "$base.json"
$hotkey = @($F24)
# Autostart und Zwischenablage gehören dem Nutzer. Am Ende steht beides wieder wie vorher.
$runKeys = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run', 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$runBefore = foreach ($key in $runKeys) { , (Get-ItemProperty $key -ErrorAction Ignore).Sona }
$clipboard = [Windows.Forms.DataObject]::new()
$current = [Windows.Forms.Clipboard]::GetDataObject()
foreach ($format in $current.GetFormats($false)) {
    try { if ($null -ne ($data = $current.GetData($format))) { $clipboard.SetData($format, $data) } } catch { "Zwischenablage: $format nicht gesichert" }
}
$form = [Windows.Forms.Form]@{ Text = 'Sona-Test'; Width = 700; Height = 120; TopMost = $true; StartPosition = 'CenterScreen' }
$box = [Windows.Forms.TextBox]@{ Dock = 'Fill'; Multiline = $true }
$form.Controls.Add($box)
$app = $null
$socket = $null
$request = 0
$correcting = $false
try {
    Start-Sona

    if ($Models) { Test-Models }

    # Die Auswahl über das Fenster. Abmelden kommt hier nie vor: Die Konten sind die echten.
    if ($Speech -ne 'vosk') {
        Invoke-Page "await go('speech'); speeches['$Speech'].radio.click(); document.getElementById('yes').click()"
        Wait-Page "Erkennung $Speech gewählt" "view.speech === '$Speech' && !view.problem"
        Assert-Equal 'Erkennung gespeichert' (Read-Settings).speech $Speech
    }
    if ($Corrector) {
        Invoke-Page "await go('correction'); correctors['$Corrector'].radio.click()"
        if ($Corrector -eq 'openai') {
            Wait-Page 'Modellliste geladen' "document.getElementById('models').open" 30
            Invoke-Page "const all = [...document.querySelectorAll('#modelList button')]; (all.find((b) => b.textContent === t('model.recommended', { name: b.textContent.split(' · ')[0] })) ?? all[0]).click()"
        }
        Wait-Page "Korrektur $Corrector gewählt" "view.chosen_corrector === '$Corrector'"
        Invoke-Page "if (!document.getElementById('correct').checked) document.getElementById('correct').click()"
        Wait-Page 'Korrektur eingeschaltet' "view.corrector === '$Corrector' && !view.correction_problem"
        $correcting = $true
    }

    # Diktat in ein fremdes Programm.
    $form.Show()
    Start-Dictation
    [void](Wait-Until 45 { $box.Text })
    [void](Wait-Until 1 { $false })
    Assert-Dictated 'Diktat in ein fremdes Fenster' $box.Text

    # Die Seite „Allgemein“.
    Set-Autostart $true
    Assert-Equal 'Autostart nur für diesen Benutzer' (Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run').Sona $null
    Assert-Equal 'Autostart startet diese Datei' ((Get-ItemProperty $runKeys[0]).Sona.Trim() -replace '"') (Resolve-Path "$root/target/debug/sona-desktop.exe").Path
    Set-Autostart $false
    $dark = "matchMedia('(prefers-color-scheme: dark)').matches"
    $system = Invoke-Page "return $dark"
    Set-General 'theme' 'light'
    Wait-Page 'Fenster hell' "!$dark"
    Set-General 'theme' 'system'
    Wait-Page 'Fenster wie das System' "$dark === $("$system".ToLower())"
    Set-General 'theme' 'dark'
    Wait-Page 'Fenster dunkel' $dark
    Set-General 'position' 'top'
    Set-General 'sounds' $true
    Set-General 'still' $true

    Set-General 'insertion' 'type'
    Connect-Overlay
    Invoke-Page 'window.tones = []; const Real = AudioContext; window.AudioContext = class extends Real { constructor() { super(); tones.push(this); } }' $overlay
    [Windows.Forms.Clipboard]::SetText('vorher ä')
    Start-Dictation
    [void](Wait-Until 45 { $box.Text })
    $rect = [Sona.Native+Rect]::new()
    $window = [Sona.Native]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, [NullString]::Value, 'Sona Overlay')
    [void][Sona.Native]::GetWindowRect($window, [ref]$rect)
    $screen = [Windows.Forms.Screen]::FromHandle($form.Handle).WorkingArea
    Assert-Equal 'Overlay oben' ($rect.Top -ge $screen.Top -and $rect.Top -lt $screen.Top + 60) $true
    [void](Wait-Until 1 { $false })
    Assert-Dictated 'Diktat per Tastatureingabe' $box.Text
    Assert-Equal 'Zwischenablage unberührt' ([Windows.Forms.Clipboard]::GetText()) 'vorher ä'
    Assert-Equal 'Overlay ohne Bewegung' (Invoke-Page "return document.documentElement.className + ' ' + getComputedStyle(document.getElementById('pill')).transitionProperty" $overlay) 'still none'
    Assert-Equal 'Zwei Töne abgespielt' (Invoke-Page 'return tones.filter((a) => a.currentTime > 0.1).length + " von " + tones.length' $overlay) '2 von 2'

    Set-General 'insertion' 'copy'
    Start-Dictation
    [void](Wait-Until 45 { [Windows.Forms.Clipboard]::GetText() -ne 'vorher ä' })
    [void](Wait-Until 1 { $false })
    Assert-Dictated 'Diktat nur in die Zwischenablage' ([Windows.Forms.Clipboard]::GetText())
    Assert-Equal 'Nichts eingefügt' $box.Text ''
    Set-General 'insertion' 'paste'
    $form.Hide()

    # Das Kürzel ändern. Alle folgenden Diktate nutzen das neue.
    Set-Hotkey 'Strg + Win aufgenommen' @($Ctrl, $Win) 'saved' 'ctrl+win'
    Set-Hotkey 'Umschalt + A abgelehnt' @($Shift, 0x41) 'needs-modifier' 'ctrl+win'
    Set-Hotkey 'Esc bricht ab' @($Escape) 'cancelled' 'ctrl+win'
    $hotkey = @($Ctrl, $F24)
    Set-Hotkey 'Strg + F24 aufgenommen' $hotkey 'saved' 'ctrl+f24'
    Invoke-Page 'modes.toggle.radio.click()'
    Wait-Page 'Nur tippen gewählt' "view.hotkey_mode === 'toggle' && document.getElementById('hotkey').textContent === view.hotkey"
    Assert-Equal 'Bedienung gespeichert' (Read-Settings).hotkey_mode 'toggle'

    # Diktat in Sona selbst.
    Invoke-Page "await go('start')"
    Invoke-Dictation 'try'
    Wait-Page 'Letzter Text angezeigt' "view.last && document.getElementById('last').textContent === view.last"

    # Eine Anweisung diktieren, speichern und wählen.
    Invoke-Page "await go('correction'); document.getElementById('newStyle').click(); document.getElementById('styleName').value = 'Testanweisung'"
    Invoke-Dictation 'styleText'
    $text = Invoke-Page "return document.getElementById('styleText').value"
    Invoke-Page "document.querySelector('#styleForm .primary').click()"
    Wait-Page 'Anweisung angelegt' "view.styles.some((s) => s.name === 'Testanweisung') && !document.getElementById('correction').hidden"
    $saved = (Read-Settings).styles | Where-Object name -EQ 'Testanweisung'
    Assert-Equal 'Diktierte Anweisung gespeichert' $saved.text $text.Trim()
    Invoke-Page "document.querySelector('#styles input[value=""1""]').click()"
    Wait-Page 'Caveman gewählt' 'view.style === 1'
    Invoke-Page "document.querySelector('#styles input[value=""$($saved.id)""]').click()"
    Wait-Page 'Eigene Anweisung gewählt' "view.style === $($saved.id)"

    Stop-Sona
    Start-Sona
    Assert-Equal 'Auswahl nach Neustart' (Invoke-Page 'return `${view.speech} ${view.corrector ?? ""} ${view.style} ${view.hotkey_mode} ${view.keys.endsWith("F24")}`') "$Speech $Corrector $($saved.id) toggle true"
    Assert-Equal 'Allgemein nach Neustart' (Invoke-Page 'return Object.values(view.general).join(" ")') 'paste dark top true true'
    Wait-Page 'Fenster nach Neustart dunkel' $dark
    Invoke-Page "await go('correction'); editStyle(view.styles.find((s) => s.id === $($saved.id))); document.getElementById('styleDelete').click()"
    Wait-Page 'Rückfrage vor dem Löschen' "document.getElementById('dialog').open"
    Invoke-Page "document.getElementById('yes').click()"
    Wait-Page 'Anweisung gelöscht' "!view.styles.some((s) => s.id === $($saved.id)) && view.style === 0"
    Assert-Equal 'Löschen gespeichert' @((Read-Settings).styles | Where-Object id -EQ $saved.id).Count 0
    'Alles bestanden.'
} catch {
    if (Test-Path "$base.log") { Get-Content "$base.log" -Tail 20 }
    throw
} finally {
    Stop-Sona
    for ($i = 0; $i -lt 2; $i++) {
        if ($null -ne $runBefore[$i]) { Set-ItemProperty $runKeys[$i] Sona $runBefore[$i] }
        else { Remove-ItemProperty $runKeys[$i] Sona -ErrorAction Ignore }
    }
    if ($clipboard.GetFormats().Count) { [Windows.Forms.Clipboard]::SetDataObject($clipboard, $true) } else { [Windows.Forms.Clipboard]::Clear() }
    $form.Dispose()
    # Nur das Modell, das dieser Lauf geladen hat. Sonst bricht der nächste Lauf ab.
    if ($script:ownModel -and (Test-Path $script:ownModel)) { Remove-Item $script:ownModel -Recurse -Force }
    # WebView2 gibt seinen Ordner erst kurz nach dem Ende von Sona frei.
    [void](Wait-Until 10 {
            Remove-Item "$base.webview" -Recurse -Force -ErrorAction Ignore
            -not (Test-Path "$base.webview")
        })
    Remove-Item "$base.wav", "$base.log", "$base.json" -ErrorAction Ignore
}
