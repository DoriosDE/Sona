const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const ACCOUNTS = {
  openai: { name: 'OpenAI', plan: 'ChatGPT' },
  anthropic: { name: 'Anthropic', plan: 'Claude' },
};
// Shown as recommended, never chosen by Sona.
const RECOMMENDED = 'gpt-6.1-terra';
const CHOICES = ['insertion', 'theme', 'position'];
const SWITCHES = ['sounds', 'still'];
let view;
let asked = 0;
const cards = {};
/** The style being edited: its id (null for a new one) and the name and text it started with. */
let draft = null;
let stylesShown = '';
let recording = false;

const reason = (name, code) => known(`sign-in.${code}`) ?? known(`${name}.${code}`) ?? t(`${name}.other`);
const problemText = (code) => known(`error.${code}`) ?? t('state.not-ready');
const missing = (account) => ['out', 'expired'].includes(view[account]);

const accountText = (name) => known(`account.${view[name]}`) ?? problemText(view[name]);

function ask(question, details, yes, no = t('dialog.back')) {
  $('question').textContent = question;
  $('details').textContent = details;
  $('yes').textContent = yes;
  $('no').textContent = no;
  $('dialog').returnValue = 'no';
  $('dialog').showModal();
  return new Promise((done) => {
    $('dialog').addEventListener('close', () => done($('dialog').returnValue === 'yes'), { once: true });
  });
}

function show(page) {
  for (const section of document.querySelectorAll('main > section')) section.hidden = section.id !== page;
  for (const button of document.querySelectorAll('[data-page]')) {
    if (button.dataset.page === (page === 'style' ? 'correction' : page)) button.setAttribute('aria-current', 'page');
    else button.removeAttribute('aria-current');
  }
  document.querySelector('main').scrollTop = 0;
}

/** Leaves the page. A changed instruction is dropped only after a question. */
async function go(page) {
  const changed = draft && ($('styleName').value !== draft.name || $('styleText').value !== draft.text);
  if (changed && !await ask(t('style.discard-ask'), t('style.discard-text'), t('dialog.discard'), t('style.discard-back'))) return;
  draft = null;
  if (recording) invoke('cancel_recording');
  $('recordNote').textContent = '';
  show(page);
}

/** Saves a choice. The window then shows what Sona really uses, also after a failure. */
async function change(command, values) {
  try {
    await invoke(command, values);
  } catch (code) {
    console.warn(command, code);
  }
  await refresh();
}

function addOption(list, group, choose) {
  const option = $('option').content.firstElementChild.cloneNode(true);
  const find = (part) => option.querySelector(part);
  const parts = { radio: find('input'), name: find('[data-name]'), detail: find('[data-detail]'), more: find('[data-more]') };
  parts.radio.name = group;
  parts.radio.addEventListener('change', choose);
  parts.more.hidden = true;
  $(list).append(option);
  return parts;
}

function privacy() {
  const speech = ACCOUNTS[view.speech];
  const corrector = ACCOUNTS[view.corrector];
  if (speech && corrector) return t('privacy.audio-and-text', { speech: speech.name, corrector: corrector.name });
  if (speech) return t('privacy.audio', speech);
  return corrector ? t('privacy.text', corrector) : t('privacy.local');
}

const needs = (...names) => [...new Set(names)].filter((name) => ACCOUNTS[name] && missing(name));

function renderNotices() {
  $('settings').hidden = !view.notice;
  $('settings').firstElementChild.textContent = view.notice ? t(`settings.${view.notice}`) : '';
  const pages = { start: needs(view.speech, view.corrector), speech: needs(view.speech), correction: needs(view.corrector) };
  for (const [page, needed] of Object.entries(pages)) {
    const notice = document.querySelector(`[data-needs=${page}]`);
    notice.hidden = !needed.length;
    notice.firstElementChild.textContent = needed.map((name) => t(view[name] === 'out' ? 'account.missing' : 'account.was-expired', ACCOUNTS[name])).join(' ');
  }
  for (const node of document.querySelectorAll('.privacy')) node.textContent = privacy();
  const signedIn = Object.keys(ACCOUNTS).every((name) => view[name] === 'in');
  for (const node of document.querySelectorAll('[data-where]')) node.hidden = signedIn;
}

