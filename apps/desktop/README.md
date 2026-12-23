# Sona für den Desktop

Entwicklungsstand von v0.4.0, bisher nur für Windows. Das Kürzel (Standard `Strg + Win`) halten und sprechen, beim Loslassen fügt Sona den Text ein. Kurz tippen startet die freihändige Aufnahme, erneutes Drücken beendet sie. Nach 60 Sekunden ohne Sprache endet sie von selbst und fügt den bisherigen Text ein. `Esc` bricht ab.

Sona nimmt das Standardmikrofon von Windows auf und speichert keine Aufnahme.

## Anbieter wählen

Bis es Einstellungen gibt, liest Sona die Auswahl beim Start aus Umgebungsvariablen. Nach einer Änderung Sona neu starten. Sona wechselt nie von selbst zu einem anderen Anbieter. Die Diktiersprache ist Deutsch. Die Oberfläche folgt der Anzeigesprache von Windows: Deutsch oder Englisch, bei jeder anderen Sprache Englisch.

| `SONA_PROVIDER` | Erkennung | Voraussetzung |
|---|---|---|
| nicht gesetzt oder `vosk` | lokal | Modell in `SONA_VOSK_MODEL`, Bibliothek in `SONA_VOSK_LIBRARY` oder neben dem Programm, siehe [Vosk einrichten](../../crates/sona-vosk/README.md#desktop-einrichten) |
| `openai` | Audio geht live an OpenAI, experimentell | Anmeldung |
| `anthropic` | Audio geht live an Anthropic, experimentell | Anmeldung und freigegebener Zugang |
| `mock` | fester Testtext | keine |

In PowerShell im Projektverzeichnis:

```powershell
$env:SONA_VOSK_LIBRARY = 'C:\Sona\Vosk\libvosk.dll'
$env:SONA_VOSK_MODEL = 'C:\Sona\Modelle\vosk-model-small-de-0.15'
cargo run --manifest-path apps/desktop/Cargo.toml
```

## Korrektur einschalten

Sona kann den erkannten Text vor dem Einfügen von einem Sprachmodell bereinigen lassen. Das ist standardmäßig aus und unabhängig von der Erkennung wählbar. **Mit `openai` oder `anthropic` verlässt der Text das Gerät, auch wenn Vosk lokal erkennt.** Audio geht dabei nicht an die Korrektur.

| `SONA_CORRECTION` | Korrektur | Voraussetzung |
|---|---|---|
| nicht gesetzt oder `off` | keine | keine |
| `openai` | Modell aus `SONA_CORRECTION_MODEL` | Anmeldung und Modell, es gibt keine Vorgabe |
| `anthropic` | Claude Haiku 4.5 | Anmeldung |
| `mock` | fester Testtext nach vier Sekunden, passend zu `SONA_PROVIDER=mock` | keine |

Welche Modelle dein ChatGPT-Konto anbietet, zeigt die CLI. Sona muss dabei beendet sein:

```powershell
cargo run -p sona-cli -- openai models --profile-dir "$env:APPDATA\de.sona.desktop\openai"
```

Während der Korrektur nennt das Overlay das Modell. `Tab` oder „Original“ fügt sofort den erkannten Text ein, `Esc` oder ✕ verwirft das Diktat. Scheitert die Korrektur oder dauert sie länger als zehn Sekunden, fügt Sona den erkannten Text ein und nennt den Grund.

## Kürzel wählen

`SONA_HOTKEY` legt die Tasten zum Diktieren fest, verbunden mit `+`. Es gilt immer genau ein Kürzel. Auch hier gilt: nach einer Änderung Sona neu starten.

| Zusatztaste | Beide Seiten | Nur links | Nur rechts |
|---|---|---|---|
| Strg | `ctrl` | `left-ctrl` | `right-ctrl` |
| Win | `win` | `left-win` | `right-win` |
| Umschalt | `shift` | `left-shift` | `right-shift` |
| Alt | – | `alt` | – (AltGr) |

Dazu kann höchstens eine Haupttaste kommen:

| Haupttaste | Werte | Bedingung |
|---|---|---|
| Funktionstasten | `f1` bis `f24` | auch allein |
| Einfg, Menü | `insert`, `menu` | auch allein |
| Pause, Rollen | `pause`, `scroll` | auch allein, nicht mit Strg |
| Leertaste, Buchstaben, Ziffern | `space`, `a` bis `z`, `0` bis `9` | nur mit Strg, Win oder Alt, `win+l` ist gesperrt |

Sona fängt die Haupttaste ab. Das Kürzel hat dann in keinem anderen Programm mehr seine bisherige Funktion, solange Sona läuft. Mit weiteren Zusatztasten gedrückt gilt es als anderes Kürzel und bleibt unberührt.

`SONA_HOTKEY_MODE` legt die Bedienung fest:

| Wert | Halten | Kurz tippen |
|---|---|---|
| nicht gesetzt oder `both` | nimmt bis zum Loslassen auf | startet freihändig, erneutes Drücken beendet |
| `hold` | nimmt bis zum Loslassen auf | wird verworfen |
| `toggle` | wie Tippen | startet freihändig, erneutes Drücken beendet |

```powershell
$env:SONA_HOTKEY = 'ctrl+shift+space'   # nicht gesetzt: 'ctrl+win'
$env:SONA_HOTKEY_MODE = 'toggle'
```

Bei einem ungültigen Wert reagiert Sona auf `Strg + Win`, zeigt aber nur „Kürzel ungültig“ und nimmt nichts auf.

## Anmelden

Öffne das Fenster mit einem Doppelklick auf das Tray-Symbol oder über „Einstellungen“ im Tray-Menü. Unter „Konten“ meldest du dich an und ab.

- **OpenAI:** Nach der Anmeldung im Browser ist Sona sofort verbunden. Der Versuch läuft nach 5 Minuten ab.
- **Anthropic:** Der Browser zeigt am Ende einen Code. Kopiere ihn in das Feld in Sona. Der Versuch läuft nach 10 Minuten ab.

Ein neuer Zugang gilt ab dem nächsten Diktat, ohne Neustart. „Abmelden“ schaltet nur ab, was das Konto genutzt hat: Die Erkennung wechselt zu Vosk, die Korrektur geht aus. Solange die Umgebungsvariablen gelten, kehrt die alte Auswahl beim nächsten Start zurück.

Die Zugänge liegen in der Windows-Anmeldeinformationsverwaltung. Der Ordner `%APPDATA%\de.sona.desktop` enthält je Konto nur eine Sperrdatei.

## Ohne Sprechen testen

Im Debug-Build spielt Sona statt des Mikrofons eine WAV-Datei ab, wenn `SONA_AUDIO_FILE` gesetzt ist. Alles danach läuft wie bei einem echten Diktat: Overlay, Erkennung, Korrektur und Einfügen. Mit `openai` oder `anthropic` geht der Inhalt der Datei an den Anbieter. Release-Builds ignorieren die Variable.

Windows kann die Testdatei selbst sprechen, in PowerShell:

```powershell
Add-Type -AssemblyName System.Speech
$stimme = New-Object System.Speech.Synthesis.SpeechSynthesizer
$stimme.SelectVoice('Microsoft Hedda Desktop')
$stimme.SetOutputToWaveFile("$env:TEMP\sona-test.wav")
$stimme.Speak('Wir treffen uns am Dienstag, nein, am Mittwoch um vierzehn Uhr.')
$stimme.Dispose()

$env:SONA_AUDIO_FILE = "$env:TEMP\sona-test.wav"
cargo run --manifest-path apps/desktop/Cargo.toml
```

Kürzel kurz antippen: Sona spielt die Datei in Echtzeit ab und beendet die Aufnahme an ihrem Ende selbst. Wer das Kürzel hält und früher loslässt, schneidet die Datei ab. Eine neue Datei unter demselben Pfad gilt ab dem nächsten Diktat. Zurück zum Mikrofon: `Remove-Item Env:SONA_AUDIO_FILE` und Sona neu starten.

Der ganze Ablauf mit Vosk läuft auch automatisch, von der simulierten Taste bis zum eingefügten Text:

```powershell
pwsh apps/desktop/test-diktat.ps1
```

Der Test braucht PowerShell 7, die Stimme „Hedda“ und einen entsperrten Desktop. Sona darf nicht schon laufen. Für etwa 15 Sekunden erscheint ein Testfenster, in dieser Zeit nicht tippen oder klicken. Es geht nichts an einen Anbieter.

## Fehlersuche

Das Overlay nennt den Grund in Kurzform. Einzelheiten stehen im Terminal, aber nur im Debug-Build.
