# Sona – Changelog

Die Einträge beschreiben den Entwicklungsverlauf. Die Zuordnung früherer Beobachtungen zu veröffentlichten Builds ist offen.

## Unveröffentlicht

- Desktop: Sprachmodelle für Vosk lassen sich im Fenster herunterladen, wählen und löschen. Zur Wahl stehen neun Sprachen, das Modell bestimmt die Diktiersprache.
- Desktop: OpenAI und Anthropic erhalten die Anzeigesprache von Windows statt immer Deutsch.
- Desktop und CLI: `SONA_VOSK_MODEL` entfällt. Die CLI braucht für Vosk jetzt `--model`.
- Desktop: `vosk-dlls.ps1` legt die Vosk-DLLs neben das Programm, `SONA_VOSK_LIBRARY` ist dafür nicht mehr nötig.

## v0.4.2 – Desktop-App für Windows

- Desktop: Neue App für Windows. Sona läuft im Tray, nimmt per Kürzel auf und fügt den Text in das aktive Feld ein. macOS und Linux werden noch nicht unterstützt. Ein Installationspaket gibt es noch nicht.
- Desktop: Ein kleines Overlay zeigt Pegel, Live-Vorschau, Korrektur und Fehler, ohne den Fokus zu nehmen.
- Desktop: Spracherkennung mit Vosk (lokal, Standard), OpenAI oder Anthropic. Die Korrektur ist standardmäßig aus und läuft über Anthropic oder ein wählbares OpenAI-Modell.
- Desktop: Wechselt während des Diktats das Fenster, fügt Sona nichts ein und legt den Text in die Zwischenablage.
- Desktop: Eine freihändige Aufnahme endet nach 60 Sekunden ohne Sprache.
- Desktop: Im Fenster lassen sich Konten, Spracherkennung, Korrektur samt eigenen Anweisungen, Kürzel, Autostart, Einfügemethode und Darstellung einstellen.
- Desktop: Für Vosk müssen Modell und Bibliothek noch über `SONA_VOSK_MODEL` und `SONA_VOSK_LIBRARY` angegeben werden.
- Android und Desktop: Oberfläche auf Deutsch und Englisch, passend zur Systemsprache. Ohne deutsches System ist sie jetzt englisch.
- Android: Anmeldungen liegen in einem neuen Format. Nach dem Update ist bei OpenAI und Anthropic einmal eine neue Anmeldung nötig.
- Android-VersionCode 48.

## v0.3.4 – Tastaturwechsel repariert

- Android: Die Taste zur vorherigen Tastatur reagiert jetzt immer. Bisher konnte sie ins Leere laufen, wenn Android Sona selbst als vorherige Tastatur führte.
- Android-VersionCode 47.

## v0.3.3 – Neue Android-Oberfläche und einheitliche Namen

- Android: Die App hat jetzt eine Startseite mit Menü. Spracherkennung, Korrektur, Konten und Diagnose haben eigene Seiten. Die Einrichtung erscheint nur, solange etwas fehlt.
- Android: Einheitliche Namen. Anbieter und Konten heißen „OpenAI · ChatGPT-Subscription“ und „Anthropic · Claude-Subscription“, die Korrektur nennt immer das genaue Modell, auch auf der Tastatur.
- Android: Die Seite „Konten“ steht im Menü oben und zeigt je Konto Status, mögliche Funktionen und genau eine Taste.
- Android: Sona merkt sich, wenn ein Anbieter die Anmeldung ablehnt, und zeigt „Anmeldung abgelaufen“, in der App und auf der Tastatur. „Neu anmelden“ ersetzt den alten Zugang erst nach Erfolg.
- Android: Anbieter und Modelle sind nur mit gültiger Anmeldung wählbar. „Ändern“ öffnet die Modellliste von OpenAI direkt am Eintrag.
- Android: Mehrere Korrekturanweisungen mit eigenem Namen. Neu ist „Standard“: Fehler, Füllwörter und Selbstkorrekturen werden bereinigt, der Wortlaut bleibt. „Caveman“ ist löschbar und bleibt ausgewählt, wenn die Korrektur schon genutzt wurde, auch mit angepasstem Text. Die Korrekturtaste auf der Tastatur zeigt die aktuelle und öffnet die Auswahl mit „Aus“ und allen Anweisungen.
- Android: Die Abmeldung ändert nur, was das Konto genutzt hat. Bisher wechselte die Spracherkennung nach der Abmeldung von Anthropic immer zu Vosk, auch wenn OpenAI eingestellt war.
- Android: „Token manuell einrichten“ für Anthropic entfällt, die Anmeldung läuft über den Browser. Gespeicherte Zugänge bleiben erhalten.
- Die Standardanweisung der Korrektur behält den Wortlaut bei, statt den Text im Caveman-Stil zu kürzen. Das gilt auch außerhalb von Android, wenn keine eigene Anweisung gesetzt ist.
- Android: Dunkelmodus nach Systemeinstellung.
- Android: Der Mock ist ein Testmodus auf der Seite „Diagnose“.
- Tastatur: Flachere Darstellung mit Symboltasten, etwa halb so hoch wie bisher. Auf der neuen Seite „Tastatur“ ist „Kompakt“ oder „Minimal“ wählbar.
- Tastatur: Folgt dem hellen oder dunklen Modus von Android, auch die Systemleiste darunter.
- Tastatur: „verbinde …“ steht in der Aufnahmetaste neben der Zeit und blendet weich aus, sobald die Verbindung steht.
- Tastatur: „Original“ steht oben rechts statt auf der Starttaste. Meldungen verschwinden nach drei Sekunden, Fehler bleiben stehen.
- Tastatur: Die Vorschau wächst auf bis zu vier Zeilen und zeigt immer die neuesten Wörter.
- Tastatur: Neue Tasten „Löschen“, „Leerzeichen“ und „Enter“. „Enter“ übernimmt die Aktion des Feldes, z. B. „Suchen“.
- Tastatur: Pegelanzeige während der Aufnahme, Vibration bei Aufnahmestart und Stopp.
- Tastatur: Verständlicher Status statt Messwerten. Die Zeiten stehen in der Sona-App auf der Seite „Diagnose“.
- Tastatur: Die Korrekturtaste hat eine größere Tippfläche.
- Tastatur: Der Inhalt hält Abstand zum Rand.
- Android: Das Probefeld in der Sona-App bleibt über der Tastatur sichtbar.
- Android-VersionCode 46.

