# Sona – Changelog

Die Einträge beschreiben den Entwicklungsverlauf. Die Zuordnung früherer Beobachtungen zu veröffentlichten Builds ist offen.

## v0.2.0 – Diktatkorrektur unter Android

- Der gemeinsame Rust-Kern trennt die Transkription von der optionalen Korrektur und wendet das persönliche Wörterbuch lokal an.
- Claude nutzt die bestehende OAuth-Anmeldung. Das Modell ist einstellbar. Standard ist `claude-haiku-4-5`.
- Die lokale Option entfernt einzelne Fülllaute und ergänzt einfache Satzzeichen. Sie benötigt kein Konto.
- Die Tastatur bietet Vorschau, Original und einmaliges Einfügen. Abbruch und Feldwechsel verwerfen das Ergebnis.
- Der Android-Build hat `versionCode=12`. Die Mindestversion bleibt Android 9.

## v0.1.11 – Android-Systemsprache für Anthropic

Tastatur und Verbindungstest verwenden die primäre Systemsprache. Während der Aufnahme und im Diagnosebericht erscheint der gewählte Sprachcode. Der [Gerätetest](android/README.md) für den Sprachwechsel steht aus.

## v0.1.10 – Native Anthropic-Vorschau und Diagnose

Der Cloud-Modus zeigt ausschließlich Servertexte. Die optionale Diagnose unterscheidet frühe Nachrichten von Antworten nach Aufnahmeende und misst die Zeit bis zur ersten Vorschau. Im Android-PoC wurden wortweise Vorschauen bei Vosk und Anthropic sowie die Übernahme des vollständigen Textes nach Stopp beobachtet.

## v0.1.9 – Lokale Vorschau für Anthropic

Vosk lieferte einen Entwurf bis zum ersten Servertext. Das Endergebnis kam ausschließlich von Anthropic.

## v0.1.8 – Browser-Anmeldung auf Android

Die Android-App übernahm die Rust-Anmeldung aus v0.1.3 mit manueller Code-Eingabe und verschlüsselter Speicherung.

## v0.1.7 – Anthropic Voice auf Android

Neben Vosk und Mock kam der experimentelle Anthropic-Provider hinzu. Vor der Cloud-Aufnahme wartet Sona auf die Verbindung. Android speichert erneuerbare Zugangsdaten verschlüsselt. Rust übernimmt die Erneuerung.

## v0.1.6 – Gemeinsame Offline-Spracherkennung

Das Rust-Paket `sona-vosk` wurde aus der Android-Anbindung herausgelöst. Die CLI kann das Modell über einen Pfad wechseln. Android verwendet das mitgelieferte deutsche Modell. Laut Projektverlauf ergab identisches PCM unter Linux über CLI und JNI denselben Endtext.

## v0.1.5 – Android-Diktiertastatur als Proof of Concept

Die Test-APK enthielt Mock und deutsche Offline-Erkennung mit Vosk. Der JNI-Test auf Linux lieferte Vorschau und Endtext.
