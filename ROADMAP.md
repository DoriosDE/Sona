# Sona – Roadmap

## Android-Proof-of-Concept (v0.1.x)

- [x] Live-Vorschau für Vosk und Anthropic beobachtet
- [x] Finalen Text nach Stop in das Editierfeld übernehmen
- [x] Android-PoC erfolgreich erprobt
- [ ] Diagnosemodus und genaue Streaming-Parameter anhand des Quellcodes verifizieren

Dokumentierter Entwicklungsstand: v0.1.10. Siehe [Android-PoC](docs/ANDROID_POC.md).

## Weitere Roadmap

Festgelegtes Desktop-Gerüst: Rust mit Tauri 2.

### v0.2.0 – KI-gestützte Diktatkorrektur

Die KI-gestützte Diktatkorrektur wird vor der Desktop-Entwicklung umgesetzt und bereits in v0.2.0 in die Android-App integriert. Sie soll anschließend auch in der Desktop-Anwendung verfügbar sein. Die Korrekturlogik soll plattformübergreifend wiederverwendbar sein; eine gemeinsame Implementierung im Rust-Kern ist der vorgesehene Ansatz. Als Bedienungsreferenz dient Open Whisper.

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

### v0.2.x – Weiterentwicklung und Optimierung

In der Versionsreihe v0.2.x wird die Diktatkorrektur unter Android erweitert.

- [ ] OpenAI Codex als zweiten KI-Korrekturprovider integrieren, vor dem Desktop-Start in v0.3.0
- [ ] Eigene Abo-Anmeldung ohne separaten API-Key und ohne automatischen Wechsel zur API-Abrechnung
- [ ] Kontospezifische Modellauswahl unabhängig von der Spracherkennung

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
