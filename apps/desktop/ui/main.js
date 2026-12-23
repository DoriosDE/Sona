const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const ACCOUNTS = {
  openai: { name: 'OpenAI', plan: 'ChatGPT' },
  anthropic: { name: 'Anthropic', plan: 'Claude' },
};
let view;
let asked = 0;
const cards = {};

const reason = (name, code) => known(`sign-in.${code}`) ?? known(`${name}.${code}`) ?? t(`${name}.other`);
const problemText = (code) => known(`error.${code}`) ?? t('state.not-ready');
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
  if (speech && corrector) return t('privacy.audio-and-text', { speech: speech.name, corrector: corrector.name });
  if (speech) return t('privacy.audio', speech);
  return corrector ? t('privacy.text', corrector) : t('privacy.local');
}

function renderStart() {
  const loading = view.problem === 'loading';
  const needed = [...new Set([view.speech, view.corrector])].filter((name) => ACCOUNTS[name] && missing(name));
  const problem = view.problem || view.correction_problem || needed.length;
  const ready = t(needed.includes(view.speech) ? 'state.not-ready' : 'state.ready');
  $('status').className = `status ${view.active ? 'busy' : problem ? 'problem' : ''}`;
  $('state').textContent = view.active ? t('state.dictating') : view.problem ? problemText(view.problem) : ready;
  const correction = view.model ?? (view.correction_problem ? problemText(view.correction_problem) : t('start.correction-off'));
  $('using').textContent = view.speech ? t('start.using', { speech: t(`speech.${view.speech}`), correction }) : '';
  $('notice').hidden = loading || !needed.length;
  $('reason').textContent = needed.map((name) => t(view[name] === 'out' ? 'account.missing' : 'account.was-expired', ACCOUNTS[name])).join(' ');
  $('hotkey').textContent = view.hotkey;
  $('privacy').textContent = view.speech ? privacy() : '';
  $('last').textContent = view.last || t('start.last-none');
  $('discard').hidden = !view.last;
}

function renderAccount(name) {
  const { card, find, busy } = cards[name];
  const state = view[name];
  const waiting = view.waiting === name;
  const code = waiting && name === 'anthropic';
  find('state').textContent = waiting ? t('account.waiting') : known(`account.${state}`) ?? problemText(state);
  find('state').classList.toggle('warn', !waiting && !['in', 'out'].includes(state));
  const act = find('act');
  act.textContent = waiting ? t(`${name}.cancel`) : t({ in: 'account.sign-out', out: 'account.sign-in' }[state] ?? 'account.sign-in-again');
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
  $('version').textContent = t('nav.version', view);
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
  const again = view[name] !== 'out';
  if (!await ask(t(again ? 'sign-in.ask-again' : 'sign-in.ask', ACCOUNTS[name]), t(`${name}.about`), t('sign-in.open'))) return;
  cards[name].find('note').textContent = t(`${name}.waiting`);
  await invoke('sign_in', { service: name });
  cards[name].find('note').textContent = '';
}

async function signOut(name) {
  const effects = [];
  if (view.speech === name) effects.push(t('sign-out.speech'));
  if (view.corrector === name) effects.push(t('sign-out.correction'));
  if (!await ask(t('sign-out.ask', ACCOUNTS[name]), [...effects, t(`${name}.leaving`)].join('\n\n'), t('account.sign-out'))) return;
  cards[name].busy = true;
  cards[name].find('note').textContent = t('account.wait');
  render();
  cards[name].find('note').textContent = t(`sign-out.${await invoke('sign_out', { service: name })}`);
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

for (const name of Object.keys(ACCOUNTS)) {
  const card = $('card').content.firstElementChild.cloneNode(true);
  const find = (part) => card.querySelector(`[data-${part}]`);
  cards[name] = { card, find, busy: false };
  find('name').textContent = t('account.title', ACCOUNTS[name]);
  card.setAttribute('aria-label', find('name').textContent);
  find('can').append(...['speech', 'correction'].map((can) => Object.assign(document.createElement('li'), { textContent: t(`account.${can}`) })));
  find('act').addEventListener('click', () => act(name));
  find('form').addEventListener('submit', (event) => {
    event.preventDefault();
    const code = find('code').value;
    if (!/^[!-~]+$/.test(code) || code.startsWith('sk-ant-api')) {
      find('note').textContent = t('account.code-invalid');
      return;
    }
    cards[name].busy = true;
    invoke('enter_code', { code });
    find('code').value = '';
    find('note').textContent = t('account.wait');
    render();
  });
  $('cards').append(card);
}
document.querySelector('.side').addEventListener('click', ({ target }) => target.dataset.page && show(target.dataset.page));
$('toAccounts').addEventListener('click', () => show('accounts'));
$('discard').addEventListener('click', () => invoke('discard_last'));
window.__TAURI__.event.listen('changed', refresh).then(refresh);
