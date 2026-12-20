# Architekturentscheidungen

## ADR-001 – Desktop mit Rust und Tauri 2

Beschlossen für v0.3.0. Die Desktop-Anwendung soll denselben Rust-Kern wie die Android-Tastatur verwenden.

## ADR-002 – Sprache für Android

Seit v0.1.11 verwenden Tastatur und Verbindungstest die primäre Android-Systemsprache. Unbekannte Sprachcodes führen zu `en`. Eine automatische Erkennung durch den Server wird damit nicht vorausgesetzt.

## ADR-003 – Native Live-Vorschau

Seit v0.1.10 verwendet der Anthropic-Modus Servertexte ohne lokale Vosk-Zwischenstufe. [Diagnose und offene Prüfungen](ANDROID_POC.md).

## ADR-004 – Diktatkorrektur zuerst auf Android

Die [Roadmap](../ROADMAP.md) sieht die Integration in v0.2.0 und die Optimierung unter Android in v0.2.x vor. Die gemeinsame Rust-Implementierung unterstützt lokale Regeln und Claude. [Ablauf und Tests](DICTATION_CORRECTION.md).

## ADR-005 – Getrennte Providerwahl

Die Korrektur erhält nur den Endtext und verwendet für Claude die vorhandene OAuth-Sitzung. Es gibt keinen API-Key-Fallback. OpenAI Codex folgt als zweiter KI-Provider in v0.2.1.
