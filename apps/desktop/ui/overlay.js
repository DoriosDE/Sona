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
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');

function setPreview(text) {
  const line = document.getElementById('preview');
  if (line.textContent === text) return;
  const first = !line.textContent;
  // Measured while a glide may still run, so the next one continues from the visible position.
  const from = line.getBoundingClientRect().left;
  line.getAnimations().forEach((glide) => glide.cancel());
  line.textContent = text;
  const shift = from - line.getBoundingClientRect().left;
  if (first || !text || shift <= 0 || reducedMotion.matches) return;
  line.animate([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 250, easing: 'ease-out' });
}

window.__TAURI__.event.listen('overlay', ({ payload }) => {
  document.getElementById('pill').dataset.state = payload.state;
  const failed = payload.state === 'error';
  document.getElementById('msg').textContent = (failed && ERROR[payload.text]) || LABEL[payload.state];
  setPreview(failed ? '' : payload.text);
});