function renderStart() {
  const needed = needs(view.speech, view.corrector);
  const problem = view.problem || view.correction_problem || needed.length;
  const ready = t(needed.includes(view.speech) ? 'state.not-ready' : 'state.ready');
  $('status').className = `status ${view.active ? 'busy' : problem ? 'problem' : ''}`;
  $('state').textContent = view.active ? t('state.dictating') : view.problem ? problemText(view.problem) : ready;
  const correction = view.model ?? (view.correction_problem ? problemText(view.correction_problem) : t('start.correction-off'));
  $('using').textContent = t('start.using', { speech: t(`speech.${view.speech}`), correction });
  $('hotkey').textContent = view.hotkey;
  $('last').textContent = view.last || t('start.last-none');
  $('discard').hidden = !view.last;
}

function renderSpeech() {
  for (const [name, option] of Object.entries(speeches)) {
    const locked = ACCOUNTS[name] && view[name] !== 'in';
    option.radio.checked = view.speech === name;
    option.radio.disabled = locked;
    option.detail.textContent = locked ? accountText(name) : ACCOUNTS[name] ? t('recognition.cloud') : voskText();
  }
  $('mock').hidden = view.speech !== 'mock';
}

/** The model Vosk can use, if there is one. */
const voskModel = () => view.problem !== 'model' && view.models.find(({ chosen, installed }) => chosen && installed);

function voskText() {
  const model = voskModel();
  const loading = view.models.find(({ percent }) => percent !== null);
  return [
    model && `${languages.of(model.language)} · ${t('recognition.vosk-window')}`,
    loading && `${languages.of(loading.language)}: ${voskDetail(loading)}`,
  ].filter(Boolean).join(' ') || t('vosk.missing');
}

const languages = new Intl.DisplayNames([window.LANGUAGE], { type: 'language' });

function voskDetail({ percent, installed, suggested, bytes }) {
  if (percent !== null) return percent < 100 ? t('vosk.loading', { percent }) : t('vosk.unpacking');
  if (installed) return t('vosk.installed');
  return t(suggested ? 'vosk.size-suggested' : 'vosk.size', { size: Math.round(bytes / 2 ** 20) });
}

function renderVoskModels() {
  const loading = view.models.some(({ percent }) => percent !== null);
  for (const model of view.models) {
    const row = voskModels[model.name] ??= addVoskModel(model);
    const action = model.percent !== null ? 'cancel' : model.installed ? 'delete' : 'download';
    row.pick.disabled = !model.installed;
    if (model.chosen && model.installed) row.pick.setAttribute('aria-current', 'true');
    else row.pick.removeAttribute('aria-current');
    row.detail.textContent = voskDetail(model);
    row.more.dataset.action = action;
    row.more.textContent = t(action === 'download' ? 'vosk.download' : `dialog.${action}`);
    row.more.setAttribute('aria-label', `${row.name.textContent}: ${row.more.textContent}`);
    // Vosk needs the model it is using, unless it cannot load it.
    row.more.disabled = action === 'delete' ? model.chosen && view.speech === 'vosk' && view.problem !== 'model' : action === 'download' && loading;
  }
  const { more } = speeches.vosk;
  more.hidden = false;
  more.textContent = t(voskModel() ? 'model.change' : 'vosk.to-models');
  if (voskModel()) more.setAttribute('aria-label', t('vosk.change-label'));
  else more.removeAttribute('aria-label');
  $('noModel').hidden = view.problem !== 'model';
}

