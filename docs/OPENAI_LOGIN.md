# ChatGPT-Anmeldung in Sona

Sona meldet sich über den Browser mit dem öffentlichen Codex-Client bei ChatGPT an und nutzt das Kontingent des ChatGPT-Abos. Es gibt keine Registrierung, kein Client-Secret, keinen API-Key und keine API-Abrechnung. Code: `crates/sona-openai` (`oauth.rs`, `loopback.rs`, `id_token.rs`, `correction/`).

## Feste Werte

| Name | Wert |
|---|---|
| Client-ID | `app_EMoamEEZ73f0CkXaXp7hrann` (öffentlicher Codex-Client) |
| Issuer | `https://auth.openai.com` |
| Callback-Port | `1455`, Ausweichport `1457` |
| Bind-Versuche / Pause | 10 Versuche, je 200 ms |
| Codex-Basis-URL | `https://chatgpt.com/backend-api/codex` |
| `originator` | `sona` |
| `User-Agent` | `sona/<Paketversion>` |
| `client_version` für `/models` | `0.179.0` (Codex CLI, Stand 17.12.2026) |

## Anmeldung (Authorization Code + PKCE, Loopback)

1. **PKCE erzeugen**
   - `verifier`: 43 Zufallsbytes, jedes per `byte % 66` auf `A–Z a–z 0–9 - . _ ~` abgebildet.
   - `challenge`: `base64url(SHA-256(verifier))` ohne Padding.
2. **`state`**: 32 Zufallsbytes, base64url.
3. **Loopback-Server starten** (lauscht auf `127.0.0.1`):
   1. Bind auf Port 1455.
   2. Port belegt: `GET http://localhost:1455/cancel` (Timeout 2 s, Ergebnis egal), um eine dort noch laufende Anmeldung zu beenden. Danach 200 ms warten und bis zu 9 weitere Versuche auf 1455 im 200-ms-Takt.
   3. Weiterhin belegt: bis zu 10 Versuche auf 1457.
   4. Beide belegt: Fehler „OpenAI browser login needs local port 1455 or 1457, but both are already in use. Stop the processes using those ports, then try again.“
   - Andere Bind-Fehler brechen sofort ab.
4. **`redirect_uri`** = `http://localhost:<port>/auth/callback` (wörtlich `localhost`).
5. **Browser öffnen** mit
   ```
   https://auth.openai.com/oauth/authorize?
     response_type=code
     &client_id=app_EMoamEEZ73f0CkXaXp7hrann
     &redirect_uri=http://localhost:<port>/auth/callback
     &scope=openid profile email offline_access
     &code_challenge=<challenge>
     &code_challenge_method=S256
     &id_token_add_organizations=true
     &codex_cli_simplified_flow=true
     &state=<state>
     &originator=sona
   ```
   Parameter in dieser Reihenfolge, form-kodiert (Leerzeichen als `+`).
6. **Callback auswerten** (jede Anfrage an den Server):
   - Pfad ≠ `/auth/callback` → `404 Not found`, die Anmeldung läuft weiter.
   - `error_description` oder `error` gesetzt → die Anmeldung schlägt mit diesem Text fehl, `400` mit Fehlerseite.
   - `code` fehlt → „Missing authorization code“; `state` weicht ab → „Invalid OAuth state“; jeweils `400` mit Fehlerseite.
   - Sonst `200` mit Erfolgsseite, `code` wird übernommen.
   - Bei wiederholten Parametern zählt der erste Wert.
7. **Token-Tausch**: `POST https://auth.openai.com/oauth/token`, `application/x-www-form-urlencoded`:
   ```
   grant_type=authorization_code
   code=<code>
   redirect_uri=http://localhost:<port>/auth/callback
   client_id=app_EMoamEEZ73f0CkXaXp7hrann
   code_verifier=<verifier>
   ```
   Jeder `2xx`-Status gilt als Erfolg. Erwartete Antwort: `access_token`, `refresh_token`, optional `id_token` und `expires_in`. Bei einem Fehler nennt die Diagnose Status, `error` und `error_description`.
8. **Speichern**: Refresh-Token und Konto-ID gehen an den `RefreshStore` (CLI: Schlüsselspeicher des Betriebssystems).

Die CLI wartet bis zu fünf Minuten auf den Browser, Strg+C bricht ab.

## Konto-ID

Erster Treffer aus `id_token`, sonst aus `access_token`. Die Payload (2. JWT-Teil, base64url) wird **ohne Signaturprüfung** dekodiert, denn das Token kommt direkt vom Token-Endpunkt. Reihenfolge:

1. `chatgpt_account_id`
2. `["https://api.openai.com/auth"].chatgpt_account_id`
3. `organizations[0].id`

Die Konto-ID ist optional. Ohne sie fehlt nur der Header `chatgpt-account-id`.

## Erneuerung

