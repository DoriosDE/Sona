# Architekturentscheidungen

## ADR-001 – Desktop mit Rust und Tauri 2

Beschlossen für v0.4.0. Die Desktop-Anwendung soll denselben Rust-Kern wie die Android-Tastatur verwenden.

## ADR-002 – Sprache für Android

Seit v0.1.11 verwenden Tastatur und Verbindungstest die primäre Android-Systemsprache. Unbekannte Sprachcodes führen zu `en`. Eine automatische Erkennung durch den Server wird damit nicht vorausgesetzt.

## ADR-003 – Native Live-Vorschau

Seit v0.1.10 verwendet der Anthropic-Modus Servertexte ohne lokale Vosk-Zwischenstufe. [Diagnose und offene Prüfungen](ANDROID_POC.md).

## ADR-004 – Diktatkorrektur zuerst auf Android

Die [Roadmap](../ROADMAP.md) sieht die Integration in v0.2.0 und die Optimierung unter Android in v0.2.x vor. Die gemeinsame Rust-Implementierung und die [Abnahmekriterien](DICTATION_CORRECTION.md) gelten ab v0.2.0.

## ADR-005 – Getrennte Providerwahl

Die Korrektur verarbeitet den bestätigten Endtext. Claude verwendet die vorhandene OAuth-Sitzung. Es gibt keinen API-Key-Fallback. OpenAI Codex ist als zweiter KI-Provider für v0.3.0 vorgesehen.

## ADR-006 – Anbieterbasierte Crate-Architektur mit Cargo-Features

**Beschlossen für die Weiterentwicklung ab v0.1.12.** Umgesetzt in v0.1.12 und v0.2.0.

### Entscheidung

Pro Anbieter gibt es ein Rust-Crate. Innerhalb von `sona-anthropic` und dem geplanten `sona-openai` liegen Spracherkennung und Diktatkorrektur in getrennten Modulen. `sona-core` definiert dafür zwei unabhängige Traits. Android und Desktop verwenden dieselben Schnittstellen.

- Das Cargo-Feature `stt` aktiviert die Spracherkennung, `correction` die Diktatkorrektur. Beide lassen sich einzeln oder zusammen kompilieren. Ein Anbieter muss nur die Funktionen anbieten, die er unterstützt.
- Anmeldung, Tokenverwaltung und gemeinsame Netzwerkfunktionen bleiben im jeweiligen Anbieter-Crate. Jedes Modul prüft seine eigene Berechtigung. Eine gemeinsame Sitzung darf nur für entsprechend freigegebene Dienste verwendet werden.
- Funktionsspezifische Abhängigkeiten sind optional. Benötigt etwa OAuth einen HTTP-Client, muss er auch im reinen STT-Build verfügbar sein.
- Anbieter-Crates hängen nicht voneinander ab. Jede Live-Vorschau stammt vom gewählten STT-Anbieter. Ein automatischer Wechsel oder die Zuschaltung eines zweiten Anbieters ist ausgeschlossen.
- Die App bietet zur Laufzeit nur einkompilierte Funktionen an. Die Auswahl von Anbieter und Modell erfolgt für jede Funktion separat, soweit der Dienst eine Modellwahl unterstützt. Die Korrektur lässt sich ausschalten.

### Namenskonvention für Anbieter-Typen

Konkrete Rust-Typen folgen dem Schema **Anbieter + Funktion**. Für OpenAI verwenden wir im Rust-Code das Präfix `OpenAi`. Produkt- und Modellnamen wie Claude, Codex und Haiku gehören in die Konfiguration und die Anzeige. Die gemeinsamen Traits `Provider` und `Corrector` bleiben anbieterneutral.

| Funktion | Anthropic | OpenAI |
|---|---|---|
| Gemeinsamer Client | `AnthropicClient` | `OpenAiClient` |
| Authentifizierung | `AnthropicAuth` | `OpenAiAuth` |
| OAuth | `AnthropicOAuth` | `OpenAiOAuth` |
| Spracherkennung | `AnthropicStt` | `OpenAiStt` |
| Diktatkorrektur | `AnthropicCorrector` | `OpenAiCorrector` |
| Anbieterfähigkeiten | `AnthropicCapabilities` | `OpenAiCapabilities` |
| Diagnose | `AnthropicDiagnostics` | `OpenAiDiagnostics` |

Die Tabelle legt die Namen fest, soweit der Anbieter die jeweilige Funktion als eigenen Typ bereitstellt. Ein reiner STT-Anbieter kann beispielsweise allein `VoskStt` anbieten. Die Umbenennung von Rust-Typen lässt gespeicherte Provider-IDs, Einstellungen und Anmeldedaten unverändert.

