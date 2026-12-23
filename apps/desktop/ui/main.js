const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
// The wording follows the Android app (AccountActions.kt, Setup.kt).
const ACCOUNTS = {
  openai: {
    name: 'OpenAI', plan: 'ChatGPT', cancel: 'Anmeldung abbrechen',
    about: 'Sona nutzt dein ChatGPT-Abo für die Textkorrektur und, wenn du sie auswählst, für die Spracherkennung, ohne API-Key. Die Anmeldung öffnet sich im Browser. Danach leitet der Browser an Sona auf diesem Gerät zurück (localhost). Sona meldet sich dabei wie die Codex CLI an. Dieser Weg ist für Desktop-Apps nicht offiziell dokumentiert. Bei Plus teilt sich Sona das Fünf-Stunden-Kontingent mit anderen Apps, die das Abo nutzen.',
    waiting: 'Im Browser mit ChatGPT anmelden. Sona wartet bis zu fünf Minuten.',
    leaving: 'Sona widerruft den Zugang bei OpenAI und löscht ihn samt Modellwahl auf diesem Gerät.',
    failed: {
      refused: 'Nicht angemeldet oder Zugang abgelehnt. Bitte bei OpenAI anmelden.',
      forbidden: 'OpenAI erlaubt Sona die Nutzung des Abos nicht. Es wurde nichts gespeichert.',
      timeout: 'Keine Antwort innerhalb der Wartezeit.',
      quota: 'Kontingent des Abos aufgebraucht. Später erneut versuchen.',
      port: 'Die Anmeldung kann den Browser nicht erreichen. Läuft gerade eine andere Anmeldung bei OpenAI?',
      other: 'Anmeldung oder Schlüsselspeicher prüfen.',
    },
  },
  anthropic: {
    name: 'Anthropic', plan: 'Claude', cancel: 'Abbrechen',
    about: 'Dieser experimentelle Login nutzt die öffentliche Client-ID von Claude Code. Auch wenn im Browser Claude Code steht, erhält Sona die Tokens und ersetzt bei Erfolg den bisherigen Zugang. Anthropic schließt diesen Login für Drittanbieter-Apps aus. Nur mit ausdrücklicher Genehmigung verwenden.',
    waiting: 'Bei Claude anmelden, den vollständigen Code kopieren und hier eingeben.',
    leaving: 'Sona löscht den Zugang auf diesem Gerät. Bei Anthropic wird nichts widerrufen.',
    failed: {
      refused: 'Code ungültig oder abgelehnt. Bitte erneut bei Anthropic anmelden.',
      forbidden: 'Code ungültig oder abgelehnt. Bitte erneut bei Anthropic anmelden.',
      timeout: 'Zeit für die Anmeldung überschritten. Bitte erneut im Browser anmelden.',
      quota: 'Limit erreicht. Später erneut versuchen.',
      other: 'Zugang oder Schlüsselspeicher prüfen.',
    },
  },
};
const FEATURES = ['Spracherkennung', 'Korrektur'];
const SIGNED_OUT = {
  revoked: 'Von OpenAI abgemeldet. Zugang widerrufen und gelöscht.',
  unconfirmed: 'Lokal abgemeldet. OpenAI hat den Widerruf nicht bestätigt. Sona lässt sich auch in den ChatGPT-Einstellungen trennen.',
  local: 'Lokal abgemeldet.',
};
const SPEECH = { vosk: 'Vosk · offline', openai: 'OpenAI · Cloud', anthropic: 'Anthropic · Cloud', mock: 'Mock · Testtext' };
const STATE = { in: 'Angemeldet', out: 'Nicht angemeldet', expired: 'Anmeldung abgelaufen' };
const FAILED = {
  cancelled: 'Anmeldung abgebrochen.', browser: 'Browser konnte nicht geöffnet werden.', network: 'Verbindung fehlgeschlagen.',
  dictating: 'Das geht nicht während eines Diktats.', waiting: 'Es läuft schon eine Anmeldung.',
};
let view;
let asked = 0;
const cards = {};

const reason = (name, code) => FAILED[code] ?? ACCOUNTS[name].failed[code] ?? ACCOUNTS[name].failed.other;
const missing = (account) => ['out', 'expired'].includes(view[account]);

function ask(question, details, yes) {
  $('question').textContent = question;
  $('details').textContent = details;
  $('yes').textContent = yes;
  $('dialog').returnValue = 'no';
  $('dialog').showModal();
  return new Promise((done) => {
    $('dialog').addEventListener('close', () => done($('dialog').returnValue === 'yes'), { once: true });
  });
}

function show(page) {
  for (const button of document.querySelectorAll('[data-page]')) {
    const on = button.dataset.page === page;
    if (on) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
    $(button.dataset.page).hidden = !on;
  }
}

function privacy() {
  const speech = ACCOUNTS[view.speech];
  const corrector = ACCOUNTS[view.corrector];
  if (speech) return `Audio geht live an ${speech.name}.${corrector ? ` Der erkannte Text geht zusätzlich zur Korrektur an ${corrector.name}.` : ''}`;
  if (corrector) return `Der erkannte Text geht zur Korrektur an ${corrector.name}. Audio bleibt auf diesem Gerät.`;
  return 'Alles bleibt auf diesem Gerät.';
}

