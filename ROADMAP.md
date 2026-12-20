# Sona – Roadmap

## Android-Proof-of-Concept (v0.1.x)

- [x] Live-Vorschau für Vosk und Anthropic beobachtet
- [x] Finalen Text nach Stop in das Editierfeld übernehmen
- [x] Android-PoC erfolgreich erprobt
- [x] Diagnosemodus und genaue Streaming-Parameter anhand des Quellcodes verifizieren

Zuletzt getaggt wurde v0.1.11. Siehe [Android-PoC](docs/ANDROID_POC.md).

### v0.1.12 – OpenAI-Spracherkennung über das Abo

Ziel ist ein zusätzlicher Speech-to-Text-Provider für Android vor der Einführung der Diktatkorrektur. Die Anmeldung soll später auch für die Codex-Textkorrektur nutzbar sein.

- [x] [ASA](https://github.com/FezVrasta/ai-subscription-assist/blob/b5f456c065de0a5d53463fa7a06080cada9a0da8/custom_components/ai_subscription_assist/stt.py#L54-L56) prüfen. Die STT-Integration ist dort auf Claude beschränkt.
- [ ] Einen für Sona freigegebenen Audiozugang über das OpenAI-Abo ohne separaten API-Key und ohne zusätzliche API-Abrechnung bestätigen.
- [ ] Bei bestätigtem Zugang den Rust-Provider und die Android-Auswahl ergänzen. Audio erst nach expliziter Auswahl übertragen.
- [ ] Mit deutschen Testdiktaten die Ausgabe nach Stopp, Abbruch, Feldwechsel und Kontolimits prüfen. Live-Vorschau nur anbieten, wenn der Zugang Streaming unterstützt.

**Zugangsstatus am 20.12.2026**
Der [offizielle Abo-Zugang für Apps](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) unterstützt derzeit weder Audioeingaben noch die Transkriptions-API. Die [Diktierfunktion von Codex](https://github.com/openai/codex/blob/main/codex-rs/backend-client/src/client.rs) verarbeitet einzelne Audioclips. Daraus ergibt sich keine Freigabe für Sona. Bis zur Bestätigung bleibt die OpenAI-Spracherkennung offen. Es gibt keinen automatischen Wechsel auf eine kostenpflichtige API. Die Textkorrektur kann unabhängig davon weiterentwickelt werden.

## Anbieterarchitektur ab v0.1.12

- [x] [ADR-006](docs/DECISIONS.md#adr-006--anbieterbasierte-crate-architektur-mit-cargo-features) beschlossen. Pro Anbieter gibt es ein Crate mit getrennten Modulen und den Cargo-Features `stt` und `correction`.
- [ ] Nach gesonderter Freigabe die [Modulstruktur](docs/ARCHITECTURE.md#zielstruktur-der-anbieter-crates) je Anbieter umsetzen. Gemeinsame Anmeldung und dienstspezifische Berechtigungen prüfen.
- [ ] In der CI je nach unterstützten Funktionen STT allein, Korrektur allein und beide zusammen bauen und testen. Abhängigkeiten und APK-Größe vergleichen.
- [ ] Unabhängige Auswahl zur Laufzeit prüfen. Keine kombinierte Spracherkennung, keine automatische Umschaltung und keine Vorschau über einen zweiten Anbieter.

## Weitere Roadmap

Festgelegtes Desktop-Gerüst: Rust mit Tauri 2.

### v0.2.0 – KI-gestützte Diktatkorrektur

Die KI-gestützte Diktatkorrektur wird vor der Desktop-Entwicklung umgesetzt und bereits in v0.2.0 in die Android-App integriert. Sie soll anschließend auch in der Desktop-Anwendung verfügbar sein. Die Korrekturlogik soll plattformübergreifend wiederverwendbar sein; eine gemeinsame Implementierung im Rust-Kern ist der vorgesehene Ansatz. Als Bedienungsreferenz dient Open Whisper.

- [ ] Claude mit bestehender Sona-OAuth-Anmeldung und einstellbarem Modell, standardmäßig Haiku 4.5
- [ ] Integration und Erprobung in der Android-App
- [ ] Plattformübergreifend wiederverwendbare Korrekturlogik
- [ ] Rechtschreibung und Zeichensetzung
- [ ] Entfernung von Füllwörtern
- [ ] Erkennung mündlicher Selbstkorrekturen
- [ ] Persönliches Wörterbuch
- [ ] Separat wählbarer Korrekturprovider
- [ ] Optionale lokale Verarbeitung

**Beispiel**

Gesprochen:

> wir treffen uns äh am dienstag nein am mittwoch um 14 uhr

Eingefügt:

> Wir treffen uns am Mittwoch um 14 Uhr.

### v0.2.1 – OpenAI Codex als zweiter KI-Korrekturprovider

- [ ] [Anmeldung und Modellauswahl über das Abo](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) ohne separaten API-Key und ohne automatischen Wechsel zur API-Abrechnung
- [ ] Nur den bestätigten Text an den gewählten Korrekturprovider übergeben, unabhängig von der Spracherkennung
- [ ] Kombinationen mit Vosk und Anthropic Voice sowie Abbruch und Rückkehr zum Original testen

### v0.2.x – Weiterentwicklung und Optimierung

Die Versionsreihe v0.2.x bleibt für die Weiterentwicklung und Optimierung der KI-gestützten Diktatkorrektur unter Android reserviert.

### v0.3.0 – Desktop-Grundgerüst

- [ ] Plattformübergreifende Desktop-Anwendung
- [ ] Integration der KI-gestützten Diktatkorrektur aus v0.2.0
- [ ] Wiederverwendung des bestehenden Rust-Kerns
- [ ] System-Tray
- [ ] Globaler Tastatur-Hotkey
- [ ] Mikrofonaufnahme
- [ ] Start, Stopp und Abbruch
- [ ] Vosk- und Anthropic-Provider

### v0.3.1 – Diktier-Overlay

- [ ] Schwebendes, kompaktes Vorschaufenster
- [ ] Wortweise Live-Transkription
- [ ] Mikrofon-Pegelanzeige
- [ ] Aufnahme- und Verbindungsstatus
- [ ] Kein Fokusverlust der aktiven Anwendung

### v0.3.2 – Systemweite Texteingabe

- [ ] Einfügen in das aktive Eingabefeld
- [ ] Unterstützung von Windows, macOS und Linux
- [ ] Schutz vor versehentlichem Einfügen nach Fensterwechsel
- [ ] Konfigurierbare Einfügemethode

### v0.3.3 – Einstellungen und Providerverwaltung

- [ ] Grafische Providerauswahl
- [ ] OAuth-Anmeldung und sichere Tokenverwaltung
- [ ] Mikrofon- und Sprachauswahl
- [ ] Vosk-Modellverwaltung
- [ ] Konfigurierbare Hotkeys
- [ ] Autostart

### v0.4.0 – Distribution

- [ ] Installationspakete
- [ ] Automatische Updates
- [ ] Portable Version
- [ ] Performance- und Datenschutzoptimierung

## Übergreifende technische Aufgaben

- [ ] Audioaufnahme und Streaming-Schnittstellen definieren
- [ ] Provider-Abstraktion und Diagnosemodus entwickeln
- [ ] Desktop-PoC testen
