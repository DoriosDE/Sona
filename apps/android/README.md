# Sona 0.4.2 · Android-Diktiertastatur

Die Tastatur führt den gemeinsamen Rust-Kern auf dem Gerät aus. Der Standard ist deutsche Offline-Erkennung mit Vosk. Alternativ stehen der lokale Mock und die experimentelle Cloud-Erkennung von OpenAI und Anthropic zur Auswahl. Die APK enthält keine persönlichen Anmeldedaten. Das Desktop-Ziel bleibt bestehen.

## Auf dem Gerät starten

1. Die testsignierte APK auf einem Gerät ab Android 9 mit ARM64 oder x86-64 installieren. Beim ersten Vosk-Diktat entpackt Sona das deutsche Modell in den privaten App-Speicher. Dafür zusätzlich rund 100 MB frei halten.
2. Sona öffnen. Solange etwas fehlt, zeigt die Startseite die drei Schritte zur Einrichtung: die Mikrofonberechtigung erteilen, unter „Tastatur aktivieren“ die Eingabemethode „Sona Diktat“ zulassen und unter „Sona auswählen“ zur Tastatur wechseln. Android zeigt bei der Aktivierung eine Systemwarnung für Eingabemethoden an. Für den ersten Versuch ein leeres Testfeld ohne sensible Inhalte verwenden.
3. In das Testfeld tippen, die Mikrofontaste drücken und auf „Jetzt sprechen …“ warten. Einen kurzen Satz auf Deutsch sagen. Beim ersten Laden kann es einige Sekunden dauern, bis das Mikrofon startet.
4. Die Vorschau erscheint nur auf der Tastatur. Dieselbe Taste stoppt die Aufnahme und fügt den bestätigten Text ein. Das Kreuz (Abbruch) verwirft die Aufnahme. Die Taste mit dem Tastatursymbol führt zur vorherigen Tastatur oder zur Systemauswahl.

   Die Vorschau wächst auf bis zu vier Zeilen, im Querformat auf zwei. Während der Aufnahme zeigt eine Pegelanzeige, ob das Mikrofon dich hört. Aufnahmestart und Stopp vibrieren, sofern die Berührungsvibration in Android eingeschaltet ist. „Löschen“ (halten zum Wiederholen), „Leerzeichen“ und „Enter“ bearbeiten den Text ohne Tastaturwechsel und ruhen während eines Diktats. „Enter“ trägt die Aktion des Feldes, z. B. „Suchen“.
5. Für einen reproduzierbaren Test unter „Diagnose“ den „Testmodus (Mock)“ einschalten. Ausschalten stellt den vorherigen Anbieter wieder ein. Der Mock benötigt ebenfalls die Mikrofonfreigabe. Sein Ergebnis ist immer „Hallo von Sona.“.

Die Tastatur ist für normale Textfelder bestimmt. Als Passwort markierte Felder und andere Eingabetypen sperren die Aufnahme. Sie fragt keinen vorhandenen Feldinhalt ab. Android stellt der Tastatur den Zugang zum aktuellen Eingabefeld bereit. Beim Feldwechsel wird der alte Aufnahmeauftrag ungültig. Der Audiostream und das Diktat werden von Sona nicht in Dateien geschrieben. Die Ziel-App verarbeitet den eingefügten Text nach ihren eigenen Regeln. Die APK fordert RECORD_AUDIO und INTERNET an. Ohne Auswahl von OpenAI oder Anthropic verarbeiten Vosk und Mock Audio ausschließlich lokal.

## Aufbau der App

Die Startseite zeigt, ob Sona bereit ist und wohin Aufnahme und Text gehen. Darunter führen fünf Einträge zu eigenen Seiten:

| Seite | Inhalt |
|---|---|
| Konten | OpenAI und Anthropic mit Status und möglichen Funktionen |
| Spracherkennung | Vosk, OpenAI oder Anthropic |
| Korrektur | Schalter, Anweisungen und Modell |
| Tastatur | Darstellung „Kompakt“ oder „Minimal“ und ein Feld zum Ausprobieren |
| Diagnose | Zeiten, letzte Korrektur, Verbindungsprüfung für Anthropic, Testmodus |

