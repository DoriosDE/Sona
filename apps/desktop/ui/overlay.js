const LABEL = {
  connecting: 'Verbinde …', recording: 'Aufnahme läuft', finishing: 'Fertigstellen …',
  inserted: 'Eingefügt', clipboard: 'In Zwischenablage · Strg + V', error: 'Diktat fehlgeschlagen',
};
window.__TAURI__.event.listen('overlay', ({ payload }) => {
  document.getElementById('pill').dataset.state = payload.state;
  document.getElementById('msg').textContent = LABEL[payload.state];
  document.getElementById('preview').textContent = payload.text;
});