function addVoskModel({ name, language }) {
  const model = $('voskModel').content.firstElementChild.cloneNode(true);
  const find = (part) => model.querySelector(`[data-${part}]`);
  const row = { pick: find('pick'), name: find('name'), detail: find('detail'), more: find('more') };
  row.name.textContent = languages.of(language);
  row.pick.addEventListener('click', async () => {
    $('voskDialog').close();
    await voskAction('use_vosk_model', name);
    speeches.vosk.radio.focus();
  });
  row.more.addEventListener('click', async ({ detail }) => {
    // By the second click of a double click, the button already cancels the download.
    if (detail > 1) return;
    const { action } = row.more.dataset;
    if (action === 'cancel') return invoke('cancel_download');
    if (action === 'delete' && !await ask(t('vosk.delete-ask', { name: row.name.textContent }), t('vosk.delete-text'), t('dialog.delete'))) return;
    await voskAction(`${action}_model`, name);
  });
  $('voskModels').append(model);
  return row;
}

/** Choosing a model also makes Vosk listen. Closing the list changes nothing, a download goes on. */
function chooseVoskModel() {
  voskNote('');
  $('voskDialog').showModal();
}

/** On the page and in the list, because a download may end after the list was closed. */
function voskNote(text) {
  for (const note of document.querySelectorAll('[data-vosk-note]')) note.textContent = text;
}

async function voskAction(command, name) {
  voskNote('');
  try {
    await invoke(command, { name });
  } catch (code) {
    if (code !== 'cancelled') voskNote(known(`vosk.${code}`) ?? known(`settings.${code}`) ?? problemText(code));
  }
  await refresh();
}

/** What keeps the correction from being switched on. */
function correctionBlock() {
  const names = Object.keys(ACCOUNTS);
  if (names.every((name) => view[name] !== 'in')) return t('correction.needs-account');
  const name = view.chosen_corrector;
  const ready = !ACCOUNTS[name] || (view[name] === 'in' && (name !== 'openai' || view.openai_model));
  return ready ? '' : t('correction.needs-model');
}

function renderCorrection() {
  const block = view.corrector ? '' : correctionBlock();
  $('correct').checked = !!view.corrector;
  $('correct').disabled = !!block;
  $('correctDetail').textContent = block || t('correction.switch-detail-window');
  for (const [name, option] of Object.entries(correctors)) {
    const locked = view[name] !== 'in';
    const model = name === 'openai' ? view.openai_model?.name : 'Claude Haiku 4.5';
    option.radio.checked = view.chosen_corrector === name && view[name] !== 'out' && !!model;
    option.radio.disabled = locked;
    option.name.textContent = model ?? t(locked ? 'model.title' : 'model.choose');
    option.detail.textContent = locked ? accountText(name) : t('account.title', ACCOUNTS[name]);
  }
  correctors.openai.more.hidden = view.openai !== 'in' || !view.openai_model;
  const styles = JSON.stringify(view.styles);
  if (styles !== stylesShown) {
    stylesShown = styles;
    $('styles').replaceChildren();
    for (const style of view.styles) {
      const option = addOption('styles', 'style', () => change('use_style', { id: style.id }));
      option.radio.value = style.id;
      option.name.textContent = style.name;
      option.detail.textContent = style.text;
      option.more.hidden = false;
      option.more.textContent = t('dialog.edit');
      option.more.setAttribute('aria-label', t('style.edit-name', style));
      option.more.addEventListener('click', () => editStyle(style));
    }
  }
  for (const radio of $('styles').querySelectorAll('input')) radio.checked = Number(radio.value) === view.style;
}

function renderShortcut() {
  $('keys').textContent = recording ? t('hotkey.recording') : view.keys;
  $('record').textContent = t(recording ? 'hotkey.stop' : 'hotkey.change');
  if (recording) $('record').removeAttribute('aria-label');
  else $('record').setAttribute('aria-label', t('hotkey.change-label'));
  for (const [name, option] of Object.entries(modes)) option.radio.checked = view.hotkey_mode === name;
}

