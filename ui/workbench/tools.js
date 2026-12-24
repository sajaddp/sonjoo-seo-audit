import { el, safeAddress } from './core.js';

function field(label, input) {
  return el('label', { class: 'field' }, label, input);
}

function copyButton(getText) {
  const status = el('span', { role: 'status' });
  return el('div', { class: 'row' }, el('button', { type: 'button', onclick: async () => {
    try {
      const text = getText();
      if (!text) return;
      await navigator.clipboard.writeText(text);
      status.textContent = 'Copied';
    } catch { status.textContent = 'Clipboard unavailable. Select the text and copy manually.'; }
  } }, 'Copy'), status);
}

const tags = ['source', 'medium', 'campaign', 'term', 'content'];
export function campaign(destination, values, replace) {
  let url;
  try { url = new URL(destination); } catch { return { error: 'Enter an absolute URL, including https:// or http://.' }; }
  if (!/^https?:\/\//i.test(destination) || !safeAddress(destination) || url.username || url.password)
    return { error: 'Use an HTTP or HTTPS address without credentials.' };
  const existing = [];
  for (const [key, value] of [...url.searchParams]) {
    if (!tags.some(tag => key.toLowerCase() === 'utm_' + tag)) continue;
    existing.push(key + '=' + value);
    url.searchParams.delete(key);
  }
  if (existing.length && !replace) return { existing, error: 'Confirm replacement or edit the destination.' };
  for (const tag of tags) {
    const value = values[tag]?.trim();
    if (value) url.searchParams.set('utm_' + tag, value);
    else if (!['term','content'].includes(tag)) return { existing, error: 'Enter the campaign ' + (tag === 'campaign' ? 'name' : tag) + '.' };
  }
  return { existing, url: url.href };
}

function builder() {
  const destination = el('input', { type: 'url', placeholder: 'https://example.com/' });
  const inputs = tags.map(() => el('input', { dir: 'auto' }));
  const accept = el('input', { type: 'checkbox' });
  const existing = el('div', { class: 'stack' });
  const preview = el('textarea', { readonly: true, rows: 3 });
  const status = el('p', { role: 'status' });
  const copy = copyButton(() => preview.value);
  function update(event) {
    if (event?.target === destination) accept.checked = false;
    const result = campaign(destination.value.trim(), Object.fromEntries(tags.map((tag,i) => [tag, inputs[i].value])), accept.checked);
    existing.hidden = !result.existing?.length;
    existing.firstChild.textContent = result.existing?.join(' · ') || '';
    preview.value = result.url || '';
    copy.hidden = !result.url;
    status.textContent = result.error || '';
  }
  existing.append(el('p'), el('label', {}, accept, ' Replace existing campaign fields, including empty optional fields'));
  update();
  return el('section', { class: 'panel stack', oninput: update },
    el('h2', {}, 'UTM link builder'), field('Destination', destination), existing,
    ['Source', 'Medium', 'Campaign name', 'Term (optional)', 'Content (optional)'].map((label,i) => field(label, inputs[i])),
    status, field('Campaign URL', preview), copy);
}

export function renderTools(main) {
  main.replaceChildren(el('h1', {}, 'SEO tools'), builder());
}