### Einheitliche Modulstruktur und Reihenfolge

Für beide Cloud-Crates gilt die [gemeinsame Modulübersicht](ARCHITECTURE.md#zielstruktur-der-anbieter-crates). Unter `src/` bündelt `lib.rs` die öffentlichen Schnittstellen. `auth.rs`, `oauth.rs`, `client.rs`, `capabilities.rs` und `diagnostics.rs` unterstützen die Dienste des Anbieters. `stt/` enthält `mod.rs`, `audio.rs`, `transport.rs` und `events.rs`. `correction/` enthält `mod.rs`. Ein separates `models.rs` ist bei dynamischer Modellwahl möglich. Für v0.2.0 ist Haiku 4.5 festgelegt. Integrationstests liegen in `tests/`. Für fehlende Dienste sind keine leeren Module erforderlich.

In v0.1.12 dient `sona-anthropic` als Referenz. Dabei prüfen wir, welche Schnittstellen für Fähigkeiten, Fehler, Diagnosen, Audioformate und Tokenverwaltung anbieterübergreifend in `sona-core` gehören. Die konkreten OAuth-Abläufe bleiben beim Anbieter. Das bisherige Diktierverhalten muss erhalten bleiben.

Danach folgen das Korrekturmodul für Claude (v0.2.0) und seine Optimierung unter Android (v0.2.x). Vor dem Desktop-Grundgerüst (v0.4.0) folgen `sona-openai` mit Abo-Anmeldung und Codex-Korrektur (v0.3.0), die zugangsabhängige Realtime-Spracherkennung von OpenAI (v0.3.1) und der Vergleich beider Anbieter (v0.3.2). Die Berechtigung für Textkorrektur wird unabhängig vom Audiozugang geprüft.

### Begründung und Folgen

Ein gemeinsamer Zugang pro Anbieter vereinfacht die Token-Erneuerung. Separate Crates pro Funktion würden zusätzliche Schnittstellen für die gemeinsame Anmeldung erfordern. Cargo-Features erlauben kleinere Builds, erhöhen aber die Zahl der zu prüfenden Konfigurationen. Die tatsächliche APK-Größe muss gemessen werden.

Eine spätere Aufteilung bleibt möglich, falls Module eigene Veröffentlichungszyklen oder eine stärkere Trennung ihrer Abhängigkeiten benötigen. Die [Architektur](ARCHITECTURE.md) beschreibt die Modulgrenzen. Die [Roadmap](../ROADMAP.md) führt die offenen Prüfschritte auf.

## ADR-007 – OpenAI-Anmeldung mit dem öffentlichen Codex-Client

**Beschlossen am 21.12.2026 für v0.3.0.** Ersetzt die zuvor geplante dynamische Registrierung („Sign in with ChatGPT“ für Open-Source-Apps).

### Entscheidung

`sona-openai` meldet sich ausschließlich im Browser mit dem öffentlichen Codex-Client `app_EMoamEEZ73f0CkXaXp7hrann` an: Authorization Code mit PKCE (S256), Rückruf über `http://localhost:1455/auth/callback` (Ausweichport 1457), Token-Endpunkt `https://auth.openai.com/oauth/token`. Modelle und Korrektur laufen über `https://chatgpt.com/backend-api/codex`. Sona sendet `originator: sona` und `User-Agent: sona/<Version>`. Der genaue Ablauf steht in [OPENAI_LOGIN.md](OPENAI_LOGIN.md).

- Keine Registrierung, keine Host-ID, kein `nonce` und keine JWKS-Prüfung. Die Konto-ID kommt ungeprüft aus dem Token, das direkt vom Token-Endpunkt stammt.
- Keine Anmeldung per Gerätecode. Sie wird nicht gebraucht und ist im ATS-Workspace ohnehin gesperrt.
- `/models` erhält `client_version` der aktuellen Codex CLI (0.179.0), weil das Backend mit Sonas eigener Version keine Modelle liefert.
- Gespeicherte Anmeldungen der Registrierung gelten als abgemeldet.

### Begründung und Folgen

Der Codex-Client ist der Weg, den Codex CLI und andere Werkzeuge verwenden, und funktioniert mit dem ATS-Workspace. Am 21.12.2026 wurden Anmeldung, Modellliste, Korrektur und Abmeldung über die CLI mit echtem Konto geprüft. Der Weg ist für Drittanbieter-Apps nicht offiziell dokumentiert und hängt davon ab, dass OpenAI ihn weiter zulässt. `client_version` muss bei neuen Modellen von Hand nachgezogen werden. Die Android-App wird in einem eigenen Schritt umgestellt.
