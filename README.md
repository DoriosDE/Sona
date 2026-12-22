# Sona 0.3.4 · Streaming-Diktat in Rust

Der Workspace enthält den plattformunabhängigen Diktierkern, drei Provider und eine CLI für PCM-Audio. Der Mock läuft ohne Konto und Netzwerk. Anthropic Voice ist experimentell. Das Produktziel ist eine eigenständige Desktop-Anwendung. Die Android-Diktiertastatur soll als Proof of Concept zeigen, dass der gemeinsame Rust-Kern den Diktierablauf auf beiden Plattformen steuern kann. Sona benötigt weder Home Assistant noch einen eigenen Server.

## Projektstand

Mit v0.2.0 kann die [Android-Tastatur](apps/android/README.md) nach dem Stopp den erkannten Text mit Claude Haiku 4.5 korrigieren. Die [Diktatkorrektur](docs/DICTATION_CORRECTION.md) ist standardmäßig aus. Auch bei lokaler Vosk-Erkennung sendet die aktivierte Korrektur Text und Anweisung an Claude. Der vorhandene OAuth-Zugang muss für diesen Dienst freigeschaltet sein.

[Roadmap](ROADMAP.md) · [Changelog](CHANGELOG.md) · [Architektur](docs/ARCHITECTURE.md) · [Entscheidungen](docs/DECISIONS.md) · [Android](apps/android/README.md) · [Desktop](apps/desktop/README.md) · [UI-Konzept Desktop](docs/UI_CONCEPT.md)

## Offline-Diktat auf dem Desktop

Ab 0.1.6 verwenden CLI und Android-Tastatur denselben Rust-Provider `sona-vosk`. Die Desktop-CLI nimmt PCM über die Standardeingabe an. Das Linux-Paket enthält die native Bibliothek und das deutsche Modell. Bei einem eigenen Build die [Vosk-Einrichtung für Linux, Windows und macOS](crates/sona-vosk/README.md) beachten.

```sh
./sona-cli vosk de --model ./vosk-model-small-de-0.15 < diktat.pcm
```

## Android-Diktiertastatur

Die Test-APK für Android 9 oder neuer (ARM64 und x86-64) enthält deutsche Offline-Erkennung mit Vosk, den Mock und den optionalen Cloud-Provider Anthropic Voice. Vosk bleibt Standard. Anthropic verwendet beim Start jedes Android-Diktats die primäre Systemsprache. Für Anthropic ist ein gesondert autorisierter Voice-Zugang erforderlich. Die Einrichtung führt durch Mikrofonfreigabe und Tastaturauswahl. [Anleitung, Gerätetest und APK-Build](apps/android/README.md)

## Erste Schritte

Im entpackten Ordner mit Rust 1.100 oder neuer sowie einem C-Compiler für die TLS-Abhängigkeit ausführen. Mit rustup wird die in `rust-toolchain.toml` festgelegte Version automatisch verwendet. Beim ersten Build lädt Cargo die Abhängigkeiten aus Cargo.lock.

```sh
cargo run --locked -p sona-cli -- demo
cargo test --locked --workspace
cargo build --locked --release
```

Die Demo speist synthetische Stille ein. Der Mock liefert schrittweise den festen Text „Hallo von Sona.“. Die CLI schreibt die Vorschau auf stderr und das Endergebnis auf stdout. Beide können sensible Inhalte enthalten. Sona legt keine Aufnahme oder Verlaufdatei an.

## Mit Docker bauen

Im Projektverzeichnis mit Docker Compose v2 oder neuer ausführen. Docker Desktop muss im Linux-Modus laufen. Rust, Clippy und rustfmt in Version 1.100.1 kommen aus dem Container. Beim ersten Aufruf lädt Docker die Images und Cargo die Abhängigkeiten.

