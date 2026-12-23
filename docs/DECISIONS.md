# Architekturentscheidungen

## ADR-001 – Desktop mit Rust und Tauri 2

Beschlossen für v0.4.0. Die Desktop-Anwendung soll denselben Rust-Kern wie die Android-Tastatur verwenden.

## ADR-002 – Sprache für Diktate

Seit v0.1.11 verwenden Tastatur und Verbindungstest die primäre Android-Systemsprache. Unbekannte Sprachcodes führen zu `en`. Eine automatische Erkennung durch den Server wird damit nicht vorausgesetzt. Die Desktop-App übergibt OpenAI und Anthropic ebenso die Anzeigesprache von Windows, bei Vosk gilt die Sprache des Modells.

## ADR-003 – Native Live-Vorschau

Seit v0.1.10 verwendet der Anthropic-Modus Servertexte ohne lokale Vosk-Zwischenstufe. [Abnahme und offene Prüfungen](../apps/android/README.md#abnahme-auf-echter-hardware).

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

Konkrete Rust-Typen folgen dem Schema **Anbieter + Funktion**. Für OpenAI verwenden wir im Rust-Code das Präfix `OpenAi`. Produkt- und Modellnamen wie Claude, Codex und Haiku gehören in die Konfiguration und die Anzeige. Die gemeinsamen Traits `Transcriber` und `Corrector` bleiben anbieterneutral. Auch `Capabilities`, `ServiceAccess` und `AuthStatus` liegen anbieterneutral in `sona-core`.

| Funktion | Anthropic | OpenAI |
|---|---|---|
| Gemeinsamer Client | `AnthropicClient` | `OpenAiClient` |
| Authentifizierung | `AnthropicAuth` | `OpenAiAuth` |
| OAuth | `AnthropicOAuth` | `OpenAiOAuth` |
| Token-Quelle | `AnthropicSource` | `OpenAiSource` |
| Spracherkennung | `AnthropicStt` | `OpenAiStt` |
| Diktatkorrektur | `AnthropicCorrector` | `OpenAiCorrector` |
| Diagnose | `AnthropicDiagnostics` | `OpenAiDiagnostics` |

Die Tabelle legt die Namen fest, soweit der Anbieter die jeweilige Funktion als eigenen Typ bereitstellt. Ein reiner STT-Anbieter kann beispielsweise allein `VoskStt` anbieten. Die Umbenennung von Rust-Typen lässt gespeicherte Provider-IDs, Einstellungen und Anmeldedaten unverändert.

### Einheitliche Modulstruktur und Reihenfolge

Für beide Cloud-Crates gilt die [gemeinsame Modulübersicht](ARCHITECTURE.md#zielstruktur-der-anbieter-crates). Unter `src/` bündelt `lib.rs` die öffentlichen Schnittstellen. `auth.rs`, `oauth.rs`, `client.rs` und `diagnostics.rs` unterstützen die Dienste des Anbieters. `stt/` enthält `mod.rs`, `audio.rs`, `transport.rs` und `events.rs`. `correction/` enthält `mod.rs`. Ein separates `models.rs` ist bei dynamischer Modellwahl möglich. Für v0.2.0 ist Haiku 4.5 festgelegt. Integrationstests liegen in `tests/`. Für fehlende Dienste sind keine leeren Module erforderlich.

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

## ADR-008 – Hotkey, Wayland und Zwischenablage auf dem Desktop

**Beschlossen für v0.4.x.** Beantwortet die offenen Fragen 1 bis 3 aus dem [UI-Konzept](UI_CONCEPT.md#entschiedene-fragen). Die mit „im PoC prüfen“ markierten Punkte werden im Tauri-Gerüst von v0.4.0 bestätigt oder als Änderung dieses ADR nachgetragen.

### Entscheidung 1 – Standard-Hotkey

Der Standard ist eine reine Modifier-Kombination, die gehalten wird. Sie liegt auf allen Systemen auf den beiden Tasten links unten.

| System | Standard | Umsetzung |
|---|---|---|
| Windows | `Strg + Win` | Eigener Low-Level-Tastaturhook |
| macOS | `Ctrl + Option` (⌃⌥) | Eigener Event-Tap, Berechtigung „Bedienungshilfen“ |
| Linux X11 | `Strg + Super` | Eigener Hook über X11 |
| Linux Wayland | Vorschlag `Strg + Super + Leertaste`, Festlegung durch den Desktop | Portal `GlobalShortcuts`, siehe Entscheidung 2 |

- **Halten und Tippen** wie im UI-Konzept: Ab 500 ms gilt der Druck als Halten, kürzer als Tippen (Freihand). Die Aufnahme beginnt sofort beim Drücken, damit die erste Silbe nicht verloren geht.
- **Andere Taste während des Haltens.** Drückt der Nutzer zusätzlich eine weitere Taste, etwa `Strg + Win + D` für einen virtuellen Desktop, verwirft Sona das begonnene Diktat ohne Anzeige und ohne Einfügen. Die Kombination bleibt für das System nutzbar.
- **Startmenü unter Windows.** Das Loslassen der Win-Taste darf das Startmenü nicht öffnen. Der Hook unterdrückt das (unter Windows bestätigt am 23.12.2026).
- **Der Hook wertet nur aus, ob die Kombination gehalten wird und ob eine weitere Taste dazukommt.** Er speichert und überträgt keine Tastencodes.
- **Eigene Kürzel** (ab v0.4.3) können eine reine Modifier-Kombination sein oder eine Kombination mit genau einer Haupttaste. Unter Windows wertet derselbe Hook beide aus. Beim Aufnehmen eines neuen Kürzels liest er die Tasten mit, aber nur solange das Fenster von Sona im Vordergrund ist, höchstens 15 Sekunden. Eine Haupttaste ohne Modifier ist nur erlaubt, wenn sie keinen Text schreibt, etwa `F9`. Unter macOS ist zusätzlich `Fn` (🌐) wählbar. Dafür muss in den Systemeinstellungen „🌐-Taste drücken: Keine Aktion“ gesetzt sein, was die Seite „Kürzel“ erklärt.

**Begründung.** Hold-to-talk mit einer Haupttaste ist auf Dauer unbequem, und die naheliegenden Kombinationen sind belegt. `Strg + Leertaste` startet in Entwicklungsumgebungen wie VS Code die Autovervollständigung, schaltet unter Windows asiatische Eingabemethoden um und wechselt unter macOS die Eingabequelle. Das gilt unter macOS auch für `Ctrl + Option + Leertaste`. Reine Modifier-Kombinationen lösen dagegen von sich aus nichts aus. Das Tauri-Plugin kann sie nicht abbilden, weil es eine Haupttaste verlangt. Unter Linux unterstützt es nur X11. Ein eigener Hook ist deshalb nötig. Die Berechtigung „Bedienungshilfen“ unter macOS braucht Sona ohnehin zum Einfügen. `Fn` ist nicht Standard, weil viele externe Tastaturen die Taste nicht an das System melden und die Taste unter macOS meist schon belegt ist.

### Entscheidung 2 – Wayland

Wayland wird in v0.4.x unterstützt, mit klar benannten Einschränkungen. X11 hat vollen Funktionsumfang.

| Baustein | Mit Unterstützung des Desktops | Rückfall |
|---|---|---|
| Hotkey | Portal `GlobalShortcuts`. Es meldet Drücken (`Activated`) und Loslassen (`Deactivated`), Halten funktioniert also. Verfügbar unter anderem in KDE Plasma und ab GNOME 48 | Befehl `sona-desktop --toggle`, den der Nutzer in den Tastatureinstellungen des Desktops auf ein Kürzel legt. Nur Freihand, kein Halten. Zusätzlich „Diktat starten“ im Tray-Menü |
| Einfügen | Tastatureingabe über das Portal `RemoteDesktop`. Einmalige Zustimmung des Nutzers, die Sona als Wiederherstellungstoken speichert | Zwischenablage nach Entscheidung 3, sonst Anzeige im Hauptfenster mit „Kopieren“ |
| Overlay | Layer-Shell, wo der Compositor sie anbietet (KDE, wlroots-basierte Compositors) | Unter GNOME das Overlay als X11-Fenster über XWayland (im PoC prüfen). Scheitert das, entfällt das Overlay unter GNOME. Status und Ergebnis zeigen dann Tray-Symbol und Systembenachrichtigung |

- Die Wahl der Tastenkombination liegt unter Wayland beim Desktop. Sona übergibt nur einen Vorschlag (`preferred_trigger`). Die Seite „Kürzel“ zeigt die tatsächlich vergebene Kombination und verweist auf die Einstellungen des Desktops. Ob der Desktop reine Modifier-Kombinationen annimmt, wird nicht vorausgesetzt.
- Die Ersteinrichtung erkennt die Sitzung (X11 oder Wayland) und die verfügbaren Portale. Sie zeigt nur die Schritte, die auf dem System nötig sind.
- Es gibt kein Paket nur für X11 und keinen erzwungenen Start unter X11.

**Begründung.** Unter Wayland dürfen Anwendungen weder Tastatureingaben anderer Programme mitlesen noch Fenster frei positionieren oder in fremde Fenster tippen. Die Portale sind der vorgesehene Weg, sind aber je nach Desktop unterschiedlich weit umgesetzt. Ein Rückfall, der überall funktioniert (Befehl plus Desktop-Kürzel, Zwischenablage), ist wichtiger als ein Sonderweg je Compositor.

### Entscheidung 3 – Zwischenablage

Die Zwischenablage ist Einfügemethode und Rückfall zugleich.

| Einfügemethode | Standard auf | Verhalten |
|---|---|---|
| Zwischenablage und Einfügen | Windows, macOS, X11 | Text in die Zwischenablage, Einfügen auslösen (`Strg + V` oder `⌘ V`), danach den vorherigen Inhalt wiederherstellen |
| Tastatureingabe | Wayland | Zeichenweise Eingabe. Wählbar auf allen Systemen für Programme, die Einfügen blockieren |
| Nur Zwischenablage | – | Text in die Zwischenablage, kein automatisches Einfügen |

**Rückfall.** Sona legt den Text in die Zwischenablage, statt einzufügen, wenn

- das Vordergrundfenster seit dem Start des Diktats gewechselt hat (Schutz aus v0.4.2),
- eine nötige Berechtigung fehlt oder abgelehnt wurde (Bedienungshilfen unter macOS, Portal unter Wayland) oder
- das Auslösen des Einfügens scheitert.

Das Overlay zeigt dann drei Sekunden lang „In Zwischenablage · Strg + V“ (unter macOS „⌘ V“) mit dem Grund in der Diagnose. Der vorherige Inhalt wird in diesem Fall nicht wiederhergestellt, sonst wäre der Rückfall nutzlos. Sona fügt nach einem Fensterwechsel nie automatisch ein. Kann Sona auch die Zwischenablage nicht setzen, bleibt der Text als letztes Diktat im Hauptfenster mit der Schaltfläche „Kopieren“.

**Schutz des Diktats in der Zwischenablage.** Sona markiert den Text als vorübergehend, damit er nicht in Verläufen landet. Unter Windows setzt Sona dafür die Formate, die Zwischenablageverlauf und Cloud-Synchronisierung ausschließen. Unter macOS setzt Sona die Typen für vorübergehende und vertrauliche Inhalte nach der Konvention von nspasteboard.org, die verbreitete Zwischenablage-Manager beachten. Unter Linux gibt es keinen einheitlichen Mechanismus. Die Wiederherstellung umfasst alle Formate des vorherigen Inhalts, soweit das System sie herausgibt. Sonst stellt Sona nur den Text wieder her und meldet das in der Diagnose.

**Begründung.** Einfügen über die Zwischenablage ist schnell, überträgt Umlaute und Sonderzeichen zuverlässig und kommt nicht mit Autovervollständigung im Zielprogramm in Konflikt. Zeichenweise Eingabe ist unter Wayland der einzige Weg ohne Fokus und bleibt als Alternative wählbar. Der Rückfall auf die Zwischenablage stellt sicher, dass ein Diktat nie verloren geht und nie im falschen Fenster landet. Die Markierung als vorübergehend folgt dem Grundsatz, dass Sona keinen Verlauf von Diktaten erzeugt.
