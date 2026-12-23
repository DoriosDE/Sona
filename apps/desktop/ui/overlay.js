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

// Room noise stays below this level. Short gaps between words keep the bars, a pause brings the dot back.
const VOICE = 0.15;
const PAUSE_BARS = 8;
const badge = document.getElementById('badge');
let quiet = PAUSE_BARS;

window.__TAURI__.event.listen('level', ({ payload }) => {
  quiet = payload > VOICE ? 0 : quiet + 1;
  badge.classList.toggle('voice', quiet < PAUSE_BARS);
  const bar = bars.firstElementChild;
  bar.style.height = `${3 + payload * 15}px`;
  bars.append(bar);
});

window.__TAURI__.event.listen('overlay', ({ payload }) => {
  document.getElementById('pill').dataset.state = payload.state;
  const failed = payload.state === 'error';
  document.getElementById('msg').textContent = (failed && ERROR[payload.text]) || LABEL[payload.state];
  setPreview(failed ? '' : payload.text);
  if (payload.state !== 'recording') {
    quiet = PAUSE_BARS;
    badge.classList.remove('voice');
  }
});
