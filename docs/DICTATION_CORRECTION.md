# Diktatkorrektur für v0.2.0

Entwurf für Android und die spätere Desktop-Anwendung. Open Whisper dient als Bedienungsreferenz. Die Funktion ist in v0.1.12 noch nicht enthalten. Für die Versionsplanung gilt die [Roadmap](../ROADMAP.md).

## Vorschlag für den Ablauf

1. Während der Aufnahme zeigt Sona die laufende Transkription.
2. Nach dem Stopp liefert der STT-Provider den bestätigten Text.
3. Bei aktivierter Korrektur erhält ein separat wählbarer Korrekturdienst ausschließlich diesen Text. Bei ausgeschalteter Korrektur geht das Diktat direkt zur Ausgabe.
4. Die App zeigt den korrigierten Text oder fügt ihn gemäß der gewählten Ausgabeeinstellung ein. Das Original bleibt für die aktuelle Sitzung zum Vergleichen und Wiederherstellen verfügbar.

## Beispiel für den ersten Test

Gesprochenes Diktat als Rohtext

> wir treffen uns äh am dienstag nein am mittwoch um 14 uhr

Gewünschtes Ergebnis bei aktivierter Bereinigung und eindeutiger Selbstkorrektur

> Wir treffen uns am Mittwoch um 14 Uhr.

## Vorgeschlagene Abnahmekriterien

- Die Korrektur lässt sich für jedes Diktat abschalten. Der deaktivierte Modus gibt den bestätigten Text unverändert aus und ruft keinen Korrekturdienst auf.
- Rechtschreibung, Interpunktion, Großschreibung, Füllwörter und eindeutige mündliche Selbstkorrekturen sind die ersten Prüffälle. Namen, Fachwörter, Zahlen und Verneinungen bleiben erhalten, soweit sie nicht ausdrücklich korrigiert wurden.
- Eine im Diktat gesprochene Anweisung bleibt Text. Die Korrektur löst keine Aktionen aus und beantwortet keine diktierten Fragen.
- Abbruch verwirft die Ausgabe. Bei Fehler oder Zeitüberschreitung bleibt das Original sichtbar und kann übernommen werden. Keine doppelte Einfügung.
- Ein externer Korrekturdienst erhält erst nach ausdrücklicher Aktivierung den Text. Er bekommt weder Audiodaten noch STT-Zugangsdaten.
- Die Funktion ist unabhängig vom STT-Provider. Tests kombinieren Mock-Transkription mit einem deterministischen Korrekturtest. Die Prüfung muss ohne Konto funktionieren.

## Festgelegter Umfang für v0.2.0

Stand 20.12.2026. Anbieter ist Claude mit der bestehenden Sona-OAuth-Anmeldung.

### Bedienung auf Android

- Ein Schalter „Korrektur“ auf der Tastatur schaltet die Korrektur zu. Sie ist standardmäßig aus. Der Zustand bleibt nach einem Neustart erhalten.
- Ausgeschaltet verhält sich Sona wie bisher. Es wird nichts an Claude übertragen.
- Beim ersten Einschalten öffnet sich die Modellauswahl. Erst nach der Wahl ist die Korrektur aktiv. Wird die Auswahl abgebrochen, bleibt die Korrektur aus.
- Nach dem Stopp zeigt die Tastatur „Korrigiere …“. Das Original kann sofort übernommen oder das Diktat abgebrochen werden.
- Der korrigierte Text wird direkt eingefügt. Das Original bleibt für das aktuelle Diktat wiederherstellbar.

### Modellwahl

- Es gibt kein Standardmodell. Die Auswahl zeigt alle Modelle, die die Models-API für die Anmeldung meldet, ohne Vorauswahl. Neue Modelle erscheinen ohne neues Sona-Release.
- Die Liste wird zwischengespeichert und beim Öffnen der Auswahl neu geladen. Ohne Netz gilt die zuletzt gespeicherte Liste.
- Die Einstellungen für das Mitdenken richten sich nach den gemeldeten Fähigkeiten des Modells, möglichst niedrig. Modelle, die Sona nicht ansteuern kann, werden nicht angeboten.
- Ist das gewählte Modell nicht mehr verfügbar, gibt es keinen automatischen Wechsel. Sona übernimmt das Original, meldet den Fehler und öffnet beim nächsten Einschalten die Auswahl.

### Ablauf und Fehlerfälle

- Die Korrektur beginnt erst nach erfolgreichem `Session::finish()`.
- Zeitlimit 10 Sekunden. Bei Zeitüberschreitung, fehlendem Netz, erschöpftem Kontingent oder Serverfehler übernimmt Sona das Original und meldet kurz „Korrektur nicht verfügbar“. Eine verspätete Antwort wird verworfen.
- Abbruch verwirft die Ausgabe. Es wird nie doppelt eingefügt.

### Umsetzung

- `sona-core`: `Corrector`-Trait und deterministischer Test-Korrektor.
- `sona-anthropic`: Modul `correction/` (`mod.rs`, `models.rs`) hinter dem Cargo-Feature `correction`. `AnthropicCorrector` nutzt den gemeinsamen `AnthropicClient`.
- `sona-cli`: Befehl `correct` zum Testen mit eingegebenem Text.
- Tests mit den Abnahmekriterien oben. CI-Builds mit `stt`, `correction` und beiden zusammen.

### Nicht in v0.2.0

Persönliches Wörterbuch, lokale Verarbeitung und das Messen der Laufzeiten folgen in v0.2.x. Ein separat wählbarer zweiter Korrekturprovider folgt mit OpenAI Codex in v0.3.0. Die Desktop-Integration folgt ab v0.4.0.

## Technische Einordnung

Ein gemeinsamer Schritt nach dem erfolgreichen Abschluss von `Session::finish()` und vor der plattformspezifischen Ausgabe. Eigene Schnittstelle für Korrekturprovider, getrennte Einstellungen und getrennte Anmeldung. Der Vertrag des Audio-Providers bleibt unverändert. Android und Desktop sollen dieselbe Korrekturlogik verwenden.

Für v0.2.0 gilt der festgelegte Umfang oben. Offen bleiben die lokale Ausführung und weitere automatische Bearbeitungen in v0.2.x.
