// The app sets TEXTS and LANGUAGE before the page loads, see `texts` in main.rs.
const t = (key, values = {}) => (TEXTS[key] ?? key).replace(/\{(\w+)\}/g, (_, name) => values[name]);
const known = (key) => TEXTS[key] && t(key);

function translate(root) {
  for (const node of root.querySelectorAll('[data-t]')) node.textContent = t(node.dataset.t);
  for (const node of root.querySelectorAll('[data-t-label]')) node.setAttribute('aria-label', t(node.dataset.tLabel));
  for (const node of root.querySelectorAll('[data-t-hint]')) node.placeholder = t(node.dataset.tHint);
  for (const template of root.querySelectorAll('template')) translate(template.content);
}

document.documentElement.lang = LANGUAGE;
translate(document);