function renderStart() {
  const loading = view.problem === 'loading';
  const needed = [...new Set([view.speech, view.corrector])].filter((name) => ACCOUNTS[name] && missing(name));
  const problem = view.problem || view.correction_problem || needed.length;
  const ready = needed.includes(view.speech) ? 'Nicht bereit' : 'Bereit';
  $('status').className = `status ${view.active ? 'busy' : problem ? 'problem' : ''}`;
  $('state').textContent = view.active ? 'Diktat läuft' : view.problem ? ERROR[view.problem] ?? 'Nicht bereit' : ready;
  const correction = view.model ?? (view.correction_problem ? ERROR[view.correction_problem] : 'aus');
  $('using').textContent = view.speech ? `${SPEECH[view.speech]} · Korrektur: ${correction}` : '';
  $('notice').hidden = loading || !needed.length;
  $('reason').textContent = needed.map((name) => `${ACCOUNTS[name].name}: ${view[name] === 'out' ? 'Anmeldung fehlt' : STATE.expired}.`).join(' ');
  $('hotkey').textContent = view.hotkey;
  $('privacy').textContent = view.speech ? privacy() : '';
  $('last').textContent = view.last || 'Noch kein Diktat.';
  $('discard').hidden = !view.last;
}

function renderAccount(name) {
  const { card, find, busy } = cards[name];
  const state = view[name];
  const waiting = view.waiting === name;
  const code = waiting && name === 'anthropic';
  find('state').textContent = waiting ? 'Wartet auf Anmeldung …' : STATE[state] ?? ERROR[state] ?? 'Nicht bereit';
  find('state').classList.toggle('warn', !waiting && !['in', 'out'].includes(state));
  const act = find('act');
  act.textContent = waiting ? ACCOUNTS[name].cancel : { in: 'Abmelden', out: 'Im Browser anmelden' }[state] ?? 'Neu anmelden';
  act.classList.toggle('primary', !waiting && state !== 'in');
  act.disabled = !waiting && (busy || !!view.waiting || view.active);
  const form = find('form');
  const opened = form.hidden && code;
  form.hidden = !code;
  form.querySelector('button').disabled = busy;
  if (!code) find('code').value = '';
  if (opened) find('code').focus();
  card.setAttribute('aria-busy', busy);
}

function render() {
  $('version').textContent = `Version ${view.version}`;
  renderStart();
  Object.keys(ACCOUNTS).forEach(renderAccount);
}

async function refresh() {
  const mine = ++asked;
  const next = await invoke('view');
  // A slower answer must not replace a newer one.
  if (mine !== asked) return;
  view = next;
  render();
}

async function signIn(name) {
  const { name: title, about, waiting } = ACCOUNTS[name];
  const again = view[name] !== 'out';
  if (!await ask(`Bei ${title} ${again ? 'neu ' : ''}anmelden?`, about, 'Browser öffnen')) return;
  cards[name].find('note').textContent = waiting;
  await invoke('sign_in', { service: name });
  cards[name].find('note').textContent = '';
}

async function signOut(name) {
  const { name: title, leaving } = ACCOUNTS[name];
  const effects = [];
  if (view.speech === name) effects.push('Die Spracherkennung wechselt zu Vosk.');
  if (view.corrector === name) effects.push('Die Korrektur wird ausgeschaltet.');
  if (!await ask(`Von ${title} abmelden?`, [...effects, leaving].join('\n\n'), 'Abmelden')) return;
  cards[name].busy = true;
  cards[name].find('note').textContent = 'Bitte warten …';
  render();
  cards[name].find('note').textContent = SIGNED_OUT[await invoke('sign_out', { service: name })];
}

async function act(name) {
  const card = cards[name];
  if (view.waiting === name) return invoke('cancel_sign_in');
  card.find('note').textContent = '';
  try {
    await (view[name] === 'in' ? signOut(name) : signIn(name));
  } catch (code) {
    card.find('note').textContent = reason(name, code);
  }
  card.busy = false;
  await refresh();
}

for (const [name, { name: title, plan }] of Object.entries(ACCOUNTS)) {
  const card = $('card').content.firstElementChild.cloneNode(true);
  const find = (part) => card.querySelector(`[data-${part}]`);
  cards[name] = { card, find, busy: false };
  find('name').textContent = `${title} · ${plan}-Subscription`;
  card.setAttribute('aria-label', find('name').textContent);
  find('can').append(...FEATURES.map((text) => Object.assign(document.createElement('li'), { textContent: text })));
  find('act').addEventListener('click', () => act(name));
  find('form').addEventListener('submit', (event) => {
    event.preventDefault();
    const code = find('code').value;
    if (!/^[!-~]+$/.test(code) || code.startsWith('sk-ant-api')) {
      find('note').textContent = 'Vollständigen Code ohne Leerzeichen einfügen';
      return;
    }
    cards[name].busy = true;
    invoke('enter_code', { code });
    find('code').value = '';
    find('note').textContent = 'Bitte warten …';
    render();
  });
  $('cards').append(card);
}
document.querySelector('.side').addEventListener('click', ({ target }) => target.dataset.page && show(target.dataset.page));
$('toAccounts').addEventListener('click', () => show('accounts'));
$('discard').addEventListener('click', () => invoke('discard_last'));
window.__TAURI__.event.listen('changed', refresh).then(refresh);
