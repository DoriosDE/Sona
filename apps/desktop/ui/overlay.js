const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
const root = document.documentElement;
let still = reducedMotion.matches;

/** A short, quiet tone. The microphone may already be open. */
function tone(pitch) {
  const audio = new AudioContext();
  const [sound, volume] = [audio.createOscillator(), audio.createGain()];
  const end = audio.currentTime + 0.12;
  sound.frequency.value = pitch;
  volume.gain.setValueAtTime(0.06, audio.currentTime);
  volume.gain.linearRampToValueAtTime(0, end);
  sound.connect(volume).connect(audio.destination);
  sound.onended = () => audio.close();
  sound.start();
  sound.stop(end);
}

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
  if (first || !text || shift <= 0 || still) return;
  line.animate([{ transform: `translateX(${shift}px)` }, { transform: 'none' }], { duration: 250, easing: 'ease-out' });
}

const bars = document.getElementById('bars');
for (let i = 0; i < 5; i++) bars.append(document.createElement('b'));

// Short gaps between words keep the bars, a pause brings the dot back.
const PAUSE_BARS = 8;
const badge = document.getElementById('badge');
let quiet = PAUSE_BARS;
let filled = 0;

window.__TAURI__.event.listen('level', ({ payload }) => {
  quiet = payload.voice ? 0 : quiet + 1;
  badge.classList.toggle('voice', quiet < PAUSE_BARS);
  const bar = bars.firstElementChild;
  bar.style.height = `${3 + payload.level * 15}px`;
  bars.append(bar);
  filled += (payload.level - filled) * 0.3;
  bars.style.setProperty('--level', `${filled * 100}%`);
});

window.__TAURI__.event.listen('overlay', ({ payload }) => {
  const { state, text, general } = payload;
  const pill = document.getElementById('pill');
  still = general.still || reducedMotion.matches;
  root.classList.toggle('still', still);
  root.dataset.position = general.position;
  // The preview repeats the state while recording.
  if (general.sounds && state !== pill.dataset.state) {
    if (state === 'recording') tone(660);
    if (state === 'finishing') tone(440);
  }
  pill.dataset.state = state;
  let message = t(`overlay.${state}`);
  if (state === 'error') message = known(`error.${text}`) ?? message;
  if (state === 'original') message = `${known(`error.${text}`) ?? t('overlay.correction-failed')} · ${message}`;
  if (state === 'clipboard' && text) message = t('overlay.clipboard-original');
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
