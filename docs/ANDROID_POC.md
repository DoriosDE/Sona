# Android-Proof-of-Concept

Im Praxistest aktualisierten Vosk und Anthropic die Vorschau wortweise. Nach dem Stopp erschien der gesamte Text im Editierfeld. Die genaue Build-Zuordnung dieser Beobachtungen ist offen.

## Quellstand v0.1.11

- [Tastatur](../android/src/Keyboard.kt) und [Verbindungstest](../android/src/Providers.kt) übergeben die [primäre Systemsprache](../android/src/Setup.kt). Der Rust-Provider verwendet bei unbekanntem Sprachcode `en`.
- Der [Anthropic-Provider](../crates/sona-anthropic/src/lib.rs) fordert `use_conversation_engine=true` und `stt_provider=deepgram-nova3` an. Er sendet `encoding=linear16`, `channels=1`, `sample_rate=16000`, `endpointing_ms=300` und `utterance_end_ms=1000`. Die serverseitige Wirkung ist noch zu prüfen.
- Der optionale Diagnosebericht enthält die Sprache und die Zeit bis zur ersten sichtbaren Vorschau. Die Cloud-Vorschau verwendet Servertexte.

## Prüfkriterien



1. Die Android-Tastatur und die Desktop-CLI verwenden dieselben Rust-Crates. Mit identischen Testdaten und dem Mock-Provider liefern sie denselben bestätigten Text.
2. Auf einem Android-Gerät lässt sich ein Diktat in einem echten Eingabefeld starten, als laufende Vorschau verfolgen und stoppen. Der bestätigte Text wird genau einmal eingefügt.
3. Bei Abbruch, Feldwechsel oder Tastaturwechsel endet die Aufnahme. Verspätete Ergebnisse gelangen in kein anderes Eingabefeld. Eine neue Sitzung kann sofort starten.
4. Der Wechsel vom Mock zu echter Spracherkennung erfordert keine zweite Implementierung der Diktierlogik in Kotlin. Auf dem Gerät werden die Zeiten bis zur ersten Vorschau und vom Stopp bis zum fertigen Text gemessen.


Für v0.1.11 sind insbesondere Sprachwechsel, Android Keystore und Live-Verbindung mit autorisiertem Anthropic-Zugang offen. Siehe [Build und Gerätetest](../android/README.md).
