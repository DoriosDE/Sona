# UI-Konzept für die Desktop-Anwendung

Entwurf für v0.4.x, Stand 20.12.2026. Das Konzept legt Aufbau, Zustände und Gestaltung der Desktop-Oberfläche fest, bevor Code entsteht. Technische Grundlage ist [ADR-001](DECISIONS.md#adr-001--desktop-mit-rust-und-tauri-2). Die Oberfläche steuert den vorhandenen Rust-Kern und enthält keine eigene Diktierlogik.

## Ziel und Leitprinzipien

Sona soll sich anfühlen wie ein Systemwerkzeug, nicht wie eine Anwendung, die man öffnet. Als Vorbild für Look and Feel dient [Wispr Flow](https://wisprflow.ai): ein Tastendruck, ein kleines schwebendes Element, der Text erscheint im aktiven Feld.

1. **Unsichtbar, bis man sie braucht.** Im Alltag sieht man nur das Overlay und das Tray-Symbol. Das Hauptfenster ist für Einrichtung und Einstellungen da.
2. **Eine Geste fürs Diktat.** Hotkey halten, sprechen, loslassen. Alternativ Hotkey drücken, sprechen, erneut drücken.
3. **Kein Fokusverlust.** Das Overlay nimmt weder Fokus noch Tastatureingaben. Der Cursor bleibt im Zielfeld.
4. **Ruhig und eindeutig.** Wenig Farbe, runde Formen, ein Zustand zeigt genau eine Sache. Jeder Zustand ist auch ohne Farbe erkennbar.
5. **Datenschutz sichtbar machen.** Die Oberfläche zeigt, ob Audio oder Text das Gerät verlässt, und wohin.

## Orientierung an Wispr Flow

Die folgende Beschreibung beruht auf allgemeinem Wissen über das Produkt und ist nicht gegen die aktuelle Version geprüft. Sona übernimmt Interaktionsmuster und Stimmung. Name, Logo, Icons, Farbwerte, Grafiken und Texte werden nicht kopiert.

| Muster | Übernahme in Sona |
|---|---|
| Kleine schwebende Pille am unteren Bildschirmrand mit Pegelanzeige | Ja, siehe [Diktier-Overlay](#diktier-overlay) |
| Push-to-talk und Freihandmodus mit demselben Hotkey | Ja |
| Text erscheint direkt im aktiven Feld, auch ohne Fensterwechsel | Ja, ab v0.4.2 |
| Heller, großzügiger Look mit Seitenleiste im Hauptfenster | Ja, in reduzierter Form |
| Geführtes Onboarding für Berechtigungen und Hotkey-Test | Ja |
| Verlauf aller Diktate und Nutzungsstatistik | **Nein.** Sona legt keine Verlaufdatei an. Siehe [Verlauf](#verlauf-und-datenschutz) |
| Wörterbuch und Textbausteine | **Nein.** Das persönliche Wörterbuch ist in v0.2.x vorerst übersprungen |
| Konto, Abo und Cloud-Pflicht | **Nein.** Vosk läuft ohne Konto und Netzwerk |

## Oberflächen im Überblick

| Oberfläche | Zweck | Sichtbarkeit | Version |
|---|---|---|---|
| Tray-Symbol und Menü | Status, Start, Stopp, Einstellungen, Beenden | Immer | v0.4.0 |
| Diktier-Overlay | Aufnahme, Vorschau, Korrektur, Ergebnis | Nur während eines Diktats | v0.4.1 |
| Hauptfenster | Einstellungen, Konten, Diagnose | Auf Wunsch | v0.4.3 |
| Ersteinrichtung | Berechtigungen, Mikrofon, Hotkey, Anbieter | Beim ersten Start | v0.4.3 |

Sona läuft nach dem Start im Tray. Das Schließen des Hauptfensters beendet die Anwendung nicht.

## Diktier-Overlay

### Aussehen

Ein Kreis mit 48 px Durchmesser, der zur Pille von etwa 400 × 48 px wächst, sobald Text da ist, und nach dem Einfügen wieder zum Kreis schrumpft. Rechts sitzt das Zustandszeichen: ein farbiger Punkt, bei hörbarem Ton stattdessen der Pegel, am Ende ein Symbol. Der Text ist einzeilig und beginnt links. Ist die Zeile voll, laufen ältere Wörter links hinaus. Neue Wörter blenden weich ein, beide Ränder blenden weich aus. Das Overlay sitzt unten mittig auf dem Bildschirm mit dem aktiven Fenster, 24 px über dem unteren Rand und über der Taskleiste. Hintergrund halbtransparent dunkel mit Unschärfe, wo das Betriebssystem es erlaubt, sonst deckend. Es ist nicht verschiebbar und nicht klickbar, abgesehen von den beiden Schaltflächen in der Korrekturphase.

```text
Stille   Sprache   Aufnahme mit Vorschau                      Eingefügt
╭───╮    ╭─────╮   ╭────────────────────────────────────╮     ╭───╮
│ ● │    │ ▃▇▅ │   │ … am Mittwoch um vierzehn Uhr  ▃▇▅ │     │ ✓ │
╰───╯    ╰─────╯   ╰────────────────────────────────────╯     ╰───╯
Korrektur
┌──────────────────────────────────┐
│ ✦ Korrigiere mit   [Original] ✕ │
│   Claude Haiku 4.5 …            │
└──────────────────────────────────┘
```

### Zustände

```mermaid
stateDiagram-v2
    [*] --> Verborgen
    Verborgen --> Verbinden: Hotkey
    Verbinden --> Aufnahme: Mikrofon nimmt auf
    Verbinden --> Fehler: Verbindung gescheitert
    Aufnahme --> Verarbeitung: Loslassen / zweiter Druck
    Aufnahme --> Verborgen: Esc (Abbruch)
    Verarbeitung --> Korrektur: Korrektur aktiv
    Verarbeitung --> Eingefügt: Korrektur aus
    Korrektur --> Eingefügt: Fertig
    Korrektur --> Eingefügt: Original / Zeitlimit / Fehler
    Korrektur --> Verborgen: Abbruch
    Eingefügt --> Verborgen: nach 1,2 s
    Fehler --> Verborgen: nach 4 s oder Esc
```

| Zustand | Anzeige | Text in der Pille | Bemerkung |
|---|---|---|---|
| Verborgen | Nichts | – | Tray zeigt Ruhezustand |
| Verbinden | Grauer, ruhig pulsierender Punkt | – | Erscheint sofort beim Drücken. Wird rot, sobald das Mikrofon aufnimmt, auch wenn die Verbindung noch aufgebaut wird. Der Ton wird bis dahin gepuffert |
| Aufnahme | Roter Punkt bei Stille, roter Pegel bei hörbarem Ton | – | Vorschau erscheint wortweise, sobald der Provider sie liefert |
| Verarbeitung | Grauer, ruhig pulsierender Punkt, Text bleibt stehen | – | Kurz, bis `Session::finish()` zurückkehrt |
| Korrektur | Funkel-Symbol, Schaltflächen „Original“ und „Abbruch“ | Zweizeilig „Korrigiere mit“ und darunter der volle Modellname, z. B. „Claude Haiku 4.5 …“ | Nur mit aktivierter Korrektur, Zeitlimit zehn Sekunden. Bei Fehler, abgelehnter Anmeldung oder erschöpftem OpenAI-Kontingent wird das Original eingefügt und der Grund kurz genannt |
| Eingefügt | Grünes Häkchen im Kreis | – | Ersetzt sich nach 1,2 s durch Ausblenden |
| In Zwischenablage | Zwischenablage-Symbol | „In Zwischenablage · Strg + V“ | Rückfall nach [ADR-008](DECISIONS.md#entscheidung-3--zwischenablage), etwa nach Fensterwechsel. Bleibt 3 s sichtbar, Grund in der Diagnose |
| Fehler | Warnsymbol, Kurztext | z. B. „Kein Mikrofon“ | Details im Hauptfenster unter Diagnose |

Das Verhalten in der Korrekturphase folgt [Ablauf und Fehlerfälle](DICTATION_CORRECTION.md#ablauf-und-fehlerfälle): „Original“ übernimmt den erkannten Text sofort, „Abbruch“ verwirft das Diktat, späte Antworten lösen keine Einfügung aus.

### Bedienung

| Aktion | Standard | Wirkung |
|---|---|---|
| Halten | Hotkey halten | Aufnahme, Loslassen beendet sie |
| Freihand | Hotkey kurz tippen | Aufnahme bleibt an, erneutes Tippen beendet sie. Nach 60 Sekunden ohne Sprache endet sie von selbst, der bisherige Text wird eingefügt |
| Abbruch | `Esc` | Verwirft das Diktat in jeder Phase |
| Original | `Tab` oder Klick | Nur in der Korrekturphase |

Ob ein Druck „halten“ oder „tippen“ ist, entscheidet eine Schwelle von 500 ms. Der Standard-Hotkey ist eine gehaltene Modifier-Kombination: `Strg + Win` unter Windows, `Ctrl + Option` unter macOS und `Strg + Super` unter Linux X11. Unter Wayland legt der Desktop das Kürzel fest. Kommt während des Haltens eine weitere Taste dazu, verwirft Sona das Diktat still, damit Systemkürzel wie `Strg + Win + D` weiter funktionieren. Begründung und Umsetzung stehen in [ADR-008](DECISIONS.md#entscheidung-1--standard-hotkey). Ab v0.4.3 ist das Kürzel konfigurierbar.

### Fokus und Plattformen

Das Overlay ist ein rahmenloses, transparentes Tauri-Fenster, immer im Vordergrund, ohne Eintrag in der Taskleiste und ohne Fokus.

| Plattform | Umsetzung | Einschränkung |
|---|---|---|
| Windows | Fensterstil ohne Aktivierung (`WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`) | Hotkey über eigenen Low-Level-Hook. Das Loslassen der Win-Taste darf das Startmenü nicht öffnen |
| macOS | Nicht aktivierendes Panel (`NSPanel`), Rechte für Bedienungshilfen und Mikrofon | Berechtigungen müssen in der Ersteinrichtung geführt werden |
| Linux X11 | Fenstertyp „Utility/Notification“, kein Fokus | – |
| Linux Wayland | Layer-Shell, wo der Compositor es anbietet. Unter GNOME X11-Fenster über XWayland | Hotkey und Einfügen über Portale, Rückfälle nach [ADR-008](DECISIONS.md#entscheidung-2--wayland) |

## Hauptfenster

Ein schmales Fenster (etwa 880 × 600 px) mit Seitenleiste links und Inhalt rechts. Das Fenster öffnet über Tray-Menü, Doppelklick auf das Tray-Symbol oder den Zweitstart der Anwendung.

```text
┌──────────────────────┬─────────────────────────────────────────────┐
│  Sona                │  Start                                      │
│                      │                                             │
│  ▸ Start             │  ● Bereit · Vosk · offline · Deutsch        │
│    Konten            │                                             │
│    Spracherkennung   │  ┌───────────────────────────────────────┐  │
│    Korrektur         │  │ Hier ausprobieren                     │  │
│    Mikrofon          │  │ Halte [Strg + Win] und sprich.        │  │
│    Kürzel            │  │ ┌───────────────────────────────────┐ │  │
│    Allgemein         │  │ │                                   │ │  │
│    Diagnose          │  │ └───────────────────────────────────┘ │  │
│                      │  └───────────────────────────────────────┘  │
│  Version 0.4         │  Audio bleibt auf diesem Gerät.             │
└──────────────────────┴─────────────────────────────────────────────┘
```

| Bereich | Inhalt | Roadmap |
|---|---|---|
| Start | Status, Probierfeld, Datenschutzhinweis zum gewählten Anbieter | v0.4.0 |
| Konten | OpenAI und Anthropic mit Status, möglichen Funktionen und genau einer Taste je Konto | v0.4.3 |
| Spracherkennung | Vosk, OpenAI, Anthropic, Mock | v0.4.3 |
| Korrektur | Schalter, Modell (Claude Haiku 4.5 oder ein OpenAI-Modell), mehrere benannte Anweisungen wie in Android: „Standard“ (bearbeitbar, nicht löschbar), „Caveman“ und eigene, genau eine ist aktiv | v0.4.3 |
| Mikrofon | Geräteauswahl, Pegeltest, Sprache | v0.4.3 |
| Kürzel | Hotkey aufnehmen und prüfen, Konflikte anzeigen | v0.4.3 |
| Allgemein | Autostart, Einfügemethode (Standard nach [ADR-008](DECISIONS.md#entscheidung-3--zwischenablage)), Erscheinungsbild, Overlay-Position | v0.4.2 / v0.4.3 |
| Diagnose | Verbindungsstatus, Laufzeiten, Anfragekennungen. Ohne Zugangsdaten und Diktatinhalte | v0.4.0 |

### Namen

Die Namen gelten wie in der Android-App:

| Was | Name |
|---|---|
| Anbieter | OpenAI, Anthropic |
| Konto und Spracherkennung | „OpenAI · ChatGPT-Subscription“, „Anthropic · Claude-Subscription“ |
| Statuszeile | „OpenAI · Cloud“, „Anthropic · Cloud“, „Vosk · offline“ |
| Korrekturmodell | Immer der volle Name, z. B. „Claude Haiku 4.5“ oder „GPT-6.1 Terra“ |

### Konten

Jedes Konto ist eine Karte mit Status, Funktionsliste und genau einer Taste. Die Liste zeigt, was das Konto **kann**, nicht was gerade benutzt wird. Künftige Anbieter dürfen auch nur eine Funktion haben, siehe [Architektur](ARCHITECTURE.md#zielstruktur-der-anbieter-crates).

| Status | Taste |
|---|---|
| Nicht angemeldet | „Im Browser anmelden“ |
| Angemeldet | „Abmelden“ |
| Anmeldung abgelaufen (Warnfarbe) | „Neu anmelden“ |

- „Abgelaufen“ gilt erst, wenn der Anbieter den gespeicherten Zugang ablehnt. Netzfehler und erschöpfte Kontingente zählen nicht dazu.
- „Neu anmelden“ ersetzt den alten Zugang erst nach erfolgreicher Anmeldung. Ein Abbruch ändert nichts.
- „Abmelden“ stellt die Spracherkennung auf Vosk und schaltet die Korrektur aus, falls sie das Konto nutzen. Ein Dialog nennt das vorher.

### Spracherkennung und Korrektur

| Anbieter | Spracherkennung | Korrektur | Anmeldung | Hinweise |
|---|---|---|---|---|
| Vosk | Lokal, Standard | – | Keine | Sprachmodell herunterladen, neun Sprachen |
| OpenAI | Live-Erkennung, experimentell | Modell aus der Liste des Kontos | OAuth im Browser mit lokalem Rückruf auf `127.0.0.1` | Der Zugang ist für Apps nicht freigegeben und kann entfallen. „Kontingent erschöpft“ erscheint in Overlay und Diagnose |
| Anthropic | Live-Erkennung, experimentell | Claude Haiku 4.5 | OAuth im Browser, der dort angezeigte Code wird in Sona eingefügt | Der Zugang zur Spracherkennung ist gesondert freigegeben und kann trotz Anmeldung fehlen |
| Mock | Fester Testtext | – | Keine | Nur zum Ausprobieren |

- Beide Funktionen sind unabhängig wählbar, z. B. Vosk mit OpenAI-Korrektur.
- Anbieter und Modelle ohne gültige Anmeldung sind gesperrt und nennen den Grund. Vosk braucht kein Konto. Angemeldet wird nur unter „Konten“.
- Der Vosk-Eintrag nennt die Sprache des gewählten Modells. „Ändern“ öffnet die Liste der Sprachmodelle, das zur Systemsprache passende zuerst. Fehlt das Modell, heißt die Taste „Modell wählen“. Wer dann Vosk wählt, sieht ebenfalls zuerst die Liste. Auch die Startseite führt dorthin.
- Je Modell gibt es in der Liste genau eine Taste: „Herunterladen“, „Abbrechen“ oder „Löschen“. Wählbar sind nur geladene Modelle. Eine Auswahl stellt die Erkennung auf Vosk um, Schließen ändert nichts. Ein Download läuft dabei weiter, seinen Fortschritt zeigt auch der Vosk-Eintrag. Das gerade genutzte Modell lässt sich nicht löschen.
- Der OpenAI-Eintrag heißt wie das gewählte Modell. „Ändern“ öffnet die Modellliste. Eine Auswahl dort stellt die Korrektur auf OpenAI um, Abbrechen ändert nichts.
- Ist eine benötigte Anmeldung weg, bleibt die Auswahl bestehen. Startseite, Spracherkennung und Korrektur zeigen einen Hinweis mit „Zu den Konten“, das Overlay nennt z. B. „OpenAI: Anmeldung abgelaufen“. Betrifft es nur die Korrektur, fügt Sona das Original ein.
- Es gibt keinen automatischen Wechsel zu einem anderen oder kostenpflichtigen Anbieter.

## Ersteinrichtung

Vier Schritte, jeder auf einer Karte, mit „Weiter“ erst nach erfüllter Bedingung:

1. **Willkommen und Datenschutz.** Ein Satz, was lokal bleibt und was nicht. Anbieterwahl, Standard Vosk.
2. **Mikrofon.** Berechtigung anfordern, Gerät wählen, Pegel live zeigen.
3. **Systemzugriff.** Bedienungshilfen unter macOS, Hinweise zu Wayland unter Linux. Der Schritt entfällt, wo er nicht nötig ist.
4. **Hotkey testen.** Probierfeld, Overlay erscheint tatsächlich. Danach läuft Sona im Tray.

Das Vosk-Modell wird in Schritt 1 geladen oder ausgewählt, falls es nicht im Paket liegt. Ein Fortschrittsbalken zeigt den Download.

## Verlauf und Datenschutz

Sona legt keine Aufnahme- oder Verlaufdatei an. Daran ändert die Desktop-Oberfläche nichts.

- Das Hauptfenster zeigt **nur das letzte Diktat und nur im Arbeitsspeicher**. Es verschwindet beim Beenden. Die Schaltfläche „Verwerfen“ löscht es sofort.
- Eine Statistik („Wörter diese Woche“) gibt es nicht.
- Der Datenschutzhinweis im Overlay und auf der Startseite nennt den tatsächlichen Datenfluss:

| Auswahl | Hinweis |
|---|---|
| Vosk, Korrektur aus | „Alles bleibt auf diesem Gerät.“ |
| Vosk, Korrektur an | „Der erkannte Text geht zur Korrektur an Anthropic.“ oder „… an OpenAI.“ je nach Korrekturanbieter |
| OpenAI oder Anthropic, Korrektur aus | „Deine Aufnahme wird an OpenAI gesendet.“ oder „… an Anthropic gesendet.“ |
| OpenAI oder Anthropic, Korrektur an | Zusätzlich der Satz zur Korrektur, mit dem gewählten Korrekturanbieter |

Ein persistenter Verlauf wäre eine eigene Entscheidung (neuer ADR) und müsste standardmäßig aus sein.

## Visuelle Gestaltung

Die Werte sind Startpunkte für den Prototyp und werden am Bildschirm geprüft.

| Thema | Festlegung |
|---|---|
| Erscheinungsbild | Hell und dunkel, folgt dem System, manuell umschaltbar. Das Overlay ist immer dunkel, damit es auf jedem Hintergrund lesbar bleibt |
| Farben | Neutrale Grautöne, ein Akzent in warmem Violett für Aktion und Fokus. Rot nur für Aufnahme, Gelb für Warnung. Kontrast mindestens 4,5 : 1 |
| Typografie | Systemschrift (Segoe UI Variable, SF Pro, Inter oder Noto Sans als Rückfall). 14 px Fließtext, 20 px Seitentitel |
| Form | Radius 12 px für Karten, volle Rundung für Pille und Schalter. Wenig Linien, Trennung durch Fläche und Abstand |
| Abstände | 4-px-Raster, Karten mit 16 bis 24 px Innenabstand |
| Bewegung | 150 bis 200 ms, ease-out. Pille blendet mit leichtem Hochgleiten ein. Pegel mit 30 Bildern pro Sekunde. Bei „Bewegung reduzieren“ keine Animation, der Pegel wird als ruhige Füllung gezeigt |
| Icons | Ein einheitlicher Linien-Satz mit freier Lizenz, Lizenz vor Übernahme prüfen |
| Töne | Optional, standardmäßig aus. Kurzer Ton bei Start und Ende |

### Barrierefreiheit

- Das Hauptfenster ist vollständig per Tastatur bedienbar und hat sichtbaren Fokus.
- Zustandswechsel des Overlays gehen zusätzlich an die Bedienungshilfen des Systems (Live-Region), damit Screenreader „Aufnahme läuft“ und „Eingefügt“ melden.
- Farbe ist nie der einzige Hinweis: Die Aufnahme zeigt beim Sprechen den Pegel, Warten pulsiert, Ergebnisse und Fehler haben ein Symbol.

### Sprache der Oberfläche

Deutsch und Englisch, Standard ist die Systemsprache. Die Sprache der Oberfläche ist unabhängig von der Diktiersprache. Die Texte stehen in Ressourcendateien, nicht im Code. Kurztexte im Overlay bleiben unter 24 Zeichen.

## Technische Anbindung

Das Frontend ist reine Darstellung. Der Rust-Kern sendet Ereignisse an das Overlay, das Overlay sendet nur Bedienwünsche zurück.

| Richtung | Ereignis | Inhalt |
|---|---|---|
| Kern → UI | `dictation:state` | Zustand aus der Tabelle oben |
| Kern → UI | `dictation:level` | Pegel 0 bis 1, höchstens 30 Mal pro Sekunde |
| Kern → UI | `dictation:preview` | Vorschautext, ersetzt den vorigen Stand |
| Kern → UI | `dictation:error` | Kurzcode für die Anzeige, ohne Zugangsdaten und Diktatinhalte |
| UI → Kern | `dictation:cancel`, `dictation:use-original` | Entsprechen Abbruch und Original aus der Diktatkorrektur |

Das Einfügen in das aktive Feld (v0.4.2) gehört nicht zur Oberfläche, sondern zu einem plattformspezifischen Modul im Kern. Die Oberfläche zeigt nur dessen Ergebnis.

Frontend-Technik ist noch offen. Ein kleines Framework ohne große Laufzeit (Svelte oder Solid) passt zu Tauri und zum geringen Umfang. Die Entscheidung folgt im Prototyp.

## Zuordnung zur Roadmap

| Version | UI-Bausteine |
|---|---|
| v0.4.0 | Tray-Symbol und -Menü, minimales Hauptfenster mit Start und Diagnose, Overlay nur als Text-Status |
| v0.4.1 | Vollständiges Overlay mit Pegel, Vorschau, Zuständen, Fehleranzeige, ohne Fokus |
| v0.4.2 | Eingefügt-Bestätigung, Schutz bei Fensterwechsel (Hinweis im Overlay statt Einfügen), Einfügemethode in „Allgemein“ |
| v0.4.3 | Ersteinrichtung, Bereiche Konten, Spracherkennung, Korrektur, Mikrofon, Kürzel, Allgemein, Autostart |
| v0.5.0 | Feinschliff, Designprüfung, Barrierefreiheit, Installer-Texte |

## Entschiedene Fragen

Festgehalten in [ADR-008](DECISIONS.md#adr-008--hotkey-wayland-und-zwischenablage-auf-dem-desktop).

1. **Standard-Hotkey.** Gehaltene Modifier-Kombination links unten: `Strg + Win` (Windows), `Ctrl + Option` (macOS), `Strg + Super` (Linux X11). `Strg + Leertaste` scheidet aus, weil es in Entwicklungsumgebungen, Eingabemethoden und unter macOS belegt ist. `Fn` ist unter macOS wählbar, aber nicht Standard.
2. **Wayland.** Unterstützt mit Einschränkungen: Hotkey über das Portal `GlobalShortcuts`, Einfügen über das Portal `RemoteDesktop`, Overlay über Layer-Shell oder unter GNOME über XWayland. Rückfall ist ein Befehl für ein Desktop-Kürzel (nur Freihand) und die Zwischenablage.
3. **Zwischenablage.** Standard-Einfügemethode auf Windows, macOS und X11 mit Wiederherstellung des vorherigen Inhalts. Rückfall bei Fensterwechsel, fehlender Berechtigung oder gescheitertem Einfügen, angezeigt als „In Zwischenablage“. Der Text wird als vorübergehend markiert, damit er nicht in Zwischenablage-Verläufen landet.

## Offene Fragen

1. **Vorschau im Overlay oder im Feld.** Das Overlay zeigt die Vorschau. Ein Einfügen in Echtzeit ins Zielfeld ist fehleranfällig (Korrekturen, Fensterwechsel) und bleibt außerhalb des Umfangs. Eingefügt wird erst der bestätigte Text.
2. **Overlay-Position.** Unten mittig ist Standard, oben mittig wählbar. Später auch am Cursor?
3. **Eigene Marke.** Ein eigenes Erscheinungsbild von Sona (Logo, Akzentfarbe) ist noch nicht entworfen.
4. **Kontingent bei OpenAI.** Bei Plus teilen sich alle Apps ein Fünf-Stunden-Kontingent. Soll Sona den Verbrauch anzeigen, sofern die Schnittstelle ihn liefert, oder nur den Fehler bei Erschöpfung?
5. **Mehrsprachiges Diktat.** Wechsel der Diktiersprache per Overlay-Chip oder nur in den Einstellungen?

## Nächste Schritte

1. Den [klickbaren Prototyp](ui-prototype/index.html) (Overlay und Hauptfenster, simuliert) im Browser durchspielen und Look and Feel mit dem Konzept abgleichen. Die Ersteinrichtung ist darin noch nicht enthalten.
2. Tauri-Gerüst mit nicht fokussierendem Overlay auf Windows, macOS, X11 und Wayland (GNOME und KDE) testen. Das ist das größte technische Risiko der Oberfläche.
3. Im selben Gerüst die mit „im PoC prüfen“ markierten Punkte aus ADR-008 bestätigen: Overlay über XWayland unter GNOME. Die Startmenü-Unterdrückung unter Windows ist bestätigt.
