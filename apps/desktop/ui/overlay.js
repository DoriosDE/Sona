const LABEL = {
  connecting: 'Verbinde …', recording: 'Aufnahme läuft', finishing: 'Fertigstellen …', correcting: 'Korrigiere mit',
  inserted: 'Eingefügt', clipboard: 'In Zwischenablage · Strg + V', error: 'Diktat fehlgeschlagen',
  original: 'Original eingefügt',
};
const ERROR = {
  'no-speech': 'Nichts erkannt', login: 'Anmeldung fehlt', quota: 'Kontingent erschöpft',
  busy: 'Konto in Benutzung', storage: 'Schlüsselbund gesperrt',
  network: 'Keine Verbindung', provider: 'Anbieter unbekannt', hotkey: 'Kürzel ungültig', model: 'Sprachmodell fehlt',
  timeout: 'Zeitlimit erreicht', correction: 'Korrektur unbekannt', 'correction-model': 'Modell nicht verfügbar',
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
  // Only new or changed words are replaced, so that just these fade in.
  const words = text ? text.split(/\s+/).map((word, i) => (i ? ` ${word}` : word)) : [];
  const shown = [...line.children];
  let same = 0;
  while (same < words.length && shown[same]?.textContent === words[same]) same++;
  shown.slice(same).forEach((word) => word.remove());
  for (const word of words.slice(same)) line.append(Object.assign(document.createElement('span'), { textContent: word }));
  line.parentElement.classList.toggle('full', line.offsetWidth > 308);
  const shift = from - line.getBoundingClientRect().left;
  if (first || !text || shift <= 0 || reducedMotion.matches) return;
  line.animate([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 250, easing: 'ease-out' });
}

const bars = document.getElementById('bars');
for (let i = 0; i < 5; i++) bars.append(document.createElement('b'));

// Short gaps between words keep the bars, a pause brings the dot back.
const PAUSE_BARS = 8;
const badge = document.getElementById('badge');
let quiet = PAUSE_BARS;

window.__TAURI__.event.listen('level', ({ payload }) => {
  quiet = payload.voice ? 0 : quiet + 1;
  badge.classList.toggle('voice', quiet < PAUSE_BARS);
  const bar = bars.firstElementChild;
  bar.style.height = `${3 + payload.level * 15}px`;
  bars.append(bar);
});

window.__TAURI__.event.listen('overlay', ({ payload }) => {
  document.getElementById('pill').dataset.state = payload.state;
  const { state, text } = payload;
  let message = LABEL[state];
  if (state === 'error') message = ERROR[text] ?? message;
  if (state === 'original') message += ` · ${ERROR[text] ?? 'Korrektur fehlgeschlagen'}`;
  if (state === 'clipboard' && text) message = 'Original in Zwischenablage · Strg + V';
  if (state === 'correcting') {
    message += ` ${text}`;
    document.getElementById('model').textContent = `${text} …`;
  }
  document.getElementById('msg').textContent = message;
  // In the other states the text is a name or a reason, not dictated words.
  setPreview(['error', 'original', 'correcting', 'clipboard'].includes(state) ? '' : text);
  if (payload.state !== 'recording') {
    quiet = PAUSE_BARS;
    badge.classList.remove('voice');
  }
});

for (const id of ['original', 'cancel']) {
  document.getElementById(id).addEventListener('click', () => window.__TAURI__.core.invoke('choose', { original: id === 'original' }));
}
