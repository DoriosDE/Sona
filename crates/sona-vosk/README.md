# sona-vosk

Dieser Provider implementiert den Vertrag von `sona-core`. JNI, Android, die Desktop-CLI und die Anthropic-Anmeldung gehören nicht zu seinen Abhängigkeiten. Vosk arbeitet lokal, nur der Download eines Modells braucht das Internet. Die native Bibliothek wird erst bei der Initialisierung geladen.

## Modelle herunterladen

`Models` verwaltet einen Ordner mit Sprachmodellen: herunterladen, auflisten und löschen. `MODELS` nennt die angebotenen Modelle mit Sprache, Größe und SHA-256. Der Anbieter selbst veröffentlicht nur MD5. Ein Download startet nur auf Aufruf. Das Modell erscheint erst, wenn Prüfsumme und Aufbau stimmen, bei Fehler oder Abbruch bleibt nichts zurück. Bisher nutzt das nur die [Desktop-App](../../apps/desktop/README.md#sprachmodell-für-vosk-laden).

Ein neues Modell braucht einen Eintrag in `src/models.rs`. Es muss `am/final.mdl` und `conf/model.conf` enthalten. Die kleinen Modelle für Portugiesisch und Türkisch sind anders aufgebaut und fehlen deshalb.

## Desktop einrichten

Die [Vosk-Laufzeit](https://github.com/alphacep/vosk-api/releases) muss zum Betriebssystem und zur Architektur des Prozesses passen. Nur vertrauenswürdige Bibliotheken verwenden, da sie im Sona-Prozess ausgeführt werden. Die [Sprachmodelle](https://alphacephei.com/vosk/models) sind separat erhältlich. Die gewünschte Lizenz und den Speicherbedarf vor dem Download prüfen. Für den Vergleich mit der Tastatur dient `vosk-model-small-de-0.15`.

| System | Bibliothek neben dem Programm |
|---|---|
| Linux | libvosk.so |
| Windows | libvosk.dll und die mitgelieferten abhängigen DLLs |
| macOS | libvosk.dylib |

Alternativ verweist `SONA_VOSK_LIBRARY` direkt auf die absolute Bibliotheksdatei. Die Variable hat Vorrang. Ein relativer Pfad wird abgelehnt. Auf Android nutzt Sona die mit der APK ausgelieferte Bibliothek. Für den JNI-Test auf einem Entwicklungsrechner gilt die Desktop-Regel. Bei der JVM ist das ausführbare Programm üblicherweise Java. Deshalb beim Sprachtest die Variable explizit setzen.

Das Modellverzeichnis muss die entpackten Unterordner `am` und `conf` enthalten. Sona prüft vorab `am/final.mdl` und `conf/model.conf`. Die vollständige Modellprüfung übernimmt Vosk. Die Sprachangabe deklariert die Sprache des ausgewählten Modells. Sie übersetzt den Text nicht. Für ein anderes Modell beim nächsten Start den Pfad wechseln. Die CLI erhält den Pfad über `--model`. Die Standardsprache ist `de`.

### Beispiel für Linux und macOS

Im Ordner des Programms mit passender nativer Bibliothek und entpacktem Modell ausführen. Für WAV, MP3 oder andere Container wandelt FFmpeg das Signal in PCM um.

```sh
ffmpeg -v error -i diktat.wav -ac 1 -ar 16000 -f s16le - | ./sona-cli vosk de --model vosk-model-small-de-0.15
```

Diktat vom Standardmikrofon unter Linux für zehn Sekunden

```sh
ffmpeg -v error -f pulse -i default -t 10 -ac 1 -ar 16000 -f s16le - | ./sona-cli vosk de --model vosk-model-small-de-0.15
```

### Beispiel für Windows in PowerShell

```powershell
$env:SONA_VOSK_LIBRARY = 'C:\Sona\Vosk\libvosk.dll'
cmd /c ".\sona-cli.exe vosk de --model C:\Sona\Modelle\vosk-model-small-de-0.15 < diktat.pcm"
```

Der PCM-Eingang erwartet 16 kHz, Mono, vorzeichenbehaftete 16-Bit-Samples in Little Endian ohne Header. Die CLI schreibt Vorschau und Diagnosen auf stderr und den bestätigten Text auf stdout. Bei einem Fehler wechselt sie nicht zu einem Cloud-Dienst.

## Verwendung in Rust

```rust
use sona_vosk::{ModelSpec, Vosk};
use sona_core::Session;
use std::sync::Arc;

async fn start() -> Result<Session, Box<dyn std::error::Error>> {
    let spec = ModelSpec::new("vosk-model-small-de-0.15", "de")?;
    let provider = Arc::new(Vosk::load(spec)?);
    Ok(Session::start(provider, "de-DE")?)
}
```

Die Anwendung kann das geladene Modell als Arc für mehrere Sitzungen behalten. Jede Sitzung besitzt ihren eigenen Decoder. Die Modellinitialisierung und das Decodieren enthalten synchrone native Aufrufe. In grafischen Anwendungen außerhalb des UI-Threads betreiben.

## Reproduzierbarer Vergleich

Nach dem Android-Build im Workspace-Stamm die Variablen `SONA_VOSK_LIBRARY` und `SONA_TEST_PCM` auf absolute Pfade setzen. Dann `bash scripts/check-vosk.sh <Modellordner>` mit absolutem Pfad ausführen. Der Test erwartet eine ausreichend lange deutsche Sprachprobe mit Zwischenstand. Er prüft Abbruch, Modellwiederverwendung, Stille und die Übereinstimmung der Endtexte über CLI und Kotlin/JNI. Nur unkritische Testdaten einsetzen. Der lokale Test prüft keine Android-Hardware.