`POST https://auth.openai.com/oauth/token`, form-urlencoded, ohne `scope`:
```
grant_type=refresh_token
refresh_token=<refresh>
client_id=app_EMoamEEZ73f0CkXaXp7hrann
```
- Ablaufzeit = jetzt + `expires_in` Sekunden, Standard 3600.
- Ein neues Refresh-Token ersetzt das alte und wird sofort gespeichert.
- Liefern die neuen Tokens keine Konto-ID, bleibt die alte. Eine andere Konto-ID wird mitgespeichert.
- Erneuerungen laufen nacheinander, weil OpenAI das Refresh-Token bei jeder Erneuerung wechselt.

## Abmelden

`logout` widerruft das Refresh-Token bei OpenAI und löscht den lokalen Zugang in jedem Fall. Ein leeres `200` gilt als Erfolg, vorübergehende Fehler werden wiederholt.

## Nutzung des Tokens

Gilt für Tokens aus dieser Anmeldung:

- Basis-URL `https://chatgpt.com/backend-api/codex`.
- Header bei jeder Anfrage: `originator: sona`, `x-codex-beta-features: remote_compaction_v2`, `chatgpt-account-id: <Konto-ID>` (falls vorhanden).
- `session-id` nur bei Modellanfragen (`/responses`): eine Zufalls-ID je `OpenAiClient`, nach ihr verteilt ChatGPT den Prompt-Cache.
- Request-Body von `/responses` zstd-komprimiert (`Content-Encoding: zstd`).
- `max_output_tokens` und andere Felder, die das Backend ablehnt, werden nicht gesendet.
- `/models?client_version=0.179.0`: Das Backend listet nur Modelle, die diese Codex-CLI-Version unterstützt. Mit Sonas eigener Version kommt eine leere Liste.
- Angeboten werden nur `gpt-<major>[.<minor>]`-Modelle mit Version über 5.5, außer `gpt-5.6`.
- Sona zeigt nur Einträge mit `visibility: "list"`. Ausgeblendete Modelle (`hide`) nimmt das Backend zwar an, sie werden aber nicht angeboten.
- `reasoning: {"effort": …}` mit der niedrigsten Stufe aus `supported_reasoning_levels` des Modells, `text: {"verbosity": "low"}` nur bei `support_verbosity: true`. Fehlen die Angaben, sendet Sona keines der Felder, dann gilt der Standard des Servers.
- Diese Werte speichert die App zusammen mit der Modellwahl. Fehlen sie, lädt Sona die Modellliste vor der ersten Korrektur einer Sitzung einmal nach (höchstens drei Sekunden).
- Ein HTTP-Client je `OpenAiClient` für Modellliste und Korrektur. Nach `response.completed` liest Sona den Stream im Hintergrund zu Ende (höchstens fünf Sekunden), damit die Verbindung für die nächste Korrektur offen bleibt.

## Live-Transkription (experimentell)

Cargo-Feature `stt`, eingebunden in `sona-cli` und in der Android-Tastatur. Dort läuft sie nur nach ausdrücklicher Auswahl von „OpenAI“.

- WebSocket `wss://api.openai.com/v1/realtime?intent=transcription` mit `Authorization`, `chatgpt-account-id` (falls vorhanden) und `User-Agent: sona/<Version>`.
- Ein ungültiges Token lehnt der Server erst nach dem Verbindungsaufbau mit einem `error`-Ereignis ab (`invalid_jwt`, `invalid_api_key`). Sona erneuert es dann einmal, bevor Audio gesendet wird.
- Festes Modell `gpt-live-transcribe`, PCM16 mit 24 kHz. Sona rechnet die 16-kHz-Aufnahme um.
- Das Modell unterstützt keine Sprechpausenerkennung. Sona schließt die Aufnahme beim Stopp mit `input_audio_buffer.commit` ab.
- Endtext ist nur, was der Server mit `completed` bestätigt. Nach einem Verbindungsabbruch wird Audio nicht erneut gesendet.
- Kein Wechsel auf einen API-Key oder ein anderes Modell.

Am 22.12.2026 mit einem ChatGPT-Konto und einer synthetischen deutschen Aufnahme von neun Sekunden geprüft: erster Text 0,4 bis 0,6 s nach Bereitschaft, Endtext 0,5 bis 0,8 s nach dem Stopp. Der Verbindungsaufbau dauerte 1,3 bis 1,5 s. Ein Diktat von 61 Sekunden mit Pausen kam vollständig an.

OpenAI schließt Audio und Transkription beim [Abo-Zugang für Apps](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) aus. Der Zugang kann jederzeit entfallen. Laut OpenAI wird die Audioeingabe nicht abgerechnet (Stand 22.12.2026).

## Bekannte Grenzen

- Die Anmeldung per Gerätecode wird nicht unterstützt.
- Korrekturen laufen über HTTP mit Streaming, nicht über WebSocket.
- `client_version` muss von Hand nachgezogen werden, wenn neue Modelle nur für neuere Codex-Versionen freigegeben werden.
- Anmeldungen einer älteren Sona-Version (dynamische Registrierung) gelten als abgemeldet.
