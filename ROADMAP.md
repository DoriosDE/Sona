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

Die KI-gestützte Diktatkorrektur wird vor der Desktop-Entwicklung umgesetzt. Als Bedienungsreferenz dient Open Whisper.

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

### v0.2.1 – Desktop-Grundgerüst

- [ ] Plattformübergreifende Desktop-Anwendung
- [ ] Wiederverwendung des bestehenden Rust-Kerns
- [ ] System-Tray
- [ ] Globaler Tastatur-Hotkey
- [ ] Mikrofonaufnahme
- [ ] Start, Stopp und Abbruch
- [ ] Vosk- und Anthropic-Provider

### v0.2.2 – Diktier-Overlay

- [ ] Schwebendes, kompaktes Vorschaufenster
- [ ] Wortweise Live-Transkription
- [ ] Mikrofon-Pegelanzeige
- [ ] Aufnahme- und Verbindungsstatus
- [ ] Kein Fokusverlust der aktiven Anwendung

### v0.2.3 – Systemweite Texteingabe

- [ ] Einfügen in das aktive Eingabefeld
- [ ] Unterstützung von Windows, macOS und Linux
- [ ] Schutz vor versehentlichem Einfügen nach Fensterwechsel
- [ ] Konfigurierbare Einfügemethode

### v0.2.4 – Einstellungen und Providerverwaltung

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