| Befehl | Ergebnis |
|---|---|
| `docker compose run --rm fmt` | Formatiert den Rust-Code von Kern und Desktop-App direkt im Projektverzeichnis. |
| `docker compose run --rm check` | Prüft die Formatierung von Kern und Desktop-App und führt Clippy für alle Targets des Haupt-Workspace aus. |
| `docker compose run --rm test` | Führt die Workspace-Tests, die Demo und die Offline-Korrektur aus der CI aus. |
| `docker compose run --rm build` | Baut den Linux-Release und kopiert die CLI nach `dist/sona-cli`. |
| `docker compose run --rm android` | Baut die testsignierte APK für ARM64 und x86-64, prüft sie und führt den JNI-Smoke-Test aus. Die APK liegt danach unter `dist/Sona-v<Version>.apk`. |

Für Android muss `ANDROID_HOME` auf ein lokales Android-SDK mit der bereits akzeptierten Lizenz unter `licenses/android-sdk-license` zeigen. Docker bindet diese Datei während der SDK-Installation als Build-Secret ein. Das Image verwendet JDK 21, Android 35, Build-Tools 35.0.0 und NDK 27.3.13750724. Der erste Build benötigt mehrere GB freien Platz.

Die Quellen sind schreibgeschützt eingebunden, nur `fmt` darf sie ändern. Cargo-Cache, Zwischenprodukte und der lokale Android-Testschlüssel bleiben in Docker-Volumes erhalten. Wer die Volumes löscht, benötigt für ein Update der installierten Test-App den bisherigen Schlüssel oder muss die App neu installieren. Nach Änderungen am Dockerfile den jeweiligen Befehl mit `--build` vor dem Dienstnamen ausführen.

Für die **Windows-EXE** in PowerShell mit Rust und den Visual Studio C++ Build Tools nativ bauen. Dafür ist rustfmt optional.

```powershell
cargo build --locked --workspace --release -j 2
.\target\release\sona-cli.exe demo
```

## Mikrofon oder Datei

Beispiel für zehn Sekunden unter Linux mit FFmpeg und PulseAudio oder PipeWire-Pulse.

```sh
ffmpeg -nostdin -loglevel error -f pulse -i default -t 10 -ac 1 -ar 16000 -f s16le - | ./target/release/sona-cli mock de
```

Für eine vorhandene Aufnahme im gleichen Terminal mit Wiedergabe in Echtzeit:

```sh
ffmpeg -nostdin -loglevel error -re -i notiz.wav -ac 1 -ar 16000 -f s16le - | ./target/release/sona-cli mock de
```

Die CLI erwartet headerloses, vorzeichenbehaftetes PCM16 Little Endian, mono, 16 000 Hz. Dateiende schließt das Diktat ab. Strg+C bricht ab. Der Mock prüft den Datenpfad und erzeugt keine Spracherkennung. Audioquellen und Resampling übernimmt in diesen Beispielen FFmpeg. Im Core genügen Blöcke mit 1 bis 320 i16-Samples.

## Provider-Vertrag

| Paket | Verantwortung |
|---|---|
| sona-core | Trait `Transcriber`, Session, Audio-Warteschlange, Live-Vorschau, Abschluss und Abbruch |
| sona-mock | Reproduzierbare lokale Ausgaben ohne Netzwerk |
| sona-anthropic | Credential-Quelle, WebSocket, TLS, Zwischenstände, Segmentgrenzen und Fehler |
| sona-vosk | Gemeinsames Modell, native Vosk-Bibliothek und getrennte Decoder pro Diktat |
| sona-android | JNI, Auswahl zwischen Vosk, Anthropic und Mock sowie Rückruf für rotierte Tokens |
| sona-cli | Providerwahl, PCM-Eingang und Textausgabe |

In einem laufenden Tokio-Runtime-Kontext kann der Aufrufer pro Sitzung einen anderen Provider auswählen. Dieselbe Provider-Instanz lässt sich für mehrere Sitzungen verwenden.

```rust
use sona_core::{Result, Session, Transcriber};
use std::sync::Arc;

async fn dictate(provider: Arc<dyn Transcriber>, audio: &[i16]) -> Result<String> {
    let session = Session::start(provider, "de-DE")?;
    for frame in audio.chunks(sona_core::FRAME_SAMPLES) {
        session.push(frame).await?;
    }
    session.finish().await
}
```

