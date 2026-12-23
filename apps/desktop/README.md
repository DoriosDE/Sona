# Sona für den Desktop

Entwicklungsstand von v0.4.0, bisher nur für Windows. Das Kürzel (Standard `Strg + Win`) halten und sprechen, beim Loslassen fügt Sona den Text ein. Kurz tippen startet die freihändige Aufnahme, erneutes Drücken beendet sie. Nach 60 Sekunden ohne Sprache endet sie von selbst und fügt den bisherigen Text ein. `Esc` bricht ab.

Sona nimmt das Standardmikrofon von Windows auf und speichert keine Aufnahme.

## Anbieter wählen

Bis es Einstellungen gibt, liest Sona die Auswahl beim Start aus Umgebungsvariablen. Nach einer Änderung Sona neu starten. Sona wechselt nie von selbst zu einem anderen Anbieter. Die Diktiersprache ist Deutsch.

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

## Kürzel wählen

`SONA_HOTKEY` legt die Tasten fest, die du zum Diktieren hältst. Erlaubt sind eine oder mehrere Zusatztasten, verbunden mit `+`. Andere Tasten wie Leertaste oder F-Tasten gehen noch nicht. Auch hier gilt: nach einer Änderung Sona neu starten.

| Taste | Beide Seiten | Nur links | Nur rechts |
|---|---|---|---|
| Strg | `ctrl` | `left-ctrl` | `right-ctrl` |
| Win | `win` | `left-win` | `right-win` |
| Umschalt | `shift` | `left-shift` | `right-shift` |
| Alt | – | `alt` | – (AltGr) |

```powershell
$env:SONA_HOTKEY = 'right-ctrl'   # oder 'win+alt', nicht gesetzt: 'ctrl+win'
```

Bei einem ungültigen Wert reagiert Sona auf `Strg + Win`, zeigt aber nur „Kürzel ungültig“ und nimmt nichts auf.

## Anmelden

Die Anmeldung läuft vorerst über die CLI. Sona muss dabei beendet sein, denn die laufende App sperrt ihr Konto. Der Ordner `de.sona.desktop` entsteht beim ersten Start der App.

```powershell
cargo run -p sona-cli -- openai login --profile-dir "$env:APPDATA\de.sona.desktop\openai"
cargo run -p sona-cli -- login --oauth-dir "$env:APPDATA\de.sona.desktop\anthropic"
```

Die Zugänge liegen in der Windows-Anmeldeinformationsverwaltung. Der Ordner enthält nur die Sperrdatei.

## Fehlersuche

Das Overlay nennt den Grund in Kurzform. Einzelheiten stehen im Terminal, aber nur im Debug-Build.