/** Sona itself takes the keys, because a page never sees some of them. */
async function record() {
  if (recording) return invoke('cancel_recording');
  recording = true;
  $('recordNote').textContent = '';
  renderShortcut();
  let note;
  try {
    await invoke('record_hotkey');
    note = t('hotkey.saved');
  } catch (code) {
    note = known(`hotkey.${code}`) ?? '';
  }
  recording = false;
  await refresh();
  if (!$('shortcut').hidden) $('recordNote').textContent = note;
}

function renderAccount(name) {
  const { card, find, busy } = cards[name];
  const state = view[name];
  const waiting = view.waiting === name;
  const code = waiting && name === 'anthropic';
  find('state').textContent = waiting ? t('account.waiting') : accountText(name);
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
  renderNotices();
  renderStart();
  renderSpeech();
  renderVoskModels();
  renderCorrection();
  renderShortcut();
  renderGeneral();
  Object.keys(ACCOUNTS).forEach(renderAccount);
}

function renderGeneral() {
  for (const name of CHOICES) $(name).value = view.general[name];
  for (const name of SWITCHES) $(name).checked = view.general[name];
  const still = view.general.still || matchMedia('(prefers-reduced-motion: reduce)').matches;
  document.documentElement.classList.toggle('still', still);
}

function saveGeneral() {
  const general = {};
  for (const name of CHOICES) general[name] = $(name).value;
  for (const name of SWITCHES) general[name] = $(name).checked;
  change('use_general', { general });
}

/** Sona does not store this. It can also be changed in the Task Manager. */
async function readAutostart() {
  try {
    $('autostart').checked = await invoke('autostart');
  } catch {
    $('autostartNote').textContent = t('general.autostart-failed');
  }
}

async function useAutostart() {
  $('autostartNote').textContent = '';
  try {
    await invoke('use_autostart', { on: $('autostart').checked });
  } catch {
    $('autostartNote').textContent = t('general.autostart-failed');
  }
  await readAutostart();
}

async function refresh() {
  const mine = ++asked;
  const next = await invoke('view');
  // A slower answer must not replace a newer one.
  if (mine !== asked) return;
  view = next;
  render();
}

async function chooseSpeech(speech) {
  if (speech === 'vosk' && !voskModel()) {
    render();
    return chooseVoskModel();
  }
  const cloud = ACCOUNTS[speech];
  if (cloud && !await ask(t('recognition.ask', cloud), t(`recognition.${speech}`), t('recognition.use'))) return render();
  await change('use_speech', { speech });
}

/** Choosing a model also makes OpenAI correct. Closing the list changes nothing. */
async function chooseModel() {
  const { more, radio } = correctors.openai;
  const note = $('modelNote');
  note.textContent = t('model.loading');
  more.disabled = true;
  let models = [];
  try {
    models = await invoke('models');
    note.textContent = models.length ? '' : t('model.none');
  } catch (code) {
    note.textContent = `${t('model.failed')} ${reason('openai', code)}`;
  }
  more.disabled = false;
  render();
  // The user may have moved on while the list was loading.
  if (!models.length || $('correction').hidden || document.querySelector('dialog[open]')) return;
  $('modelList').replaceChildren(...models.map((model) => {
    const button = Object.assign(document.createElement('button'), { className: 'button', type: 'button' });
    button.textContent = model.slug === RECOMMENDED ? t('model.recommended', model) : model.name;
    if (model.slug === view.openai_model?.slug) button.setAttribute('aria-current', 'true');
    button.addEventListener('click', async () => {
      $('models').close();
      await change('use_model', { model });
      radio.focus();
    });
    return button;
  }));
  $('models').showModal();
}

function chooseCorrector(corrector) {
  $('modelNote').textContent = '';
  if (corrector === 'openai' && !view.openai_model) return chooseModel();
  return change('use_corrector', { corrector });
}

function styleProblem(code) {
  const field = { 'name-empty': 'styleName', 'name-taken': 'styleName', 'text-empty': 'styleText' }[code];
  for (const id of ['styleName', 'styleText']) $(id).removeAttribute('aria-invalid');
  $('styleError').textContent = code ? known(`style.${code}`) ?? t('settings.unsaved') : '';
  if (!field) return;
  $(field).setAttribute('aria-invalid', 'true');
  $(field).focus();
}

