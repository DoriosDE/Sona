# Sona – Roadmap

## Android-Proof-of-Concept (v0.1.x)

- [x] Live-Vorschau für Vosk und Anthropic beobachtet
- [x] Finalen Text nach Stop in das Editierfeld übernehmen
- [x] Android-PoC erfolgreich erprobt
- [x] Diagnosemodus und genaue Streaming-Parameter anhand des Quellcodes verifizieren

Zuletzt getaggt wurde v0.1.11. Siehe [Android-PoC](docs/ANDROID_POC.md).

### v0.1.12 – Anthropic als Referenz für ADR-006

Die [Architekturentscheidung](docs/DECISIONS.md#adr-006--anbieterbasierte-crate-architektur-mit-cargo-features) ist beschlossen. Vor Beginn der Implementierung erfolgt eine gesonderte Rücksprache und Freigabe.

- [x] `sona-anthropic` gemäß der [Modulübersicht](docs/ARCHITECTURE.md#zielstruktur-der-anbieter-crates) aufteilen. Die bestehende Spracherkennung aus `lib.rs` nach `stt/` verschieben.
- [x] Die [Namenskonvention aus ADR-006](docs/DECISIONS.md#namenskonvention-für-anbieter-typen) anwenden. `AnthropicVoice` in `AnthropicStt` umbenennen und Exporte, CLI, IME, Tests und Beispiele anpassen. Bestehende Provider-IDs und gespeicherte Einstellungen beibehalten.
- [x] Die gemeinsame Anmeldung in `AnthropicClient` bündeln und den WebSocket-Handshake nach `stt/transport.rs` verschieben. Ab v0.2.0 soll `AnthropicCorrector` denselben Client unabhängig von `AnthropicStt` nutzen.
- [x] Gemeinsame Schnittstellen in `sona-core` prüfen und das Cargo-Feature `stt` einführen. Das Feature `correction` folgt mit dem Korrekturmodul in v0.2.0.
- [x] Mit v0.1.11 vergleichen. Anmeldung, Token-Erneuerung, native Vorschau, Stopp, Abbruch, Feldwechsel und Diagnosen müssen erhalten bleiben.

## Weitere Roadmap

Festgelegtes Desktop-Gerüst: Rust mit Tauri 2.

### v0.2.0 – KI-gestützte Diktatkorrektur

Die KI-gestützte Diktatkorrektur wird vor der Desktop-Entwicklung umgesetzt und bereits in v0.2.0 in die Android-App integriert. Sie soll anschließend auch in der Desktop-Anwendung verfügbar sein. Die Korrekturlogik soll plattformübergreifend wiederverwendbar sein; eine gemeinsame Implementierung im Rust-Kern ist der vorgesehene Ansatz. Als Bedienungsreferenz dient Open Whisper.

Festgelegter Umfang siehe [Diktatkorrektur](docs/DICTATION_CORRECTION.md#festgelegter-umfang-für-v020).

- [x] Den `Corrector`-Trait und einen deterministischen Test-Korrektor in `sona-core` einführen.
- [x] Das Modul `correction/` in `sona-anthropic` hinter dem Cargo-Feature `correction` einführen. `AnthropicCorrector` nutzt den gemeinsamen `AnthropicClient` und die bestehende Sona-OAuth-Anmeldung.
- [ ] Verfügbare Modelle zur Laufzeit über die Models-API abfragen und zwischenspeichern. Kein Standardmodell: Das Modell wird beim ersten Einschalten gewählt.
- [ ] Rechtschreibung, Zeichensetzung, Großschreibung, Füllwörter und eindeutige mündliche Selbstkorrekturen bereinigen. Diktierte Anweisungen bleiben Text.
- [ ] Korrektur erst nach erfolgreichem `Session::finish()`. Zeitlimit 10 Sekunden, danach oder bei Fehler das Original. Abbruch verwirft die Ausgabe. Keine doppelte Einfügung.
- [ ] Android: Schalter „Korrektur“ auf der Tastatur, standardmäßig aus, Zustand gespeichert. Korrigierten Text direkt einfügen, Original für das aktuelle Diktat wiederherstellbar. Während der Korrektur Original sofort übernehmen oder abbrechen.
- [x] CLI-Befehl `correct` zum Testen der Korrektur mit eingegebenem Text.
- [x] Testfälle aus der Diktatkorrektur. CI-Builds mit `stt`, `correction` und beiden zusammen.
- [ ] Integration und Erprobung in der Android-App

**Beispiel**

Gesprochen:

> wir treffen uns äh am dienstag nein am mittwoch um 14 uhr

Eingefügt:

> Wir treffen uns am Mittwoch um 14 Uhr.

### v0.2.x – Weiterentwicklung und Optimierung

Die Versionsreihe v0.2.x bleibt für die Weiterentwicklung und Optimierung der KI-gestützten Diktatkorrektur unter Android reserviert.

- [ ] Laufzeiten der Korrektur messen und das Zeitlimit anpassen
- [ ] Persönliches Wörterbuch
- [ ] Optionale lokale Verarbeitung

### v0.3.0 – OpenAI Codex als zweiter KI-Korrekturprovider

Die OpenAI-Teile waren zuvor in v0.1.x und v0.2.x geplant. Sie folgen nach der Claude-Korrektur und ihrer Optimierung unter Android und vor dem Desktop-Grundgerüst, weil der Abo-Zugang derzeit nur Text erlaubt.

- [ ] `sona-openai` nach derselben Struktur wie `sona-anthropic` aufbauen. OAuth mit PKCE, geschützte Speicherung, Token-Erneuerung und Abmeldung vorsehen.
- [ ] [Registrierung und Anmeldung](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) gemäß Doku: Erstregistrierung mit `dynamic_agent_client` und `agent_name_hint=Sona`, ausgegebene `client_id` je Konto speichern, dauerhafte `ext_agent_host_id` je Installation, Rückruf über `http://127.0.0.1:<port>/auth/callback`, ID-Token gegen die JWKS prüfen, Refresh-Token bei Abmeldung widerrufen.
- [ ] Berechtigungen für Audio und Text getrennt prüfen. Text nur bei erteiltem Scope `chatgpt.tokens.use.direct`. Kein separater API-Key, keine zusätzliche API-Abrechnung und kein automatischer Wechsel auf einen kostenpflichtigen Zugang.
- [ ] [Modellauswahl über das Abo](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) ohne separaten API-Key und ohne automatischen Wechsel zur API-Abrechnung
- [ ] Separat wählbarer Korrekturprovider. Nur den bestätigten Text an den gewählten Korrekturprovider übergeben, unabhängig von der Spracherkennung
- [ ] Kombinationen mit Vosk und Anthropic STT sowie Abbruch und Rückkehr zum Original testen

### v0.3.1 – OpenAI Realtime STT über das Abo

Setzt die OpenAI-Anmeldung aus v0.3.0 voraus.

- [x] [ASA](https://github.com/FezVrasta/ai-subscription-assist/blob/b5f456c065de0a5d53463fa7a06080cada9a0da8/custom_components/ai_subscription_assist/stt.py#L54-L56) prüfen. Die STT-Integration ist dort auf Claude beschränkt.
- [ ] Einen für Sona autorisierten Abo-Zugang für reine Live-Transkription ohne generierte Antworten bestätigen. Bis dahin bleibt die Funktion offen.
- [ ] Bei bestätigtem Zugang Streaming, native Live-Vorschau und Endtext in Rust und Android integrieren. Audio nur nach expliziter Auswahl übertragen. Kein zweiter STT-Anbieter.

**Zugangsstatus am 20.12.2026**
Der [offizielle Abo-Zugang für Apps](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) unterstützt derzeit weder Audioeingaben noch die Transkriptions-API. Die [Diktierfunktion von Codex](https://github.com/openai/codex/blob/main/codex-rs/backend-client/src/client.rs) verarbeitet einzelne Audioclips. Daraus ergibt sich keine Freigabe für Sona. Bis zur Bestätigung bleibt die OpenAI-Spracherkennung offen. Es gibt keinen automatischen Wechsel auf eine kostenpflichtige API. Die Textkorrektur kann unabhängig davon weiterentwickelt werden.

### v0.3.2 – Anbieter vergleichen und optimieren

- [ ] Anthropic und bei verfügbarem Zugang OpenAI mit denselben deutschen Testdiktaten einzeln prüfen. Zeit bis zur ersten Vorschau, Zeit ab Stopp bis zum Endtext und Erkennungsqualität vergleichen.
- [ ] Abbruch, Feldwechsel, Netzwerkfehler und Kontolimits prüfen. Kein automatischer Anbieterwechsel.
- [ ] Je nach Funktionsumfang STT allein, Korrektur allein und beide zusammen in der CI testen. Abhängigkeiten und APK-Größe vergleichen. Diese Prüfungen bei Einführung der Korrekturmodule fortführen.

### v0.4.0 – Desktop-Grundgerüst

- [ ] Plattformübergreifende Desktop-Anwendung
- [ ] Integration der KI-gestützten Diktatkorrektur aus v0.2.0
- [ ] Wiederverwendung des bestehenden Rust-Kerns
- [ ] System-Tray
- [ ] Globaler Tastatur-Hotkey
- [ ] Mikrofonaufnahme
- [ ] Start, Stopp und Abbruch
- [ ] Vosk- und Anthropic-Provider

### v0.4.1 – Diktier-Overlay

- [ ] Schwebendes, kompaktes Vorschaufenster
- [ ] Wortweise Live-Transkription
- [ ] Mikrofon-Pegelanzeige
- [ ] Aufnahme- und Verbindungsstatus
- [ ] Kein Fokusverlust der aktiven Anwendung

### v0.4.2 – Systemweite Texteingabe

- [ ] Einfügen in das aktive Eingabefeld
- [ ] Unterstützung von Windows, macOS und Linux
- [ ] Schutz vor versehentlichem Einfügen nach Fensterwechsel
- [ ] Konfigurierbare Einfügemethode

### v0.4.3 – Einstellungen und Providerverwaltung

- [ ] Grafische Providerauswahl
- [ ] OAuth-Anmeldung und sichere Tokenverwaltung
- [ ] Mikrofon- und Sprachauswahl
- [ ] Vosk-Modellverwaltung
- [ ] Konfigurierbare Hotkeys
- [ ] Autostart

### v0.5.0 – Distribution

- [ ] Installationspakete
- [ ] Automatische Updates
- [ ] Portable Version
- [ ] Performance- und Datenschutzoptimierung

## Übergreifende technische Aufgaben

- [ ] Audioaufnahme und Streaming-Schnittstellen definieren
- [ ] Provider-Abstraktion und Diagnosemodus entwickeln
- [ ] Desktop-PoC testen
