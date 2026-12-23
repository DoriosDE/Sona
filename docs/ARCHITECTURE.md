# Architektur

## Ordner

Ausführbare Anwendungen liegen unter `apps/`, gemeinsame Rust-Bibliotheken unter `crates/`. Dazu gehört auch `crates/sona-android`, die JNI-Bibliothek der Android-App. `crates/sona-credentials` speichert Anmeldungen für CLI und Desktop-App im Schlüsselspeicher des Betriebssystems und sperrt jedes Profil für einen Prozess. Das Crate kennt keine Anbieter: Es setzt `SecretStore` aus `sona-core` um. Format und Name des Eintrags gehören zu `AnthropicLogin` und `OpenAiLogin` in den Anbieter-Crates. Android nutzt dieselben Typen. Dort setzt `JavaStore` in `sona-android` `SecretStore` um. Kotlin verschlüsselt den Eintrag mit dem Android Keystore (`KeystoreEntry`) und verhindert, dass eine alte Anfrage nach einer Abmeldung noch schreibt (`CredentialGuard`).

## Gemeinsamer Rust-Kern

`crates/sona-core` definiert Sitzungen und die Provider-Schnittstelle. `sona-mock`, `sona-vosk` und `sona-anthropic` liefern Testdaten, lokale Spracherkennung und experimentelle Cloud-Transkription. `sona-openai` ergänzt Textkorrektur und eine experimentelle Live-Transkription. `sona-texts` enthält die Oberflächentexte, eine JSON-Datei je Sprache mit denselben Schlüsseln. Desktop- und Android-App zeigen dieselben Texte in der ersten bekannten Systemsprache, sonst Englisch. Android holt sie über `Bridge.texts` und `t()`. Nur den Namen der Tastatur zeigt Android selbst aus `res/values*/strings.xml` an. `sona-cli` dient als Testwerkzeug. Der gemeinsame Audiopfad verarbeitet einkanaliges PCM mit 16 Bit und 16 kHz.

## Zielstruktur der Anbieter-Crates

[ADR-006](DECISIONS.md#adr-006--anbieterbasierte-crate-architektur-mit-cargo-features) legt für Anthropic und OpenAI dieselbe Struktur fest. Die Tabelle beschreibt das Zielbild. Der aktuelle Ausbau unterscheidet sich je Anbieter.

| Pfad im Crate | Aufgabe | Cargo-Feature |
|---|---|---|
| `Cargo.toml`, `src/lib.rs` | Features, optionale Abhängigkeiten und öffentliche Schnittstellen | Gemeinsam |
| `src/auth.rs`, `src/oauth.rs` | Anmeldung, Tokenverwaltung und Erneuerung | Gemeinsam, soweit benötigt |
| `src/client.rs` | Netzwerkzugriff des Anbieters | Gemeinsam, soweit benötigt |
| `src/diagnostics.rs` | Verbindungsstatus und Laufzeiten ohne Zugangsdaten oder Diktatinhalte | Gemeinsam; derzeit nur `stt` |
| `src/stt/mod.rs` | STT-Schnittstelle und Sitzungsablauf | `stt` |
| `src/stt/audio.rs` | Audioformat und erforderliche Abtastratenkonvertierung | `stt` |
| `src/stt/transport.rs` | Verbindungsaufbau und Audiotransport | `stt` |
| `src/stt/events.rs` | Vorschau, Endtext und Fehlerereignisse | `stt` |
| `src/correction/mod.rs` | Textkorrektur mit festem Haiku 4.5 | `correction` |
| `tests/` | Integrations- und Vertragstests | Je aktivierter Funktion |

Anbieter mit nur einer Funktion lassen das jeweils andere Modul weg. Die Anwendung unterscheidet zwischen einkompilierten Funktionen und den Berechtigungen des angemeldeten Kontos.

Die Anwendung kombiniert die Funktionen über `sona-core`. Beispielsweise kann Vosk das gesamte Diktat einschließlich Vorschau lokal erkennen. Erst nach Stopp darf die separat aktivierte Claude-Korrektur den bestätigten Text erhalten. Vosk ist dabei der einzige STT-Anbieter. Für ein OpenAI-Diktat liefert ausschließlich OpenAI die Vorschau.

Cargo führt die Features desselben Pakets aus dem Abhängigkeitsgraphen zusammen. Deshalb müssen die Zielanwendungen ihre Feature-Auswahl explizit festlegen und die tatsächlich eingebundenen Abhängigkeiten je Build prüfen.

## Android

Die Aufnahme läuft von `apps/android/src/Keyboard.kt` über `Bridge.kt` und `crates/sona-android` zum Rust-Kern. Android zeigt die laufende Vorschau und übernimmt nach dem Stopp den bestätigten Text.



- **Rust** verarbeitet die Audioblöcke, steuert die Sitzung und die Provider, verwaltet Zwischenstände und entscheidet bei Stopp, Fehler oder Abbruch, ob ein Ergebnis zur Ausgabe freigegeben wird.
- **Android und Kotlin** stellen die Tastatur über `InputMethodService` bereit, holen die Mikrofonberechtigung ein, erfassen Audio mit `AudioRecord` und zeigen die Vorschau an. Vor dem Einfügen prüft Android, ob das ursprüngliche Eingabefeld noch aktiv ist. Die Tastatur ermöglicht die Rückkehr zur vorherigen Eingabemethode.
- **JNI** überträgt Audioblöcke und Bedienereignisse an Rust sowie Status und Text zurück an Android. Die Sitzungslogik bleibt an einer Stelle in Rust.


## Desktop

[`apps/desktop`](../apps/desktop/README.md) nimmt das Standardmikrofon auf und wandelt es in 16 kHz Mono um, weil Windows nur das Format des Geräts liefert. Die Aufnahme beginnt vor dem Verbindungsaufbau, der Kern puffert sie. Den Anbieter lädt die App einmal beim Start.

## Geplante Erweiterungen

Seit v0.2.0 läuft die optionale [Diktatkorrektur](DICTATION_CORRECTION.md) nach Abschluss der Transkription. Ab v0.4.0 soll eine Desktop-Oberfläche mit Rust und Tauri 2 den Kern wiederverwenden. Mikrofonzugriff, Bedienung und Texteingabe bleiben plattformspezifisch. Das Desktop-Gerüst liegt unter `apps/desktop/` und hat einen eigenen Cargo-Workspace. Die Oberfläche ist im [UI-Konzept](UI_CONCEPT.md) beschrieben.