## v0.3.2 – Spracherkennung mit OpenAI in Android

- Experimentell: Die Tastatur kann Diktate mit der ChatGPT-Anmeldung über `gpt-live-transcribe` erkennen. Auswahl unter „Spracherkennung“, mit Bestätigung vor der ersten Übertragung.
- Die Aufnahme startet auch hier sofort. Bei Fehlern zeigt die Tastatur den Fehlercode von OpenAI.
- Laut OpenAI wird die Audioeingabe nicht abgerechnet.
- Android-VersionCode 32.

## v0.3.1 – Kürzere Wartezeiten, Live-Transkription mit OpenAI in der CLI

- Die Tastatur nimmt sofort auf, während die Verbindung zu Anthropic noch aufgebaut wird. Sona puffert bis zu 15 Sekunden und sendet sie danach. Scheitert die Verbindung, geht das Gesprochene verloren.
- Beim Einblenden der Tastatur erneuert Sona ein fehlendes oder abgelaufenes Anthropic-Token vorab. Audio wird dabei nicht gesendet.
- Bei der Korrektur mit OpenAI erneuert Sona das Token schon während der Aufnahme statt erst nach dem Stopp.
- Folgende Korrekturen mit Claude verwenden die offene HTTP-Verbindung wieder.
- Nach einem kurzen Diktat mit langsamem Verbindungsaufbau wartet Sona länger auf den Endtext, damit das vorab Gesprochene vollständig ankommt.
- Experimentell: `sona-cli openai stt` transkribiert mit der ChatGPT-Anmeldung live über `gpt-live-transcribe`. OpenAI dokumentiert diesen Zugang für Apps nicht, die Abrechnung ist ungeklärt.
- `sona-openai` hat dafür das Cargo-Feature `stt`. Android bindet es noch nicht ein.
- Android-VersionCode 30.

## v0.3.0 – OpenAI als zweiter Korrekturprovider

- Die Diktatkorrektur kann statt Claude Haiku 4.5 ein OpenAI-Modell über das ChatGPT-Abo nutzen, ohne API-Key und ohne API-Abrechnung. Es korrigiert immer nur der gewählte Anbieter, Audio geht nie an OpenAI.
- Anmeldung in CLI und Android mit dem öffentlichen Codex-Client im Browser, Rückruf über `localhost:1455`. Anmeldungen aus Testbuilds mit dynamischer Registrierung gelten als abgemeldet und müssen einmal neu gemacht werden.
- Die Modellliste stammt aus dem Abo. GPT-6.1 Terra ist als empfohlen markiert.
- Für kurze Antwortzeiten sendet Sona die niedrigste Reasoning-Stufe des Modells und `text.verbosity: low`, speichert beides mit der Modellwahl und nutzt die Verbindung für weitere Korrekturen wieder.
- Die Diagnose zeigt bei OpenAI zusätzlich Reasoning-Stufe, Cache-Token und die Zeiten für Modellliste, ersten und letzten Text. `sona-cli openai correct` gibt sie auf stderr aus.
- Die Anmeldebereiche für ChatGPT und Claude stehen über der Korrekturanweisung und lassen sich einklappen.
- Android-VersionCode 27. Kombinationen mit Vosk und Anthropic STT sowie Abbruch und Rückkehr zum Original sind mit OpenAI nicht gesondert getestet.

## v0.2.0 – KI-gestützte Diktatkorrektur

- Android und Rust-Kern unterstützen eine optionale Korrektur mit Claude Haiku 4.5 nach Abschluss der Spracherkennung.
- Eine editierbare deutsche Caveman-Anweisung ergänzt die feste englische Sicherheitsanweisung. Das Diktat bleibt eine separate Textnachricht.
- Die Tastatur kann das Original übernehmen oder wiederherstellen. Bei Fehlern oder nach zehn Sekunden greift sie auf das Original zurück.
- Die Diagnose zeigt Laufzeit, Anfragekennungen und verfügbare Tokenzahlen. Die CLI unterstützt den festen Modellnamen und einen Offline-Test.
- Android-VersionCode 20. Bestehende eigene Korrekturanweisungen bleiben beim Update erhalten.

## v0.1.11 – Android-Systemsprache für Anthropic

Tastatur und Verbindungstest verwenden die primäre Systemsprache. Während der Aufnahme und im Diagnosebericht erscheint der gewählte Sprachcode. Der [Gerätetest](apps/android/README.md) für den Sprachwechsel steht aus.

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
