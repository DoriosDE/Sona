# Sona – Roadmap

## Android-Proof-of-Concept (v0.1.x)

- [x] Live-Vorschau für Vosk und Anthropic beobachtet
- [x] Finalen Text nach Stop in das Editierfeld übernehmen
- [x] Android-PoC erfolgreich erprobt
- [x] Diagnosemodus und genaue Streaming-Parameter anhand des Quellcodes verifizieren

Siehe [Android-PoC](docs/ANDROID_POC.md).

### v0.1.12 – Anthropic als Referenz für ADR-006

Die [Architekturentscheidung](docs/DECISIONS.md#adr-006--anbieterbasierte-crate-architektur-mit-cargo-features) ist umgesetzt.

- [x] `sona-anthropic` gemäß der [Modulübersicht](docs/ARCHITECTURE.md#zielstruktur-der-anbieter-crates) aufteilen. Die bestehende Spracherkennung aus `lib.rs` nach `stt/` verschieben.
- [x] Die [Namenskonvention aus ADR-006](docs/DECISIONS.md#namenskonvention-für-anbieter-typen) anwenden. `AnthropicVoice` in `AnthropicStt` umbenennen und Exporte, CLI, IME, Tests und Beispiele anpassen. Bestehende Provider-IDs und gespeicherte Einstellungen beibehalten.
- [x] Die gemeinsame Anmeldung in `AnthropicClient` bündeln und den WebSocket-Handshake nach `stt/transport.rs` verschieben. Ab v0.2.0 soll `AnthropicCorrector` denselben Client unabhängig von `AnthropicStt` nutzen.
- [x] Gemeinsame Schnittstellen in `sona-core` prüfen und das Cargo-Feature `stt` einführen. Das Feature `correction` folgt mit dem Korrekturmodul in v0.2.0.
- [x] Mit v0.1.11 vergleichen. Anmeldung, Token-Erneuerung, native Vorschau, Stopp, Abbruch, Feldwechsel und Diagnosen müssen erhalten bleiben.

## Weitere Roadmap

Festgelegtes Desktop-Gerüst: Rust mit Tauri 2.

### v0.2.0 – KI-gestützte Diktatkorrektur

Abgeschlossen. [Bedienung, technische Grenzen und Abnahme](docs/DICTATION_CORRECTION.md).

- [x] Gemeinsamer Rust-Kern mit `Corrector`, Zeitlimit und deterministischem Test-Korrektor.
- [x] Anthropic-Korrektur als unabhängiges Cargo-Feature mit bestehender Anmeldung und festem Haiku 4.5.
- [x] Editierbarer Caveman-Standard, feste Sicherheitsanweisung und Diktat als reiner Text.
- [x] Android-Schalter, Original übernehmen oder wiederherstellen, Abbruch und Diagnose.
- [x] CLI und automatisierte Tests mit getrennten und kombinierten Features.
- [x] Gerätetest mit der APK 0.2.0.

### v0.2.x – Weiterentwicklung und Optimierung

Die Versionsreihe v0.2.x bleibt für die Weiterentwicklung und Optimierung der KI-gestützten Diktatkorrektur unter Android reserviert.

- [ ] ~~Gemessene Laufzeiten auswerten und das Zeitlimit bei Bedarf anpassen~~ (übersprungen, das Zeitlimit bleibt bei 10 s)
- [ ] ~~Persönliches Wörterbuch~~ (vorerst übersprungen)
- [ ] ~~Optionale lokale Verarbeitung~~ (vorerst übersprungen)

### v0.3.0 – OpenAI Codex als zweiter KI-Korrekturprovider

Die OpenAI-Teile waren zuvor in v0.1.x und v0.2.x geplant. Sie folgen nach der Claude-Korrektur und ihrer Optimierung unter Android und vor dem Desktop-Grundgerüst, weil der Abo-Zugang derzeit nur Text erlaubt.

**Stand der Prüfung am 20.12.2026:** Die [Doku zur Anmeldung](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) beschreibt die Registrierung ohne Prüfung durch OpenAI nur für Desktop- und lokal gehostete Apps. Für [Mobil-Apps](https://developers.openai.com/siwc/native-mobile) verlangt sie einen registrierten Client mit App Link, der derzeit nur ausgewählten Partnern offensteht. Zahlreiche Android-Apps nutzen dennoch die Desktop-Anmeldung mit einem lokalen Rückruf-Server in der App, darunter die Diktier-Tastatur [OpenHinoVoice](https://github.com/iiinno/OpenHinoVoice) mit Rust-Kern. Sona folgt diesem Weg. Er ist für Android nicht offiziell dokumentiert und hängt davon ab, dass OpenAI ihn weiter zulässt. Fremder Code wird nur nach Lizenzprüfung übernommen.

- [ ] `sona-openai` nach derselben Struktur wie `sona-anthropic` aufbauen. OAuth mit PKCE (S256), `state` und `nonce`, geschützte Speicherung, Token-Erneuerung und Abmeldung vorsehen. Zugangs-Token gelten eine Stunde, Refresh-Token 30 Tage. Refresh-Token werden bei jeder Erneuerung ersetzt, Erneuerungen laufen deshalb nacheinander.
- [ ] Registrierung und Anmeldung gemäß Doku: Erstregistrierung mit `client_id=dynamic_agent_client` und `agent_name_hint=Sona`, ausgegebene `client_id` je Konto speichern und bei späteren Anmeldungen und Erneuerungen verwenden. Dauerhafte `ext_agent_host_id` je Installation im Format `urn:uuid:<UUIDv4>`. ID-Token gegen die JWKS von `https://auth.openai.com` prüfen (`iss`, `aud`, `exp`, `nonce`, `sub`). Refresh-Token bei Abmeldung widerrufen.
- [ ] Android: Anmeldung in den Einstellungen, nicht in der Tastatur. Lokaler Rückruf-Server auf `127.0.0.1` mit freiem Port und Rückruf über `http://127.0.0.1:<port>/auth/callback`. Anmeldeseite im Systembrowser (Custom Tabs), keine WebView. Die Tastatur verwendet nur die gespeicherten Tokens.
- [ ] Scopes `openid profile email offline_access resource.invoke chatgpt.tokens.use.direct` mit `resource=https://api.openai.com/v1` anfordern und die erteilten Scopes nach der Anmeldung prüfen. Ohne `chatgpt.tokens.use.direct` keine Korrektur über das Abo. Kein separater API-Key, keine zusätzliche API-Abrechnung und kein automatischer Wechsel auf einen kostenpflichtigen Zugang. Audio ist über diesen Zugang nicht möglich.
- [ ] [Modelle über das Abo](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) zur Laufzeit über `GET /v1/models` abfragen, nur Einträge mit `visibility == "list"` anzeigen und keine Modellnamen fest eintragen.
- [ ] Korrektur über `POST /v1/responses` mit `stream: true` und `store: false`, Anweisungen über `instructions`, Diktat als Eingabe. Nicht erlaubte Felder wie `max_output_tokens` und `temperature` weglassen. Erfolg nur bei `response.completed`. Kontolimits (`subscription_sharing_usage_limit_exceeded`) in der Diagnose anzeigen. Bei Plus gilt ein gemeinsames Fünf-Stunden-Kontingent aller Apps.
- [ ] Separat wählbarer Korrekturprovider. Nur den bestätigten Text an den gewählten Korrekturprovider übergeben, unabhängig von der Spracherkennung.
- [ ] Kombinationen mit Vosk und Anthropic STT sowie Abbruch und Rückkehr zum Original testen.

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

Oberfläche und Bedienung: [UI-Konzept](docs/UI_CONCEPT.md).

- [ ] Plattformübergreifende Desktop-Anwendung
- [ ] Integration der KI-gestützten Diktatkorrektur aus v0.2.0
- [ ] Wiederverwendung des bestehenden Rust-Kerns
- [ ] System-Tray
- [ ] Globaler Tastatur-Hotkey nach [ADR-007](docs/DECISIONS.md#adr-007--hotkey-wayland-und-zwischenablage-auf-dem-desktop)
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
- [ ] Konfigurierbare Einfügemethode, Zwischenablage als Rückfall nach ADR-007
- [ ] Wayland über die Portale `GlobalShortcuts` und `RemoteDesktop` mit Rückfällen nach ADR-007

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
