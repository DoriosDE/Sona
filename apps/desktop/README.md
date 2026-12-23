# Sona für den Desktop

Entwicklungsstand von v0.4.0, bisher nur für Windows. Das Kürzel (Standard `Strg + Win`) halten und sprechen, beim Loslassen fügt Sona den Text ein. Kurz tippen startet die freihändige Aufnahme, erneutes Drücken beendet sie. Nach 60 Sekunden ohne Sprache endet sie von selbst und fügt den bisherigen Text ein. `Esc` bricht ab.

Sona nimmt das Standardmikrofon von Windows auf und speichert keine Aufnahme.

## Anbieter wählen

Öffne das Fenster mit einem Doppelklick auf das Tray-Symbol oder über „Einstellungen“ im Tray-Menü. Unter „Spracherkennung“ wählst du den Anbieter. OpenAI und Anthropic erhalten die Anzeigesprache von Windows, bei Vosk bestimmt das [Sprachmodell](#sprachmodell-für-vosk-laden) die Sprache. Eine Änderung gilt ab dem nächsten Diktat, ohne Neustart. Sona wechselt nie von selbst zu einem anderen Anbieter. Die Oberfläche folgt der Anzeigesprache von Windows: Deutsch oder Englisch, bei jeder anderen Sprache Englisch.

| Auswahl | Erkennung | Voraussetzung |
|---|---|---|
| Vosk (Standard) | lokal | [Sprachmodell](#sprachmodell-für-vosk-laden) und die Vosk-DLLs neben dem Programm |
| OpenAI | Audio geht live an OpenAI, experimentell | [Anmeldung](#anmelden) |
| Anthropic | Audio geht live an Anthropic, experimentell | [Anmeldung](#anmelden) und freigegebener Zugang |

Bauen und starten, in PowerShell 7 im Projektverzeichnis:

```powershell
cargo build --manifest-path apps/desktop/Cargo.toml
pwsh apps/desktop/vosk-dlls.ps1
cargo run --manifest-path apps/desktop/Cargo.toml
```

`vosk-dlls.ps1` lädt das offizielle Vosk-Paket 0.3.45 (15 MB), prüft die SHA-256 und legt die vier DLLs neben die gebaute `sona-desktop.exe`. Das ist nur einmal nötig, nach `cargo clean` oder dem ersten Build mit `--release` erneut. Sona selbst lädt keine DLLs nach.

## Sprachmodell für Vosk laden

Vosk braucht ein Sprachmodell. Unter „Spracherkennung“ öffnet „Modell wählen“ oder „Ändern“ beim Eintrag „Vosk“ die Liste. Dort stehen Deutsch, Englisch, Französisch, Spanisch, Italienisch, Niederländisch, Polnisch, Russisch und Tschechisch zur Wahl. „Herunterladen“ holt das Modell von [alphacephei.com](https://alphacephei.com/vosk/models), je 38 bis 51 MB. Entpackt sind es 57 bis 91 MB. Sona lädt nie ohne Klick und verwirft eine Datei, deren SHA-256 nicht stimmt.

Das erste geladene Modell ist sofort für Vosk gewählt. Danach bestimmt die Auswahl die Diktiersprache, ab dem nächsten Diktat. Wer ein Modell anklickt, stellt damit auch die Erkennung auf Vosk um. Schließen ändert nichts, ein Download läuft weiter. Das Modell, das Vosk gerade nutzt, lässt sich nicht löschen.

Die Modelle liegen in `%LOCALAPPDATA%\de.sona.desktop\models`. Sie stehen unter Apache 2.0, das tschechische unter MIT.

## Korrektur einschalten

Sona kann den erkannten Text vor dem Einfügen von einem Sprachmodell bereinigen lassen. Das ist standardmäßig aus und unabhängig von der Erkennung wählbar. **Mit OpenAI oder Anthropic verlässt der Text das Gerät, auch wenn Vosk lokal erkennt.** Audio geht dabei nicht an die Korrektur.

Unter „Korrektur“ legst du fest:

- **Modell:** Claude Haiku 4.5 oder ein OpenAI-Modell aus deinem Konto. Beides braucht eine Anmeldung. Für OpenAI gibt es keine Vorgabe.
- **Anweisung:** „Standard“, „Caveman“ oder eine eigene. „Standard“ lässt sich ändern, aber nicht löschen.
- **Diktat korrigieren:** Der Schalter ist erst verfügbar, wenn Anmeldung und Modell da sind.

## Einstellungen

Sona speichert die Auswahl in `%APPDATA%\de.sona.desktop\settings.json`, ohne Zugangsdaten. Ist die Datei beschädigt, gelten die Standardwerte, und eine Kopie bleibt als `settings.damaged` erhalten.

Für Tests legt `SONA_SETTINGS` eine andere Datei fest. Darin lässt sich auch der Testmodus einschalten, der nichts sendet: `{"speech":"mock","correct":true,"corrector":"mock"}`.

## Kürzel wählen

Auf der Seite „Kürzel“ auf „Ändern“ klicken, die Tasten drücken und loslassen. Das neue Kürzel gilt sofort und bleibt nach einem Neustart erhalten. `Esc` bricht ab. Standard ist `Strg + Win`, es gilt immer genau ein Kürzel.

Möglich sind Strg, Win, Umschalt und Alt, einzeln oder zusammen. Zusammen mit anderen Tasten zählen sie auf beiden Seiten. Allein gilt eine Zusatztaste nur auf der gedrückten Seite, etwa „Strg rechts“. AltGr ist nicht möglich. Dazu kann höchstens eine Haupttaste kommen:

| Haupttaste | Bedingung |
|---|---|
| F1 bis F24, Einfg, Menü | auch allein |
| Pause, Rollen | auch allein, nicht mit Strg |
| Leertaste, Buchstaben, Ziffern | nur mit Strg, Win oder Alt, `Win + L` ist gesperrt |

Sona fängt die Haupttaste ab. Das Kürzel hat dann in keinem anderen Programm mehr seine bisherige Funktion, solange Sona läuft. Mit weiteren Zusatztasten gedrückt gilt es als anderes Kürzel und bleibt unberührt.

Darunter lässt sich die Bedienung wählen:

| Bedienung | Halten | Kurz tippen |
|---|---|---|
| Halten und tippen (Standard) | nimmt bis zum Loslassen auf | startet freihändig, erneutes Drücken beendet |
| Nur halten | nimmt bis zum Loslassen auf | wird verworfen |
| Nur tippen | wie Tippen | startet freihändig, erneutes Drücken beendet |

## Allgemeine Einstellungen

Die Seite „Allgemein“ enthält:

| Einstellung | Standard | Wirkung |
|---|---|---|
| Mit dem System starten | aus | Sona startet bei der Windows-Anmeldung still im Tray, nur für den angemeldeten Benutzer |
| Einfügemethode | Zwischenablage und Einfügen | „Tastatureingabe“ schreibt den Text Zeichen für Zeichen und lässt die Zwischenablage unberührt. „Nur Zwischenablage“ fügt nichts ein |
| Erscheinungsbild | System | Hell oder dunkel. Das Overlay ist immer dunkel |
| Overlay-Position | unten mittig | Unten oder oben auf dem Bildschirm des Zielfensters |
| Töne bei Start und Ende | aus | Ein kurzer Ton, wenn die Aufnahme beginnt und endet |
| Bewegung reduzieren | aus | Keine Animationen. Gilt immer, wenn Windows Animationen abschaltet |

Den Autostart speichert Sona nicht selbst, er steht nur in Windows. Eine Änderung im Task-Manager zeigt das Fenster deshalb ebenfalls. Der Eintrag verweist auf die Datei, aus der er eingeschaltet wurde: Nach dem Verschieben von Sona den Schalter aus- und wieder einschalten.

Zeilenumbrüche sendet die Tastatureingabe als `Umschalt + Enter`, damit ein Chat die Nachricht nicht abschickt. Wechselt währenddessen das Fenster, bricht Sona ab und legt den ganzen Text in die Zwischenablage.

## Anmelden

Unter „Konten“ meldest du dich an und ab.

- **OpenAI:** Nach der Anmeldung im Browser ist Sona sofort verbunden. Der Versuch läuft nach 5 Minuten ab.
- **Anthropic:** Der Browser zeigt am Ende einen Code. Kopiere ihn in das Feld in Sona. Der Versuch läuft nach 10 Minuten ab.

Ein neuer Zugang gilt ab dem nächsten Diktat, ohne Neustart. „Abmelden“ schaltet nur ab, was das Konto genutzt hat: Die Erkennung wechselt zu Vosk, die Korrektur geht aus.

Die Zugänge liegen in der Windows-Anmeldeinformationsverwaltung. Der Ordner `%APPDATA%\de.sona.desktop` enthält je Konto nur eine Sperrdatei, dazu die [Einstellungen](#einstellungen).

## Ohne Sprechen testen

Im Debug-Build spielt Sona statt des Mikrofons eine WAV-Datei ab, wenn `SONA_AUDIO_FILE` gesetzt ist. Alles danach läuft wie bei einem echten Diktat: Overlay, Erkennung, Korrektur und Einfügen. Mit OpenAI oder Anthropic geht der Inhalt der Datei an den Anbieter. Release-Builds ignorieren die Variable.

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

Der ganze Ablauf läuft auch automatisch, von der simulierten Taste bis zum eingefügten Text. Der Test diktiert in ein fremdes Fenster und in Sona selbst, ändert das Kürzel und die allgemeinen Einstellungen, legt im Fenster von Sona eine Anweisung an, wählt sie, startet Sona neu und löscht sie wieder:

```powershell
pwsh apps/desktop/test-diktat.ps1
```

Der Test braucht PowerShell 7, die Stimme „Hedda“ und einen entsperrten Desktop. Sona darf nicht schon laufen. Etwa eine Minute lang nicht tippen oder klicken. Die eigenen Einstellungen bleiben unberührt. Fehlen die Vosk-DLLs oder das deutsche Modell, lädt der Test sie herunter und lässt sie für Sona liegen. Autostart-Eintrag und Zwischenablage stellt der Test am Ende wieder her. Ohne Parameter geht nichts an einen Anbieter.

Mit einem Anbieter laufen Testsatz und Text über das in Sona angemeldete Konto:

```powershell
pwsh apps/desktop/test-diktat.ps1 -Speech openai -Corrector anthropic
```

`-Models` prüft zusätzlich die Modellverwaltung: Der Test lädt das französische Modell, bricht dabei einmal ab, wechselt dorthin und zurück und löscht es wieder.

Zum Steuern des Fensters öffnet der Debug-Build mit `SONA_DEBUG_PORT` einen lokalen Port. Solange er offen ist, kann jedes Programm auf dem Rechner das Fenster bedienen. Release-Builds ignorieren die Variable.

## Fehlersuche

Das Overlay nennt den Grund in Kurzform. Einzelheiten stehen im Terminal, aber nur im Debug-Build.