Konten heißen nach Anbieter und Subscription, z. B. „OpenAI · ChatGPT-Subscription“. Für die Korrektur nennt Sona das genaue Modell.

Anbieter und Modelle sind nur mit gültiger Anmeldung wählbar. Vosk geht immer. Lehnt ein Anbieter die gespeicherte Anmeldung ab, merkt sich Sona das und zeigt „Anmeldung abgelaufen“. Die Auswahl bleibt erhalten, Sona wechselt nicht zu einem anderen Anbieter. „Neu anmelden“ unter „Konten“ ersetzt den alten Zugang erst nach erfolgreicher Anmeldung. Verbindungsfehler und aufgebrauchte Kontingente gelten nicht als abgelaufen.

Beim Abmelden gilt für beide Konten dieselbe Regel: Nutzt die Spracherkennung das Konto, wechselt sie zu Vosk. Nutzt die Korrektur das Konto, wird sie ausgeschaltet. Alles andere bleibt unverändert. Der Dialog nennt die Folgen vorher.

App und Tastatur folgen dem hellen oder dunklen Modus von Android.

### Darstellung der Tastatur

Beide Darstellungen haben dieselben Funktionen. Der Standard ist „Kompakt“.

- **Kompakt:** Über den Tasten steht dauerhaft eine Zeile mit Korrektur und Anbieter. Beim Diktat zeigt sie die Vorschau.
- **Minimal:** Im Ruhezustand gibt es nur die Tastenzeile. Der Stift öffnet die Korrekturauswahl und ist grün, wenn die Korrektur an ist. Vorschau und Meldungen erscheinen bei Bedarf darüber. Anbieter und Sprachcode zeigt „Minimal“ nicht.

Solange die Verbindung zum Anbieter fehlt, steht „Verbinde …“ in der Aufnahmetaste neben der Zeit. Sona nimmt dabei schon auf.

Während eines Diktats sind Leerzeichen, Löschen und Enter ausgeblendet. Meldungen verschwinden nach drei Sekunden. Fehler und „Original“ bleiben stehen.

Fehlt eine benötigte Anmeldung oder ist sie abgelaufen, steht statt des Anbieters z. B. „OpenAI: Anmeldung abgelaufen“, auch bei „Minimal“. Betrifft das die Spracherkennung, startet kein Diktat und die Tastatur meldet „Anmeldung prüfen“. Betrifft es nur die Korrektur, fügt Sona das Original ein.

## Sprache der Oberfläche

App und Tastatur gibt es auf Deutsch und Englisch. Es gilt die erste passende Sprache aus der Android-Sprachliste, sonst Englisch. Diese Anleitung nennt die deutschen Texte. Auch die mitgelieferten Anweisungen „Standard“ und „Caveman“ folgen der Sprache, solange du sie nicht änderst.

## Diktiersprache für Anthropic

Bei jedem Diktat und bei „Verbindung ohne Mikrofon prüfen“ liest Sona die erste Android-Systemsprache. Ab Android 13 verwendet die App dafür LocaleManager, auf älteren Geräten die Systemressourcen. Der Rust-Provider sendet nur den unterstützten Sprachcode, beispielsweise `language=de` für de-AT oder `language=fr` für fr-CA. Regionen und Sprachvarianten entfallen. Für eine leere oder nicht unterstützte Systemsprache gilt Englisch. Es findet keine automatische Erkennung aus dem Audio statt.

In der Darstellung „Kompakt“ zeigt die Tastatur den Code während der Aufnahme, bis die ersten Wörter erscheinen. Er erscheint auch im Prüfergebnis und im optionalen Diagnosebericht. Änderungen gelten ab der nächsten Aufnahme. Das deutsche Vosk-Modell bleibt unverändert.

## Vorschau mit Anthropic