- Für echtes Streaming pro eingehendem Audioblock push aufrufen. try_push wartet nicht. Bei Busy den Block erneut anbieten oder das Diktat abbrechen. Die Warteschlange fasst 100 Blöcke, also bei 20 ms je Block zwei Sekunden. Für Echtzeit-Callbacks einen separaten Audio-Worker vorsehen.
- Mit session.updates() vor dem Senden einen Beobachter holen. latest() liefert den Zustand, next().await die nächste Änderung. Pro Snapshot committed und pending neu darstellen. Zwischenstände können zusammengefasst werden. Nur das Ergebnis von finish() automatisch einfügen.
- finish() verbraucht die Sitzung und wartet höchstens 20 Sekunden. cancel().await und Drop stoppen den Provider. Keine erneute Übertragung nach Abbruch. Bereits versandtes Audio lässt sich nicht zurückholen.
- Neue Provider implementieren Transcriber::run. ready() nach Initialisierung aufrufen, recv() bis None lesen, partial() für Korrekturen und commit() für feste Segmente nutzen. Vorzeitiger Erfolg oder unbestätigter Resttext führt zu Incomplete. Beim Providerwechsel bleiben Audioquelle und UI identisch.

## Anthropic Voice und Ablauf der Anmeldung

Der direkte Modus überträgt Sprache an Anthropic. Der Dienst hinter Claude Code /voice ist privat und undokumentiert. Ein Abo ist keine zugesicherte Berechtigung für Drittsoftware. Sona identifiziert sich als Sona und kann daher auch mit gültigem Zugang abgewiesen werden. Nur mit entsprechender Erlaubnis verwenden. Keine Abrechnung oder Verfügbarkeit zugesichert. Der direkte Modus wurde ohne echten Account gegen einen simulierten WebSocket getestet.

Die CLI wählt den Provider über `sona-cli anthropic de` aus. Ohne weitere Optionen erwartet sie einen bereits autorisierten, für diesen Dienst gültigen Bearer in SONA_VOICE_TOKEN. Keine Zugangsdaten als Argumente, im Repository, in der CI oder in Logs hinterlegen. Die CLI erneuert diesen einzelnen Wert nicht. Ein gewöhnlicher Anthropic-API-Key ist kein Ersatz. Der integrierte OAuth-Login benötigt weder fremde Anmeldedateien noch einen Hintergrunddienst.

| Konfiguration | Verhalten |
|---|---|
| AnthropicStt::new | Fester Zugang ohne Ablaufmetadaten, bei 401 sofortiger Fehler |
| AnthropicStt::with_token | Fester Zugang mit optionalem Ablaufzeitpunkt, abgelaufene Werte vor Verbindungsaufbau abweisen |
| AnthropicStt::with_source | Eine berechtigte Host-Anwendung implementiert TokenSource::fresh und liefert AccessToken mit optionalem SystemTime-Ablaufdatum |

### Erneuerung in der Host-App

Eine Instanz pro Konto in einer dauerhaften Tokio-Runtime verwenden. Die App übergibt eine autorisierte Quelle als `Arc<dyn TokenSource>` oder asynchronen Callback an `AnthropicStt::with_source`. Für OAuth übernimmt `AnthropicSource` den Austausch und die Rotation. Die Host-App stellt die Erstanmeldung und den Speicher bereit. Für den privaten Sprachdienst ist kein offiziell unterstützter externer OAuth-Flow belegt.

- `prepare().await` wärmt den Zugang vor der Aufnahme auf und prüft nach Standby erneut die Systemzeit. Der erste Verbindungsaufbau startet die Verwaltung auch ohne Aufwärmen.
- Die aktive Runtime erneuert den Zugang alle sieben Stunden oder zehn Minuten vor dem bekannten Ablauf, je nachdem, was früher eintritt. Bei höchstens zehn Minuten Gesamtlaufzeit erfolgt die Prüfung nach der Hälfte der Restlaufzeit. Ohne Ablaufdatum gilt der Sieben-Stunden-Takt. Ein vom Betriebssystem suspendierter Prozess kann keinen Timer ausführen.
- Gleichzeitige Diktate teilen sich einen Erneuerungsvorgang. Bei HTTP 401 vor dem Audioversand darf genau ein neuer Verbindungsversuch mit geändertem Zugang erfolgen. Bei 403 und nach Beginn der Übertragung wird kein Audio wiederholt.
- Die Quelle hat acht Sekunden Zeit. Bei Netzwerkfehler, Timeout, 429 oder 5xx wartet Sona 60 Sekunden bis zum erneuten Versuch. Ein alter Zugang darf nur bei bekanntem, noch nicht erreichtem Ablauf und ohne vorherige Ablehnung weiterverwendet werden.
- `auth_status()` liefert einen Tokio-Watch-Kanal mit Idle, Refreshing, Ready, Retrying und SignInRequired. Ready bestätigt nur die lokale Verfügbarkeit. Bei SignInRequired stoppt die Erneuerung. Nach erfolgreicher Anmeldung eine neue Instanz erstellen. Nach Freigabe der letzten Provider-Referenz endet die Verwaltung.

