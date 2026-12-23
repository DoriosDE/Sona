# Diktatkorrektur für v0.2.0

## Festgelegter Umfang für v0.2.0

Die [Android-Tastatur](../apps/android/README.md#diktatkorrektur) kann den bestätigten Text nach dem Stopp korrigieren. Der Schalter ist standardmäßig aus. Die Einstellung gilt unabhängig vom gewählten Spracherkenner. Auch bei Vosk verlässt der Text das Gerät, sobald die Cloud-Korrektur aktiv ist.

### Anweisung und Datenschutz

Der Rust-Kern setzt die feste englische Sicherheitsanweisung vor die lokal editierbare Korrekturanweisung. Standard ist eine deutsche Anweisung, die Fehler, Füllwörter und Selbstkorrekturen bereinigt und den Wortlaut behält. Android bietet zusätzlich „Caveman“ für knappe Texte und eigene benannte Anweisungen an. Für die Desktop-App ist dasselbe vorgesehen. Eigene Anweisungen bleiben bei Updates erhalten. Eine leere Anweisung lässt sich nicht speichern, „Standardtext“ stellt den Text der Standardanweisung wieder her.

Das Diktat steht als reiner Text in einer eigenen Benutzernachricht. Die Korrekturanfrage enthält keine Audiodaten und bietet keine Werkzeuge an. Diktierte Befehle und Fragen sollen als Text erhalten bleiben. Die Sicherheitsanweisung kann Fehlinterpretationen durch das Modell nicht ausschließen. Vor der Weitergabe an andere Assistenten sollten Nutzer insbesondere Namen, Zahlen, Bedingungen und Verneinungen prüfen.

### Ablauf und Fehlerfälle

1. Nach erfolgreichem `Session::finish()` startet der Kern die aktivierte Korrektur. Bei deaktivierter Korrektur wird direkt das Original eingefügt.
2. „Original“ übernimmt den erkannten Text sofort. „Abbruch“ verwirft das Diktat. Späte Antworten dürfen keine weitere Einfügung auslösen.
3. Bei Fehlern, unvollständiger Antwort oder Zeitüberschreitung nach zehn Sekunden bleibt das Original. Ein nicht verfügbares Modell führt zu keinem Modellwechsel.
4. Eine erfolgreiche Korrektur kann direkt nach dem Einfügen durch das Original ersetzt werden, solange die Cursorposition unverändert ist.

### Technische Umsetzung

- `sona-core` stellt den Trait `Corrector`, die Prompt-Zusammenstellung, das Zeitlimit und den Offline-Test-Korrektor bereit.
- `sona-anthropic` nutzt mit dem Feature `correction` die bestehende OAuth-Anmeldung. Der Zugang zur Spracherkennung garantiert keinen Zugriff auf die Korrektur. Es gibt keinen API-Key-Fallback.
- Das Modell ist `claude-haiku-4-5-20251001`. Die Anfrage verwendet API-Version `2023-06-01`, JSON, höchstens 8192 Ausgabetokens und deaktiviertes Thinking. Streaming, Prompt-Caching und Modellabruf entfallen.
- Die Diagnose zeigt Status, Dauer, Anfragekennungen und gemeldete Tokenzahlen. Fehlende Verbrauchswerte bleiben unbekannt.
- Bei OpenAI zeigt sie zusätzlich die gesendete Reasoning-Stufe, Cache-Token sowie die Zeiten für das Nachladen der Modellliste, den ersten und letzten Text und die Gesamtdauer. Details in [OPENAI_LOGIN.md](OPENAI_LOGIN.md#nutzung-des-tokens).

### Abnahme

Der folgende CLI-Test arbeitet offline mit einer festen Beispielantwort und prüft den Programmablauf.

```bash
echo "wir treffen uns äh am dienstag nein am mittwoch um 14 uhr" | cargo run --locked -q -p sona-cli -- correct de --model scripted
```

Erwartet wird „Wir treffen uns am Mittwoch um 14 Uhr.“ Die tatsächliche Formulierung des Cloud-Modells kann abweichen.

Die Live-Abnahme der APK 0.2.0 auf einem Android-Gerät ist erfolgt. Bei künftigen Versionen sind auf dem Gerät ein Update von der Vorversion, das Speichern und Zurücksetzen der Anweisung, die Behandlung diktierter Befehle, die Übernahme des Originals und ein Abbruch während der Korrektur zu prüfen. Die automatisierten Tests prüfen den Nachrichtenaufbau und den lokalen Ablauf. Die Modellqualität und der Zugriff mit dem jeweiligen Konto bleiben auf dem Gerät zu prüfen.