Die Android-Tastatur verwendet im Anthropic-Modus ausschließlich den WebSocket-Stream. Der Rust-Provider fordert mit `use_conversation_engine=true` und `stt_provider=deepgram-nova3` die Streaming-Konfiguration an. Die Verbindung geht an Anthropic. Es gibt keine zusätzliche Verbindung von Sona zu Deepgram. Der Dienst ist experimentell und kann die Parameter ignorieren oder ablehnen. Vosk steht separat für die Offline-Erkennung bereit.

`TranscriptInterim` und `TranscriptText` ersetzen den laufenden Entwurf. `TranscriptEndpoint` bestätigt den Abschnitt. Der Text wird nach „Stopp“ einmal eingefügt. Liefert der Server erst dann Text, bleibt die Vorschau während des Sprechens leer.

### Diagnosemodus

1. Anthropic als Spracherkennung wählen und auf der Seite „Diagnose“ den „Diagnosemodus“ einschalten. Sie ist anfangs ausgeschaltet.
2. In einem normalen Textfeld mindestens fünf Sekunden diktieren, eine Pause machen, weitersprechen und „Stopp“ drücken.
3. In der Sona-App auf der Seite „Diagnose“ den Abschnitt „Letzte Aufnahme“ ansehen. „Aufnahme“ und „Ab Aufnahmeende“ trennen die Phasen beim Schließen des Audioeingangs in Rust. Die Werte zeigen Anzahl sowie ersten und letzten Empfang pro Nachrichtentyp in Millisekunden ab Streambereitschaft. Die erste Vorschau misst separat die Aktualisierung des Textfelds ab Mikrofonstart.
4. Bei Textmeldungen nur nach Aufnahmeende kam keine frühe Textantwort an. Bei frühen Textmeldungen ohne sichtbare Vorschau können leere Inhalte oder die Anzeige in Android eine Rolle spielen. Unbekannte Typen werden zusammengefasst.

Nur der letzte Bericht bleibt im Arbeitsspeicher. Er enthält keine Rohdaten, Transkripte oder Zugangsdaten. Die Einstellung selbst bleibt gespeichert. Ausschalten, Abmelden oder Prozessende entfernt den Bericht.

## Diktatkorrektur

Die Korrektur ist standardmäßig aus und unabhängig von der Spracherkennung. Sie nutzt Claude Haiku 4.5 oder ein OpenAI-Modell. Eine Cloud-Spracherkennung überträgt unabhängig von dieser Einstellung Audio.

1. Unter „Konten“ bei Anthropic anmelden, für ein OpenAI-Modell siehe unten. Ohne gültige Anmeldung ist die Korrektur gesperrt.
   Auf der Seite „Korrektur“ „Diktat korrigieren“ einschalten oder auf der Tastatur „Korrektur aus“ antippen und eine Anweisung wählen. Der Zustand bleibt nach dem Neustart erhalten.
2. Unter „Anweisung“ stehen anfangs „Standard“ und „Caveman“. „Standard“ korrigiert Fehler, Füllwörter und Selbstkorrekturen und behält den Wortlaut bei. „Caveman“ kürzt stark. „Neue Anweisung“ legt weitere an, der Stift bearbeitet Name und Text. „Standard“ lässt sich mit „Standardtext“ zurücksetzen, aber nicht löschen, alle anderen sind löschbar. Wer die Korrektur schon vor diesem Update genutzt hat, behält „Caveman“ als Auswahl, einschließlich eines angepassten Textes. Alle Anweisungen gelten für beide Korrekturanbieter.

   Die Korrekturtaste auf der Tastatur zeigt die aktuelle Anweisung oder „Korrektur aus“, bei „Minimal“ ist es der Stift. Antippen öffnet die Auswahl mit „Aus“ und allen Anweisungen.