### Einmalige Anmeldung im Browser

**Experimentell.** Sona nutzt wie [AI Subscription Assist](https://github.com/FezVrasta/ai-subscription-assist/blob/main/custom_components/ai_subscription_assist/config_flow.py) die öffentliche Claude-Code-Client-ID `9d1c250a-e61b-44d9-88ed-5944d1962f5e`. Die Freigabe im Browser kann deshalb Claude Code als Client ausweisen. Die Zugangsdaten erhält Sona. [Anthropics Regeln](https://code.claude.com/docs/en/legal-and-compliance) schließen Claude.ai-Login in Drittanbieter-Apps aus. Nur mit entsprechender Genehmigung einsetzen. Live-Kompatibilität und Zugang zum Sprachdienst sind ungeprüft.

```sh
cargo run --locked -p sona-cli -- login --oauth-dir "$HOME/.sona"
```

1. Den angezeigten Link im Browser öffnen und bei Claude anmelden.
2. Den vollständigen Autorisierungscode in dasselbe Terminal einfügen und Enter drücken. Die Eingabe bleibt unsichtbar. Weder Passwort noch Code in den Chat eingeben.
3. Sona tauscht den Code direkt bei Anthropic ein und speichert Client-ID und Refresh-Token im Schlüsselspeicher des Betriebssystems. Ein erfolgreicher Login ersetzt die vorherige Anmeldung in diesem Verzeichnis. Nach einem Abbruch den Befehl für einen neuen Link wiederholen.

Der Befehl erstellt das private Zielverzeichnis, wenn es fehlt. Unter Windows einen privaten absoluten Pfad angeben. Sona benötigt kein Home Assistant und keinen lokalen Webserver. Die Rust-Schnittstelle besteht aus `AnthropicOAuth::start()`, `authorization_url()` und `finish(code, store).await`. Sona verwendet PKCE mit S256 und unabhängigem Zufallswert für `state`. Bei `code#state` prüft Sona den mitgelieferten Wert. Bei einem kurzen Code verwendet Sona den lokal erzeugten Wert. Für Diktate fordert Sona nur `user:profile` und `user:inference` an. Die ASA-Berechtigung `org:create_api_key` entfällt.

### Sichere Tokenverwaltung ab 0.1.4

| Desktop | Speicher |
|---|---|
| Linux | Secret Service über D-Bus mit verschlüsselter Übertragung, z. B. GNOME Keyring |
| macOS | Schlüsselbund |
| Windows | Windows-Anmeldeinformationsverwaltung |

Sona speichert den Refresh-Token, die Client-ID und die letzte bekannte Ablaufzeit im Systemdienst. Der Access-Token bleibt im Arbeitsspeicher. Der Schutz auf der Festplatte hängt vom gewählten Betriebssystemdienst und seiner Konfiguration ab. Der Dienst muss verfügbar und entsperrt sein. Bei einem Fehler gibt es keinen Rückfall auf eine Klartextdatei. Auf Linux-Systemen ohne Desktop kann der Dienst fehlen.

Der absolute Profilpfad bestimmt über einen Hash des kanonischen Pfads den Eintrag im Schlüsselspeicher. Dasselbe Verzeichnis für alle Aufrufe verwenden. Der Ordner enthält nur die Sperrdatei `oauth.lock` und benötigt unter Unix Modus 700. Unter Windows einen privaten Ordner verwenden. Vor einem Umzug mit dem alten Pfad abmelden. Das Löschen des Ordners allein löscht die Anmeldung nicht.

#### Bestehende Anmeldung von 0.1.2 oder 0.1.3 übernehmen

Nur bei bestehender `oauth.json` einmal ausführen. Die Datei muss unter Unix privat sein (Modus 600). Währenddessen alle weiteren Sona-Prozesse für dieses Profil schließen.

```sh
cargo run --locked -p sona-cli -- migrate --oauth-dir "$HOME/.sona"
```

Sona prüft das Dateiformat, schreibt den Eintrag und vergleicht ihn mit dem zurückgelesenen Inhalt. Erst danach wird die Datei entfernt. Ein identischer bereits vorhandener Eintrag erlaubt die Wiederholung. Bei unterschiedlichen Anmeldungen bleiben beide erhalten. Alte Sicherungskopien und eventuell nach einem Absturz zurückgebliebene `oauth.*.tmp` separat prüfen. Das Entfernen der Datei garantiert keine physische Löschung aller Kopien.

#### Status, Verbindungsprüfung und Abmeldung

```sh
cargo run --locked -p sona-cli -- status --oauth-dir "$HOME/.sona"
cargo run --locked -p sona-cli -- auth-check --oauth-dir "$HOME/.sona"
cargo run --locked -p sona-cli -- anthropic de --oauth-dir "$HOME/.sona" < diktat.pcm
cargo run --locked -p sona-cli -- logout --oauth-dir "$HOME/.sona"
```

- `status` fragt lokal den Schlüsselspeicher ab. Die UTC-Zeit bezieht sich auf den zuletzt ausgestellten Access-Token. Sie ist nach einer Migration bis zum nächsten Austausch unbekannt. Ein abgelaufener Access-Token kann mit einem gültigen Refresh-Token erneuert werden.
- `auth-check` führt einen echten HTTPS-Austausch durch und kann den gespeicherten Refresh-Token ersetzen. Der Befehl sendet kein Audio und prüft keine Voice-Berechtigung.
- `anthropic` fordert bei jedem CLI-Start einen frischen Access-Token an. Nur ein Prozess gleichzeitig darf das Profil verwenden. Die Option `--oauth-dir` ignoriert SONA_VOICE_TOKEN und lässt sich nicht mit `--token-helper` kombinieren.
- `logout` löscht den lokalen Schlüsselspeichereintrag sowie eine vorhandene gültige Sona-Altdaten-Datei im angegebenen Verzeichnis. Ein Widerruf beim Anbieter erfolgt nicht. Andere Profile, externe Helfer und Umgebungsvariablen bleiben unverändert.

Wie beim [Refresh in AI Subscription Assist](https://github.com/FezVrasta/ai-subscription-assist/blob/main/custom_components/ai_subscription_assist/__init__.py) sendet Sona den Grant-Typ `refresh_token`, die Client-ID und den Refresh-Token als JSON an `https://console.anthropic.com/v1/oauth/token`. Weiterleitungen bleiben deaktiviert. Sona verlangt eine positive Laufzeit in Sekunden (`expires_in`). Der Access-Token bleibt im Arbeitsspeicher. Enthält die Antwort einen Ersatz für den Refresh-Token, speichert die CLI den Ersatz. Andernfalls behält sie den vorigen Refresh-Token und aktualisiert die Ablaufzeit.

Für eine App `AnthropicSource::new(client_id, refresh_token, store)` erstellen und mit `AnthropicStt::with_source(Arc::new(source))` verwenden. Der eigene `RefreshStore::save` muss den neuen Wert synchron und dauerhaft sichern, etwa über einen plattformgeschützten Speicher. Scheitert das Speichern, versucht die laufende Instanz vor dem nächsten Austausch zuerst die Speicherung erneut. Endet der Prozess vor erfolgreicher Speicherung oder geht die Antwort bei der Rotation verloren, kann eine neue Anmeldung nötig sein.

### Android-Tokenverwaltung

Die Android-Tastatur bietet einen temporären Zugang im Arbeitsspeicher oder einen verschlüsselten OAuth-Speicher mit Android Keystore. Der Rust-Provider meldet die Token-Rotation über `RefreshStore::issued` an Kotlin. Der Browser-Login ist auch in der Android-App verfügbar. Die Schlüsselbunde der Desktop-Systeme verwenden CLI und Desktop-App über `sona-credentials`. [Android-Einrichtung und Voraussetzungen](apps/android/README.md#spracherkennung-mit-anthropic-einrichten)

### Optionaler lokaler Tokenlieferant für die CLI

Mit `--token-helper` kann die CLI ein ausdrücklich gewähltes, vertrauenswürdiges Programm über einen absoluten Pfad starten. Unter Windows muss es eine EXE sein. Der Aufruf erfolgt direkt ohne Shell. Das Programm läuft mit den Rechten des Benutzers, erbt die Umgebung außer SONA_VOICE_TOKEN und bekommt weder Mikrofonstream noch Kommandozeilenargumente. Nur selbst geprüfte Programme verwenden. Der statische Umgebungswert wird in diesem Modus ignoriert.

Das Programm liefert auf stdout genau ein JSON-Objekt mit `access_token` und `expires_at` (absolute Unixzeit in Sekunden, maximal 16 KiB für die gesamte Antwort). Es muss einen frischen Zugang liefern können. Keine Refresh-Tokens übergeben. Exitcode 75 bedeutet vorübergehend nicht verfügbar. Andere Fehler erfordern eine erneute Anmeldung. Die CLI hält den Zugang nur pro Prozess. Ein Hilfsprogramm muss parallele Aufrufe aus mehreren Prozessen selbst koordinieren.

Lokaler Test mit synthetischen Testdaten unter Linux und macOS

```sh
cargo build --locked -p sona-cli --example demo_broker
cargo run --locked -p sona-cli -- auth-check --token-helper "$PWD/target/debug/examples/demo_broker"
```

Unter Windows in PowerShell

```powershell
cargo build --locked -p sona-cli --example demo_broker
cargo run --locked -p sona-cli -- auth-check --token-helper "$PWD\target\debug\examples\demo_broker.exe"
```

Mit `--token-helper` startet auth-check nur den lokalen Helfer. Der Beispielprozess liefert absichtlich ungültige Testdaten für den entfernten Dienst. Für einen autorisierten Lieferanten akzeptiert `sona-cli anthropic de --token-helper ABSOLUTER_PFAD` denselben PCM-Eingang wie der Mock. Die CLI verarbeitet ein Diktat pro Prozess. Die periodische Erneuerung ist vor allem für dauerhafte App-Instanzen relevant.

Seit 0.1.10 fordert der gemeinsame Provider die Conversation Engine mit Deepgram Nova 3 über Anthropic an. [Native Android-Vorschau und Diagnose](apps/android/README.md#vorschau-mit-anthropic)

Das Sprachprotokoll verwendet Mono-PCM mit je 500 ms Stille vor und nach dem Audio, KeepAlive alle acht Sekunden und CloseStream zum Abschluss. Die Vorschau ersetzt unbestätigten Text. Ein Endpoint bestätigt ein Segment. Nach CloseStream wartet Sona zunächst 1,5 s, bei weiteren Textmeldungen bis zu 5 s und nach Bestätigung noch bis zu 350 ms auf Nachläufer. Diese Zeitfenster sind heuristisch. Der TLS-Client verwendet rustls mit ring und WebPKI-Wurzeln. Der ring-Provider hat keine hybriden Post-Quanten-Gruppen.

## OpenAI über das ChatGPT-Abo

**Experimentell.** `sona-openai` meldet sich mit der öffentlichen Codex-Client-ID `app_EMoamEEZ73f0CkXaXp7hrann` bei ChatGPT an. Der Ablauf ist in [docs/OPENAI_LOGIN.md](docs/OPENAI_LOGIN.md) beschrieben. Sona nutzt das Kontingent des ChatGPT-Abos für die Textkorrektur, ohne API-Key und ohne API-Abrechnung. Die Live-Transkription läuft mit derselben Anmeldung in `sona-cli` und in der Android-Tastatur. OpenAI dokumentiert sie für Apps nicht. Laut OpenAI wird die Audioeingabe nicht abgerechnet. Bei Plus teilen sich alle Apps, die das Abo nutzen, ein Fünf-Stunden-Kontingent.

```sh
cargo run --locked -p sona-cli -- openai login --profile-dir "$HOME/.sona-openai"
cargo run --locked -p sona-cli -- openai models --profile-dir "$HOME/.sona-openai"
echo "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr" | cargo run --locked -q -p sona-cli -- openai correct de --model SLUG --profile-dir "$HOME/.sona-openai"
cargo run --locked -q -p sona-cli -- openai stt de --profile-dir "$HOME/.sona-openai" < aufnahme.pcm
cargo run --locked -p sona-cli -- openai logout --profile-dir "$HOME/.sona-openai"
```

1. `login` zeigt einen Link zu `auth.openai.com`. Ihn im Browser auf demselben Rechner öffnen und mit ChatGPT anmelden. Sona empfängt die Antwort über `http://localhost:1455/auth/callback` und weicht auf Port 1457 aus. Ist 1455 belegt, bittet Sona eine dort laufende Anmeldung per `/cancel`, den Port freizugeben. Sona wartet bis zu fünf Minuten.
2. Im Schlüsselspeicher des Betriebssystems liegen das Refresh-Token und die ChatGPT-Konto-ID aus dem Token. Die Signatur des Tokens prüft Sona nicht, es kommt direkt vom Token-Endpunkt.
3. Modellliste und Korrektur laufen über `https://chatgpt.com/backend-api/codex` mit den Headern `originator: sona`, `chatgpt-account-id` und `session-id`. Der Request-Body ist zstd-komprimiert. Angeboten werden nur `gpt-`-Modelle mit einer Version über 5.5, außer `gpt-5.6`. `openai correct` gibt den korrigierten Text auf stdout und die Diagnose (Reasoning-Stufe, Token, Zeiten) auf stderr aus.
4. `openai stt` liest rohes PCM (s16le, mono, 16 kHz) von stdin und sendet das Audio an `wss://api.openai.com/v1/realtime?intent=transcription` mit dem Modell `gpt-live-transcribe`. Vorschau und Zeiten gehen auf stderr, der Endtext auf stdout.
5. `logout` widerruft das Refresh-Token und löscht den lokalen Zugang. Anmeldungen einer älteren Sona-Version (dynamische Registrierung) gelten als abgemeldet.

Die Android-App nutzt denselben Weg, siehe [apps/android/README.md](apps/android/README.md).

## Prüfung und Plattformen

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

Die Tests laufen ohne Cloudzugriff, darunter ein echter WebSocket-Handshake über einen lokalen In-Memory-Duplexkanal mit simulierten Antworten. Die CI-Datei bereitet Linux, Windows und einen Check für Android ARM64 vor. Ein eigener Windows-Job prüft die Desktop-App. Pushes, die nur Markdown-Dateien oder `docs/` ändern, starten keinen Lauf. macOS läuft nur bei manuellem Start: auf GitHub unter „Actions“ → „Sona“ → „Run workflow“. Für den Android-Check Rust-Target aarch64-linux-android und Android NDK installieren. Die Variablen für Clang und llvm-ar stehen in .github/workflows/ci.yml. Ein cargo check prüft den Code, aber weder APK-Linking noch Mikrofonhardware.

## Referenzen

- [Claude Code Voice](https://code.claude.com/docs/en/voice-dictation) und [Regeln zur Authentifizierung](https://code.claude.com/docs/en/legal-and-compliance)
- [Ablauf und Erneuerung der Claude-Code-Anmeldung](https://code.claude.com/docs/en/authentication)
- [jaskier-os/anthropic-stt](https://github.com/jaskier-os/anthropic-stt/blob/main/src/claude-credentials.js) und [AI Subscription Assist](https://github.com/FezVrasta/ai-subscription-assist/blob/main/custom_components/ai_subscription_assist/stt.py) als Vergleich für die Ablaufprüfung
- [Handy](https://github.com/cjpais/Handy) als Referenz für den Diktierablauf
