# Diktatkorrektur für v0.2.0

Entwurf für Android und die spätere Desktop-Anwendung. Open Whisper dient als Bedienungsreferenz. Die Funktion ist in v0.1.11 noch nicht enthalten. Für die Versionsplanung gilt die [Roadmap](../ROADMAP.md).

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

## Technische Einordnung

Ein gemeinsamer Schritt nach dem erfolgreichen Abschluss von `Session::finish()` und vor der plattformspezifischen Ausgabe. Eigene Schnittstelle für Korrekturprovider, getrennte Einstellungen und getrennte Anmeldung. Der Vertrag des Audio-Providers bleibt unverändert. Android und Desktop sollen dieselbe Korrekturlogik verwenden.

Offen bleiben die konkrete Modellauswahl, lokale oder cloudbasierte Ausführung und der Umfang der automatischen Bearbeitung. Die obigen Details sind Entwurfsvorschläge.