3. Nach „Stopp“ zeigt die Tastatur den erkannten Text und „Korrigiere mit“ samt Modell, z. B. „Claude Haiku 4.5“. „Original“ fügt sofort den erkannten Text ein, „Abbruch“ verwirft das Diktat. Danach wird eine spätere Antwort verworfen.
4. Der korrigierte Text wird direkt eingefügt. Solange der Cursor direkt hinter dem eingefügten Text steht, ersetzt „Original“ ihn durch den erkannten Text. Sona verfolgt dafür nur die Cursorposition und liest keinen Feldinhalt. Nach einer Cursorbewegung, einem Feldwechsel oder dem nächsten Diktat ist das Original nicht mehr wiederherstellbar.

Nach Stopp gehen der bestätigte Text und die Anweisung an den Anbieter des gewählten Modells. Bei Fehlern oder nach zehn Sekunden wird das Original eingefügt, z. B. mit „Zeitlimit erreicht · Original eingefügt“. Die technische Meldung des Anbieters steht auf der Seite „Diagnose“. Ein nicht mehr verfügbares Modell deaktiviert die Korrektur. Auf der Seite „Diagnose“ stehen die Laufzeit und, soweit gemeldet, die Tokenzahlen. Siehe [Diktatkorrektur](../../docs/DICTATION_CORRECTION.md).

### Korrektur mit OpenAI

Sona meldet sich mit dem öffentlichen Codex-Client an, wie die Codex CLI ([Anmeldung](../../docs/OPENAI_LOGIN.md)). Eine frühere Anmeldung über die Registrierung gilt als abgemeldet; Sona löscht sie lokal, danach einmal neu anmelden.

**Experimentell.** Statt Claude Haiku 4.5 kann ein OpenAI-Modell korrigieren. Sona nutzt dafür dein ChatGPT-Abo, ohne API-Key und ohne API-Abrechnung. Die Korrektur überträgt nur Text, nie Audio. Es korrigiert immer nur der gewählte Anbieter, ohne automatischen Wechsel.

1. Unter „Konten“ bei „OpenAI · ChatGPT-Subscription“ „Im Browser anmelden“ antippen.
2. Die Anmeldeseite öffnet sich im Systembrowser. Nach der Anmeldung leitet der Browser an `http://localhost:1455/auth/callback` zurück (Ausweichport 1457). Diese Adresse beantwortet Sona selbst auf dem Gerät. Damit Android Sona im Hintergrund nicht einfriert, läuft während der Anmeldung ein kurzer Vordergrunddienst mit der Benachrichtigung „Sona wartet auf OpenAI“. Android beendet ihn nach etwa drei Minuten. Der Browser meldet „Sona ist angemeldet“. Danach zu Sona zurückwechseln.
3. Nach der Anmeldung auf der Seite „Korrektur“ „OpenAI-Modell wählen“ antippen. Mit der Auswahl korrigiert dieses Modell. Später öffnet „Ändern“ die Liste wieder, „Abbrechen“ ändert nichts. Die Liste stammt aus deinem Abo. „GPT-6.1 Terra“ ist als „empfohlen“ markiert: Im Vergleich mit der Anweisung „Caveman“ war es fast so schnell wie das schnellste Modell und lieferte die besten Ergebnisse.
4. Dann die Korrektur einschalten. Status, Diagnose und die Rückkehr zum Original funktionieren wie mit Claude Haiku 4.5.

Die Seite „Konten“ zeigt je Konto den Status und die möglichen Funktionen, unabhängig von der aktuellen Auswahl.

Sona sendet die niedrigste Reasoning-Stufe, die das Modell laut Modellliste unterstützt, und `text.verbosity: low`, falls das Modell es kann. Beides speichert Sona mit der Modellwahl. Fehlt das, etwa bei einer Modellwahl aus einem älteren Build, lädt Sona die Modellliste beim ersten Diktat einmal nach (höchstens drei Sekunden). Das Modell einmal neu zu wählen behebt das dauerhaft. Die Seite „Diagnose“ zeigt die Reasoning-Stufe, die Token einschließlich Cache sowie die Zeiten für Modellliste, ersten und letzten Text sowie die Gesamtdauer.