function editStyle(style) {
  $('styleTitle').textContent = t(style ? 'style.edit' : 'style.new');
  $('styleName').value = style?.name ?? '';
  $('styleText').value = style?.text ?? '';
  // Read back, because a field may change line breaks.
  draft = { id: style?.id ?? null, name: $('styleName').value, text: $('styleText').value };
  $('styleReset').hidden = draft.id !== 0;
  $('styleDelete').hidden = !draft.id;
  styleProblem();
  show('style');
  $('styleName').focus();
}

async function saveStyle(event) {
  event.preventDefault();
  try {
    // Blank text would mean the standard text, so Sona refuses it.
    await invoke('save_style', { id: draft.id, name: $('styleName').value, text: $('styleText').value });
  } catch (code) {
    return styleProblem(code);
  }
  draft = null;
  await refresh();
  show('correction');
}

async function deleteStyle() {
  const style = view.styles.find(({ id }) => id === draft.id);
  const details = view.style === draft.id ? t('style.delete-next', view.styles[0]) : t('style.delete-text');
  if (!await ask(t('style.delete-ask', style), details, t('dialog.delete'))) return;
  try {
    await invoke('delete_style', { id: style.id });
  } catch (code) {
    return styleProblem(code);
  }
  draft = null;
  await refresh();
  show('correction');
}

/** The field gets the supplied text of the window language. It counts only after saving. */
async function resetStyle() {
  $('styleText').value = await invoke('standard_text');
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
const speeches = {};
for (const name of ['vosk', ...Object.keys(ACCOUNTS)]) {
  speeches[name] = addOption('speeches', 'speech', () => chooseSpeech(name));
  speeches[name].name.textContent = ACCOUNTS[name] ? t('account.title', ACCOUNTS[name]) : 'Vosk';
}
const voskModels = {};
speeches.vosk.more.addEventListener('click', chooseVoskModel);
const correctors = {};
for (const name of ['anthropic', 'openai']) correctors[name] = addOption('correctors', 'corrector', () => chooseCorrector(name));
correctors.openai.more.textContent = t('model.change');
correctors.openai.more.setAttribute('aria-label', t('model.change-label'));
correctors.openai.more.addEventListener('click', chooseModel);
$('correct').addEventListener('change', () => change('use_correction', { on: $('correct').checked }));
const modes = {};
for (const [mode, key] of [['both', 'both'], ['hold', 'hold-only'], ['toggle', 'toggle']]) {
  modes[mode] = addOption('modes', 'mode', () => change('use_hotkey_mode', { mode }));
  modes[mode].name.textContent = t(`hotkey.${key}`);
  modes[mode].detail.textContent = t(`hotkey.${key}-detail`);
}
$('record').addEventListener('click', record);
window.addEventListener('blur', () => recording && invoke('cancel_recording'));
for (const name of [...CHOICES, ...SWITCHES]) $(name).addEventListener('change', saveGeneral);
$('autostart').addEventListener('change', useAutostart);
window.addEventListener('focus', readAutostart);
readAutostart();
$('newStyle').addEventListener('click', () => editStyle());
$('styleForm').addEventListener('submit', saveStyle);
$('styleBack').addEventListener('click', () => go('correction'));
$('styleReset').addEventListener('click', resetStyle);
$('styleDelete').addEventListener('click', deleteStyle);
document.querySelector('.side').addEventListener('click', ({ target }) => target.dataset.page && go(target.dataset.page));
for (const button of document.querySelectorAll('[data-needs] button')) button.addEventListener('click', () => go('accounts'));
$('noModel').querySelector('button').addEventListener('click', () => go('speech').then(chooseVoskModel));
$('discard').addEventListener('click', () => invoke('discard_last'));
window.__TAURI__.event.listen('changed', refresh).then(refresh);
