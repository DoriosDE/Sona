# Architektur

## Gemeinsamer Rust-Kern

`crates/sona-core` definiert Sitzungen und die Provider-Schnittstelle. `sona-mock`, `sona-vosk` und `sona-anthropic` liefern Testdaten, lokale Spracherkennung und experimentelle Cloud-Transkription. `sona-cli` dient als Testwerkzeug. Der gemeinsame Audiopfad verarbeitet einkanaliges PCM mit 16 Bit und 16 kHz.

## Android

Die Aufnahme läuft von `android/src/Keyboard.kt` über `Bridge.kt` und `crates/sona-ime` zum Rust-Kern. Android zeigt die laufende Vorschau und übernimmt nach dem Stopp den bestätigten Text.


- **Rust** verarbeitet die Audioblöcke, steuert die Sitzung und die Provider, verwaltet Zwischenstände und entscheidet bei Stopp, Fehler oder Abbruch, ob ein Ergebnis zur Ausgabe freigegeben wird.
- **Android und Kotlin** stellen die Tastatur über `InputMethodService` bereit, holen die Mikrofonberechtigung ein, erfassen Audio mit `AudioRecord` und zeigen die Vorschau an. Vor dem Einfügen prüft Android, ob das ursprüngliche Eingabefeld noch aktiv ist. Die Tastatur ermöglicht die Rückkehr zur vorherigen Eingabemethode.
- **JNI** überträgt Audioblöcke und Bedienereignisse an Rust sowie Status und Text zurück an Android. Die Sitzungslogik bleibt an einer Stelle in Rust.

## Diktatkorrektur und Desktop

Seit v0.2.0 ruft die Tastatur nach erfolgreichem Abschluss der Transkription optional die [Diktatkorrektur](DICTATION_CORRECTION.md) auf. Der Rust-Kern definiert den Vertrag `Corrector`. Die Android-App behält das Original und prüft das Eingabefeld vor dem Einfügen. Ab v0.3.0 soll eine Desktop-Oberfläche mit Rust und Tauri 2 den Kern wiederverwenden. Mikrofonzugriff, Bedienung und Texteingabe bleiben plattformspezifisch. Der Desktop-Pfad `apps/desktop/` ist ein Vorschlag.
