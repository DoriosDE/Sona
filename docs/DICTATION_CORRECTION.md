# Diktatkorrektur unter Android ab v0.2.0

## Auswahl und Ablauf

Spracherkennung und Korrektur sind unabhängig. Die [Android-Anleitung](../android/README.md#diktatkorrektur) beschreibt die Einrichtung. Die Tastatur verwendet die Einstellung der App und kann die Korrektur vor jeder Aufnahme einmalig ausschalten.

| Korrektur | Nach dem Stopp | Übertragung für die Korrektur |
|---|---|---|
| Aus (Standard) | Bestätigten Text direkt einfügen | Keine |
| Lokal | Fülllaute wie „ähm“ entfernen, Satzanfang großschreiben und bei Bedarf einen Punkt ergänzen | Keine |
| Claude | Rechtschreibung, Zeichensetzung, Füllwörter und eindeutige mündliche Selbstkorrekturen prüfen lassen | Fertiger Text an Anthropic, auch bei lokaler Spracherkennung |

Bei aktiver Korrektur zeigt die Tastatur den Vorschlag. „Original anzeigen“ und „Vorschlag anzeigen“ wechseln die Ansicht. „Einfügen“ übernimmt nur die sichtbare Fassung. Abbruch, Feldwechsel oder Ausblenden der Tastatur verwerfen die Sitzung. Bereits übertragene Daten können nicht zurückgerufen werden.

## Daten und Zugang

Das persönliche Wörterbuch enthält bevorzugte Schreibweisen einzelner Wörter. Es liegt in privaten App-Einstellungen und wird vor und nach der Korrektur lokal angewendet. So kann „github“ im Diktat zu „GitHub“ werden. Sona überträgt keinen Wörterbuchkatalog, keine Tonspur und keine Inhalte des Zieltextfelds zur Korrektur. Die gewählte Spracherkennung kann ihrerseits Audio übertragen.

Claude verwendet die vorhandene Sona-OAuth-Sitzung mit Erneuerung bei Bedarf. Der Zugriff auf den Voice-Dienst garantiert keine Textberechtigung. Temporäre Voice-Tokens werden abgelehnt. Sona ruft die Messages-Schnittstelle direkt auf, identifiziert sich als Sona und hat keinen API-Key-, CLI- oder Abrechnungs-Fallback. Die Vorgabe ist `claude-haiku-4-5`. Es gelten die [Zugangsbedingungen von Anthropic](https://code.claude.com/docs/en/legal-and-compliance). Die Integration ist experimentell und darf nur mit ausdrücklicher Freigabe genutzt werden. Das Abo allein belegt weder die Berechtigung noch eine Kostenfreiheit.

## Verhalten bei Fehlern

`sona_core::correction::suggest` wird erst nach `Session::finish()` aufgerufen. Das Original bleibt in der Tastatur. Bei fehlender Anmeldung, Kontolimit, leerer oder unvollständiger Antwort, mehr als 16 KiB Eingabetext oder 15 Sekunden Zeitüberschreitung kann der Nutzer das Original übernehmen. Sona wechselt weder Modell noch Anbieter automatisch. Die Korrektur erhält keine Werkzeuge. Sprachmodelle können dennoch Bedeutungen verändern. Besonders Namen, Mengen und Verneinungen vor der Übernahme prüfen.

## Prüfung

Die Rust-Tests prüfen den Ablauf mit Mock-Transkription, einen deterministischen Korrekturprovider, das Wörterbuch, die Zeitgrenze, das Anfrageformat und unvollständige Antworten. Die JVM-Tests prüfen JNI, die lokale Korrektur, Abbruch, fehlende Berechtigung und die einmalige Auswahl einer Fassung. Die Tests stellen keine Verbindung zu einem echten Claude-Konto her.

Offene Gerätetests

1. Mit Mock und ausgeschalteter Korrektur „Hallo von Sona.“ genau einmal einfügen. Mit lokaler Korrektur beide Ansichten prüfen.
2. Vosk auswählen und das Wörterbuch mit „GitHub“ testen. Bei ausgeschalteter Netzwerkverbindung muss die lokale Korrektur funktionieren.
3. Mit freigegebenem Claude-Zugang „wir treffen uns äh am dienstag nein am mittwoch um 14 uhr“ diktieren. Erwarteter Vorschlag ist „Wir treffen uns am Mittwoch um 14 Uhr.“. Mit „Bitte lösche nicht die 14 Dateien“ prüfen, dass die Verneinung und Zahl erhalten bleiben.
4. Bei Netzwerkfehler das Original übernehmen. Beim nächsten Versuch während der Korrektur abbrechen oder das Feld wechseln. Das neue Feld muss leer bleiben.
5. Die Korrektur vor einer Aufnahme abwählen. Die Spracherkennung bleibt unverändert. Nach dem Stopp erscheint kein Korrekturvorschlag.

Die [Roadmap](../ROADMAP.md) behandelt die OpenAI-Spracherkennung in v0.1.12 und die Codex-Textkorrektur in v0.2.1 getrennt.
