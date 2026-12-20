# Architektur

## Bestätigte Entscheidung
Desktop-Gerüst: Rust mit Tauri 2.

## Beobachtetes Verhalten des Android-PoC
Audioeingabe → Transkription → laufende Textvorschau → finaler Text nach Stop.

## Vorgeschlagene Zielstruktur
- `apps/android/`: Android-PoC
- `apps/desktop/`: Tauri-2-Anwendung
- `crates/sona-core/`: gemeinsame Rust-Logik, sofern sinnvoll

Provider-Schnittstellen, Audioformate und Plattformintegration sind noch zu spezifizieren.
