# Sona – Roadmap

## Android-Proof-of-Concept (v0.1.x)

- [x] Live-Vorschau für Vosk und Anthropic beobachtet
- [x] Finalen Text nach Stop in das Editierfeld übernehmen
- [x] Android-PoC erfolgreich erprobt
- [x] Diagnosemodus und genaue Streaming-Parameter anhand des Quellcodes verifizieren

Siehe [Android-Tastatur](apps/android/README.md).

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

**Stand der Prüfung am 20.12.2026:** Die [Doku zur Anmeldung](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) beschreibt die Registrierung ohne Prüfung durch OpenAI nur für Desktop- und lokal gehostete Apps. Für [Mobil-Apps](https://developers.openai.com/siwc/native-mobile) verlangt sie einen registrierten Client mit App Link, der derzeit nur ausgewählten Partnern offensteht. Zahlreiche Android-Apps nutzen dennoch die Desktop-Anmeldung mit einem lokalen Rückruf-Server in der App, darunter die Diktier-Tastatur [OpenHinoVoice](https://github.com/iiinno/OpenHinoVoice) mit Rust-Kern. Sona folgt diesem Weg. Er ist für Android nicht offiziell dokumentiert und hängt davon ab, dass OpenAI ihn weiter zulässt. Fremder Code wird nur nach Lizenzprüfung übernommen. **Stand 21.12.2026:** Sona meldet sich stattdessen mit dem öffentlichen Codex-Client an, ohne Registrierung (siehe [Anmeldung](docs/OPENAI_LOGIN.md) und ADR-007).

- [x] `sona-openai` nach derselben Struktur wie `sona-anthropic` aufbauen. OAuth mit PKCE (S256) und `state`, geschützte Speicherung, Token-Erneuerung und Abmeldung. Zugangs-Token gelten eine Stunde, ohne Angabe nimmt Sona 3600 s an. Refresh-Token werden bei jeder Erneuerung ersetzt, Erneuerungen laufen deshalb nacheinander.
- [x] Anmeldung mit dem öffentlichen Codex-Client `app_EMoamEEZ73f0CkXaXp7hrann` im Browser, Rückruf über `http://localhost:1455/auth/callback` (Ausweichport 1457, belegter Port wird per `/cancel` freigegeben). Konto-ID aus dem Token ohne Signaturprüfung. Refresh-Token bei Abmeldung widerrufen. In der CLI am 21.12.2026 mit echtem Konto geprüft (Anmeldung, Modelle, Korrektur, Abmeldung). Keine Anmeldung per Gerätecode.
- [x] Android: Anmeldung in den Einstellungen, nicht in der Tastatur, mit dem Codex-Client und Rückruf über `localhost:1455`. Anmeldeseite im Systembrowser (Custom Tabs), keine WebView. Die Tastatur verwendet nur die gespeicherten Tokens. Kotlin und JNI sind umgestellt, alte Anmeldungen werden lokal gelöscht. Am 21.12.2026 auf dem Gerät geprüft (Anmeldung, Modellwahl, Korrektur).
- [x] Scopes `openid profile email offline_access`. Kein separater API-Key, keine zusätzliche API-Abrechnung und kein automatischer Wechsel auf einen kostenpflichtigen Zugang. Audio ist über diesen Zugang nicht möglich.
- [x] Modelle zur Laufzeit über `GET https://chatgpt.com/backend-api/codex/models?client_version=0.179.0` abfragen (mit Sonas eigener Version kommt eine leere Liste), nur Einträge mit `visibility == "list"` und Version über 5.5 außer `gpt-5.6` anzeigen, keine Modellnamen fest eintragen.
- [x] Korrektur über `POST https://chatgpt.com/backend-api/codex/responses` mit `stream: true` und `store: false`, zstd-komprimiert, Header `originator: sona`, `chatgpt-account-id` und `session-id`. Anweisungen über `instructions`, Diktat als Eingabe. Nicht erlaubte Felder wie `max_output_tokens` und `temperature` weglassen. Erfolg nur bei `response.completed`. Kontolimits in der Diagnose anzeigen. Bei Plus gilt ein gemeinsames Fünf-Stunden-Kontingent aller Apps.
- [x] Separat wählbarer Korrekturprovider. Nur den bestätigten Text an den gewählten Korrekturprovider übergeben, unabhängig von der Spracherkennung.
- [ ] ~~Kombinationen mit Vosk und Anthropic STT sowie Abbruch und Rückkehr zum Original testen~~ (für v0.3.0 übersprungen)

### v0.3.1 – OpenAI Realtime STT über das Abo

Setzt die OpenAI-Anmeldung aus v0.3.0 voraus.

- [x] [ASA](https://github.com/FezVrasta/ai-subscription-assist/blob/b5f456c065de0a5d53463fa7a06080cada9a0da8/custom_components/ai_subscription_assist/stt.py#L54-L56) prüfen. Die STT-Integration ist dort auf Claude beschränkt.
- [ ] Einen für Sona autorisierten Abo-Zugang für reine Live-Transkription ohne generierte Antworten bestätigen. Bis dahin bleibt die Funktion experimentell und inoffiziell.
- [x] Live-Transkription mit `gpt-live-transcribe` in `sona-openai` hinter dem Feature `stt`, nutzbar über `sona-cli openai stt`. Mit einem ChatGPT-Konto geprüft.
- [x] Abrechnung klären. Laut OpenAI wird die Audioeingabe nicht abgerechnet.
- [x] Native Live-Vorschau und Endtext in Android integrieren. Audio nur nach expliziter Auswahl übertragen. Kein zweiter STT-Anbieter.

**Zugangsstatus am 22.12.2026**
Der [offizielle Abo-Zugang für Apps](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) unterstützt derzeit weder Audioeingaben noch die Transkriptions-API. Die [Diktierfunktion von Codex](https://github.com/openai/codex/blob/main/codex-rs/backend-client/src/client.rs) verarbeitet einzelne Audioclips. Daraus ergibt sich keine Freigabe für Sona. Technisch nimmt die Realtime-API die Codex-Anmeldung für die Transkription an, siehe [OPENAI_LOGIN.md](docs/OPENAI_LOGIN.md#live-transkription-experimentell). Es gibt keinen automatischen Wechsel auf eine kostenpflichtige API. Die Textkorrektur kann unabhängig davon weiterentwickelt werden.

### v0.3.2 – Anbieter vergleichen und optimieren

- [ ] Anthropic und bei verfügbarem Zugang OpenAI mit denselben deutschen Testdiktaten einzeln prüfen. Zeit bis zur ersten Vorschau, Zeit ab Stopp bis zum Endtext und Erkennungsqualität vergleichen.
- [ ] Abbruch, Feldwechsel, Netzwerkfehler und Kontolimits prüfen. Kein automatischer Anbieterwechsel.
- [x] Spracherkennung und Korrektur in der CI einzeln und zusammen testen und dabei die Abhängigkeiten prüfen.
- [ ] APK-Größe je nach Funktionsumfang vergleichen.

### v0.3.3 – Tastatur und Konten unter Android

- [x] Kompakte Tastatur mit mehrzeiliger Vorschau, Bearbeitungstasten und Pegelanzeige, hell und dunkel
- [x] Anmeldungen im Abschnitt „Konten“ gebündelt, Hinweis bei fehlender oder abgelaufener Anmeldung

### v0.3.4 – Fehlerbehebung unter Android

- [x] Tastaturwechsel läuft nicht mehr ins Leere

### v0.4.0 – Desktop-Grundgerüst

Oberfläche und Bedienung: [UI-Konzept](docs/UI_CONCEPT.md).

**Stand 23.12.2026:** Die [Desktop-App](apps/desktop/README.md) läuft bisher nur unter Windows. Haken in v0.4.0 bis v0.4.3 bedeuten: unter Windows umgesetzt und getestet. Was noch von Hand zu prüfen ist, steht bei v0.4.3. macOS und Linux stehen als eigene offene Punkte in der Liste.

- [ ] Plattformübergreifende Desktop-Anwendung (macOS und Linux fehlen)
- [x] Integration der KI-gestützten Diktatkorrektur aus v0.2.0, samt Korrekturphase im Overlay
- [x] Wiederverwendung des bestehenden Rust-Kerns
- [x] System-Tray
- [x] Globaler Tastatur-Hotkey nach [ADR-008](docs/DECISIONS.md#adr-008--hotkey-wayland-und-zwischenablage-auf-dem-desktop)
- [x] Mikrofonaufnahme
- [x] Start, Stopp und Abbruch. Eine freihändige Aufnahme endet nach 60 Sekunden ohne Sprache von selbst.
- [x] OpenAI- und Anthropic-Provider
- [x] Vosk-Provider

### v0.4.1 – Diktier-Overlay

- [x] Schwebendes, kompaktes Vorschaufenster
- [x] Wortweise Live-Transkription
- [x] Mikrofon-Pegelanzeige
- [x] Aufnahme- und Verbindungsstatus
- [x] Kein Fokusverlust der aktiven Anwendung

### v0.4.2 – Systemweite Texteingabe

- [x] Einfügen in das aktive Eingabefeld
- [ ] Unterstützung von macOS und Linux (Windows ist umgesetzt)
- [x] Schutz vor versehentlichem Einfügen nach Fensterwechsel
- [x] Zwischenablage als Rückfall nach ADR-008
- [x] Konfigurierbare Einfügemethode
- [ ] Wayland über die Portale `GlobalShortcuts` und `RemoteDesktop` mit Rückfällen nach ADR-008

### v0.4.3 – Einstellungen und Providerverwaltung

- [x] Grafische Auswahl von Spracherkennung, Korrektur, OpenAI-Modell und Anweisungen
- [x] OAuth-Anmeldung in der Oberfläche, ohne CLI. Die Zugänge liegen in der Windows-Anmeldeinformationsverwaltung.
- [x] Oberfläche auf Deutsch und Englisch, mit gemeinsamen Texten für Desktop und Android (`sona-texts`)
- [x] Seite „Allgemein“ mit Erscheinungsbild, Overlay-Position, Tönen und reduzierter Bewegung
- [x] Automatischer Test von Diktat und Fenster (`test-diktat.ps1`)
- [ ] Mikrofon- und Sprachauswahl
- [x] Vosk-Modellverwaltung am Desktop: neun Sprachen zur Laufzeit herunterladen, wählen und löschen (`sona-vosk`)
- [ ] Vosk-Modellverwaltung für Android, mit demselben Rust-Code. Das deutsche Modell bleibt in der APK.
- [x] Konfigurierbare Hotkeys in der Oberfläche
- [x] Autostart
- [ ] [Ersteinrichtung](docs/UI_CONCEPT.md#ersteinrichtung) beim ersten Start. Setzt Mikrofonauswahl und Vosk-Modellverwaltung voraus.
- [ ] Von Hand prüfen: Abmelden bei einem gewählten Anbieter, Autostart nach einer Windows-Anmeldung, Töne und reduzierte Bewegung mit echtem Mikrofon

### v0.5.0 – Distribution

- [ ] Installationspakete
- [ ] Automatische Updates
- [ ] Portable Version
- [ ] Performance- und Datenschutzoptimierung

## Übergreifende technische Aufgaben

- [x] Audioaufnahme und Streaming-Schnittstellen definieren
- [x] Provider-Abstraktion entwickeln
- [ ] Diagnosemodus in der Desktop-App (unter Android vorhanden)
- [x] Desktop-PoC unter Windows testen
- [ ] Desktop-PoC unter macOS und Linux testen
