import { download } from './tools.js';
import { t } from './locale.js';
import { el, safeAddress } from './core.js';
import { archivedImage } from './replay.js';

const groups = {
  'Open Graph': ['og:title', 'og:description', 'og:image', 'og:type', 'og:url'],
  'X Card': ['twitter:card', 'twitter:title', 'twitter:description', 'twitter:image'],
  'Page metadata': ['title', 'description', 'canonical', 'robots'],
  'Mobile': ['viewport', 'theme-color', 'mobile-web-app-capable', 'apple-mobile-web-app-capable', 'apple-mobile-web-app-title'],
};

function markup(key, value) {
  const escaped = value.replaceAll('&', '&amp;').replaceAll('"', '&quot;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  if (key === 'title') return `<title>${escaped}</title>`;
  if (key === 'canonical') return `<link rel="canonical" href="${escaped}">`;
  return `<meta ${key.startsWith('og:') ? 'property' : 'name'}="${key}" content="${escaped}">`;
}

export function socialPreview(parent, { row, openGraph, descriptionLimit = 500 }, platform, captures) {
  const tags = row.socialMeta;
  const dialog = el('dialog', { class: 'social-editor', 'aria-labelledby': 'social-heading', onclose: () => dialog.remove() });
  const close = el('button', { type: 'button', onclick: () => dialog.close() }, t('Close'));
  const network = el('select', { 'aria-label': t('Preview platform') },
    ['Facebook', 'LinkedIn', 'X'].map(name => el('option', {}, name)));
  if (platform === 'twitter') network.value = 'X';
  const archived = new Map();
  const picture = el('div', { class: 'social-image' });
  const headline = el('strong', { dir: 'auto' });
  const description = el('p', { dir: 'auto' });
  const card = el('div', { class: 'social-card' }, picture,
    el('div', { class: 'social-copy' }, el('small', { class: 'social-host' }), headline, description));
  const sources = el('div', { class: 'muted social-sources' });
  const output = el('textarea', { readonly: true, dir: 'ltr', rows: 7, 'aria-label': t('HTML preview'), spellcheck: false });
  const copy = el('button', { type: 'button', onclick: copyHtml }, t('Copy HTML'));
  const save = el('button', { type: 'button', onclick: () => download('metadata.html', output.value) }, t('Download HTML'));
  const note = el('p', { role: 'status', class: 'muted' });
  const fields = new Map();
  const checks = new Map();
  const editor = el('div', { class: 'stack', oninput: render });
  const include = el('div', { class: 'row', onchange: render });
  const declarations = row.canonicalEvidence?.sources?.map(s =>
    s.source + ' · ' + (s.destination || 'Invalid') + (s.queryRedacted ? ' (query hidden)' : ''));
  const observed = { title: row.title, description: row.metaDescription, canonical: row.canonical };
  for (const [group, keys] of Object.entries(groups)) {
    const checked = el('input', { type: 'checkbox', checked: group === 'Open Graph' || group === 'X Card' });
    checks.set(group, checked);
    include.append(el('label', {}, checked, ' ', t(group)));
    const section = el('details', { open: group === (network.value === 'X' ? 'X Card' : 'Open Graph') },
      el('summary', {}, t(group)));
    const body = el('div', { class: 'stack' });
    if (group === 'Open Graph') body.append(el('p', { class: 'muted' }, t('Recorded markup · '), openGraph));
    if (group === 'Page metadata') body.append(el('p', { class: 'muted' },
      t('Review HTML and HTTP headers before choosing a canonical or robots directive. Both start blank.')));
    for (const key of keys) {
      const tag = tags?.[key];
      const images = key === 'og:image';
      const multiple = images ? [tag?.value, ...(tag?.alternatives ?? [tag?.other])]
        .filter(Boolean).map(url => url.replace(/[\r\n]/g, ' ')).join('\n') : null;
      const recorded = multiple ?? tag?.value ?? observed[key] ?? '';
      const existing = key === 'title' ? row.contentStats?.titles : key === 'description' ? row.contentStats?.descriptions : 0;
      const conflict = !images && tag?.other != null;
      const clipped = tag?.clipped || row.contentStats?.[key] > recorded.length || (key === 'title' && recorded.length >= 300) || (key === 'description' && recorded.length >= descriptionLimit);
      const manual = existing > 1 || conflict || clipped || ['canonical', 'robots'].includes(key);
      const input = el(images || key.endsWith('description') || key.endsWith('title') ? 'textarea' : 'input',
        { id: 'draft-' + key.replace(':', '-'), dir: 'auto', rows: 2, maxlength: images ? 8192 : 2048,
          placeholder: images ? t('One absolute image URL per line') : undefined });
      input.defaultValue = manual ? '' : recorded;
      const hint = el('small', { class: 'muted' });
      const evidence = key === 'canonical' && declarations?.length ? t('Review declarations') + ' · ' + declarations.join(' / ') :
        key === 'canonical' && tags?.canonicalSources ? t('Review declarations') + ' · ' + tags.canonicalSources.join(' / ') :
        existing > 1 ? t('Multiple declarations · enter a replacement') :
        conflict ? `${t('Conflict')} · ${recorded} / ${tag.other}` :
        clipped ? t('Possibly clipped · enter the full value') :
        recorded ? `${t('Recorded')} · ${tag?.source ?? key}${manual ? ' · ' + recorded : ''}` :
          tag ? t('Empty tag') : tags ? t('No recorded value') : t('Not measured');
      fields.set(key, { input, hint, evidence, replace: Boolean(existing || tag || recorded ||
        key === 'canonical' && declarations?.length) });
      body.append(el('div', { class: 'field' }, el('label', { for: input.id }, key,
        images && t(' (one URL per line)')), input, hint));
    }
    section.append(body);
    editor.append(section);
  }

  function render() {
    note.textContent = '';
    const html = [];
    const omitted = [];
    for (const [group, keys] of Object.entries(groups)) {
      for (const key of keys) {
        const { input, hint, evidence, replace } = fields.get(key);
        hint.textContent = (input.value === input.defaultValue ? evidence : t('Edited locally') + ' · ' + evidence)
          + (replace
            ? ' · ' + t('Replace the existing {key} tag if included', {key}) : '');
        if (!checks.get(group).checked) continue;
        const values = key === 'og:image' ? input.value.split('\n') : [input.value];
        for (const raw of values) {
          const value = raw.trim();
          if (!value) continue;
          if ((key.endsWith(':image') || key === 'og:url' || key === 'canonical') &&
            (!safeAddress(value) || !/^https?:\/\//i.test(value) || /\s/.test(value))) {
            omitted.push(key);
            continue;
          }
          html.push(markup(key, value));
        }
      }
    }
    output.value = html.join('\n');
    save.disabled = copy.disabled = !output.value;
    if (omitted.length) note.textContent = 'Omitted invalid or relative URLs. Use absolute HTTP(S) URLs for ' + omitted.join(', ') + '.';
    const x = network.value === 'X';
    sources.replaceChildren();
    function read(name) {
      let key = (x ? 'twitter:' : 'og:') + name;
      const fallback = x && name !== 'card' && !tags?.[key] && !fields.get(key).input.value.trim()
        && fields.get('og:' + name).input.value.trim();
      if (fallback) key = 'og:' + name;
      const { input, evidence } = fields.get(key);
      const value = name === 'image' ? input.value.trim().split('\n')[0] : input.value.trim();
      const origin = input.value !== input.defaultValue ? t('Edited locally') : evidence;
      sources.append(el('div', {}, el('b', {}, name + ' · '), fallback && t('Fallback') + ' · ', key, ' · ', origin));
      return value;
    }
    headline.textContent = read('title') || t('No title');
    description.textContent = read('description') || t('No description');
    const image = read('image');
    const type = read(x ? 'card' : 'type');
    const address = x ? row.url : read('url');
    card.querySelector('.social-host').textContent = safeAddress(address) ? new URL(address).hostname : t('No valid og:url');
    const small = x && type === 'summary';
    card.dataset.layout = small ? 'square' : network.value;
    if (archived.get(image)) picture.replaceChildren(archived.get(image));
    else picture.replaceChildren(el('span', {}, image ? t('Image not captured') : t('No image')),
      el('small', {}, small ? '1:1 crop' : x ? '2:1 crop' : '1.91:1 crop'),
      ...(image ? [el('bdi', {}, image)] : []));
    if (x && !['summary', 'summary_large_image'].includes(type)) {
      sources.append(el('div', {}, 'Showing a sample large layout. The recorded card type has no matching preview.'));
    }
  }

  network.onchange = () => {
    const [og, twitter] = editor.children;
    twitter.open = network.value === 'X';
    og.open = !twitter.open;
    render();
  };
  const reset = el('button', { type: 'button', onclick: () => {
    for (const { input } of fields.values()) input.value = input.defaultValue;
    for (const check of checks.values()) check.checked = check.defaultChecked;
    render();
  } }, t('Reset edits'));
  async function copyHtml() {
    try {
      await navigator.clipboard.writeText(output.value);
      copy.textContent = t('Copied');
      setTimeout(() => { copy.textContent = t('Copy HTML'); }, 1800);
    } catch { output.select(); note.textContent = t('HTML selected. Use your keyboard to copy it.'); }
  }
  dialog.append(el('div', { class: 'stack' },
    el('div', { class: 'row social-header' }, el('h2', { id: 'social-heading' }, t('Social preview & HTML')), close),
    el('bdi', { class: 'muted' }, row.url),
    el('div', { class: 'social-layout' },
      el('div', { class: 'stack' }, el('div', { class: 'row' }, network, reset),
        el('p', { class: 'muted' }, t('Estimated layout and clipping. Images stay offline. Edits are discarded on close.')),
        card, sources, el('button', { type: 'button', onclick: () => {
          editor.firstChild.open = true;
          editor.firstChild.querySelector('summary').focus();
        } }, t('Review Open Graph markup'))),
      editor),
    el('h3', {}, t('HTML preview')), include,
    el('p', { class: 'muted' }, t('Replace matching tags in the head. Blank fields and inferred fallbacks are omitted. Review all values before publishing.')),
    output, note, el('div', { class: 'row' }, copy, save)));
  parent.append(dialog);
  render();
  dialog.showModal();
  // Only recorded URLs enter the archive lookup. Drafts stay in this tab.
  if (!captures) return;
  for (const tag of [tags?.['og:image'], tags?.['twitter:image']]) {
    if (!tag?.value || tag.clipped || archived.has(tag.value)) continue;
    archived.set(tag.value, null);
    archivedImage(captures, tag.relative || tag.value).catch(() => null).then(image => {
      if (!image || !dialog.open) return;
      archived.set(tag.value, image);
      render();
    });
  }
}
