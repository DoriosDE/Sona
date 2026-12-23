const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const ACCOUNTS = {
  openai: { name: 'OpenAI', plan: 'ChatGPT', can: ['Spracherkennung, experimentell', 'Korrektur'] },
  anthropic: { name: 'Anthropic', plan: 'Claude', can: ['Spracherkennung, experimentell', 'Korrektur mit Claude Haiku 4.5'] },
};
const SPEECH = { vosk: 'Vosk · offline', openai: 'OpenAI · Cloud', anthropic: 'Anthropic · Cloud', mock: 'Mock · Testtext' };
const STATE = { in: 'Angemeldet', out: 'Nicht angemeldet', expired: 'Anmeldung abgelaufen' };
const FAILED = {
  cancelled: '', timeout: 'Die Zeit ist abgelaufen. Starte die Anmeldung noch einmal.',
  browser: 'Der Browser ließ sich nicht öffnen.', dictating: 'Das geht nicht während eines Diktats.',
  waiting: 'Es läuft schon eine Anmeldung.', port: 'Die Anmeldung kann den Browser nicht erreichen. Läuft gerade eine andere Anmeldung bei OpenAI?',
  refused: 'Die Anmeldung wurde abgelehnt. Starte sie noch einmal.',
};
let view;
let asked = 0;
const cards = {};

const reason = (code) => FAILED[code] ?? `${ERROR[code] ?? 'Das hat nicht geklappt'}.`;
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
  find('state').textContent = !waiting ? STATE[state] ?? reason(state)
    : busy ? 'Anmeldung wird geprüft …'
    : code ? 'Melde dich im Browser an und füge den Code hier ein.' : 'Wartet auf die Anmeldung im Browser …';
  find('state').classList.toggle('warn', !waiting && !['in', 'out'].includes(state));
  const act = find('act');
  act.textContent = waiting ? 'Abbrechen' : { in: 'Abmelden', out: 'Im Browser anmelden' }[state] ?? 'Neu anmelden';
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
  const { name: title, plan } = ACCOUNTS[name];
  const again = view[name] !== 'out';
  const details = `Im Browser meldest du dich mit ${plan} an. Sona nutzt danach deine ${plan}-Subscription.${again ? ' Der alte Zugang wird erst nach erfolgreicher Anmeldung ersetzt.' : ''}`;
  if (await ask(`Bei ${title} ${again ? 'neu ' : ''}anmelden?`, details, 'Browser öffnen')) await invoke('sign_in', { service: name });
}

async function signOut(name) {
  const effects = [];
  if (view.speech === name) effects.push('Die Spracherkennung wechselt zu Vosk.');
  if (view.corrector === name) effects.push('Die Korrektur wird ausgeschaltet.');
  const title = ACCOUNTS[name].name;
  if (!await ask(`Bei ${title} abmelden?`, effects.join(' ') || 'Der Zugang wird von diesem Gerät entfernt.', 'Abmelden')) return;
  cards[name].busy = true;
  render();
  const revoked = await invoke('sign_out', { service: name });
  if (!revoked) cards[name].find('error').textContent = `Hier abgemeldet, aber ${title} hat das nicht bestätigt. Prüfe die verbundenen Apps in deinem Konto.`;
}

async function act(name) {
  const card = cards[name];
  if (view.waiting === name) return invoke('cancel_sign_in');
  card.find('error').textContent = '';
  try {
    await (view[name] === 'in' ? signOut(name) : signIn(name));
  } catch (code) {
    card.find('error').textContent = reason(code);
  }
  card.busy = false;
  await refresh();
}

for (const [name, { name: title, plan, can }] of Object.entries(ACCOUNTS)) {
  const card = $('card').content.firstElementChild.cloneNode(true);
  const find = (part) => card.querySelector(`[data-${part}]`);
  cards[name] = { card, find, busy: false };
  find('name').textContent = `${title} · ${plan}-Subscription`;
  card.setAttribute('aria-label', find('name').textContent);
  find('can').append(...can.map((text) => Object.assign(document.createElement('li'), { textContent: text })));
  find('act').addEventListener('click', () => act(name));
  find('form').addEventListener('submit', (event) => {
    event.preventDefault();
    cards[name].busy = true;
    invoke('enter_code', { code: find('code').value });
    find('code').value = '';
    render();
  });
  $('cards').append(card);
}
document.querySelector('.side').addEventListener('click', ({ target }) => target.dataset.page && show(target.dataset.page));
$('toAccounts').addEventListener('click', () => show('accounts'));
$('discard').addEventListener('click', () => invoke('discard_last'));
window.__TAURI__.event.listen('changed', refresh).then(refresh);
