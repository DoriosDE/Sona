const LABEL = {
  connecting: 'Verbinde …', recording: 'Aufnahme läuft', finishing: 'Fertigstellen …',
  inserted: 'Eingefügt', clipboard: 'In Zwischenablage · Strg + V', error: 'Diktat fehlgeschlagen',
};
const ERROR = {
  'no-speech': 'Nichts erkannt', login: 'Anmeldung fehlt', quota: 'Kontingent erschöpft',
  busy: 'Konto in Benutzung', storage: 'Schlüsselbund gesperrt',
  network: 'Keine Verbindung', provider: 'Anbieter unbekannt', model: 'Sprachmodell fehlt',
  library: 'Vosk fehlt', microphone: 'Mikrofon gestört',
  'microphone-denied': 'Mikrofon gesperrt', 'microphone-missing': 'Kein Mikrofon',
};
window.__TAURI__.event.listen('overlay', ({ payload }) => {
  document.getElementById('pill').dataset.state = payload.state;
  const failed = payload.state === 'error';
  document.getElementById('msg').textContent = (failed && ERROR[payload.text]) || LABEL[payload.state];
  document.getElementById('preview').textContent = failed ? '' : payload.text;
});