Dieser Rückweg über localhost ist für Android-Apps nicht offiziell dokumentiert. Mehrere veröffentlichte Android-Apps nutzen ihn. Bei Plus teilt sich Sona das Fünf-Stunden-Kontingent mit allen Apps, die das Abo nutzen. Kontolimits zeigt die Korrekturdiagnose an.

Kontokennung und Refresh-Token liegen getrennt vom Anthropic-Zugang in `noBackupFilesDir/openai.v1`, verschlüsselt mit einem eigenen AES-GCM-Schlüssel im Android Keystore. „Abmelden“ widerruft den Zugang bei OpenAI und löscht Schlüssel, Datei und Modellwahl. Zum Wechsel des OpenAI-Kontos zuerst abmelden.

### Spracherkennung mit OpenAI

Experimentell. Unter „Konten“ bei OpenAI anmelden, dann auf der Seite „Spracherkennung“ „OpenAI · ChatGPT-Subscription“ antippen und die Übertragung bestätigen. Ein Korrekturmodell ist dafür nicht nötig. Sona sendet die Aufnahme an `gpt-live-transcribe`, in der Android-Systemsprache. OpenAI hat diesen Zugang für Apps nicht freigegeben, er kann jederzeit entfallen. Laut OpenAI wird die Audioeingabe nicht abgerechnet. Technische Details: [OPENAI_LOGIN.md](../../docs/OPENAI_LOGIN.md#live-transkription-experimentell).

## Spracherkennung mit Anthropic einrichten

1. Unter „Konten“ bei Anthropic „Im Browser anmelden“ wählen, den Hinweis prüfen und bei entsprechender Genehmigung den Browser öffnen. Auf claude.ai anmelden und den angezeigten Code vollständig kopieren. Über die App-Übersicht zu Sona zurückkehren, „Code eingeben“ wählen und mit „Übernehmen“ bestätigen. Das Eingabefeld ist verdeckt, Android-Autofill und das Speichern des Feldinhalts sind deaktiviert. Bei Bedarf zum Eingeben über „Wechsel“ eine vertrauenswürdige Tastatur wählen. Keine Geheimnisse im Chat, in Fehlerberichten oder in Screenshots teilen.
2. Auf der Seite „Spracherkennung“ „Anthropic · Claude-Subscription“ antippen und die Übertragung an den Cloud-Dienst bestätigen. Die Einstellung gilt für die gesamte Tastatur. Der aktive Modus steht über der Vorschau. Die bisherige Mock-Einstellung bleibt beim Update erhalten.
3. „Verbindung ohne Mikrofon prüfen“ auf der Seite „Diagnose“ öffnet eine echte TLS-Verbindung. Der Provider überträgt Authentifizierung, Protokollparameter und eine kurze synthetische Stille. Diese Prüfung öffnet kein Mikrofon und bestätigt nur den Verbindungsaufbau. Sie kann eine Token-Erneuerung auslösen.
4. Zum Diktieren „Start“ drücken. Erst nach „Jetzt sprechen …“ sprechen. Sona überträgt das Mikrofon-Audio mit 16 kHz über WebSocket an Anthropic. Bereits gesendete Audiodaten lassen sich durch „Abbruch“ nicht zurückholen.
5. „Abmelden“ unter „Konten“ entfernt die Anmeldung und den zugehörigen Schlüssel vom Gerät. Die Abmeldung widerruft keine bereits ausgestellten Berechtigungen beim Anbieter. Ein einfacher Wechsel zu Vosk behält den Zugang für eine spätere Auswahl.

### Voraussetzungen und Speicherung

Der private Sprachdienst ist experimentell. [Anthropics Regeln](https://code.claude.com/docs/en/legal-and-compliance) schließen das Anbieten eines Claude.ai-Logins in Drittanbieter-Apps aus. Die experimentelle Anmeldung verwendet die öffentliche Claude-Code-Client-ID aus Sona 0.1.3. Auch wenn der Browser Claude Code nennt, erhält Sona die Tokens. Nur einen ausdrücklich für diese Anwendung und den Voice-Dienst autorisierten Zugang verwenden. Weder ein gewöhnlicher API-Key noch ein Claude-Abo allein genügen. Keine Zugangsdaten anderer Apps oder parallel rotierende Refresh-Tokens übernehmen.

Der Refresh-Token liegt mit AES-256-GCM verschlüsselt in einer privaten Datei außerhalb der Backups. Den Schlüssel erzeugt Android Keystore. Der Access-Token bleibt im Arbeitsspeicher.

Der Rust-Kern tauscht den Code mit PKCE direkt bei Anthropic ein. Der Verifier verbleibt im Arbeitsspeicher. Ein mitgelieferter state muss zur Anmeldung passen. Nach zehn Minuten, Prozessende oder einem Einlöseversuch einen neuen Login starten. Abbruch und abgelehnte Codes lassen den bisherigen Zugang bestehen. Eine erfolgreiche Anmeldung garantiert keinen Zugriff auf Voice.

Die Statuszeit ist die letzte bekannte Ablaufzeit des Access-Tokens. Es gibt keinen Klartext-Ersatzspeicher. Die App fordert keine biometrische Bestätigung an.

Rust erneuert den Zugang bei Bedarf beim Verbindungsaufbau und berücksichtigt den Ablauf sowie einen begrenzten Wiederholungsversuch bei HTTP 401. Während die Tastatur ruht, erfolgt keine geplante Erneuerung. Die App schreibt rotierte Tokens über JNI atomar und prüft das Ergebnis durch Entschlüsselung. Eine Generationsnummer sperrt verspätete Schreibzugriffe nach Abmeldung oder Kontowechsel. Bei Ablehnung oder Verbindungsproblemen wechselt Sona nicht selbsttätig den Anbieter.

## Was Rust übernimmt

`AudioRecord` liefert PCM16, mono, 16 kHz und bis zu 320 Samples pro Block. Eine serielle Arbeitsschleife in Kotlin ruft die JNI-Methoden in `Bridge.kt` auf. Die native Engine hält die Tokio-Runtime und das Modell für die Dauer des Arbeits-Threads. Das gemeinsame Rust-Paket `sona-vosk` nutzt den bestehenden Vertrag von `sona-core`. Rust bildet Teilergebnisse, bestätigt Abschnitte und beendet oder verwirft die Sitzung. Eine überfüllte Warteschlange bricht das Diktat ab. Android prüft zum Schluss den aktiven Auftrag und die Identität der Eingabeverbindung, bevor es den Text einmalig mit `commitText` einfügt.

Der [Anthropic-Provider](../../crates/sona-anthropic/src/stt/transport.rs) fordert `use_conversation_engine=true` und `stt_provider=deepgram-nova3` an. Er sendet `encoding=linear16`, `channels=1`, `sample_rate=16000`, `endpointing_ms=300` und `utterance_end_ms=1000`. Wie der Server diese Werte auswertet, ist nicht geprüft.

Nach erfolgreichem Einfügen hält Sona die Zeiten des letzten Diktats bis zum Prozessende im Arbeitsspeicher. In der Sona-App stehen sie auf der Seite „Diagnose“. „Erste Vorschau“ misst vom Aufnahmestart bis zum ersten empfangenen Zwischenstand. „Stopp bis Text“ misst bis zur Rückkehr von `commitText`. Die erste Modellinitialisierung und das Zeichnen des Textes in der Ziel-App sind nicht enthalten. Bei sehr kurzen Aufnahmen kann der erste Zwischenstand fehlen.

## Abnahme auf echter Hardware

| Versuch | Erwartung |
|---|---|
| Mock und CLI-Demo | Beide liefern genau einmal „Hallo von Sona.“ |
| Anthropic ohne Zugang | Fehlermeldung vor der Aufnahme |
| Cloud-Prüfung mit freigegebenem Zugang | Verbindung ohne Mikrofon, danach echtes Testdiktat |
| OAuth nach Prozessneustart | Anmeldung weiterhin lesbar, lokale Abmeldung entfernt sie |
| Vosk im Flugmodus | Vorschau und Endtext ohne Anmeldung. Erkennungsfehler notieren. |
| Abbruch, dann Neustart | Kein alter Text im neuen Diktat |
| Während der Aufnahme Feld oder Tastatur wechseln | Kein nachträgliches Einfügen, Mikrofon wird freigegeben |
| Keine Freigabe oder Passwortfeld | Start gesperrt |
| Systemsprache wechseln, dann diktieren | App und Tastatur zeigen die neue Sprache, sonst Englisch. Tastatur und Verbindungstest verwenden den neuen Sprachcode |
| Mehrere Diktate | Zeiten für Vorschau und Abschluss vergleichen |
| Korrektur einschalten, App neu starten | Korrektur bleibt aktiv, keine Modellauswahl |
| Mit Korrektur „wir treffen uns äh am dienstag nein am mittwoch um 14 uhr“ diktieren | Mittwoch, 14 Uhr bleibt erhalten. Nur eine Einfügung |
| Während „Korrigiere …“ „Original“ oder „Abbruch“ wählen | Original sofort eingefügt beziehungsweise nichts eingefügt, keine spätere Einfügung |
| Nach der Korrektur „Original“ wählen | Korrigierter Text durch das Original ersetzt |
| Korrektur im Flugmodus mit Vosk | Meldung „Verbindung fehlgeschlagen · Original eingefügt“ |

Die JVM-Tests prüfen AES-GCM mit einem Testschlüssel, den JNI-Rückruf, das Ablehnen von Schreibfehlern und die lokale Abmeldung. Der Android Keystore erfordert einen separaten Gerätetest. Die JNI-Prüfung auf Linux ersetzt ihn nicht. Das kleine Sprachmodell kann Erkennungsfehler machen. Der JVM-Test prüft den JNI-Ablauf der Korrektur mit einem deterministischen Test-Korrektor. Der Gerätetest der Korrektur und ihre Live-Prüfung bei Claude stehen aus.

## APK aus dem Quellcode bauen

Unter Linux x86-64 werden Rust 1.100, ein JDK 21, das Android SDK mit Plattform 35 und Build Tools 35.0.0, NDK r27d, Bash, curl, sha256sum, zip und unzip benötigt. Im Workspace-Stamm ausführen. ANDROID_HOME muss auf das SDK verweisen.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.3.13750724"
bash apps/android/build.sh
bash apps/android/smoke.sh
```

Der Build lädt die in `artifacts.sha256` festgelegten Komponenten einschließlich Kotlin, D8, Vosk 0.3.75 und `vosk-model-small-de-0.15` herunter. Er prüft ihre Hashes, baut die beiden Rust-Bibliotheken und erzeugt `target/apk/Sona-v0.2.0.apk`. Die Android-Integration verwendet direkt die SDK-Werkzeuge ohne Gradle. Die Testsignatur wird lokal im Cache unter `target/android-cache` erstellt. Sie ist nur für Testinstallationen gedacht. Ein Neubau mit einem anderen Schlüssel erfordert vor der Installation das Entfernen der vorherigen Testversion. Dabei gehen die App-Einstellungen verloren.

Der JNI-Test läuft mit der lokalen JVM und dem Mock. Für den optionalen Sprachtest den absoluten Dateipfad zur passenden Host-Bibliothek in `SONA_VOSK_LIBRARY` setzen und `bash apps/android/smoke.sh /pfad/zum/entpackten/modell /pfad/test.pcm` ausführen. Nur synthetische oder nicht vertrauliche Testdaten verwenden, denn dieser Test gibt den erkannten Text im Terminal aus.

Lizenzhinweise stehen in NOTICE.txt und LICENSE.txt. Das Modell enthält zusätzlich die ursprünglichen Dateien README und COPYING.
